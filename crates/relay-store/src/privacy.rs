//! Data protection duties: access and portability (GDPR Art. 15, 20), erasure (Art. 17) and storage
//! limitation (Art. 5(1)(e)).

use crate::*;
use relay_proto::*;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

/// Commits older than this are emptied. Devices that were offline longer rejoin on their own.
const COMMIT_DAYS: i32 = 90;

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Cleanup {
    pub expired_messages: u64,
    pub old_commits: u64,
    pub orphan_files: u64,
    pub sessions: u64,
    pub audit_entries: u64,
}

impl Store {
    /// Everything stored about somebody. Encrypted messages are included as stored; the client can
    /// export them in readable form, the server cannot.
    pub async fn export_user(&self, u: &User) -> Result<Value> {
        let addr = u.info.user.to_string();
        let list = |q: &'static str, by_addr: bool| {
            let q = sqlx::query_scalar::<_, Value>(q);
            if by_addr { q.bind(addr.clone()) } else { q.bind(u.id) }.fetch_all(&self.pool)
        };
        Ok(json!({
            "format": "relay-export-1",
            "profile": list("SELECT jsonb_build_object('username',username,'display_name',display_name,'role',role,'created_at',created_at,'two_factor',totp_secret IS NOT NULL,'org_recovery',org_recovery IS NOT NULL,'preferences',encode(preferences,'base64'),'avatar',avatar,'privacy',privacy) FROM users WHERE id = $1", false).await?,
            "profile_picture": sqlx::query_scalar::<_, String>("SELECT encode(data,'base64') FROM avatars WHERE member = $1").bind(&addr).fetch_optional(&self.pool).await?,
            "sign_in_methods": list("SELECT jsonb_build_object('kind',kind,'created_at',created_at) FROM credentials WHERE user_id = $1", false).await?,
            "card": list("SELECT jsonb_build_object('card',data,'published',published,'created_at',created_at,'updated_at',updated_at) FROM cards WHERE user_id = $1", false).await?,
            "email": self.mail_settings(u.id).await?,
            "blocked": list("SELECT jsonb_build_object('who',who) FROM blocks WHERE user_id = $1", false).await?,
            "requests": list("SELECT jsonb_build_object('from',by_addr,'state',state,'at',at,'request',data) FROM requests WHERE user_id = $1", false).await?,
            "invitations": list("SELECT jsonb_build_object('channel',channel_id,'person',member,'introduction',intro,'at',at) FROM invited WHERE by_addr = $1", true).await?,
            "first_contacts": list("SELECT jsonb_build_object('person',to_addr,'at',at) FROM first_contacts WHERE by_addr = $1", true).await?,
            "security_notes": list("SELECT jsonb_build_object('kind',kind,'detail',detail,'at',at) FROM security_notes WHERE user_id = $1", false).await?,
            "groups": list("SELECT jsonb_build_object('group',g.name) FROM group_members m JOIN groups g ON g.id = m.group_id WHERE user_id = $1", false).await?,
            "earlier_keys": list("SELECT jsonb_build_object('retired_at',retired_at) FROM retired_keys WHERE user_id = $1", false).await?,
            "devices": list("SELECT jsonb_build_object('id',id,'name',name,'created_at',created_at,'last_seen',last_seen) FROM devices WHERE user_id = $1", false).await?,
            "sessions": list("SELECT jsonb_build_object('label',label,'created_at',created_at,'last_used',last_used) FROM sessions WHERE user_id = $1", false).await?,
            "teams": list("SELECT jsonb_build_object('team',t.name,'role',m.role) FROM team_members m JOIN teams t ON t.id = m.team_id WHERE user_id = $1", false).await?,
            "channels": list("SELECT jsonb_build_object('id',c.id,'name',c.name,'level',c.level,'role',m.role,'joined_at',m.joined_at,'notify_app',m.notify_app,'notify_mail',m.notify_mail) FROM channel_members m JOIN channels c ON c.id = m.channel_id WHERE member = $1", true).await?,
            "messages": list("SELECT jsonb_build_object('channel',channel_id,'id',id,'at',at,'kind',kind,'payload',payload) FROM events WHERE sender = $1 AND kind IN ('message','encrypted') ORDER BY at", true).await?,
            "files": list("SELECT jsonb_build_object('id',id,'channel',channel_id,'size',size,'created_at',created_at) FROM blobs WHERE uploader = $1", true).await?,
            "reports": list("SELECT jsonb_build_object('reason',reason,'created_at',created_at) FROM reports WHERE reporter = $1", true).await?,
        }))
    }

    /// Deletes an account. Messages are erased too, or kept under a pseudonym if the organisation
    /// has a legal duty to keep them.
    pub async fn erase_user(&self, username: &str, erase_messages: bool) -> Result<()> {
        let u = self.user(username).await?;
        let addr = u.info.user.to_string();
        let pseudonym = format!("erased-{}", &Uuid::new_v4().simple().to_string()[..12]);
        let paddr = self.addr(&pseudonym)?.to_string();
        let mut tx = self.pool.begin().await?;
        // Also if messages are kept: a card is not one.
        self.retract_cards(&mut tx, &[u.id]).await?;
        for t in ["cards", "credentials", "devices", "sessions", "vault", "team_members", "group_members", "email_codes", "codes_sent", "retired_keys", "blocks", "requests", "security_notes"] {
            sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {t} WHERE user_id = $1"))).bind(u.id).execute(&mut *tx).await?;
        }
        // Encryption commits contain the person's address.
        sqlx::query("UPDATE events SET payload = jsonb_build_object('epoch', payload->'epoch', 'commit', '') WHERE kind = 'commit' AND channel_id IN (SELECT channel_id FROM channel_members WHERE member = $1)").bind(&addr).execute(&mut *tx).await?;
        sqlx::query("UPDATE events SET payload = jsonb_set(payload, '{user}', to_jsonb($2::text)) WHERE kind = 'membership' AND payload->>'user' = $1").bind(&addr).bind(&paddr).execute(&mut *tx).await?;
        if erase_messages {
            let targets: Vec<(Uuid, Uuid)> = sqlx::query("SELECT channel_id, id FROM events WHERE sender = $1 AND kind IN ('message','encrypted')").bind(&addr).fetch_all(&mut *tx).await?
                .iter().map(|r| Ok((r.try_get("channel_id")?, r.try_get("id")?))).collect::<Result<_>>()?;
            for (c, e) in targets {
                erase_event(&mut tx, ChannelId(c), EventId(e)).await?;
                // The marker reaches clients and other servers, which then erase their copies.
                let seq: Option<i64> = sqlx::query_scalar("UPDATE channels SET last_seq = last_seq + 1 WHERE id = $1 AND hub = $2 RETURNING last_seq").bind(c).bind(&self.server).fetch_optional(&mut *tx).await?;
                if let Some(seq) = seq {
                    let ev = Event { id: EventId::new(), channel: ChannelId(c), seq, kind: EventKind::Deleted, sender: self.addr(&pseudonym)?, device: None, at: chrono::Utc::now(), payload: json!({ "target": e }) };
                    insert_event(&mut tx, &ev, None).await?;
                }
            }
            sqlx::query("DELETE FROM blobs WHERE uploader = $1").bind(&addr).execute(&mut *tx).await?;
        }
        sqlx::query("UPDATE events SET sender = $2, device_id = NULL WHERE sender = $1").bind(&addr).bind(&paddr).execute(&mut *tx).await?;
        sqlx::query("UPDATE blobs SET uploader = $2 WHERE uploader = $1").bind(&addr).bind(&paddr).execute(&mut *tx).await?;
        sqlx::query("UPDATE channels SET created_by = $2 WHERE created_by = $1").bind(&addr).bind(&paddr).execute(&mut *tx).await?;
        sqlx::query("UPDATE reports SET reporter = $2 WHERE reporter = $1").bind(&addr).bind(&paddr).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM first_contacts WHERE $1 IN (by_addr, to_addr)").bind(&addr).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM requests WHERE by_addr = $1").bind(&addr).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM invited WHERE $1 IN (by_addr, member)").bind(&addr).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM sent_elsewhere WHERE sender = $1").bind(&addr).execute(&mut *tx).await?;
        self.forget_tries(&mut tx, &[username.to_owned()]).await?;
        let ch: Vec<Uuid> = sqlx::query_scalar("DELETE FROM channel_members WHERE member = $1 RETURNING channel_id").bind(&addr).fetch_all(&mut *tx).await?;
        for c in ch {
            bump(&mut tx, ChannelId(c)).await?;
            self.erase_left_welcome(&mut tx, ChannelId(c)).await?;
        }
        sqlx::query("DELETE FROM avatars WHERE member = $1").bind(&addr).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM profile_news WHERE user_id = $1").bind(u.id).execute(&mut *tx).await?;
        sqlx::query("UPDATE users SET username = $2, display_name = 'Deleted account', privacy = '{}', identity_key = '', sealed_identity = '', org_recovery = NULL, preferences = NULL, avatar = NULL, totp_secret = NULL, email = NULL, email_since = NULL, deactivated = true, erased = true WHERE id = $1").bind(u.id).bind(&pseudonym).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Regular cleanup. Safe to run at any time and on several servers at once.
    pub async fn cleanup(&self, audit_days: i32) -> Result<Cleanup> {
        let mut tx = self.pool.begin().await?;
        let expired = "SELECT e.channel_id, e.id FROM events e JOIN channels c ON c.id = e.channel_id WHERE c.retention_days IS NOT NULL AND e.kind IN ('message','encrypted') AND e.at < now() - make_interval(days => c.retention_days)";
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM blobs b USING ({expired}) x WHERE b.channel_id = x.channel_id AND b.event_id = x.id"))).execute(&mut *tx).await?;
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM sent_elsewhere s USING ({expired}) x WHERE s.channel_id = x.channel_id AND x.id IN (s.event_id, s.target)"))).execute(&mut *tx).await?;
        let expired_messages = sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE events e SET kind = 'deleted', payload = erased(e.id, e.kind, e.payload), search = NULL, device_id = NULL FROM ({expired}) x WHERE e.channel_id = x.channel_id AND e.id = x.id"))).execute(&mut *tx).await?.rows_affected();
        let old_commits = sqlx::query("UPDATE events SET payload = jsonb_build_object('epoch', payload->'epoch', 'commit', '') WHERE kind = 'commit' AND at < now() - make_interval(days => $1) AND payload->>'commit' <> ''").bind(COMMIT_DAYS).execute(&mut *tx).await?.rows_affected();
        let sessions = sqlx::query("DELETE FROM sessions WHERE expires_at < now()").execute(&mut *tx).await?.rows_affected();
        // A device belongs to one session. Without it, nobody can ever use the device again, but others
        // would still add it to conversations. The day leaves time for signing in.
        sqlx::query("DELETE FROM devices d WHERE created_at < now() - interval '1 day' AND NOT EXISTS (SELECT 1 FROM sessions s WHERE s.device_id = d.id)").execute(&mut *tx).await?;
        sqlx::query("DELETE FROM email_codes WHERE expires_at < now()").execute(&mut *tx).await?;
        sqlx::query("DELETE FROM codes_sent WHERE at < now() - interval '1 day'").execute(&mut *tx).await?;
        // Only networks where somebody has signed in are of use for longer than a day.
        sqlx::query("DELETE FROM sign_in_tries WHERE at < now() - interval '1 day' AND coalesce(good_at, '-infinity') < now() - interval '30 days' AND coalesce(locked_until, '-infinity') < now()").execute(&mut *tx).await?;
        Self::clean_requests(&mut tx).await?;
        sqlx::query("DELETE FROM invites WHERE expires_at < now() OR uses_left <= 0").execute(&mut *tx).await?;
        Self::drop_old_avatars(&mut tx, &self.server).await?;
        sqlx::query("DELETE FROM peer_requests WHERE at < now() - interval '10 minutes'").execute(&mut *tx).await?;
        let audit_entries = self.prune_audit(&mut tx, audit_days).await?;
        tx.commit().await?;
        Ok(Cleanup { expired_messages, old_commits, orphan_files: self.drop_orphan_blobs().await?, sessions, audit_entries })
    }
}
