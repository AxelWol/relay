//! Who may reach whom: privacy choices, blocked people, requests of strangers, and who gets the
//! keys for adding somebody to an encrypted conversation.
//!
//! A stranger never becomes part of a conversation with somebody right away. The person gets a
//! request, and joins on their own when they accept it. Whoever asks learns only about a yes.

use crate::{channels::{bump, load, notify_person}, *};
use chrono::{DateTime, Duration, Utc};
use relay_proto::*;
use sqlx::{PgConnection, Row, postgres::PgRow, types::Json};
use uuid::Uuid;

/// Unanswered requests and invitations go after this time.
pub(crate) const REQUEST_DAYS: i32 = 30;
/// Accounts younger than this count as new on servers where everybody can sign up.
const NEW_DAYS: i64 = 7;
/// So many people turn somebody down before the administrators hear about it.
const MANY_DECLINED: i64 = 10;
/// Requests a day that one other server can send to all people here together.
const PER_SERVER: i64 = 500;

/// What applies unless somebody has chosen otherwise.
#[derive(Debug, Clone, Copy)]
pub struct Rules {
    pub privacy: Privacy,
    /// How many strangers somebody can write to in a day, and how many with a new account.
    pub strangers: (i64, i64),
    /// Bytes that one person can store.
    pub space: i64,
    /// Everybody can sign up without an invitation, unless the settings say something else.
    pub open: bool,
    /// People of connected servers count like people here. Only tests use it.
    pub trusting: bool,
}
impl Default for Rules {
    fn default() -> Self {
        Self { privacy: Privacy::default(), strangers: (10, 3), space: 5 * 1024 * 1024 * 1024, open: false, trusting: false }
    }
}

/// An invitation that the server of the person has to hear about.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Ask {
    pub user: UserAddr,
    pub request: ContactRequest,
}
/// Somebody here has accepted a request from a channel on another server.
#[derive(Debug, Clone)]
pub struct Accepted {
    pub channel: ChannelId,
    pub hub: String,
    pub user: UserInfo,
}
/// What a person here has answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answered {
    /// They are in the conversation.
    Joined,
    /// Another server has to hear about it.
    TellHub,
}

fn request_row(r: &PgRow) -> Result<ContactRequest> {
    Ok(r.try_get::<Json<ContactRequest>, _>("data")?.0)
}
/// One line without characters that disguise text.
pub(crate) fn clean_intro(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control() && !matches!(*c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFEFF)).collect();
    s.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ").chars().take(MAX_INTRO).collect()
}
/// An address of a person or the name of a server.
fn check_who(who: &str) -> Result<()> {
    if who.parse::<UserAddr>().is_ok() || valid_server_name(who) { Ok(()) } else { Err(StoreError::invalid("this is neither an address nor a server")) }
}

impl Store {
    /// The defaults of this server.
    pub fn usual_privacy(&self) -> Privacy {
        self.rules.privacy.with(&self.settings().privacy)
    }
    pub(crate) fn privacy_of(&self, r: &PgRow) -> Result<Privacy> {
        Ok(self.usual_privacy().with(&r.try_get::<Json<PrivacyChange>, _>("privacy")?.0))
    }
    pub async fn privacy(&self, user: Uuid) -> Result<Privacy> {
        self.privacy_of(&sqlx::query("SELECT privacy FROM users WHERE id = $1").bind(user).fetch_one(&self.pool).await?)
    }
    pub async fn set_privacy(&self, u: &User, c: &PrivacyChange) -> Result<Privacy> {
        let mut tx = self.pool.begin().await?;
        let before = self.privacy_of(&sqlx::query("SELECT privacy FROM users WHERE id = $1 FOR UPDATE").bind(u.id).fetch_one(&mut *tx).await?)?;
        let r = sqlx::query("UPDATE users SET privacy = privacy || $2 WHERE id = $1 RETURNING privacy").bind(u.id).bind(Json(c)).fetch_one(&mut *tx).await?;
        let now = self.privacy_of(&r)?;
        if before.picture_elsewhere != now.picture_elsewhere { self.spread_profile(&mut tx, u).await?; }
        notify_person(&mut tx, &u.info.user).await?;
        tx.commit().await?;
        Ok(now)
    }

    // ---- Blocked people and servers ----

    pub async fn blocked(&self, user: Uuid) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar("SELECT who FROM blocks WHERE user_id = $1 ORDER BY who").bind(user).fetch_all(&self.pool).await?)
    }
    pub async fn block(&self, u: &User, who: &str, on: bool) -> Result<()> {
        check_who(who)?;
        if who == u.info.user.to_string() || who == self.server {
            return Err(StoreError::invalid("you cannot block yourself or your own server"));
        }
        let me = u.info.user.to_string();
        let mut tx = self.pool.begin().await?;
        if on {
            let n: i64 = sqlx::query_scalar("SELECT count(*) FROM blocks WHERE user_id = $1").bind(u.id).fetch_one(&mut *tx).await?;
            if n >= 5000 { return Err(StoreError::invalid("too many blocked people")); }
            sqlx::query("INSERT INTO blocks (user_id,who) VALUES ($1,$2) ON CONFLICT DO NOTHING").bind(u.id).bind(who).execute(&mut *tx).await?;
            let gone: Vec<String> = sqlx::query_scalar("DELETE FROM requests WHERE user_id = $1 AND state = 'open' AND $2 IN (by_addr, substr(by_addr, strpos(by_addr, ':') + 1)) RETURNING by_addr").bind(u.id).bind(who).fetch_all(&mut *tx).await?;
            for by in gone { self.turned_down(&mut tx, &by, &me).await?; }
        } else {
            sqlx::query("DELETE FROM blocks WHERE user_id = $1 AND who = $2").bind(u.id).bind(who).execute(&mut *tx).await?;
        }
        // Conversations with nobody but blocked people stand still, and go on when that changes.
        sqlx::query("UPDATE channel_members m SET frozen_seq = CASE WHEN EXISTS (SELECT 1 FROM channel_members o WHERE o.channel_id = m.channel_id AND o.member <> m.member)
                 AND NOT EXISTS (SELECT 1 FROM channel_members o WHERE o.channel_id = m.channel_id AND o.member <> m.member AND NOT EXISTS (SELECT 1 FROM blocks b WHERE b.user_id = $1 AND b.who IN (o.member, o.server)))
                 THEN coalesce(m.frozen_seq, c.last_seq) END FROM channels c WHERE c.id = m.channel_id AND c.kind = 'direct' AND m.member = $2").bind(u.id).bind(&me).execute(&mut *tx).await?;
        notify_person(&mut tx, &u.info.user).await?;
        tx.commit().await?;
        Ok(())
    }
    async fn blocks(&self, c: &mut PgConnection, user: Uuid, who: &UserAddr) -> Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM blocks WHERE user_id = $1 AND who IN ($2, $3))").bind(user).bind(who.to_string()).bind(who.server()).fetch_one(c).await?)
    }

    // ---- Who knows whom ----

    /// A common team, or a common channel that not everybody can join.
    async fn related(&self, c: &mut PgConnection, a: &UserAddr, b: &UserAddr) -> Result<bool> {
        let (x, y) = (self.local(a).unwrap_or(""), self.local(b).unwrap_or(""));
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM channel_members m JOIN channel_members n USING (channel_id) JOIN channels c ON c.id = m.channel_id WHERE m.member = $1 AND n.member = $2 AND c.visibility <> 'public')
             OR EXISTS (SELECT 1 FROM team_members m JOIN team_members n USING (team_id) JOIN users u ON u.id = m.user_id JOIN users v ON v.id = n.user_id WHERE u.username = $3 AND v.username = $4)")
            .bind(a.to_string()).bind(b.to_string()).bind(x).bind(y).fetch_one(c).await?)
    }

    /// Counts a first contact. `false`: too many today. Writing to the same person again is free.
    async fn first_contact(&self, c: &mut PgConnection, by: &UserAddr, to: &UserAddr, limit: i64) -> Result<bool> {
        // Two at the same moment must not both be the last one.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext('first contact ' || $1))").bind(by.to_string()).execute(&mut *c).await?;
        let (known, n): (bool, i64) = sqlx::query_as("SELECT coalesce(bool_or(to_addr = $2), false), count(*) FILTER (WHERE at > now() - interval '1 day') FROM first_contacts WHERE by_addr = $1")
            .bind(by.to_string()).bind(to.to_string()).fetch_one(&mut *c).await?;
        if known { return Ok(true); }
        if n >= limit { return Ok(false); }
        sqlx::query("INSERT INTO first_contacts (by_addr,to_addr) VALUES ($1,$2) ON CONFLICT DO NOTHING").bind(by.to_string()).bind(to.to_string()).execute(c).await?;
        Ok(true)
    }
    /// How many strangers somebody from here can write to in a day.
    async fn stranger_limit(&self, c: &mut PgConnection, a: &Actor) -> Result<i64> {
        if a.role == ServerRole::Admin { return Ok(i64::MAX); }
        let since: Option<DateTime<Utc>> = sqlx::query_scalar("SELECT created_at FROM users WHERE username = $1").bind(self.local(&a.addr)).fetch_optional(c).await?;
        // Somebody has vouched for everybody who needed an invitation.
        let unknown = self.settings().registration.map_or(self.rules.open, |r| r != Registration::Invite);
        let new = unknown && since.is_some_and(|s| s > Utc::now() - Duration::days(NEW_DAYS));
        Ok(if new { self.rules.strangers.1 } else { self.rules.strangers.0 })
    }
    /// Somebody does not want to hear from `by`. If many do not, the administrators should look.
    async fn turned_down(&self, c: &mut PgConnection, by: &str, me: &str) -> Result<()> {
        let new = sqlx::query("UPDATE first_contacts SET declined = true WHERE by_addr = $1 AND to_addr = $2 AND NOT declined").bind(by).bind(me).execute(&mut *c).await?.rows_affected() > 0;
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM first_contacts WHERE by_addr = $1 AND declined").bind(by).fetch_one(&mut *c).await?;
        if new && n >= MANY_DECLINED && !sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM reports WHERE accused = $1 AND reporter = $2 AND resolved_at IS NULL)").bind(by).bind(self.system()?.to_string()).fetch_one(&mut *c).await? {
            sqlx::query("INSERT INTO reports (id,reporter,reason,accused) VALUES ($1,$2,$3,$4)").bind(Uuid::now_v7()).bind(self.system()?.to_string()).bind(format!("{n} people have declined requests of this person within {REQUEST_DAYS} days")).bind(by).execute(c).await?;
        }
        Ok(())
    }

    // ---- Requests ----

    /// Whether `by` can put somebody from here into a conversation right away. If not, the person
    /// gets a request, unless they do not want any. Which of these happened stays here.
    /// `vouched`: it is certain that it is really `by` who asks.
    pub(crate) async fn let_in_or_ask(&self, c: &mut PgConnection, user: &UserAddr, q: &ContactRequest, vouched: bool, listed: bool) -> Result<bool> {
        let Some(r) = sqlx::query("SELECT id, role, privacy FROM users WHERE username = $1 AND NOT deactivated AND NOT erased").bind(self.local(user)).fetch_optional(&mut *c).await? else { return Ok(false) };
        if r.try_get::<&str, _>("role")? == ServerRole::Bot.as_str() { return Ok(true); }
        let (id, p, by): (Uuid, _, _) = (r.try_get("id")?, self.privacy_of(&r)?, &q.by.user);
        if self.blocks(c, id, by).await? { return Ok(false); }
        let reach = if q.kind == ChannelKind::Direct { p.write_first } else { p.add_me };
        let (here, related) = (self.local(by).is_some() || self.rules.trusting, self.related(c, user, by).await?);
        if vouched && match reach { Reach::Everybody => here || related, Reach::Shared => related, Reach::Nobody => false } { return Ok(true); }
        if reach == Reach::Nobody && q.kind == ChannelKind::Direct { return Ok(false); }
        if !related {
            let declined: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM first_contacts WHERE by_addr = $1 AND to_addr = $2 AND declined)").bind(by.to_string()).bind(user.to_string()).fetch_one(&mut *c).await?;
            if declined { return Ok(false); }
            // For people from here this was counted before, and they were told.
            if self.local(by).is_none() {
                let all: i64 = sqlx::query_scalar("SELECT count(*) FROM first_contacts WHERE substr(by_addr, strpos(by_addr, ':') + 1) = $1 AND at > now() - interval '1 day'").bind(by.server()).fetch_one(&mut *c).await?;
                if all >= PER_SERVER || !self.first_contact(c, by, user, self.rules.strangers.0).await? { return Ok(false); }
            }
        }
        let open: i64 = sqlx::query_scalar("SELECT count(*) FROM requests WHERE user_id = $1 AND state = 'open'").bind(id).fetch_one(&mut *c).await?;
        if open >= 200 { return Ok(false); }
        sqlx::query("INSERT INTO requests (user_id,channel_id,hub,by_addr,data,listed) VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT DO NOTHING").bind(id).bind(q.channel.0).bind(&q.hub).bind(by.to_string()).bind(Json(q)).bind(listed).execute(&mut *c).await?;
        notify_person(c, user).await?;
        Ok(false)
    }

    async fn about(&self, c: &mut PgConnection, ch: &ChannelInfo, by: &UserAddr, intro: &str, at: DateTime<Utc>) -> Result<ContactRequest> {
        let (who, since) = match self.local(by) {
            Some(n) => {
                let r = sqlx::query("SELECT id,username,display_name,role,deactivated,avatar,created_at FROM users WHERE username = $1").bind(n).fetch_one(c).await?;
                let day = r.try_get::<DateTime<Utc>, _>("created_at")?.date_naive().and_hms_opt(0, 0, 0).map(|d| d.and_utc());
                (self.user_row(&r)?.info, day)
            }
            None => {
                let name: Option<String> = sqlx::query_scalar("SELECT display_name FROM channel_members WHERE channel_id = $1 AND member = $2").bind(ch.id.0).bind(by.to_string()).fetch_optional(c).await?;
                (UserInfo { user: by.clone(), display_name: name.unwrap_or_else(|| by.name().into()), role: ServerRole::Member, deactivated: false, avatar: None }, None)
            }
        };
        // Neither the picture nor who administers the server is for strangers.
        let by = UserInfo { avatar: None, role: if who.role == ServerRole::Bot { who.role } else { ServerRole::Member }, ..who };
        Ok(ContactRequest { channel: ch.id, hub: ch.hub.clone(), by, since, kind: ch.kind, name: ch.name.clone(), level: ch.level, intro: clean_intro(intro), at })
    }

    /// Puts somebody into a channel managed here, or asks them first. Returns whether they are in.
    pub(crate) async fn add_or_ask(&self, c: &mut PgConnection, ch: &ChannelInfo, a: &Actor, m: &UserAddr, role: Role, intro: &str) -> Result<bool> {
        if let Some(name) = self.local(m) {
            let by_right: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM channel_group_roles v JOIN users u ON u.id = v.user_id WHERE v.channel_id = $1 AND u.username = $3)
                 OR EXISTS (SELECT 1 FROM team_members t JOIN users u ON u.id = t.user_id WHERE t.team_id = $2 AND u.username = $3)").bind(ch.id.0).bind(ch.team.map(|t| t.0)).bind(name).fetch_one(&mut *c).await?;
            if by_right { return Ok(true); }
        } else if self.rules.trusting {
            return Ok(true);
        }
        let q = self.about(c, ch, &a.addr, intro, Utc::now()).await?;
        let told = self.local(m).is_some();
        if told && self.let_in_or_ask(c, m, &q, true, false).await? { return Ok(true); }
        if self.local(&a.addr).is_some() && !self.related(c, &a.addr, m).await? {
            let limit = self.stranger_limit(c, a).await?;
            if !self.first_contact(c, &a.addr, m, limit).await? {
                return Err(StoreError::TooMany(format!("you can write to {limit} people a day whom you have nothing in common with")));
            }
        }
        let name: Option<String> = sqlx::query_scalar("SELECT display_name FROM users WHERE username = $1").bind(self.local(m)).fetch_optional(&mut *c).await?;
        sqlx::query("INSERT INTO invited (channel_id,member,display_name,role,by_addr,intro,told) VALUES ($1,$2,$3,$4,$5,$6,$7) ON CONFLICT (channel_id,member) DO UPDATE SET role = EXCLUDED.role, by_addr = EXCLUDED.by_addr")
            .bind(ch.id.0).bind(m.to_string()).bind(name.unwrap_or_else(|| m.name().into())).bind(role.as_str()).bind(a.addr.to_string()).bind(&q.intro).bind(told).execute(c).await?;
        Ok(false)
    }
    /// Takes an invitation back. The request goes with it.
    pub(crate) async fn uninvite(&self, c: &mut PgConnection, id: ChannelId, m: &UserAddr) -> Result<bool> {
        let n = sqlx::query("DELETE FROM invited WHERE channel_id = $1 AND member = $2").bind(id.0).bind(m.to_string()).execute(&mut *c).await?.rows_affected();
        if let Some(name) = self.local(m) {
            let gone = sqlx::query("DELETE FROM requests r USING users u WHERE u.id = r.user_id AND u.username = $2 AND r.channel_id = $1").bind(id.0).bind(name).execute(&mut *c).await?.rows_affected();
            if gone > 0 { notify_person(c, m).await?; }
        }
        Ok(n > 0)
    }
    pub(crate) async fn invited(c: &mut PgConnection, id: ChannelId) -> Result<Vec<Invited>> {
        sqlx::query("SELECT member, display_name, at FROM invited WHERE channel_id = $1 ORDER BY member").bind(id.0).fetch_all(c).await?.iter().map(|r| Ok(Invited { user: parse(r.try_get("member")?)?, display_name: r.try_get("display_name")?, at: r.try_get("at")? })).collect()
    }

    /// Somebody who was asked is in now, either because they said yes or because their server lets
    /// the person who asks add them right away (`by_itself` is false then).
    pub async fn come_in(&self, channel: ChannelId, user: &UserInfo, by_itself: bool) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let ch = load(&mut tx, channel, true, Some(&user.user)).await?;
        let row = sqlx::query("DELETE FROM invited WHERE channel_id = $1 AND member = $2 RETURNING role, by_addr").bind(channel.0).bind(user.user.to_string()).fetch_optional(&mut *tx).await?;
        if ch.role_of(&user.user).is_some() {
            tx.commit().await?;
            return Ok(());
        }
        let r = row.ok_or(StoreError::NotFound)?;
        if ch.hub != self.server || ch.archived { return Err(StoreError::NotFound); }
        self.check_new_member(&mut tx, &ch, &user.user).await?;
        let role: Role = parse(r.try_get("role")?)?;
        self.upsert_member(&mut tx, channel, &user.user, role).await?;
        if self.local(&user.user).is_none() {
            sqlx::query("UPDATE channel_members SET display_name = $3, avatar = $4, bot = $5, guest = $6 WHERE channel_id = $1 AND member = $2").bind(channel.0).bind(user.user.to_string()).bind(clean_name(&user.display_name).unwrap_or_else(|| user.user.name().into()))
                .bind(user.avatar.as_ref().map(Avatar::to_string)).bind(user.role == ServerRole::Bot).bind(user.role == ServerRole::Guest).execute(&mut *tx).await?;
        }
        let sender = if by_itself { user.user.clone() } else { parse(r.try_get("by_addr")?)? };
        let a = Actor { addr: sender, role: ServerRole::Member, device: None };
        self.append(&mut tx, channel, &a, EventId::new(), EventKind::Membership, serde_json::to_value(MembershipPayload::Added { user: user.user.clone(), role })?, None).await?;
        bump(&mut tx, channel).await?;
        tx.commit().await?;
        Ok(())
    }

    /// What waits for an answer of somebody.
    pub async fn requests(&self, user: Uuid) -> Result<Vec<ContactRequest>> {
        sqlx::query("SELECT data FROM requests WHERE user_id = $1 AND state = 'open' ORDER BY at, channel_id").bind(user).fetch_all(&self.pool).await?.iter().map(request_row).collect()
    }
    pub async fn accept(&self, u: &User, channel: ChannelId) -> Result<Answered> {
        let r = sqlx::query("SELECT hub, by_addr, listed FROM requests WHERE user_id = $1 AND channel_id = $2 AND state IN ('open','accepted')").bind(u.id).bind(channel.0).fetch_optional(&self.pool).await?.ok_or(StoreError::NotFound)?;
        sqlx::query("UPDATE first_contacts SET declined = false WHERE by_addr = $1 AND to_addr = $2").bind(r.try_get::<&str, _>("by_addr")?).bind(u.info.user.to_string()).execute(&self.pool).await?;
        if r.try_get::<&str, _>("hub")? == self.server {
            let done = self.come_in(channel, &u.info, true).await;
            // Taken back in the meantime: nothing to accept any more.
            if matches!(done, Ok(()) | Err(StoreError::NotFound)) { self.forget_request(u, channel).await?; }
            return done.map(|()| Answered::Joined);
        }
        let mut tx = self.pool.begin().await?;
        let listed: bool = r.try_get("listed")?;
        if listed {
            if sqlx::query("SELECT 1 FROM channels WHERE id = $1 FOR UPDATE").bind(channel.0).fetch_optional(&mut *tx).await?.is_none() { return Err(StoreError::NotFound); }
            self.upsert_member(&mut tx, channel, &u.info.user, Role::Member).await?;
            sqlx::query("DELETE FROM requests WHERE user_id = $1 AND channel_id = $2").bind(u.id).bind(channel.0).execute(&mut *tx).await?;
            bump(&mut tx, channel).await?;
        } else {
            sqlx::query("UPDATE requests SET state = 'accepted', told = false WHERE user_id = $1 AND channel_id = $2").bind(u.id).bind(channel.0).execute(&mut *tx).await?;
        }
        notify_person(&mut tx, &u.info.user).await?;
        tx.commit().await?;
        Ok(if listed { Answered::Joined } else { Answered::TellHub })
    }
    async fn forget_request(&self, u: &User, channel: ChannelId) -> Result<()> {
        let mut c = self.pool.acquire().await?;
        sqlx::query("DELETE FROM requests WHERE user_id = $1 AND channel_id = $2").bind(u.id).bind(channel.0).execute(&mut *c).await?;
        notify_person(&mut c, &u.info.user).await
    }
    /// Returns the server to leave, if an older one counts the person as a member already.
    pub async fn decline(&self, u: &User, channel: ChannelId) -> Result<Option<String>> {
        let mut tx = self.pool.begin().await?;
        // Stays as a note, so that asking again for the same channel changes nothing.
        let r = sqlx::query("UPDATE requests SET state = 'declined', data = '{}' WHERE user_id = $1 AND channel_id = $2 AND state = 'open' RETURNING by_addr, hub, listed").bind(u.id).bind(channel.0).fetch_optional(&mut *tx).await?.ok_or(StoreError::NotFound)?;
        self.turned_down(&mut tx, r.try_get("by_addr")?, &u.info.user.to_string()).await?;
        notify_person(&mut tx, &u.info.user).await?;
        tx.commit().await?;
        Ok(if r.try_get("listed")? { Some(r.try_get("hub")?) } else { None })
    }

    // ---- Between servers ----

    /// Invitations that a server has not heard of yet.
    pub async fn untold(&self, server: &str, channel: Option<ChannelId>) -> Result<Vec<Ask>> {
        let mut c = self.pool.acquire().await?;
        let rows = sqlx::query("SELECT i.* FROM invited i JOIN channels c ON c.id = i.channel_id WHERE NOT i.told AND c.hub = $3 AND substr(i.member, strpos(i.member, ':') + 1) = $1 AND ($2::uuid IS NULL OR i.channel_id = $2) ORDER BY i.at LIMIT 200")
            .bind(server).bind(channel.map(|c| c.0)).bind(&self.server).fetch_all(&mut *c).await?;
        let mut out = vec![];
        for r in rows {
            let user: UserAddr = parse(r.try_get("member")?)?;
            let ch = load(&mut c, ChannelId(r.try_get("channel_id")?), false, None).await?;
            out.push(Ask { user, request: self.about(&mut c, &ch, &parse(r.try_get("by_addr")?)?, r.try_get("intro")?, r.try_get("at")?).await? });
        }
        Ok(out)
    }
    /// Servers that have to hear about an invitation to a channel.
    pub async fn asking(&self, channel: ChannelId) -> Result<Vec<String>> {
        let v: Vec<String> = sqlx::query_scalar("SELECT member FROM invited WHERE channel_id = $1 AND NOT told").bind(channel.0).fetch_all(&self.pool).await?;
        let mut v: Vec<String> = v.iter().filter_map(|m| Some(m.parse::<UserAddr>().ok()?.server().to_owned())).collect();
        v.sort();
        v.dedup();
        Ok(v)
    }
    pub async fn asked(&self, channel: ChannelId, user: &UserAddr) -> Result<()> {
        sqlx::query("UPDATE invited SET told = true WHERE channel_id = $1 AND member = $2").bind(channel.0).bind(user.to_string()).execute(&self.pool).await?;
        Ok(())
    }
    /// Another server asks whether its channel may have somebody from here. Everything but a yes
    /// looks the same there.
    pub async fn request_from(&self, hub: &str, a: &Ask) -> Result<Option<UserInfo>> {
        let mut q = a.request.clone();
        // Not "not found": that is what servers say that do not know requests yet.
        if q.hub != hub || self.local(&a.user).is_none() { return Err(StoreError::Forbidden("not a channel of this server, or not a person of ours")); }
        let mut tx = self.pool.begin().await?;
        // A server speaks for its own people. That somebody from here is in the channel, we know ourselves.
        let mut vouched = q.by.user.server() == hub;
        if let Some(name) = self.local(&q.by.user) {
            let member: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM channel_members m JOIN channels c ON c.id = m.channel_id WHERE c.id = $1 AND c.hub = $2 AND m.member = $3)").bind(q.channel.0).bind(hub).bind(q.by.user.to_string()).fetch_one(&mut *tx).await?;
            if !member { return Ok(None); }
            q.by = self.user(name).await?.info;
            vouched = true;
        }
        q.by.display_name = if vouched { clean_name(&q.by.display_name) } else { None }.unwrap_or_else(|| q.by.user.name().into());
        q.by.avatar = None;
        (q.name, q.intro, q.at) = (clean_name(&q.name).unwrap_or_default(), clean_intro(&q.intro), Utc::now());
        let yes = self.let_in_or_ask(&mut tx, &a.user, &q, vouched, false).await?;
        if yes { self.expect(&mut tx, &a.user, q.channel, hub, &q.by.user).await?; }
        tx.commit().await?;
        if yes { Ok(Some(self.shown_elsewhere(self.user(a.user.name()).await?).await?)) } else { Ok(None) }
    }
    /// From now on the other server may count this person as a member of its channel.
    async fn expect(&self, c: &mut PgConnection, user: &UserAddr, channel: ChannelId, hub: &str, by: &UserAddr) -> Result<()> {
        sqlx::query("INSERT INTO requests (user_id,channel_id,hub,by_addr,data,state) SELECT id, $2, $3, $4, '{}', 'accepted' FROM users WHERE username = $1 ON CONFLICT (user_id,channel_id) DO UPDATE SET state = 'accepted', hub = $3, told = true")
            .bind(user.name()).bind(channel.0).bind(hub).bind(by.to_string()).execute(c).await?;
        Ok(())
    }
    /// Somebody joins a public channel of another server on their own.
    pub async fn expect_join(&self, user: &UserAddr, channel: ChannelId, hub: &str) -> Result<()> {
        self.expect(&mut *self.pool.acquire().await?, user, channel, hub, user).await
    }
    /// What people here have accepted and a server has to hear about.
    pub async fn accepted(&self, hub: &str) -> Result<Vec<Accepted>> {
        let rows = sqlx::query("SELECT r.channel_id, u.id,username,display_name,role,deactivated,avatar FROM requests r JOIN users u ON u.id = r.user_id WHERE r.hub = $1 AND r.state = 'accepted' AND NOT r.told LIMIT 200").bind(hub).fetch_all(&self.pool).await?;
        let mut out = vec![];
        for r in rows {
            out.push(Accepted { channel: ChannelId(r.try_get("channel_id")?), hub: hub.into(), user: self.shown_elsewhere(self.user_row(&r)?).await? });
        }
        Ok(out)
    }
    pub async fn accept_told(&self, user: &UserAddr, channel: ChannelId) -> Result<()> {
        sqlx::query("UPDATE requests r SET told = true FROM users u WHERE u.id = r.user_id AND u.username = $1 AND r.channel_id = $2").bind(user.name()).bind(channel.0).execute(&self.pool).await?;
        Ok(())
    }
    /// The channel does not want the person any more, or they could not join it.
    pub async fn drop_request(&self, user: &UserAddr, channel: ChannelId) -> Result<()> {
        sqlx::query("DELETE FROM requests r USING users u WHERE u.id = r.user_id AND u.username = $1 AND r.channel_id = $2").bind(user.name()).bind(channel.0).execute(&self.pool).await?;
        Ok(())
    }
    /// Which of our people another server may count as members of its channel. Others get a request
    /// instead: older servers do not ask.
    pub(crate) async fn welcome_in(&self, c: &mut PgConnection, ch: &ChannelInfo, events: &[Event]) -> Result<Vec<UserAddr>> {
        let listed: Vec<&UserAddr> = ch.members.iter().map(|m| &m.user).filter(|u| self.local(u).is_some()).collect();
        if self.rules.trusting { return Ok(listed.into_iter().cloned().collect()); }
        let names: Vec<&str> = listed.iter().map(|u| u.name()).collect();
        let fine: Vec<String> = sqlx::query_scalar("SELECT username FROM users u WHERE username = ANY($2) AND (role = 'bot' OR EXISTS (SELECT 1 FROM channel_members m WHERE m.channel_id = $1 AND m.member = '@' || u.username || ':' || $3)
             OR EXISTS (SELECT 1 FROM requests r WHERE r.user_id = u.id AND r.channel_id = $1 AND r.state = 'accepted'))").bind(ch.id.0).bind(&names).bind(&self.server).fetch_all(&mut *c).await?;
        let mut out = vec![];
        for u in listed {
            let mut ok = fine.iter().any(|n| n == u.name());
            if !ok {
                let adds = |e: &&Event| e.kind == EventKind::Membership && matches!(serde_json::from_value(e.payload.clone()), Ok(MembershipPayload::Added { user, .. }) if user == *u);
                let by = events.iter().rfind(adds).map_or(&ch.created_by, |e| &e.sender);
                let name = ch.members.iter().find(|m| m.user == *by).and_then(|m| clean_name(&m.display_name)).unwrap_or_else(|| by.name().into());
                let q = ContactRequest {
                    channel: ch.id, hub: ch.hub.clone(), by: UserInfo { user: by.clone(), display_name: name, role: ServerRole::Member, deactivated: false, avatar: None },
                    since: None, kind: ch.kind, name: clean_name(&ch.name).unwrap_or_default(), level: ch.level, intro: String::new(), at: Utc::now(),
                };
                ok = self.let_in_or_ask(c, u, &q, by.server() == ch.hub, true).await?;
            }
            if ok { out.push(u.clone()); }
        }
        // Once in the channel, the note has done its work. Whoever adds them again later has to ask again.
        let done: Vec<&str> = out.iter().map(|u| u.name()).collect();
        sqlx::query("DELETE FROM requests r USING users u WHERE u.id = r.user_id AND r.channel_id = $1 AND r.state = 'accepted' AND u.username = ANY($2)").bind(ch.id.0).bind(&done).execute(c).await?;
        Ok(out)
    }

    // ---- What others see ----

    /// Name and picture of somebody from here for another server.
    pub async fn shown_elsewhere(&self, u: User) -> Result<UserInfo> {
        let p = self.privacy(u.id).await?;
        let role = match u.info.role { ServerRole::Admin => ServerRole::Member, r => r };
        Ok(UserInfo { avatar: u.info.avatar.filter(|_| p.picture_elsewhere), role, ..u.info })
    }
    /// Those of these people whose picture stays on this server.
    pub(crate) async fn hides_picture(&self, users: &[UserAddr]) -> Result<Vec<String>> {
        let names: Vec<&str> = users.iter().filter_map(|u| self.local(u)).collect();
        Ok(sqlx::query_scalar("SELECT username FROM users WHERE username = ANY($1) AND NOT coalesce((privacy->>'picture_elsewhere')::boolean, $2)").bind(&names).bind(self.usual_privacy().picture_elsewhere).fetch_all(&self.pool).await?)
    }
    /// What another server gets to know about somebody: nothing, unless they have something to do
    /// with each other or the person wants to be found.
    pub async fn profile_for(&self, server: &str, user: &UserAddr) -> Result<UserInfo> {
        let u = self.user(self.local(user).ok_or(StoreError::NotFound)?).await?;
        let known = self.shares_channel(server, user).await? || sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM requests WHERE user_id = $1 AND hub = $2 AND state = 'accepted')").bind(u.id).bind(server).fetch_one(&self.pool).await?;
        if !known && (u.info.deactivated || !self.privacy(u.id).await?.found_elsewhere) { return Err(StoreError::NotFound); }
        let i = self.shown_elsewhere(u).await?;
        // Being found shows the name. The picture is for those who share a channel.
        Ok(if known { i } else { UserInfo { avatar: None, ..i } })
    }

    // ---- Keys ----

    /// Whether `by` may get the keys of somebody from here: both are in the channel, or, for apps
    /// that do not name one, they know each other. Nobody learns anything from a no.
    pub async fn may_have_keys(&self, user: &UserAddr, by: &UserAddr, channel: Option<ChannelId>) -> Result<bool> {
        if user == by || (self.rules.trusting && self.local(by).is_none()) { return Ok(true); }
        let mut c = self.pool.acquire().await?;
        let Some(id) = sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE username = $1 AND NOT deactivated AND NOT erased").bind(self.local(user)).fetch_optional(&mut *c).await? else { return Ok(false) };
        if let Some(ch) = channel {
            return Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM channel_members m JOIN channel_members n USING (channel_id) WHERE m.channel_id = $1 AND m.member = $2 AND n.member = $3)
                 OR EXISTS (SELECT 1 FROM requests WHERE user_id = $4 AND channel_id = $1 AND state = 'accepted' AND hub = $5)").bind(ch.0).bind(user.to_string()).bind(by.to_string()).bind(id).bind(by.server()).fetch_one(&mut *c).await?);
        }
        if self.blocks(&mut c, id, by).await? { return Ok(false); }
        // Without a channel nobody can be asked first. Who may be added without asking is fine, too.
        let open = self.local(by).is_some() && self.privacy(id).await?.write_first == Reach::Everybody;
        Ok(open || self.related(&mut c, user, by).await?)
    }
    /// The same for older servers, which do not say who asks.
    pub async fn server_may_have_keys(&self, user: &UserAddr, server: &str) -> Result<bool> {
        Ok(self.rules.trusting || sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM channel_members m JOIN channel_members n USING (channel_id) JOIN channels c ON c.id = m.channel_id WHERE m.member = $1 AND n.server = $2 AND c.level <> 'open')
             OR EXISTS (SELECT 1 FROM requests r JOIN users u ON u.id = r.user_id WHERE u.username = $3 AND r.hub = $2 AND r.state = 'accepted')").bind(user.to_string()).bind(server).bind(self.local(user)).fetch_one(&self.pool).await?)
    }
    /// The answer for everybody who gets no keys, also if there is no such person.
    pub fn no_keys(user: &UserAddr) -> ClaimedKeys {
        ClaimedKeys { user: user.clone(), identity_key: B64(vec![]), devices: vec![] }
    }

    pub(crate) async fn clean_requests(c: &mut PgConnection) -> Result<()> {
        for q in ["DELETE FROM requests WHERE at < now() - make_interval(days => $1)", "DELETE FROM first_contacts WHERE at < now() - make_interval(days => $1)", "DELETE FROM security_notes WHERE at < now() - make_interval(days => $1)"] {
            sqlx::query(q).bind(REQUEST_DAYS).execute(&mut *c).await?;
        }
        let old: Vec<Uuid> = sqlx::query_scalar("DELETE FROM invited WHERE at < now() - make_interval(days => $1) RETURNING channel_id").bind(REQUEST_DAYS).fetch_all(&mut *c).await?;
        for id in old { bump(c, ChannelId(id)).await?; }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn introductions_are_one_honest_line() {
        assert_eq!(clean_intro("  Hello,\n\n I am\u{202E} Anna "), "Hello, I am Anna");
        assert_eq!(clean_intro(&"x".repeat(500)).len(), MAX_INTRO);
    }
    #[test]
    fn only_people_and_servers_can_be_blocked() {
        assert!(check_who("@eve:evil.org").is_ok() && check_who("evil.org").is_ok());
        assert!(check_who("eve at evil").is_err() && check_who("").is_err());
    }
}
