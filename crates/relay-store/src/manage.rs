//! What administrators do with accounts and channels, also with thousands at once.

use crate::*;
use relay_proto::*;
use sqlx::{PgConnection, Row, postgres::PgArguments, query::Query};
use uuid::Uuid;

const FOUND: &str = "NOT u.erased AND (u.username ILIKE $1 OR u.display_name ILIKE $1) AND ($2::text IS NULL OR u.role = $2) AND ($3::boolean IS NULL OR u.deactivated = $3)
     AND ($4::uuid IS NULL OR EXISTS (SELECT 1 FROM group_members g WHERE g.group_id = $4 AND g.user_id = u.id))";

fn bind<'q>(q: Query<'q, sqlx::Postgres, PgArguments>, f: &Filter) -> Query<'q, sqlx::Postgres, PgArguments> {
    q.bind(like(&f.q)).bind(f.role.map(|r| r.as_str())).bind(f.blocked).bind(f.group.map(|g| g.0))
}

/// What an administrator may change about a channel without being in it. None of it gives access.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManageChannel {
    pub archived: Option<bool>,
    pub newcomers: Option<bool>,
    /// Makes an existing member the administrator, for channels that lost theirs.
    pub admin: Option<UserAddr>,
}

impl Store {
    pub async fn accounts(&self, f: &Filter) -> Result<Page<AccountInfo>> {
        let sql = format!("SELECT u.*, (SELECT max(last_seen) FROM devices d WHERE d.user_id = u.id) AS seen,
                 ARRAY(SELECT name FROM group_members m JOIN groups g ON g.id = m.group_id WHERE m.user_id = u.id ORDER BY lower(name)) AS groups
             FROM (SELECT u.id,username,display_name,role,deactivated,created_at,totp_secret IS NOT NULL AS totp, count(*) OVER () AS total FROM users u WHERE {FOUND} ORDER BY username OFFSET $5 LIMIT $6) u ORDER BY username");
        let rows = bind(sqlx::query(sqlx::AssertSqlSafe(sql)), f).bind(f.offset.max(0)).bind(f.limit.unwrap_or(50).clamp(1, 500)).fetch_all(&self.pool).await?;
        page(&rows, |r| Ok(AccountInfo { info: self.user_row(r)?.info, created_at: r.try_get("created_at")?, last_seen: r.try_get("seen")?, totp: r.try_get("totp")?, groups: r.try_get("groups")? }))
    }

    async fn select(&self, c: &mut PgConnection, w: &Whom) -> Result<Vec<Uuid>> {
        match w {
            Whom::Users(v) => {
                let names: Vec<&str> = v.iter().map(|u| self.local(u).ok_or(StoreError::NotFound)).collect::<Result<_>>()?;
                let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE username = ANY($1) AND NOT erased ORDER BY id FOR UPDATE").bind(&names).fetch_all(c).await?;
                if ids.len() < names.len() { Err(StoreError::NotFound) } else { Ok(ids) }
            }
            Whom::All(f) => bind(sqlx::query(sqlx::AssertSqlSafe(format!("SELECT u.id FROM users u WHERE {FOUND} ORDER BY u.id FOR UPDATE"))), f).fetch_all(c).await?.iter().map(|r| Ok(r.try_get("id")?)).collect(),
        }
    }

    /// Does the same for everybody selected, or for nobody. Returns how many people that were.
    pub async fn act_on_accounts(&self, whom: &Whom, act: &AccountAction, by: &UserAddr) -> Result<u64> {
        let mut tx = self.pool.begin().await?;
        // Locked first, or two administrators could remove each other at the same moment.
        const ADMINS: &str = "SELECT id FROM users WHERE role = 'admin' AND NOT deactivated AND NOT erased ORDER BY id FOR UPDATE";
        let before: Vec<Uuid> = sqlx::query_scalar(ADMINS).fetch_all(&mut *tx).await?;
        let ids = self.select(&mut tx, whom).await?;
        match act {
            AccountAction::Role { role } => self.set_roles(&mut tx, &ids, *role).await?,
            AccountAction::Block | AccountAction::Unblock => {
                let off = *act == AccountAction::Block;
                sqlx::query("UPDATE users SET deactivated = $2, failed_logins = 0, locked_until = NULL WHERE id = ANY($1)").bind(&ids).bind(off).execute(&mut *tx).await?;
                if off {
                    sqlx::query("DELETE FROM sessions WHERE user_id = ANY($1)").bind(&ids).execute(&mut *tx).await?;
                    sqlx::query("SELECT pg_notify($1, 'people')").bind(NOTIFY).execute(&mut *tx).await?;
                }
            }
            AccountAction::SignOut => { sqlx::query("DELETE FROM sessions WHERE user_id = ANY($1)").bind(&ids).execute(&mut *tx).await?; }
            AccountAction::ResetTotp => { sqlx::query("UPDATE users SET totp_secret = NULL WHERE id = ANY($1)").bind(&ids).execute(&mut *tx).await?; }
            AccountAction::Join { group } | AccountAction::Leave { group } => {
                self.group(*group).await?;
                if matches!(act, AccountAction::Join { .. }) { self.join_groups(&mut tx, &[group.0], &ids, by).await?; } else { self.leave_groups(&mut tx, &[group.0], &ids, by).await?; }
            }
        }
        if matches!(act, AccountAction::Role { .. } | AccountAction::Block) {
            let left: Vec<Uuid> = sqlx::query_scalar(ADMINS).fetch_all(&mut *tx).await?;
            if left.is_empty() && !before.is_empty() {
                return Err(StoreError::Conflict("the server needs at least one administrator".into()));
            }
        }
        tx.commit().await?;
        Ok(ids.len() as u64)
    }

    async fn set_roles(&self, c: &mut PgConnection, ids: &[Uuid], role: ServerRole) -> Result<()> {
        let joined: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE id = ANY($1) AND role IN ('newcomer','guest')").bind(ids).fetch_all(&mut *c).await?;
        sqlx::query("UPDATE users SET role = $2 WHERE id = ANY($1)").bind(ids).bind(role.as_str()).execute(&mut *c).await?;
        let addrs: Vec<String> = sqlx::query_scalar("SELECT '@' || username || ':' || $2 FROM users WHERE id = ANY($1)").bind(ids).bind(&self.server).fetch_all(&mut *c).await?;
        let (bot, guest) = (role == ServerRole::Bot, role == ServerRole::Guest);
        let mut touched: Vec<Uuid> = sqlx::query_scalar("UPDATE channel_members SET bot = $2, guest = $3 WHERE member = ANY($1) AND (bot <> $2 OR guest <> $3) RETURNING channel_id").bind(&addrs).bind(bot).bind(guest).fetch_all(&mut *c).await?;
        if role.is_limited() || bot {
            touched.extend(sqlx::query_scalar::<_, Uuid>("DELETE FROM channel_members WHERE member = ANY($1) AND channel_id IN (SELECT id FROM channels WHERE level = 'confidential') RETURNING channel_id").bind(&addrs).fetch_all(&mut *c).await?);
        } else {
            self.join_default_groups(c, &joined).await?;
        }
        touched.sort();
        touched.dedup();
        for id in touched {
            bump(c, ChannelId(id)).await?;
        }
        // Tells the clients of these people.
        sqlx::query("SELECT pg_notify($1, 'people')").bind(NOTIFY).execute(c).await?;
        Ok(())
    }
    pub async fn set_role(&self, username: &str, role: ServerRole) -> Result<()> {
        self.act_on_accounts(&Whom::Users(vec![self.addr(username)?]), &AccountAction::Role { role }, &self.system()?).await.map(|_| ())
    }
    /// Blocks or unblocks an account. Blocking ends all sessions at once.
    pub async fn set_deactivated(&self, username: &str, off: bool) -> Result<()> {
        self.act_on_accounts(&Whom::Users(vec![self.addr(username)?]), if off { &AccountAction::Block } else { &AccountAction::Unblock }, &self.system()?).await.map(|_| ())
    }
    /// Newcomers become members after the time that administrators chose.
    pub async fn promote_newcomers(&self) -> Result<u64> {
        let Some(days) = self.settings().newcomer_days else { return Ok(0) };
        let mut tx = self.pool.begin().await?;
        let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE role = 'newcomer' AND NOT deactivated AND NOT erased AND created_at < now() - make_interval(days => $1) ORDER BY id FOR UPDATE SKIP LOCKED").bind(days as i32).fetch_all(&mut *tx).await?;
        if !ids.is_empty() {
            self.set_roles(&mut tx, &ids, ServerRole::Member).await?;
        }
        tx.commit().await?;
        Ok(ids.len() as u64)
    }

    /// What an administrator may see about channels: names and sizes, never contents. Direct
    /// conversations are only counted in the statistics; who talks to whom is nobody's business.
    pub async fn all_channels(&self, q: &str, offset: i64, limit: i64) -> Result<Page<ChannelRow>> {
        let rows = sqlx::query("SELECT c.id, c.hub, c.kind, c.name, c.visibility, c.level, c.federated, c.archived, c.newcomers, t.name AS team, (SELECT count(*) FROM channel_members m WHERE m.channel_id = c.id) AS members,
                 (SELECT count(*) FROM channel_members m WHERE m.channel_id = c.id AND m.role = 'admin') AS admins, c.last_seq, count(*) OVER () AS total
             FROM channels c LEFT JOIN teams t ON t.id = c.team_id WHERE c.kind = 'channel' AND (c.name ILIKE $1 OR t.name ILIKE $1) ORDER BY lower(c.name), c.id OFFSET $2 LIMIT $3")
            .bind(like(q)).bind(offset.max(0)).bind(limit).fetch_all(&self.pool).await?;
        page(&rows, |r| Ok(ChannelRow {
            id: ChannelId(r.try_get("id")?), hub: r.try_get("hub")?, kind: r.try_get("kind")?, name: r.try_get("name")?, team: r.try_get("team")?, visibility: r.try_get("visibility")?, level: r.try_get("level")?,
            federated: r.try_get("federated")?, archived: r.try_get("archived")?, newcomers: r.try_get("newcomers")?, members: r.try_get("members")?, admins: r.try_get("admins")?, events: r.try_get("last_seq")?,
        }))
    }
    pub async fn manage_channel(&self, id: ChannelId, m: &ManageChannel, by: &UserAddr) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let r = sqlx::query("SELECT kind, hub, visibility, level FROM channels WHERE id = $1 FOR UPDATE").bind(id.0).fetch_optional(&mut *tx).await?.ok_or(StoreError::NotFound)?;
        if r.try_get::<&str, _>("kind")? != "channel" || r.try_get::<&str, _>("hub")? != self.server {
            return Err(StoreError::Forbidden("only channels of this server can be managed"));
        }
        if m.newcomers == Some(true) && (r.try_get::<&str, _>("visibility")? != "public" || r.try_get::<&str, _>("level")? != "open") {
            return Err(StoreError::invalid("only public channels can be open to new members"));
        }
        sqlx::query("UPDATE channels SET archived = coalesce($2, archived), newcomers = coalesce($3, newcomers) WHERE id = $1").bind(id.0).bind(m.archived).bind(m.newcomers).execute(&mut *tx).await?;
        if let Some(u) = &m.admin {
            let n = sqlx::query("UPDATE channel_members SET role = 'admin', own_role = 'admin' WHERE channel_id = $1 AND member = $2").bind(id.0).bind(u.to_string()).execute(&mut *tx).await?.rows_affected();
            if n == 0 {
                return Err(StoreError::Forbidden("only a member of the channel can become its administrator"));
            }
            let a = Actor { addr: by.clone(), role: ServerRole::Admin, device: None };
            self.append(&mut tx, id, &a, EventId::new(), EventKind::Membership, serde_json::to_value(MembershipPayload::Role { user: u.clone(), role: Role::Admin })?, None).await?;
        }
        bump(&mut tx, id).await?;
        tx.commit().await?;
        Ok(())
    }
    /// Deletes a channel with all messages and files. This cannot be undone.
    pub async fn delete_channel(&self, id: ChannelId) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let r = sqlx::query("SELECT kind, hub FROM channels WHERE id = $1 FOR UPDATE").bind(id.0).fetch_optional(&mut *tx).await?.ok_or(StoreError::NotFound)?;
        if r.try_get::<&str, _>("kind")? != "channel" || r.try_get::<&str, _>("hub")? != self.server {
            return Err(StoreError::Forbidden("only channels of this server can be managed"));
        }
        let others: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM channel_members WHERE channel_id = $1 AND server <> $2)").bind(id.0).bind(&self.server).fetch_one(&mut *tx).await?;
        if others {
            return Err(StoreError::Conflict("people from other servers are in this channel, and their servers keep a copy; remove them first".into()));
        }
        sqlx::query("DELETE FROM vault WHERE channel_id = $1").bind(id.0).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM channels WHERE id = $1").bind(id.0).execute(&mut *tx).await?;
        sqlx::query("SELECT pg_notify($1, $2)").bind(NOTIFY).bind(format!("*{id}")).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}
