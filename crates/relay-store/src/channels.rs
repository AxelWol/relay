use crate::*;
use chrono::Utc;
use relay_proto::{policy::{Action, allowed, may_be_member, may_create_channel, validate_channel}, *};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow, types::Json};
use uuid::Uuid;

/// Who is acting. For people from other servers, their server vouches for them.
#[derive(Debug, Clone)]
pub struct Actor {
    pub addr: UserAddr,
    pub role: ServerRole,
    pub device: Option<DeviceId>,
}

/// Marks a channel as changed so clients and other servers fetch it again.
pub(crate) async fn bump(c: &mut PgConnection, id: ChannelId) -> Result<()> {
    sqlx::query("UPDATE channels SET version = version + 1 WHERE id = $1").bind(id.0).execute(&mut *c).await?;
    // The star tells listeners that somebody may have gained or lost access.
    sqlx::query("SELECT pg_notify($1, $2)").bind(NOTIFY).bind(format!("*{id}")).execute(c).await?;
    Ok(())
}
pub(crate) async fn notify(c: &mut PgConnection, id: ChannelId) -> Result<()> {
    sqlx::query("SELECT pg_notify($1, $2)").bind(NOTIFY).bind(id.to_string()).execute(c).await?;
    Ok(())
}
/// For what only one person sees, for example how far they have read. Telling the whole channel
/// would wake everybody each time somebody reads a message.
pub(crate) async fn notify_person(c: &mut PgConnection, u: &UserAddr) -> Result<()> {
    sqlx::query("SELECT pg_notify($1, $2)").bind(NOTIFY).bind(u.to_string()).execute(c).await?;
    Ok(())
}

fn channel_row(r: &PgRow) -> Result<ChannelInfo> {
    Ok(ChannelInfo {
        id: ChannelId(r.try_get("id")?),
        hub: r.try_get("hub")?,
        team: r.try_get::<Option<Uuid>, _>("team_id")?.map(TeamId),
        kind: parse(r.try_get("kind")?)?,
        name: r.try_get("name")?,
        topic: r.try_get("topic")?,
        visibility: parse(r.try_get("visibility")?)?,
        level: parse(r.try_get("level")?)?,
        federated: r.try_get("federated")?,
        created_by: parse(r.try_get("created_by")?)?,
        created_at: r.try_get("created_at")?,
        retention_days: r.try_get::<Option<i32>, _>("retention_days")?.map(|d| d as u32),
        archived: r.try_get("archived")?,
        newcomers: r.try_get("newcomers")?, keys_stay: r.try_get("keys_stay")?,
        last_seq: r.try_get("last_seq")?,
        epoch: r.try_get::<Option<i64>, _>("epoch")?.map(|e| e as u64),
        members: vec![],
        member_count: r.try_get("member_count")?,
        invited: vec![],
    })
}
pub(crate) fn event_row(r: &PgRow) -> Result<Event> {
    Ok(Event {
        id: EventId(r.try_get("id")?),
        channel: ChannelId(r.try_get("channel_id")?),
        seq: r.try_get("seq")?,
        kind: parse(r.try_get("kind")?)?,
        sender: parse(r.try_get("sender")?)?,
        device: r.try_get::<Option<Uuid>, _>("device_id")?.map(DeviceId),
        at: r.try_get("at")?,
        payload: r.try_get("payload")?,
    })
}

/// Open channels with more members than this are sent without the whole list.
const SHOW_ALL: i64 = 200;

/// Loads a channel. With a `viewer`, the member list of a large open channel contains only that
/// person and the administrators; the rest is available page by page.
pub(crate) async fn load(c: &mut PgConnection, id: ChannelId, lock: bool, viewer: Option<&UserAddr>) -> Result<ChannelInfo> {
    let q = if lock { "SELECT *, (SELECT count(*) FROM channel_members WHERE channel_id = id) AS member_count FROM channels WHERE id = $1 FOR UPDATE" } else { "SELECT *, (SELECT count(*) FROM channel_members WHERE channel_id = id) AS member_count FROM channels WHERE id = $1" };
    let r = sqlx::query(q).bind(id.0).fetch_optional(&mut *c).await?.ok_or(StoreError::NotFound)?;
    let mut ch = channel_row(&r)?;
    let part = viewer.filter(|_| ch.level == SecurityLevel::Open && !ch.federated && ch.member_count > SHOW_ALL).map(|v| v.to_string());
    ch.members = sqlx::query("SELECT member,display_name,role,bot,guest,avatar FROM (SELECT * FROM channel_members WHERE channel_id = $1 AND ($2::text IS NULL OR member = $2 OR role = 'admin') ORDER BY member IS NOT DISTINCT FROM $2 DESC, member LIMIT CASE WHEN $2::text IS NULL THEN NULL ELSE 50 END) m ORDER BY member")
        .bind(id.0).bind(part).fetch_all(&mut *c).await?.iter().map(member_row).collect::<Result<_>>()?;
    // Only for those in the channel.
    if viewer.is_none_or(|v| ch.role_of(v).is_some()) { ch.invited = Store::invited(c, id).await?; }
    Ok(ch)
}
/// Loads a channel with nobody but `viewer` in the member list. Enough to decide what they may do,
/// and quick no matter how many members there are.
async fn load_for(c: &mut PgConnection, id: ChannelId, lock: bool, viewer: &UserAddr) -> Result<ChannelInfo> {
    let q = if lock { "SELECT *, 0::bigint AS member_count FROM channels WHERE id = $1 FOR UPDATE" } else { "SELECT *, 0::bigint AS member_count FROM channels WHERE id = $1" };
    let r = sqlx::query(q).bind(id.0).fetch_optional(&mut *c).await?.ok_or(StoreError::NotFound)?;
    let mut ch = channel_row(&r)?;
    ch.members = sqlx::query("SELECT member,display_name,role,bot,guest,avatar FROM channel_members WHERE channel_id = $1 AND member = $2")
        .bind(id.0).bind(viewer.to_string()).fetch_all(c).await?.iter().map(member_row).collect::<Result<_>>()?;
    Ok(ch)
}
fn member_row(r: &PgRow) -> Result<Member> {
    Ok(Member { user: parse(r.try_get("member")?)?, display_name: r.try_get("display_name")?, role: parse(r.try_get("role")?)?, bot: r.try_get("bot")?, guest: r.try_get("guest")?, avatar: avatar(r)? })
}
async fn role_in(c: &mut PgConnection, id: ChannelId, u: &UserAddr) -> Result<Option<Role>> {
    let r: Option<String> = sqlx::query_scalar("SELECT role FROM channel_members WHERE channel_id = $1 AND member = $2").bind(id.0).bind(u.to_string()).fetch_optional(c).await?;
    r.map(|r| parse(&r)).transpose()
}

impl Store {
    /// Loads a channel somebody may read. Everything else looks like it does not exist.
    pub async fn channel_for(&self, id: ChannelId, a: &Actor) -> Result<ChannelInfo> {
        let mut c = self.pool.acquire().await?;
        let ch = load(&mut c, id, false, Some(&a.addr)).await?;
        self.readable(ch, a)
    }
    /// Like [`Self::channel_for`], but the member list has only this person and no count.
    pub async fn access(&self, id: ChannelId, a: &Actor) -> Result<ChannelInfo> {
        let mut c = self.pool.acquire().await?;
        let ch = load_for(&mut c, id, false, &a.addr).await?;
        self.readable(ch, a)
    }
    fn readable(&self, ch: ChannelInfo, a: &Actor) -> Result<ChannelInfo> {
        let role = ch.role_of(&a.addr);
        // "Public" means everybody on the server that manages the channel, not on every connected one.
        let foreign = ch.hub != self.server && role.is_none();
        if !foreign && allowed(&ch, a.role, role, Action::Read) { Ok(ch) } else { Err(StoreError::NotFound) }
    }
    /// Loads a channel without checking who asks. For internal use.
    pub async fn channel(&self, id: ChannelId) -> Result<ChannelInfo> {
        load(&mut *self.pool.acquire().await?, id, false, None).await
    }

    /// The server that manages a channel.
    pub async fn hub(&self, id: ChannelId) -> Result<String> {
        sqlx::query_scalar("SELECT hub FROM channels WHERE id = $1").bind(id.0).fetch_optional(&self.pool).await?.ok_or(StoreError::NotFound)
    }

    /// Part of the member list, for example for a search. `users` asks for certain people instead.
    pub async fn channel_members(&self, id: ChannelId, a: &Actor, q: &str, users: &[UserAddr], offset: i64, limit: i64) -> Result<Page<Member>> {
        self.access(id, a).await?;
        let names: Vec<String> = users.iter().map(|u| u.to_string()).collect();
        let rows = sqlx::query("SELECT member,display_name,role,bot,guest,avatar, count(*) OVER () AS total FROM channel_members WHERE channel_id = $1 AND (member ILIKE $2 OR display_name ILIKE $2) AND (cardinality($3::text[]) = 0 OR member = ANY($3)) ORDER BY role_rank(role) = 3 DESC, lower(display_name), member OFFSET $4 LIMIT $5")
            .bind(id.0).bind(like(q)).bind(&names).bind(offset.max(0)).bind(limit).fetch_all(&self.pool).await?;
        page(&rows, member_row)
    }

    pub(crate) async fn locked(&self, c: &mut PgConnection, id: ChannelId, a: &Actor, action: Action) -> Result<ChannelInfo> {
        let ch = load(c, id, true, Some(&a.addr)).await?;
        self.permitted(ch, a, action)
    }
    fn permitted(&self, ch: ChannelInfo, a: &Actor, action: Action) -> Result<ChannelInfo> {
        let role = ch.role_of(&a.addr);
        if !allowed(&ch, a.role, role, Action::Read) {
            return Err(StoreError::NotFound);
        }
        if !allowed(&ch, a.role, role, action) {
            return Err(StoreError::Forbidden("you do not have permission to do this in this channel"));
        }
        if ch.hub != self.server {
            return Err(StoreError::invalid("this channel is managed by another server"));
        }
        Ok(ch)
    }

    pub async fn create_channel(&self, r: &CreateChannel, a: &Actor) -> Result<ChannelInfo> {
        if !may_create_channel(a.role) {
            return Err(StoreError::Forbidden("guests, new members and bots cannot create channels"));
        }
        validate_channel(r.kind, r.team, r.visibility, r.level, r.federated).map_err(StoreError::invalid)?;
        let name = clean_name(&r.name).or_else(|| (r.kind == ChannelKind::Direct).then(String::new)).ok_or_else(|| StoreError::invalid("a channel needs a name"))?;
        let mut tx = self.pool.begin().await?;
        let mut leads = false;
        if let Some(t) = r.team {
            let role: Option<String> = sqlx::query_scalar("SELECT m.role FROM team_members m JOIN users u ON u.id = m.user_id WHERE team_id = $1 AND username = $2")
                .bind(t.0).bind(a.addr.name()).fetch_optional(&mut *tx).await?;
            if role.as_ref().is_none_or(|r| r == "reader") {
                return Err(StoreError::Forbidden("you are not a member of this team"));
            }
            leads = role.as_deref() == Some("admin");
        }
        if r.kind == ChannelKind::Channel && self.settings().channels_by_admins == Some(true) && a.role != ServerRole::Admin && !leads {
            return Err(StoreError::Forbidden("only administrators create channels on this server"));
        }
        if r.newcomers && (r.visibility != Visibility::Public || r.level != SecurityLevel::Open) {
            return Err(StoreError::invalid("only public channels can be open to new members"));
        }
        if r.keys_stay && r.level != SecurityLevel::Confidential {
            return Err(StoreError::invalid("keys can stay on the devices only in sealed letters"));
        }
        let id = ChannelId::new();
        sqlx::query("INSERT INTO channels (id,hub,team_id,kind,name,topic,visibility,level,federated,created_by,newcomers,retention_days,keys_stay) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)")
            .bind(id.0).bind(&self.server).bind(r.team.map(|t| t.0)).bind(r.kind.as_str()).bind(name).bind(r.topic.chars().take(500).collect::<String>())
            .bind(r.visibility.as_str()).bind(r.level.as_str()).bind(r.federated).bind(a.addr.to_string()).bind(r.newcomers).bind(self.settings().retention_days.map(|d| d as i32)).bind(r.keys_stay).execute(&mut *tx).await?;
        let role = if r.kind == ChannelKind::Direct { Role::Member } else { Role::Admin };
        self.upsert_member(&mut tx, id, &a.addr, role).await?;
        let ch = load(&mut tx, id, false, None).await?;
        if r.members.len() > policy::MAX_ENCRYPTED_MEMBERS { return Err(StoreError::invalid("too many people at once")); }
        for m in r.members.iter().filter(|m| **m != a.addr) {
            self.check_new_member(&mut tx, &ch, m).await?;
            if self.add_or_ask(&mut tx, &ch, a, m, Role::Member, &r.intro).await? { self.upsert_member(&mut tx, id, m, Role::Member).await?; }
        }
        bump(&mut tx, id).await?;
        let ch = load(&mut tx, id, false, None).await?;
        if ch.kind == ChannelKind::Direct && !(2..=policy::MAX_DIRECT_MEMBERS).contains(&(ch.members.len() + ch.invited.len())) {
            return Err(StoreError::invalid("a direct conversation has 2 to 10 people"));
        }
        tx.commit().await?;
        Ok(ch)
    }

    async fn role_on_server(&self, c: &mut PgConnection, u: &UserAddr) -> Result<ServerRole> {
        match self.local(u) {
            Some(name) => {
                let r: Option<String> = sqlx::query_scalar("SELECT role FROM users WHERE username = $1 AND NOT deactivated AND NOT erased").bind(name).fetch_optional(c).await?;
                parse(&r.ok_or(StoreError::NotFound)?)
            }
            None => {
                let known: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM peers WHERE server = $1 AND enabled)").bind(u.server()).fetch_one(c).await?;
                if known { Ok(ServerRole::Member) } else { Err(StoreError::invalid(format!("this server is not connected with {}", u.server()))) }
            }
        }
    }
    pub(crate) async fn check_new_member(&self, c: &mut PgConnection, ch: &ChannelInfo, u: &UserAddr) -> Result<()> {
        let role = self.role_on_server(c, u).await?;
        may_be_member(ch, u, role).map_err(StoreError::Forbidden)
    }
    pub(crate) async fn upsert_member(&self, c: &mut PgConnection, id: ChannelId, u: &UserAddr, role: Role) -> Result<()> {
        let (name, srole, avatar) = match self.local(u) {
            Some(n) => {
                let r = sqlx::query("SELECT display_name, role, avatar FROM users WHERE username = $1").bind(n).fetch_one(&mut *c).await?;
                (r.try_get::<String, _>("display_name")?, r.try_get::<String, _>("role")?, r.try_get::<Option<String>, _>("avatar")?)
            }
            None => (u.name().to_owned(), "member".into(), None),
        };
        sqlx::query("INSERT INTO channel_members (channel_id,member,server,display_name,role,own_role,bot,guest,avatar,read_seq) VALUES ($1,$2,$3,$4,$5,$5,$6,$7,$8,(SELECT last_seq FROM channels WHERE id = $1))
             ON CONFLICT (channel_id,member) DO UPDATE SET role = EXCLUDED.role, own_role = EXCLUDED.own_role")
            .bind(id.0).bind(u.to_string()).bind(u.server()).bind(name).bind(role.as_str()).bind(srole == "bot").bind(srole == "guest").bind(avatar).execute(&mut *c).await?;
        // Whoever is in needs no invitation any more.
        self.uninvite(c, id, u).await?;
        Ok(())
    }

    pub(crate) async fn append(&self, c: &mut PgConnection, ch: ChannelId, a: &Actor, id: EventId, kind: EventKind, payload: Value, search: Option<&str>) -> Result<Event> {
        let content = matches!(kind, EventKind::Message | EventKind::Encrypted);
        let seq: i64 = sqlx::query_scalar("UPDATE channels SET last_seq = last_seq + 1, message_seq = CASE WHEN $2 THEN last_seq + 1 ELSE message_seq END WHERE id = $1 RETURNING last_seq")
            .bind(ch.0).bind(content).fetch_one(&mut *c).await?;
        // PostgreSQL stores microseconds; use the same value everywhere.
        let at = chrono::DateTime::from_timestamp_micros(Utc::now().timestamp_micros()).unwrap_or_default();
        let e = Event { id, channel: ch, seq, kind, sender: a.addr.clone(), device: a.device, at, payload };
        insert_event(c, &e, search).await?;
        if content {
            sqlx::query("UPDATE channel_members SET read_seq = $3 WHERE channel_id = $1 AND member = $2").bind(ch.0).bind(a.addr.to_string()).bind(seq).execute(&mut *c).await?;
        }
        notify(c, ch).await?;
        Ok(e)
    }

    pub async fn send(&self, channel: ChannelId, ev: &SendEvent, a: &Actor) -> Result<Event> {
        let mut tx = self.pool.begin().await?;
        let action = if matches!(ev, SendEvent::EpochLink { .. }) { Action::Commit } else { Action::Post };
        let ch = self.permitted(load_for(&mut tx, channel, true, &a.addr).await?, a, action)?;
        // Sending the same event twice (after a lost answer) must not duplicate it.
        if let Some(r) = sqlx::query("SELECT * FROM events WHERE channel_id = $1 AND id = $2").bind(channel.0).bind(ev.id().0).fetch_optional(&mut *tx).await? {
            let e = event_row(&r)?;
            return if e.sender == a.addr { Ok(e) } else { Err(StoreError::Conflict("this id is already used".into())) };
        }
        let e = match ev {
            SendEvent::Message { id, content } => {
                if ch.level.is_e2ee() {
                    return Err(StoreError::invalid("this channel only accepts encrypted messages"));
                }
                content.validate().map_err(StoreError::invalid)?;
                let search = match content {
                    Content::Text { .. } => content.search_text(),
                    Content::Edit { target, body } => {
                        if !apply_edit(&mut tx, channel, *target, &a.addr, body).await? {
                            return Err(StoreError::Forbidden("only your own messages can be edited"));
                        }
                        None
                    }
                    Content::Reaction { .. } => None,
                    Content::Invite { .. } => return Err(StoreError::invalid("not needed in open channels")),
                };
                let e = self.append(&mut tx, channel, a, *id, EventKind::Message, serde_json::to_value(content)?, search.as_deref()).await?;
                if let Content::Text { attachments, .. } = content {
                    link_blobs(&mut tx, channel, *id, a, attachments.iter().map(|a| a.blob)).await?;
                }
                e
            }
            SendEvent::Encrypted { id, payload, blobs } => {
                if !ch.level.is_e2ee() {
                    return Err(StoreError::invalid("this channel is not encrypted"));
                }
                // Refusing old epochs guarantees that people who left cannot read new messages.
                if ch.epoch != Some(payload.epoch) {
                    return Err(StoreError::StaleEpoch(ch.epoch));
                }
                if payload.ciphertext.0.len() > MAX_EVENT_BYTES || blobs.len() > 20 {
                    return Err(StoreError::invalid("message is too long"));
                }
                let e = self.append(&mut tx, channel, a, *id, EventKind::Encrypted, serde_json::to_value(payload)?, None).await?;
                link_blobs(&mut tx, channel, *id, a, blobs.iter().copied()).await?;
                e
            }
            SendEvent::EpochLink { id, payload } => {
                if ch.epoch.is_none_or(|e| payload.epoch > e) || payload.epoch == 0 || payload.sealed.0.len() > 256 {
                    return Err(StoreError::invalid("invalid history link"));
                }
                // One is enough, a few more repair a wrong one. Everybody's devices fetch them all.
                let (own, all): (i64, i64) = sqlx::query_as("SELECT count(*) FILTER (WHERE sender = $3), count(*) FROM events WHERE channel_id = $1 AND kind = 'epoch_link' AND (payload->>'epoch')::bigint = $2")
                    .bind(channel.0).bind(payload.epoch as i64).bind(a.addr.to_string()).fetch_one(&mut *tx).await?;
                if own > 0 || all >= 5 {
                    return Err(StoreError::Conflict("there is such a history link already".into()));
                }
                self.append(&mut tx, channel, a, *id, EventKind::EpochLink, serde_json::to_value(payload)?, None).await?
            }
        };
        tx.commit().await?;
        Ok(e)
    }

    /// Advances the encryption group. Exactly one of several simultaneous attempts wins; the
    /// others get [`StoreError::StaleEpoch`] and retry.
    pub async fn commit(&self, channel: ChannelId, p: &PostCommit, a: &Actor) -> Result<u64> {
        let mut tx = self.pool.begin().await?;
        let ch = self.locked(&mut tx, channel, a, Action::Commit).await?;
        if ch.epoch != p.base_epoch {
            return Err(StoreError::StaleEpoch(ch.epoch));
        }
        if p.group_info.0.len() > 8 * 1024 * 1024 || p.payload.commit.0.len() > 4 * 1024 * 1024 || p.link.as_ref().is_some_and(|l| l.0.len() > 256) {
            return Err(StoreError::invalid("group change is too large"));
        }
        match p.base_epoch {
            Some(b) if p.renew => {
                if ch.kind != ChannelKind::Direct && !allowed(&ch, a.role, ch.role_of(&a.addr), Action::ChangeSettings) {
                    return Err(StoreError::Forbidden("only channel administrators can set up the encryption anew"));
                }
                // A little ahead is fine: after a backup was restored, devices know later epochs than
                // the server. Far ahead would make the next time impossible.
                if p.payload.epoch <= b || p.payload.epoch > b.saturating_add(1000) || !p.members.is_empty() {
                    return Err(StoreError::invalid("new encryption goes on counting and changes no members"));
                }
            }
            None if p.renew => return Err(StoreError::invalid("there is no encryption yet")),
            None if ch.created_by != a.addr => return Err(StoreError::Forbidden("the creator sets up encryption")),
            None => {}
            Some(b) if p.payload.epoch != b + 1 => return Err(StoreError::invalid("epochs advance one by one")),
            Some(_) => {}
        }
        sqlx::query("UPDATE channels SET epoch = $2, group_info = $3 WHERE id = $1").bind(channel.0).bind(p.payload.epoch as i64).bind(&p.group_info.0).execute(&mut *tx).await?;
        if ch.level.is_e2ee() && ch.member_count + p.members.iter().filter(|m| m.role.is_some()).count() as i64 > policy::MAX_ENCRYPTED_MEMBERS as i64 {
            return Err(StoreError::Conflict(format!("an encrypted channel has at most {} members", policy::MAX_ENCRYPTED_MEMBERS)));
        }
        // Many at once, usually a group, make one line in the channel instead of a page full.
        let many = p.members.len() > 5;
        let (mut added, mut removed) = (0, 0);
        for m in &p.members {
            // Apps that do not ask first also commit somebody in who has to be asked. The others take
            // the devices of that person out again.
            if self.apply_member(&mut tx, &ch, a, m, !many).await? { if m.role.is_some() { added += 1 } else { removed += 1 } }
        }
        if many && added + removed > 0 {
            let v = MembershipPayload::Several { added, removed, group: None };
            self.append(&mut tx, channel, a, EventId::new(), EventKind::Membership, serde_json::to_value(v)?, None).await?;
        }
        if p.renew {
            self.append(&mut tx, channel, a, EventId::new(), EventKind::Membership, serde_json::to_value(MembershipPayload::Renewed)?, None).await?;
        }
        if p.base_epoch.is_some() {
            self.append(&mut tx, channel, a, EventId::new(), EventKind::Commit, serde_json::to_value(&p.payload)?, None).await?;
        }
        if let Some(sealed) = &p.link {
            let l = EpochLinkPayload { epoch: p.payload.epoch, sealed: sealed.clone() };
            self.append(&mut tx, channel, a, EventId::new(), EventKind::EpochLink, serde_json::to_value(l)?, None).await?;
        }
        bump(&mut tx, channel).await?;
        tx.commit().await?;
        Ok(p.payload.epoch)
    }

    /// `false`: the members are the same, for example because the person gets asked first.
    async fn apply_member(&self, c: &mut PgConnection, ch: &ChannelInfo, a: &Actor, m: &MemberChange, tell: bool) -> Result<bool> {
        let (mine, current) = (ch.role_of(&a.addr), role_in(c, ch.id, &m.user).await?);
        let through: Option<i32> = match self.local(&m.user) {
            Some(n) => sqlx::query_scalar("SELECT rank FROM channel_group_roles v JOIN users u ON u.id = v.user_id WHERE channel_id = $1 AND username = $2").bind(ch.id.0).bind(n).fetch_optional(&mut *c).await?,
            None => None,
        };
        let may = |x| allowed(ch, a.role, mine, x);
        let denied = StoreError::Forbidden("you do not have permission to change members of this channel");
        let payload = match m.role {
            None => {
                if current.is_none() {
                    let by: Option<String> = sqlx::query_scalar("SELECT by_addr FROM invited WHERE channel_id = $1 AND member = $2").bind(ch.id.0).bind(m.user.to_string()).fetch_optional(&mut *c).await?;
                    let by = by.ok_or(StoreError::NotFound)?;
                    if by != a.addr.to_string() && !may(Action::RemoveMember) { return Err(denied); }
                    self.uninvite(c, ch.id, &m.user).await?;
                    return Ok(false);
                }
                if m.user != a.addr && !may(Action::RemoveMember) {
                    return Err(denied);
                }
                if ch.kind == ChannelKind::Direct && m.user != a.addr {
                    return Err(denied);
                }
                if through.is_some() {
                    return Err(StoreError::ByGroup);
                }
                if current == Some(Role::Admin) && channel_admins(c, ch.id).await? == 1 && ch.member_count > 1 && ch.kind == ChannelKind::Channel {
                    return Err(StoreError::Conflict("make somebody else an administrator of this channel first".into()));
                }
                sqlx::query("DELETE FROM channel_members WHERE channel_id = $1 AND member = $2").bind(ch.id.0).bind(m.user.to_string()).execute(&mut *c).await?;
                // Nobody gets in any more through somebody who had to go.
                if m.user != a.addr {
                    let open: Vec<String> = sqlx::query_scalar("SELECT member FROM invited WHERE channel_id = $1 AND by_addr = $2").bind(ch.id.0).bind(m.user.to_string()).fetch_all(&mut *c).await?;
                    for o in open { self.uninvite(c, ch.id, &parse(&o)?).await?; }
                }
                MembershipPayload::Removed { user: m.user.clone() }
            }
            Some(role) if current.is_none() => {
                // Joining on one's own is possible in channels that are open to the person.
                let joins = m.user == a.addr && role == Role::Member && self.may_join(c, ch, a).await?;
                if !joins && !(may(Action::AddMember) && (role <= Role::Member || mine == Some(Role::Admin))) {
                    return Err(denied);
                }
                self.check_new_member(c, ch, &m.user).await?;
                if ch.kind == ChannelKind::Direct && sqlx::query_scalar::<_, i64>("SELECT (SELECT count(*) FROM channel_members WHERE channel_id = $1) + (SELECT count(*) FROM invited WHERE channel_id = $1)").bind(ch.id.0).fetch_one(&mut *c).await? >= policy::MAX_DIRECT_MEMBERS as i64 {
                    return Err(StoreError::invalid("a private conversation has at most 10 people; create a channel for more"));
                }
                let role = if ch.is_community(&self.server) { Role::Reader } else { role };
                if m.user != a.addr && !self.add_or_ask(c, ch, a, &m.user, role, "").await? { return Ok(false); }
                self.upsert_member(c, ch.id, &m.user, role).await?;
                if ch.is_community(&self.server) { crate::cards::quiet(c, ch.id, &m.user).await?; }
                if through.is_some_and(|t| t > role as i32) {
                    // A member lets the group in, so this access ends together with the group's.
                    sqlx::query("UPDATE channel_members SET own_role = NULL, role = rank_role($3) WHERE channel_id = $1 AND member = $2").bind(ch.id.0).bind(m.user.to_string()).bind(through).execute(&mut *c).await?;
                }
                MembershipPayload::Added { user: m.user.clone(), role }
            }
            Some(role) => {
                if !may(Action::ChangeSettings) {
                    return Err(denied);
                }
                if through.is_some_and(|t| t > role as i32 + 1) {
                    return Err(StoreError::ByGroup);
                }
                if current == Some(Role::Admin) && role != Role::Admin && channel_admins(c, ch.id).await? == 1 {
                    return Err(StoreError::Conflict("make somebody else an administrator of this channel first".into()));
                }
                self.upsert_member(c, ch.id, &m.user, role).await?;
                MembershipPayload::Role { user: m.user.clone(), role }
            }
        };
        if tell {
            self.append(c, ch.id, a, EventId::new(), EventKind::Membership, serde_json::to_value(payload)?, None).await?;
        }
        Ok(true)
    }

    async fn may_join(&self, c: &mut PgConnection, ch: &ChannelInfo, a: &Actor) -> Result<bool> {
        if ch.archived || self.local(&a.addr).is_none() {
            return Ok(false);
        }
        Ok(match ch.visibility {
            Visibility::Private => false,
            Visibility::Public => !a.role.is_limited() || (a.role == ServerRole::Newcomer && ch.newcomers),
            Visibility::Team if a.role == ServerRole::Newcomer => false,
            Visibility::Team => sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM team_members m JOIN users u ON u.id = m.user_id WHERE team_id = $1 AND username = $2)")
                .bind(ch.team.map(|t| t.0)).bind(a.addr.name()).fetch_one(c).await?,
        })
    }

    /// Changes membership without touching encryption. In encrypted channels the next client that
    /// is online renews the keys; until then the server already refuses access.
    pub async fn change_member(&self, channel: ChannelId, m: &MemberChange, a: &Actor) -> Result<ChannelInfo> {
        let mut tx = self.pool.begin().await?;
        let ch = load(&mut tx, channel, true, Some(&a.addr)).await?;
        let joining = m.user == a.addr && m.role.is_some() && ch.role_of(&a.addr).is_none();
        let visible = allowed(&ch, a.role, ch.role_of(&a.addr), Action::Read) || (joining && self.may_join(&mut tx, &ch, a).await?);
        if !visible {
            return Err(StoreError::NotFound);
        }
        if ch.hub != self.server {
            return Err(StoreError::invalid("this channel is managed by another server"));
        }
        self.apply_member(&mut tx, &ch, a, m, true).await?;
        bump(&mut tx, channel).await?;
        let after = load(&mut tx, channel, false, Some(&a.addr)).await?;
        // Nobody can ever read a private conversation again that everybody has left.
        if ch.kind == ChannelKind::Direct && after.member_count == 0 {
            erase_channel(&mut tx, channel).await?;
        }
        self.erase_left_welcome(&mut tx, channel).await?;
        let ch = after;
        tx.commit().await?;
        Ok(ch)
    }

    /// Deletes a channel with everything in it. Only from the archive, so that a slip of the hand
    /// can be taken back.
    pub async fn delete_archived(&self, channel: ChannelId, a: &Actor) -> Result<ChannelInfo> {
        let mut tx = self.pool.begin().await?;
        let ch = self.locked(&mut tx, channel, a, Action::ChangeSettings).await?;
        if !ch.archived {
            return Err(StoreError::Conflict("archive the channel first".into()));
        }
        erase_channel(&mut tx, channel).await?;
        tx.commit().await?;
        Ok(ch)
    }

    pub async fn update_channel(&self, channel: ChannelId, u: &UpdateChannel, a: &Actor) -> Result<ChannelInfo> {
        let mut tx = self.pool.begin().await?;
        let ch = self.locked(&mut tx, channel, a, Action::ChangeSettings).await?;
        let name = match &u.name {
            Some(n) => clean_name(n).ok_or_else(|| StoreError::invalid("a channel needs a name"))?,
            None => ch.name.clone(),
        };
        let topic: String = u.topic.as_ref().unwrap_or(&ch.topic).chars().take(500).collect();
        let retention = u.retention_days.unwrap_or(ch.retention_days);
        if retention == Some(0) || retention.is_some_and(|d| d > 36500) {
            return Err(StoreError::invalid("retention is between 1 day and 100 years"));
        }
        let newcomers = u.newcomers.unwrap_or(ch.newcomers);
        if newcomers && (ch.visibility != Visibility::Public || ch.level != SecurityLevel::Open) {
            return Err(StoreError::invalid("only public channels can be open to new members"));
        }
        let federated = u.federated.unwrap_or(ch.federated);
        if federated != ch.federated {
            policy::validate_channel(ch.kind, ch.team, ch.visibility, ch.level, federated).map_err(StoreError::invalid)?;
            let copies: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM peer_cursors WHERE channel_id = $1) OR EXISTS (SELECT 1 FROM channel_members WHERE channel_id = $1 AND server <> $2)").bind(channel.0).bind(&self.server).fetch_one(&mut *tx).await?;
            if !federated && copies {
                return Err(StoreError::Conflict("other servers already have a copy of this channel".into()));
            }
        }
        sqlx::query("UPDATE channels SET name = $2, topic = $3, archived = $4, retention_days = $5, newcomers = $6, federated = $7 WHERE id = $1")
            .bind(channel.0).bind(&name).bind(&topic).bind(u.archived.unwrap_or(ch.archived)).bind(retention.map(|d| d as i32)).bind(newcomers).bind(federated).execute(&mut *tx).await?;
        self.append(&mut tx, channel, a, EventId::new(), EventKind::ChannelUpdate, json!({"name": name, "topic": topic, "retention_days": retention, "archived": u.archived.unwrap_or(ch.archived), "newcomers": newcomers, "federated": federated}), None).await?;
        bump(&mut tx, channel).await?;
        let ch = load(&mut tx, channel, false, Some(&a.addr)).await?;
        tx.commit().await?;
        Ok(ch)
    }

    /// Erases a message and its files, and leaves a marker so that every copy follows. `proof`: in
    /// encrypted channels, the signed statement of whoever deletes it. Only the members can read it.
    pub async fn delete_event(&self, channel: ChannelId, target: EventId, proof: Option<&EncryptedPayload>, a: &Actor) -> Result<Event> {
        let mut tx = self.pool.begin().await?;
        let ch = self.locked(&mut tx, channel, a, Action::Read).await?;
        let r = sqlx::query("SELECT kind, sender FROM events WHERE channel_id = $1 AND id = $2").bind(channel.0).bind(target.0).fetch_optional(&mut *tx).await?.ok_or(StoreError::NotFound)?;
        if !matches!(r.try_get("kind")?, "message" | "encrypted") {
            return Err(StoreError::invalid("only messages can be deleted"));
        }
        if r.try_get::<&str, _>("sender")? != a.addr.to_string() && !allowed(&ch, a.role, ch.role_of(&a.addr), Action::Moderate) {
            return Err(StoreError::Forbidden("only channel administrators can delete other people's messages"));
        }
        let mut marker = json!({ "target": target });
        if let Some(p) = proof.filter(|_| ch.level.is_e2ee()) {
            if p.ciphertext.0.len() > MAX_EVENT_BYTES { return Err(StoreError::invalid("the proof is too long")); }
            marker["proof"] = serde_json::to_value(p)?;
        }
        erase_event(&mut tx, channel, target).await?;
        let e = self.append(&mut tx, channel, a, EventId::new(), EventKind::Deleted, marker, None).await?;
        tx.commit().await?;
        Ok(e)
    }

    pub async fn events(&self, channel: ChannelId, after: i64, before: Option<i64>, limit: i64) -> Result<Vec<Event>> {
        let limit = limit.clamp(1, 500);
        let rows = match before {
            // Newest first when paging backwards, but always returned in order.
            Some(b) => sqlx::query("SELECT * FROM (SELECT * FROM events WHERE channel_id = $1 AND seq < $2 AND seq > $4 ORDER BY seq DESC LIMIT $3) x ORDER BY seq").bind(channel.0).bind(b).bind(limit).bind(after),
            None => sqlx::query("SELECT * FROM events WHERE channel_id = $1 AND seq > $2 ORDER BY seq LIMIT $3").bind(channel.0).bind(after).bind(limit),
        }.fetch_all(&self.pool).await?;
        rows.iter().map(event_row).collect()
    }
    /// Only the changes of the encryption group, for devices that were away for long.
    pub async fn commits(&self, channel: ChannelId, after: i64, limit: i64) -> Result<Vec<Event>> {
        sqlx::query("SELECT * FROM events WHERE channel_id = $1 AND seq > $2 AND kind = 'commit' ORDER BY seq LIMIT $3").bind(channel.0).bind(after).bind(limit.clamp(1, 500)).fetch_all(&self.pool).await?.iter().map(event_row).collect()
    }
    /// All history links of a channel; needed by devices that joined later.
    pub async fn links(&self, channel: ChannelId) -> Result<Vec<EpochLinkPayload>> {
        let v: Vec<Json<EpochLinkPayload>> = sqlx::query_scalar("SELECT payload FROM events WHERE channel_id = $1 AND kind = 'epoch_link' ORDER BY seq").bind(channel.0).fetch_all(&self.pool).await?;
        Ok(v.into_iter().map(|j| j.0).collect())
    }

    /// Those of these devices that are signed in here.
    pub async fn signed_in(&self, devices: &[DeviceId]) -> Result<Vec<DeviceId>> {
        let ids: Vec<Uuid> = devices.iter().map(|d| d.0).collect();
        let v: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM devices WHERE id = ANY($1)").bind(&ids).fetch_all(&self.pool).await?;
        Ok(v.into_iter().map(DeviceId).collect())
    }
    /// The identity keys of people with an account here.
    pub async fn identity_keys(&self, users: &[UserAddr]) -> Result<Vec<(UserAddr, B64)>> {
        let names: Vec<&str> = users.iter().filter(|u| u.server() == self.server).map(|u| u.name()).collect();
        let v: Vec<(String, Vec<u8>)> = sqlx::query_as("SELECT username, identity_key FROM users WHERE username = ANY($1)").bind(&names).fetch_all(&self.pool).await?;
        Ok(v.into_iter().filter_map(|(n, k)| Some((UserAddr::new(&n, &self.server).ok()?, k.into()))).collect())
    }
    pub async fn group_info(&self, channel: ChannelId) -> Result<GroupInfoResponse> {
        let r = sqlx::query("SELECT epoch, group_info FROM channels WHERE id = $1 AND group_info IS NOT NULL").bind(channel.0).fetch_optional(&self.pool).await?.ok_or(StoreError::NotFound)?;
        Ok(GroupInfoResponse { epoch: r.try_get::<i64, _>("epoch")? as u64, group_info: r.try_get::<Vec<u8>, _>("group_info")?.into() })
    }

    pub async fn states(&self, user: &UserAddr) -> Result<Vec<ChannelState>> {
        sqlx::query("SELECT c.id, coalesce(m.frozen_seq, c.last_seq) AS last_seq, least(c.message_seq, m.frozen_seq) AS message_seq, c.version, c.restored_epoch, m.read_seq, m.notify_app, m.notify_mail FROM channel_members m JOIN channels c ON c.id = m.channel_id WHERE m.member = $1 ORDER BY c.id")
            .bind(user.to_string()).fetch_all(&self.pool).await?.iter().map(|r| Ok(ChannelState {
                id: ChannelId(r.try_get("id")?), last_seq: r.try_get("last_seq")?, message_seq: r.try_get("message_seq")?, read_seq: r.try_get("read_seq")?, version: r.try_get("version")?,
                restored_epoch: r.try_get::<Option<i64>, _>("restored_epoch")?.map(|e| e as u64),
                notify: ChannelNotify { app: r.try_get::<Option<&str>, _>("notify_app")?.map(parse).transpose()?, mail: r.try_get::<Option<&str>, _>("notify_mail")?.map(parse).transpose()? },
            })).collect()
    }
    pub async fn my_channels(&self, user: &UserAddr) -> Result<Vec<ChannelInfo>> {
        let ids: Vec<Uuid> = sqlx::query_scalar("SELECT channel_id FROM channel_members WHERE member = $1").bind(user.to_string()).fetch_all(&self.pool).await?;
        let mut c = self.pool.acquire().await?;
        let mut v = vec![];
        for id in ids {
            v.push(load(&mut c, ChannelId(id), false, Some(user)).await?);
        }
        Ok(v)
    }
    /// Channels somebody could join, and those they are in. Other private channels stay unknown.
    pub async fn discover(&self, a: &Actor, query: &str) -> Result<Vec<ChannelInfo>> {
        sqlx::query("SELECT c.*, (SELECT count(*) FROM channel_members n WHERE n.channel_id = c.id) AS member_count FROM channels c WHERE NOT archived AND kind = 'channel' AND (name ILIKE $2 OR topic ILIKE $2) AND (EXISTS (SELECT 1 FROM channel_members m WHERE m.channel_id = c.id AND m.member = $1)
             OR $6 AND visibility = 'public' AND newcomers AND hub = $4 OR $5 AND (visibility = 'public' AND hub = $4 OR visibility = 'team' AND team_id IN (SELECT team_id FROM team_members t JOIN users u ON u.id = t.user_id WHERE u.username = $3))) ORDER BY lower(name) LIMIT 100")
            .bind(a.addr.to_string()).bind(like(query)).bind(a.addr.name()).bind(&self.server).bind(!a.role.is_limited()).bind(a.role == ServerRole::Newcomer).fetch_all(&self.pool).await?.iter().map(channel_row).collect()
    }
    /// What people of connected servers can find here. Nobody's name is part of it.
    pub async fn discover_for_peers(&self, query: &str) -> Result<Vec<ChannelInfo>> {
        let mut v: Vec<ChannelInfo> = sqlx::query("SELECT c.*, (SELECT count(*) FROM channel_members n WHERE n.channel_id = c.id) AS member_count FROM channels c
             WHERE NOT archived AND kind = 'channel' AND visibility = 'public' AND federated AND hub = $1 AND (name ILIKE $2 OR topic ILIKE $2) ORDER BY lower(name) LIMIT 100")
            .bind(&self.server).bind(like(query)).fetch_all(&self.pool).await?.iter().map(channel_row).collect::<Result<_>>()?;
        for c in &mut v { c.created_by = UserAddr::new("someone", &self.server).unwrap_or_else(|_| c.created_by.clone()); }
        Ok(v)
    }
    /// Somebody from a connected server joins a public channel on their own.
    pub async fn join_from_peer(&self, channel: ChannelId, user: &UserAddr) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let ch = load(&mut tx, channel, true, Some(user)).await?;
        if ch.hub != self.server || !ch.federated || ch.archived || ch.kind != ChannelKind::Channel || ch.visibility != Visibility::Public {
            return Err(StoreError::NotFound);
        }
        if ch.role_of(user).is_none() {
            self.check_new_member(&mut tx, &ch, user).await?;
            self.upsert_member(&mut tx, channel, user, Role::Member).await?;
            let a = Actor { addr: user.clone(), role: ServerRole::Member, device: None };
            self.append(&mut tx, channel, &a, EventId::new(), EventKind::Membership, serde_json::to_value(MembershipPayload::Added { user: user.clone(), role: Role::Member })?, None).await?;
            bump(&mut tx, channel).await?;
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn set_read(&self, channel: ChannelId, user: &UserAddr, seq: i64) -> Result<()> {
        let mut c = self.pool.acquire().await?;
        let n = sqlx::query("UPDATE channel_members SET read_seq = LEAST($3, (SELECT last_seq FROM channels WHERE id = $1)) WHERE channel_id = $1 AND member = $2 AND read_seq < $3")
            .bind(channel.0).bind(user.to_string()).bind(seq).execute(&mut *c).await?.rows_affected();
        if n > 0 { notify_person(&mut c, user).await } else { Ok(()) }
    }

    /// Full-text search in open channels. The join limits it to channels the person belongs to.
    pub async fn search(&self, user: &UserAddr, query: &str, channel: Option<ChannelId>, limit: i64) -> Result<Vec<SearchHit>> {
        sqlx::query("SELECT e.*, c.name FROM events e JOIN channels c ON c.id = e.channel_id JOIN channel_members m ON m.channel_id = c.id AND m.member = $1
             WHERE e.search @@ websearch_to_tsquery('simple', $2) AND ($3::uuid IS NULL OR c.id = $3) ORDER BY e.at DESC LIMIT $4")
            .bind(user.to_string()).bind(query).bind(channel.map(|c| c.0)).bind(limit.clamp(1, 200)).fetch_all(&self.pool).await?
            .iter().map(|r| Ok(SearchHit { event: event_row(r)?, channel_name: r.try_get("name")? })).collect()
    }
}

pub(crate) async fn insert_event(c: &mut PgConnection, e: &Event, search: Option<&str>) -> Result<bool> {
    let n = sqlx::query("INSERT INTO events (channel_id,seq,id,kind,sender,device_id,at,payload,search) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,to_tsvector('simple',$9)) ON CONFLICT DO NOTHING")
        .bind(e.channel.0).bind(e.seq).bind(e.id.0).bind(e.kind.as_str()).bind(e.sender.to_string()).bind(e.device.map(|d| d.0)).bind(e.at).bind(&e.payload).bind(search)
        .execute(c).await?.rows_affected();
    Ok(n > 0)
}

/// Files go to the trash by a trigger, everything else with the channel. Other servers with a copy
/// hear about it with the next delivery.
pub(crate) async fn erase_channel(c: &mut PgConnection, id: ChannelId) -> Result<()> {
    sqlx::query("INSERT INTO deleted_channels (server, channel_id) SELECT server, channel_id FROM peer_cursors WHERE channel_id = $1 ON CONFLICT DO NOTHING").bind(id.0).execute(&mut *c).await?;
    sqlx::query("SELECT pg_notify($2, member) FROM channel_members WHERE channel_id = $1").bind(id.0).bind(NOTIFY).execute(&mut *c).await?;
    // Keys that nothing is left for.
    sqlx::query("DELETE FROM vault WHERE channel_id = $1").bind(id.0).execute(&mut *c).await?;
    let asked: Vec<String> = sqlx::query_scalar("DELETE FROM requests r USING users u WHERE u.id = r.user_id AND r.channel_id = $1 RETURNING u.username").bind(id.0).fetch_all(&mut *c).await?;
    for name in asked { sqlx::query("SELECT pg_notify($1, '@' || $2 || ':' || hub) FROM channels WHERE id = $3").bind(NOTIFY).bind(name).bind(id.0).execute(&mut *c).await?; }
    sqlx::query("DELETE FROM channels WHERE id = $1").bind(id.0).execute(c).await?;
    Ok(())
}

/// Replaces the text of a message in place, so that searching and exporting show the current one.
pub(crate) async fn apply_edit(c: &mut PgConnection, channel: ChannelId, target: EventId, by: &UserAddr, body: &str) -> Result<bool> {
    let old: Option<Value> = sqlx::query_scalar("SELECT payload FROM events WHERE channel_id = $1 AND id = $2 AND sender = $3 AND kind = 'message'").bind(channel.0).bind(target.0).bind(by.to_string()).fetch_optional(&mut *c).await?;
    let Some(mut p) = old.filter(|p| p["type"] == "text") else { return Ok(false) };
    p["body"] = json!(body);
    let search = serde_json::from_value::<Content>(p.clone())?.search_text();
    sqlx::query("UPDATE events SET payload = $3, search = to_tsvector('simple', $4) WHERE channel_id = $1 AND id = $2").bind(channel.0).bind(target.0).bind(p).bind(search).execute(c).await?;
    Ok(true)
}

/// Removes content and files; keeps the position so that numbering has no gaps, and the digest of an
/// encrypted message.
pub(crate) async fn erase_event(c: &mut PgConnection, channel: ChannelId, id: EventId) -> Result<()> {
    // An edit contains the text as well.
    sqlx::query("UPDATE events SET kind = 'deleted', payload = erased(id, kind, payload), search = NULL, device_id = NULL WHERE channel_id = $1 AND (id = $2 OR kind = 'message' AND payload->>'type' = 'edit' AND payload->>'target' = $2::text)").bind(channel.0).bind(id.0).execute(&mut *c).await?;
    sqlx::query("UPDATE cards SET published = false, event_id = NULL WHERE event_id = $1").bind(id.0).execute(&mut *c).await?;
    sqlx::query("DELETE FROM sent_elsewhere WHERE channel_id = $1 AND $2 IN (event_id, target)").bind(channel.0).bind(id.0).execute(&mut *c).await?;
    sqlx::query("DELETE FROM blobs WHERE channel_id = $1 AND event_id = $2").bind(channel.0).bind(id.0).execute(c).await?;
    Ok(())
}

pub(crate) async fn link_blobs(c: &mut PgConnection, ch: ChannelId, ev: EventId, a: &Actor, ids: impl Iterator<Item = BlobId>) -> Result<()> {
    let ids: Vec<Uuid> = ids.map(|b| b.0).collect();
    sqlx::query("UPDATE blobs SET event_id = $1 WHERE id = ANY($2) AND channel_id = $3 AND uploader = $4 AND event_id IS NULL").bind(ev.0).bind(ids).bind(ch.0).bind(a.addr.to_string()).execute(c).await?;
    Ok(())
}
