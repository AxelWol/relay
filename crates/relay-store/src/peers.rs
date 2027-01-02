//! Connections to other Relay servers.
//!
//! One server, the hub, orders each channel. The others keep a full copy, so their people can read
//! everything even while the hub is unreachable.

use crate::*;
use chrono::{DateTime, Utc};
use relay_proto::*;
use sqlx::{Row, postgres::PgRow};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Peer {
    pub server: String,
    pub url: String,
    pub public_key: Vec<u8>,
    pub enabled: bool,
    pub last_ok: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}
fn peer_row(r: &PgRow) -> Result<Peer> {
    Ok(Peer { server: r.try_get("server")?, url: r.try_get("url")?, public_key: r.try_get("public_key")?, enabled: r.try_get("enabled")?, last_ok: r.try_get("last_ok")?, last_error: r.try_get("last_error")? })
}

/// New state of one channel for another server.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Push {
    pub channel: ChannelInfo,
    pub version: i64,
    pub events: Vec<Event>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PushAnswer {
    /// Highest position the receiver has; the hub continues from here.
    pub have_seq: i64,
}

impl Store {
    pub async fn add_peer(&self, server: &str, url: &str, key: &[u8]) -> Result<()> {
        if !valid_server_name(server) || server == self.server || key.len() != 49 {
            return Err(StoreError::invalid("invalid server name or key"));
        }
        sqlx::query("INSERT INTO peers (server,url,public_key) VALUES ($1,$2,$3) ON CONFLICT (server) DO UPDATE SET url = EXCLUDED.url, public_key = EXCLUDED.public_key, enabled = true, last_error = NULL")
            .bind(server).bind(url.trim_end_matches('/')).bind(key).execute(&self.pool).await?;
        Ok(())
    }
    pub async fn peers(&self) -> Result<Vec<Peer>> {
        sqlx::query("SELECT * FROM peers ORDER BY server").fetch_all(&self.pool).await?.iter().map(peer_row).collect()
    }
    pub async fn peer(&self, server: &str) -> Result<Peer> {
        let r = sqlx::query("SELECT * FROM peers WHERE server = $1 AND enabled").bind(server).fetch_optional(&self.pool).await?.ok_or(StoreError::NotFound)?;
        peer_row(&r)
    }
    pub async fn set_peer_enabled(&self, server: &str, on: bool) -> Result<()> {
        let n = sqlx::query("UPDATE peers SET enabled = $2 WHERE server = $1").bind(server).bind(on).execute(&self.pool).await?.rows_affected();
        if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
    }
    pub async fn peer_result(&self, server: &str, error: Option<&str>) -> Result<()> {
        sqlx::query("UPDATE peers SET last_ok = CASE WHEN $2::text IS NULL THEN now() ELSE last_ok END, last_error = $2 WHERE server = $1").bind(server).bind(error).execute(&self.pool).await?;
        Ok(())
    }

    /// Whether another server takes part in a channel.
    pub async fn server_in_channel(&self, channel: ChannelId, server: &str) -> Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM channel_members m JOIN channels c ON c.id = m.channel_id WHERE channel_id = $1 AND server = $2 AND federated)").bind(channel.0).bind(server).fetch_one(&self.pool).await?)
    }

    /// Channels with news for another server, including those it was just removed from.
    pub async fn pushes(&self, server: &str) -> Result<Vec<Push>> {
        let rows = sqlx::query("SELECT c.id, c.version, coalesce(p.seq, 0) AS seq FROM channels c LEFT JOIN peer_cursors p ON p.channel_id = c.id AND p.server = $1
             WHERE c.hub = $2 AND c.federated AND (p.channel_id IS NOT NULL OR EXISTS (SELECT 1 FROM channel_members m WHERE m.channel_id = c.id AND m.server = $1))
               AND (p.channel_id IS NULL OR c.last_seq > p.seq OR c.version > p.version) LIMIT 50")
            .bind(server).bind(&self.server).fetch_all(&self.pool).await?;
        let mut out = vec![];
        for r in rows {
            let id = ChannelId(r.try_get("id")?);
            let mut channel = self.channel(id).await?;
            let hidden = self.hides_picture(&channel.members.iter().filter(|m| m.avatar.is_some()).map(|m| m.user.clone()).collect::<Vec<_>>()).await?;
            for m in channel.members.iter_mut().filter(|m| m.user.server() == self.server && hidden.iter().any(|h| h == m.user.name())) { m.avatar = None; }
            let present = channel.members.iter().any(|m| m.user.server() == server);
            // Somebody who left gets the new member list, but no further messages.
            let events = if present { self.events(id, r.try_get("seq")?, None, 200).await? } else { vec![] };
            out.push(Push { channel, version: r.try_get("version")?, events });
        }
        Ok(out)
    }
    pub async fn pushed(&self, server: &str, p: &Push, have_seq: i64) -> Result<()> {
        let present = p.channel.members.iter().any(|m| m.user.server() == server);
        if present {
            sqlx::query("INSERT INTO peer_cursors (server,channel_id,seq,version) VALUES ($1,$2,$3,$4) ON CONFLICT (server,channel_id) DO UPDATE SET seq = EXCLUDED.seq, version = EXCLUDED.version")
                .bind(server).bind(p.channel.id.0).bind(have_seq).bind(p.version).execute(&self.pool).await?;
        } else {
            sqlx::query("DELETE FROM peer_cursors WHERE server = $1 AND channel_id = $2").bind(server).bind(p.channel.id.0).execute(&self.pool).await?;
        }
        Ok(())
    }

    /// Remembers what somebody from here is about to send to a channel of another server, so that the
    /// server there cannot put words into their mouth later.
    pub async fn note_sent(&self, channel: ChannelId, id: EventId, sender: &UserAddr, c: &Content) -> Result<()> {
        let (rest, body) = self.said(c)?;
        sqlx::query("INSERT INTO sent_elsewhere (channel_id,event_id,sender,target,rest,body) VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT (channel_id,event_id,sender) DO UPDATE SET target = EXCLUDED.target, rest = EXCLUDED.rest, body = EXCLUDED.body")
            .bind(channel.0).bind(id.0).bind(sender.to_string()).bind(if let Content::Edit { target, .. } = c { Some(target.0) } else { None }).bind(rest).bind(body).execute(&self.pool).await?;
        Ok(())
    }
    /// The other server did not take it.
    pub async fn not_sent(&self, channel: ChannelId, id: EventId, sender: &UserAddr) -> Result<()> {
        sqlx::query("DELETE FROM sent_elsewhere WHERE channel_id = $1 AND event_id = $2 AND sender = $3").bind(channel.0).bind(id.0).bind(sender.to_string()).execute(&self.pool).await?;
        Ok(())
    }
    /// Keyed hashes of the text and of everything else. Corrections change only the text.
    /// A field that comes to `Content` later has to stay out of this as long as there are servers that
    /// do not know it: they leave it out.
    fn said(&self, c: &Content) -> Result<(Vec<u8>, Vec<u8>)> {
        let mut v = serde_json::to_value(c)?;
        let body = v.as_object_mut().and_then(|o| o.remove("body")).unwrap_or_default();
        Ok((self.mac("sent rest", &[v.to_string().as_bytes()]), self.mac("sent body", &[body.to_string().as_bytes()])))
    }
    /// Whether somebody from here has really sent this. `have`: the position before it.
    async fn really_sent(&self, tx: &mut sqlx::PgConnection, e: &Event, c: Option<&Content>, have: i64) -> Result<bool> {
        let Some(c) = c else { return Ok(false) };
        let (rest, body) = self.said(c)?;
        let noted: Option<(Vec<u8>, Vec<u8>)> = sqlx::query_as("SELECT rest, body FROM sent_elsewhere WHERE channel_id = $1 AND event_id = $2 AND sender = $3")
            .bind(e.channel.0).bind(e.id.0).bind(e.sender.to_string()).fetch_optional(&mut *tx).await?;
        if let Some((r, b)) = noted {
            // When a channel is copied anew, messages come with the text of their last correction.
            return Ok(r == rest && (b == body || sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM sent_elsewhere WHERE channel_id = $1 AND target = $2 AND sender = $3 AND body = $4)")
                .bind(e.channel.0).bind(e.id.0).bind(e.sender.to_string()).bind(body).fetch_one(&mut *tx).await?));
        }
        // Nothing was written down before this was introduced, and what was sent after the last backup is
        // not known any more. The other server can only claim that for what comes before everything newer.
        // A server that began with this version has no such time.
        let updated: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar("SELECT installed_on FROM _sqlx_migrations WHERE version = 8 AND installed_on > (SELECT min(installed_on) FROM _sqlx_migrations) + interval '1 minute'").fetch_optional(&mut *tx).await?;
        let Some(since) = updated.max(self.restored_at) else { return Ok(false) };
        let since = since + chrono::Duration::minutes(2);
        let last: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar("SELECT at FROM events WHERE channel_id = $1 AND seq = $2").bind(e.channel.0).bind(have).fetch_optional(tx).await?;
        Ok(e.at < since && last.is_none_or(|l| l < since))
    }

    /// Whether this request of another server is new.
    pub async fn first_time(&self, origin: &str, nonce: &str) -> Result<bool> {
        Ok(sqlx::query("INSERT INTO peer_requests (origin,nonce) VALUES ($1,$2) ON CONFLICT DO NOTHING").bind(origin).bind(nonce).execute(&self.pool).await?.rows_affected() == 1)
    }

    /// Stores what a hub sent about one of its channels. Comes with the people from here whom it has
    /// quoted wrongly.
    pub async fn mirror(&self, from: &str, p: &Push) -> Result<(PushAnswer, Vec<String>)> {
        let ch = &p.channel;
        policy::validate_channel(ch.kind, None, ch.visibility, ch.level, ch.federated).map_err(StoreError::invalid)?;
        if ch.hub != from || !ch.federated || ch.hub == self.server || ch.members.len() > 10_000 {
            return Err(StoreError::Forbidden("a server can only publish its own shared channels"));
        }
        let mut tx = self.pool.begin().await?;
        let known = sqlx::query("SELECT hub, level, last_seq FROM channels WHERE id = $1 FOR UPDATE").bind(ch.id.0).fetch_optional(&mut *tx).await?;
        let (mut have, mut changed) = (0i64, known.is_none());
        let mut forged: Vec<String> = vec![];
        if let Some(k) = &known {
            if k.try_get::<&str, _>("hub")? != from {
                return Err(StoreError::Forbidden("this channel belongs to another server"));
            }
            // Otherwise a hub could quietly turn an encrypted channel into a readable one.
            if k.try_get::<&str, _>("level")? != ch.level.as_str() {
                return Err(StoreError::Forbidden("the security level of a channel never changes"));
            }
            have = k.try_get("last_seq")?;
        } else {
            sqlx::query("INSERT INTO channels (id,hub,kind,name,topic,visibility,level,federated,created_by,created_at,keys_stay) VALUES ($1,$2,$3,$4,$5,$6,$7,true,$8,$9,$10)")
                .bind(ch.id.0).bind(from).bind(ch.kind.as_str()).bind(clean_name(&ch.name).unwrap_or_default()).bind(ch.topic.chars().take(500).collect::<String>())
                .bind(ch.visibility.as_str()).bind(ch.level.as_str()).bind(ch.created_by.to_string()).bind(ch.created_at).bind(ch.keys_stay && ch.level == SecurityLevel::Confidential).execute(&mut *tx).await?;
        }
        for e in &p.events {
            if e.channel != ch.id || (ch.level.is_e2ee() && e.kind == EventKind::Message) {
                return Err(StoreError::invalid("event does not belong into this channel"));
            }
            if e.seq <= have {
                continue;
            }
            if e.seq != have + 1 {
                break; // The answer tells the hub where to continue.
            }
            let content = (e.kind == EventKind::Message).then(|| serde_json::from_value::<Content>(e.payload.clone()).ok()).flatten();
            if e.kind == EventKind::Message && self.local(&e.sender).is_some() && !self.really_sent(&mut tx, e, content.as_ref(), have).await? {
                // The position stays, so that everything after it arrives.
                insert_event(&mut tx, &Event { payload: serde_json::json!({ "type": "forged" }), ..e.clone() }, None).await?;
                forged.push(e.sender.to_string());
                have = e.seq;
                continue;
            }
            insert_event(&mut tx, e, content.as_ref().and_then(|c| c.search_text()).as_deref()).await?;
            if let Some(Content::Edit { target, body }) = &content {
                crate::channels::apply_edit(&mut tx, ch.id, *target, &e.sender, body).await?;
            }
            if e.kind == EventKind::Deleted && let Some(t) = e.payload.get("target").and_then(|t| t.as_str()).and_then(|t| t.parse().ok()) {
                erase_event(&mut tx, ch.id, t).await?;
            }
            have = e.seq;
        }
        sqlx::query("UPDATE channels SET last_seq = $2, message_seq = coalesce((SELECT max(seq) FROM events WHERE channel_id = $1 AND kind IN ('message','encrypted')), 0) WHERE id = $1")
            .bind(ch.id.0).bind(have).execute(&mut *tx).await?;
        changed |= sqlx::query("UPDATE channels SET name = $2, topic = $3, archived = $4, retention_days = $5, epoch = $6
                WHERE id = $1 AND (name, topic, archived, retention_days, epoch) IS DISTINCT FROM ($2, $3, $4, $5, $6)")
            .bind(ch.id.0).bind(clean_name(&ch.name).unwrap_or_default()).bind(ch.topic.chars().take(500).collect::<String>()).bind(ch.archived)
            .bind(ch.retention_days.map(|d| d as i32)).bind(ch.epoch.map(|e| e as i64)).execute(&mut *tx).await?.rows_affected() > 0;

        // Only those of our people who have agreed to be in the channel.
        let agreed = self.welcome_in(&mut tx, ch, &p.events).await?;
        let ours: Vec<&str> = agreed.iter().map(|u| u.name()).collect();
        // How our own people are called and look is decided here, not at the other server.
        let ours: HashMap<String, (String, Option<String>)> = sqlx::query_as::<_, (String, String, Option<String>)>("SELECT username, display_name, avatar FROM users WHERE username = ANY($1) AND NOT erased").bind(&ours).fetch_all(&mut *tx).await?
            .into_iter().map(|(u, n, a)| (u, (n, a))).collect();
        let members: BTreeMap<String, &Member> = ch.members.iter().filter(|m| self.local(&m.user).is_none_or(|n| ours.contains_key(n))).map(|m| (m.user.to_string(), m)).collect();
        let (names, avatars): (Vec<String>, Vec<Option<String>>) = members.values().map(|m| match self.local(&m.user).and_then(|n| ours.get(n)) {
            Some(own) => own.clone(),
            None => (clean_name(&m.display_name).unwrap_or_else(|| m.user.name().into()), m.avatar.as_ref().map(Avatar::to_string)),
        }).unzip();
        let keep: Vec<&String> = members.keys().collect();
        let column = |f: fn(&Member) -> String| members.values().map(|m| f(m)).collect::<Vec<_>>();
        let flag = |f: fn(&Member) -> bool| members.values().map(|m| f(m)).collect::<Vec<_>>();
        // Only what is different gets written: this runs for every message.
        changed |= sqlx::query("INSERT INTO channel_members AS o (channel_id,member,server,display_name,role,own_role,bot,guest,avatar)
                SELECT $1, m, s, n, r, r, b, g, a FROM unnest($2::text[], $3::text[], $4::text[], $5::text[], $6::bool[], $7::bool[], $8::text[]) AS x(m, s, n, r, b, g, a)
                ON CONFLICT (channel_id,member) DO UPDATE SET display_name = EXCLUDED.display_name, role = EXCLUDED.role, own_role = EXCLUDED.own_role, bot = EXCLUDED.bot, guest = EXCLUDED.guest, avatar = EXCLUDED.avatar
                WHERE (o.display_name, o.role, o.own_role, o.bot, o.guest, o.avatar) IS DISTINCT FROM (EXCLUDED.display_name, EXCLUDED.role, EXCLUDED.own_role, EXCLUDED.bot, EXCLUDED.guest, EXCLUDED.avatar)")
            .bind(ch.id.0).bind(&keep).bind(column(|m| m.user.server().into())).bind(&names)
            .bind(column(|m| m.role.as_str().into())).bind(flag(|m| m.bot)).bind(flag(|m| m.guest)).bind(&avatars).execute(&mut *tx).await?.rows_affected() > 0;
        changed |= sqlx::query("DELETE FROM channel_members WHERE channel_id = $1 AND NOT member = ANY($2)").bind(ch.id.0).bind(&keep).execute(&mut *tx).await?.rows_affected() > 0;
        let asked = crate::Store::invited(&mut tx, ch.id).await?;
        if asked.iter().map(|i| (&i.user, &i.display_name)).ne(ch.invited.iter().map(|i| (&i.user, &i.display_name))) {
            changed = true;
            sqlx::query("DELETE FROM invited WHERE channel_id = $1").bind(ch.id.0).execute(&mut *tx).await?;
            for i in ch.invited.iter().take(1000) {
                sqlx::query("INSERT INTO invited (channel_id,member,display_name,role,by_addr,at) VALUES ($1,$2,$3,'member','',$4) ON CONFLICT DO NOTHING").bind(ch.id.0).bind(i.user.to_string()).bind(clean_name(&i.display_name).unwrap_or_else(|| i.user.name().into())).bind(i.at).execute(&mut *tx).await?;
            }
        }
        if changed { bump(&mut tx, ch.id).await? } else { notify(&mut tx, ch.id).await? }
        tx.commit().await?;
        forged.sort();
        forged.dedup();
        Ok((PushAnswer { have_seq: have }, forged))
    }

    /// Channels a server still has a copy of although they were deleted here.
    pub async fn deleted_channels(&self, server: &str) -> Result<Vec<ChannelId>> {
        Ok(sqlx::query_scalar::<_, Uuid>("SELECT channel_id FROM deleted_channels WHERE server = $1 LIMIT 100").bind(server).fetch_all(&self.pool).await?.into_iter().map(ChannelId).collect())
    }
    pub async fn deletion_told(&self, server: &str, id: ChannelId) -> Result<()> {
        sqlx::query("DELETE FROM deleted_channels WHERE server = $1 AND channel_id = $2").bind(server).bind(id.0).execute(&self.pool).await?;
        Ok(())
    }
    /// Deletes our copy of a channel that `hub` manages.
    pub async fn delete_copy(&self, hub: &str, id: ChannelId) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        if hub != self.server && sqlx::query("SELECT 1 FROM channels WHERE id = $1 AND hub = $2 FOR UPDATE").bind(id.0).bind(hub).fetch_optional(&mut *tx).await?.is_some() {
            erase_channel(&mut tx, id).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// The members of a channel who have their account here.
    pub async fn local_members(&self, channel: ChannelId) -> Result<Vec<UserAddr>> {
        let v: Vec<String> = sqlx::query_scalar("SELECT member FROM channel_members WHERE channel_id = $1 AND server = $2").bind(channel.0).bind(&self.server).fetch_all(&self.pool).await?;
        v.iter().map(|m| parse(m)).collect()
    }
    pub async fn servers_of(&self, channel: ChannelId) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar("SELECT DISTINCT server FROM channel_members WHERE channel_id = $1").bind(channel.0).fetch_all(&self.pool).await?)
    }
    #[doc(hidden)]
    pub async fn raw_user_id(&self, username: &str) -> Result<Uuid> {
        Ok(self.user(username).await?.id)
    }
}

impl Store {
    /// Files of a message that another server has accepted belong to that message from now on.
    pub async fn attach_blobs(&self, channel: ChannelId, event: EventId, a: &Actor, blobs: &[BlobId]) -> Result<()> {
        let mut c = self.pool.acquire().await?;
        crate::channels::link_blobs(&mut c, channel, event, a, blobs.iter().copied()).await
    }
}
