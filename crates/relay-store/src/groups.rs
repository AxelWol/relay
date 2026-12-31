//! Groups give many people access at once.
//!
//! What a group is allowed to do is written into the member lists of teams and channels. Every
//! other rule keeps looking at one list only. `own_role` tells personal access from access through
//! a group, which ends as soon as the group no longer gives it.
//!
//! The server never adds anybody to an encrypted channel: whoever runs it could otherwise let
//! people in unnoticed. There a member's device adds the people of the group. Removing works
//! everywhere, because it only takes access away.

use crate::*;
use relay_proto::{policy::Action, *};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

/// Up to this many changes are listed by name in a channel; more become one summary.
const NAMED: usize = 5;

fn group_row(r: &sqlx::postgres::PgRow) -> Result<GroupInfo> {
    Ok(GroupInfo { id: GroupId(r.try_get("id")?), name: r.try_get("name")?, description: r.try_get("description")?, members: r.try_get("n")? })
}

impl Store {
    pub async fn groups(&self, q: &str, offset: i64, limit: i64) -> Result<Page<GroupInfo>> {
        let rows = sqlx::query("SELECT g.id,name,description,(SELECT count(*) FROM group_members m WHERE m.group_id = g.id) AS n, count(*) OVER () AS total FROM groups g WHERE name ILIKE $1 ORDER BY lower(name) OFFSET $2 LIMIT $3")
            .bind(like(q)).bind(offset.max(0)).bind(limit).fetch_all(&self.pool).await?;
        page(&rows, group_row)
    }
    pub async fn group(&self, id: GroupId) -> Result<GroupInfo> {
        let r = sqlx::query("SELECT g.id,name,description,(SELECT count(*) FROM group_members m WHERE m.group_id = g.id) AS n FROM groups g WHERE id = $1").bind(id.0).fetch_optional(&self.pool).await?.ok_or(StoreError::NotFound)?;
        group_row(&r)
    }
    pub async fn group_by_name(&self, name: &str) -> Result<GroupInfo> {
        let id: Uuid = sqlx::query_scalar("SELECT id FROM groups WHERE lower(name) = lower($1)").bind(name).fetch_optional(&self.pool).await?.ok_or(StoreError::NotFound)?;
        self.group(GroupId(id)).await
    }
    pub async fn create_group(&self, name: &str, description: &str) -> Result<GroupInfo> {
        let name = clean_name(name).ok_or_else(|| StoreError::invalid("a group needs a name"))?;
        let description: String = description.chars().take(500).collect();
        let id = GroupId::new();
        sqlx::query("INSERT INTO groups (id,name,description) VALUES ($1,$2,$3)").bind(id.0).bind(&name).bind(&description).execute(&self.pool).await.map_err(|e| taken(e, "a group with this name exists already"))?;
        Ok(GroupInfo { id, name, description, members: 0 })
    }
    pub async fn update_group(&self, id: GroupId, name: &str, description: &str) -> Result<()> {
        let name = clean_name(name).ok_or_else(|| StoreError::invalid("a group needs a name"))?;
        let description: String = description.chars().take(500).collect();
        let n = sqlx::query("UPDATE groups SET name = $2, description = $3 WHERE id = $1").bind(id.0).bind(&name).bind(&description).execute(&self.pool).await.map_err(|e| taken(e, "a group with this name exists already"))?.rows_affected();
        if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
    }
    /// Everybody loses the access they had only through this group.
    pub async fn delete_group(&self, id: GroupId, by: &UserAddr) -> Result<()> {
        let g = self.group(id).await?;
        let mut tx = self.pool.begin().await?;
        let (teams, channels) = linked(&mut tx, &[id.0]).await?;
        sqlx::query("DELETE FROM groups WHERE id = $1").bind(id.0).execute(&mut *tx).await?;
        self.sync_access(&mut tx, &teams, &channels, by, Some(&g.name)).await?;
        tx.commit().await?;
        let mut s = (*self.settings()).clone();
        if s.default_groups.contains(&id) {
            s.default_groups.retain(|g| *g != id);
            self.change_settings(&s).await?;
        }
        Ok(())
    }

    pub(crate) async fn join_groups(&self, c: &mut PgConnection, groups: &[Uuid], users: &[Uuid], by: &UserAddr) -> Result<u64> {
        let n = sqlx::query("INSERT INTO group_members (group_id,user_id) SELECT g.id, u.id FROM groups g CROSS JOIN users u WHERE g.id = ANY($1) AND u.id = ANY($2) AND NOT u.erased ON CONFLICT DO NOTHING")
            .bind(groups).bind(users).execute(&mut *c).await?.rows_affected();
        if n > 0 {
            self.sync_linked(c, groups, by).await?;
        }
        Ok(n)
    }
    pub(crate) async fn leave_groups(&self, c: &mut PgConnection, groups: &[Uuid], users: &[Uuid], by: &UserAddr) -> Result<u64> {
        let n = sqlx::query("DELETE FROM group_members WHERE group_id = ANY($1) AND user_id = ANY($2)").bind(groups).bind(users).execute(&mut *c).await?.rows_affected();
        if n > 0 {
            self.sync_linked(c, groups, by).await?;
        }
        Ok(n)
    }
    /// Groups that everybody joins who becomes a member of the server.
    pub(crate) async fn join_default_groups(&self, c: &mut PgConnection, users: &[Uuid]) -> Result<()> {
        let g: Vec<Uuid> = self.settings().default_groups.iter().map(|g| g.0).collect();
        if !g.is_empty() && !users.is_empty() {
            self.join_groups(c, &g, users, &self.system()?).await?;
        }
        Ok(())
    }
    /// Stands for the server itself where a sender is needed.
    pub fn system(&self) -> Result<UserAddr> {
        self.addr("relay.integration")
    }

    async fn sync_linked(&self, c: &mut PgConnection, groups: &[Uuid], by: &UserAddr) -> Result<()> {
        let (teams, channels) = linked(c, groups).await?;
        let name: Option<String> = match groups {
            [g] => sqlx::query_scalar("SELECT name FROM groups WHERE id = $1").bind(g).fetch_optional(&mut *c).await?,
            _ => None,
        };
        self.sync_access(c, &teams, &channels, by, name.as_deref()).await
    }
    async fn sync_access(&self, c: &mut PgConnection, teams: &[Uuid], channels: &[Uuid], by: &UserAddr, group: Option<&str>) -> Result<()> {
        for t in teams {
            self.sync_team(c, *t, by).await?;
        }
        for ch in channels {
            self.sync_channel(c, *ch, by, group).await?;
        }
        Ok(())
    }

    async fn sync_team(&self, c: &mut PgConnection, team: Uuid, by: &UserAddr) -> Result<()> {
        sqlx::query("SELECT 1 FROM teams WHERE id = $1 FOR UPDATE").bind(team).execute(&mut *c).await?;
        let gone: Vec<Uuid> = sqlx::query_scalar("DELETE FROM team_members m WHERE team_id = $1 AND own_role IS NULL AND NOT EXISTS (SELECT 1 FROM team_group_roles v WHERE v.team_id = $1 AND v.user_id = m.user_id) RETURNING user_id")
            .bind(team).fetch_all(&mut *c).await?;
        sqlx::query("UPDATE team_members m SET role = x.role FROM (SELECT m.user_id, rank_role(greatest(role_rank(m.own_role), coalesce(v.rank, 0))) AS role FROM team_members m LEFT JOIN team_group_roles v ON v.team_id = $1 AND v.user_id = m.user_id WHERE m.team_id = $1) x
             WHERE m.team_id = $1 AND m.user_id = x.user_id AND m.role <> x.role").bind(team).execute(&mut *c).await?;
        sqlx::query("INSERT INTO team_members (team_id,user_id,role) SELECT $1, v.user_id, rank_role(v.rank) FROM team_group_roles v JOIN users u ON u.id = v.user_id WHERE v.team_id = $1 AND NOT u.erased ON CONFLICT DO NOTHING").bind(team).execute(&mut *c).await?;
        self.leave_team_channels_by(c, TeamId(team), &gone, by).await
    }
    pub(crate) async fn leave_team_channels(&self, c: &mut PgConnection, team: TeamId, users: &[Uuid]) -> Result<()> {
        self.leave_team_channels_by(c, team, users, &self.system()?).await
    }
    /// Takes away personal access to all channels of a team.
    async fn leave_team_channels_by(&self, c: &mut PgConnection, team: TeamId, users: &[Uuid], by: &UserAddr) -> Result<()> {
        if users.is_empty() {
            return Ok(());
        }
        let mut ch: Vec<Uuid> = sqlx::query_scalar("UPDATE channel_members SET own_role = NULL WHERE channel_id IN (SELECT id FROM channels WHERE team_id = $1) AND member IN (SELECT '@' || username || ':' || $3 FROM users WHERE id = ANY($2)) RETURNING channel_id")
            .bind(team.0).bind(users).bind(&self.server).fetch_all(&mut *c).await?;
        ch.sort();
        ch.dedup();
        for id in ch {
            self.sync_channel(c, id, by, None).await?;
        }
        Ok(())
    }

    /// Makes the member list of one channel match the groups it is linked with.
    pub(crate) async fn sync_channel(&self, c: &mut PgConnection, id: Uuid, by: &UserAddr, group: Option<&str>) -> Result<()> {
        let level: String = sqlx::query_scalar("SELECT level FROM channels WHERE id = $1 FOR UPDATE").bind(id).fetch_one(&mut *c).await?;
        let removed: Vec<String> = sqlx::query_scalar("DELETE FROM channel_members m WHERE channel_id = $1 AND own_role IS NULL AND NOT EXISTS (SELECT 1 FROM channel_group_roles v JOIN users u ON u.id = v.user_id WHERE v.channel_id = $1 AND '@' || u.username || ':' || $2 = m.member) RETURNING member")
            .bind(id).bind(&self.server).fetch_all(&mut *c).await?;
        let changed = sqlx::query("UPDATE channel_members m SET role = x.role FROM (SELECT m.member, rank_role(greatest(role_rank(m.own_role), coalesce(v.rank, 0))) AS role FROM channel_members m
                 LEFT JOIN (SELECT '@' || u.username || ':' || $2 AS member, v.rank FROM channel_group_roles v JOIN users u ON u.id = v.user_id WHERE v.channel_id = $1) v ON v.member = m.member WHERE m.channel_id = $1) x
             WHERE m.channel_id = $1 AND m.member = x.member AND m.role <> x.role").bind(id).bind(&self.server).execute(&mut *c).await?.rows_affected();
        let mut added: Vec<String> = vec![];
        if level == "open" {
            added = sqlx::query_scalar("INSERT INTO channel_members (channel_id,member,server,display_name,role,bot,guest,avatar,read_seq) SELECT $1, '@' || u.username || ':' || $2, $2, u.display_name, rank_role(v.rank), u.role = 'bot', u.role = 'guest', u.avatar, (SELECT last_seq FROM channels WHERE id = $1)
                 FROM channel_group_roles v JOIN users u ON u.id = v.user_id WHERE v.channel_id = $1 AND NOT u.erased ON CONFLICT DO NOTHING RETURNING member").bind(id).bind(&self.server).fetch_all(&mut *c).await?;
        }
        let a = Actor { addr: by.clone(), role: ServerRole::Member, device: None };
        if added.len() + removed.len() > NAMED {
            let p = MembershipPayload::Several { added: added.len() as u32, removed: removed.len() as u32, group: group.map(str::to_owned) };
            self.append(c, ChannelId(id), &a, EventId::new(), EventKind::Membership, serde_json::to_value(p)?, None).await?;
        } else {
            for m in &removed {
                self.append(c, ChannelId(id), &a, EventId::new(), EventKind::Membership, serde_json::to_value(MembershipPayload::Removed { user: parse(m)? })?, None).await?;
            }
            for m in &added {
                self.append(c, ChannelId(id), &a, EventId::new(), EventKind::Membership, serde_json::to_value(MembershipPayload::Added { user: parse(m)?, role: Role::Member })?, None).await?;
            }
        }
        if changed > 0 || !added.is_empty() || !removed.is_empty() {
            bump(c, ChannelId(id)).await?;
        }
        Ok(())
    }

    // ---- Which groups have access ----

    pub async fn team_groups(&self, team: TeamId) -> Result<Vec<GroupLink>> {
        sqlx::query("SELECT g.id, g.name, l.role, (SELECT count(*) FROM group_members m WHERE m.group_id = g.id) AS n FROM team_groups l JOIN groups g ON g.id = l.group_id WHERE team_id = $1 ORDER BY lower(g.name)").bind(team.0).fetch_all(&self.pool).await?.iter()
            .map(|r| Ok(GroupLink { group: GroupId(r.try_get("id")?), name: r.try_get("name")?, role: parse(r.try_get("role")?)?, missing: vec![], members: r.try_get("n")? })).collect()
    }
    /// Gives a group access to a team, or takes it away (`role: None`).
    pub async fn link_team(&self, team: TeamId, group: GroupId, role: Option<Role>, by: &UserAddr) -> Result<()> {
        self.group(group).await?;
        let mut tx = self.pool.begin().await?;
        let admins = "SELECT count(*) FROM team_members WHERE team_id = $1 AND role = 'admin'";
        let before: i64 = sqlx::query_scalar(admins).bind(team.0).fetch_one(&mut *tx).await?;
        match role {
            Some(r) => sqlx::query("INSERT INTO team_groups (team_id,group_id,role) SELECT id,$2,$3 FROM teams WHERE id = $1 ON CONFLICT (team_id,group_id) DO UPDATE SET role = EXCLUDED.role").bind(team.0).bind(group.0).bind(r.as_str()).execute(&mut *tx).await?,
            None => sqlx::query("DELETE FROM team_groups WHERE team_id = $1 AND group_id = $2").bind(team.0).bind(group.0).execute(&mut *tx).await?,
        };
        self.sync_team(&mut tx, team.0, by).await?;
        let after: i64 = sqlx::query_scalar(admins).bind(team.0).fetch_one(&mut *tx).await?;
        if before > 0 && after == 0 {
            return Err(StoreError::Conflict("make somebody else an administrator of this team first".into()));
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn channel_groups(&self, channel: ChannelId, a: &Actor) -> Result<Vec<GroupLink>> {
        let ch = self.channel_for(channel, a).await?;
        ch.role_of(&a.addr).ok_or(StoreError::NotFound)?;
        let rows = sqlx::query("SELECT g.id, g.name, l.role, (SELECT count(*) FROM group_members m WHERE m.group_id = g.id) AS n FROM channel_groups l JOIN groups g ON g.id = l.group_id WHERE channel_id = $1 ORDER BY lower(g.name)").bind(channel.0).fetch_all(&self.pool).await?;
        let mut out = vec![];
        for r in rows {
            let id: Uuid = r.try_get("id")?;
            let mut missing = vec![];
            if ch.level.is_e2ee() {
                let names: Vec<String> = sqlx::query_scalar("SELECT u.username FROM group_members g JOIN users u ON u.id = g.user_id WHERE g.group_id = $1 AND NOT u.erased AND NOT u.deactivated AND ($4 OR u.role IN ('member','admin'))
                     AND NOT EXISTS (SELECT 1 FROM channel_members m WHERE m.channel_id = $2 AND m.member = '@' || u.username || ':' || $3) ORDER BY u.username LIMIT 1000")
                    .bind(id).bind(channel.0).bind(&self.server).bind(ch.level != SecurityLevel::Confidential).fetch_all(&self.pool).await?;
                missing = names.iter().map(|n| self.addr(n)).collect::<Result<_>>()?;
            }
            out.push(GroupLink { group: GroupId(id), name: r.try_get("name")?, role: parse(r.try_get("role")?)?, missing, members: r.try_get("n")? });
        }
        Ok(out)
    }
    pub async fn link_channel(&self, channel: ChannelId, group: GroupId, role: Option<Role>, a: &Actor) -> Result<()> {
        let g = self.group(group).await?;
        let mut tx = self.pool.begin().await?;
        let ch = self.locked(&mut tx, channel, a, Action::ChangeSettings).await?;
        if role.is_some() && ch.level.is_e2ee() && ch.member_count + g.members > policy::MAX_ENCRYPTED_MEMBERS as i64 {
            return Err(StoreError::Conflict(format!("an encrypted channel has at most {} members", policy::MAX_ENCRYPTED_MEMBERS)));
        }
        match role {
            Some(r) => sqlx::query("INSERT INTO channel_groups (channel_id,group_id,role) VALUES ($1,$2,$3) ON CONFLICT (channel_id,group_id) DO UPDATE SET role = EXCLUDED.role").bind(channel.0).bind(group.0).bind(r.as_str()).execute(&mut *tx).await?,
            None => sqlx::query("DELETE FROM channel_groups WHERE channel_id = $1 AND group_id = $2").bind(channel.0).bind(group.0).execute(&mut *tx).await?,
        };
        self.sync_channel(&mut tx, channel.0, &a.addr, Some(&g.name)).await?;
        if channel_admins(&mut tx, channel).await? == 0 {
            return Err(StoreError::Conflict("make somebody else an administrator of this channel first".into()));
        }
        tx.commit().await?;
        Ok(())
    }
}

pub(crate) async fn channel_admins(c: &mut PgConnection, id: ChannelId) -> Result<i64> {
    Ok(sqlx::query_scalar("SELECT count(*) FROM channel_members WHERE channel_id = $1 AND role = 'admin'").bind(id.0).fetch_one(c).await?)
}

/// Teams and channels that at least one of the groups has access to, always in the same order so
/// that simultaneous changes cannot block each other.
async fn linked(c: &mut PgConnection, groups: &[Uuid]) -> Result<(Vec<Uuid>, Vec<Uuid>)> {
    let t = sqlx::query_scalar("SELECT DISTINCT team_id FROM team_groups WHERE group_id = ANY($1) ORDER BY 1").bind(groups).fetch_all(&mut *c).await?;
    let ch = sqlx::query_scalar("SELECT DISTINCT channel_id FROM channel_groups WHERE group_id = ANY($1) ORDER BY 1").bind(groups).fetch_all(&mut *c).await?;
    Ok((t, ch))
}
