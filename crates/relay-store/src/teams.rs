use crate::*;
use relay_proto::*;
use sqlx::Row;
use uuid::Uuid;


/// A team as administrators see it.
#[derive(Debug, Clone, serde::Serialize)]
pub struct TeamRow {
    pub id: TeamId,
    pub name: String,
    pub description: String,
    pub members: i64,
    pub channels: i64,
}

impl Store {
    pub async fn create_team(&self, r: &CreateTeam, creator: Option<&User>) -> Result<TeamInfo> {
        if creator.is_some_and(|u| !policy::may_create_channel(u.info.role)) {
            return Err(StoreError::Forbidden("guests, new members and bots cannot create teams"));
        }
        if creator.is_some_and(|u| u.info.role != ServerRole::Admin) && self.settings().teams_by_admins == Some(true) {
            return Err(StoreError::Forbidden("only administrators of the server create teams"));
        }
        let name = clean_name(&r.name).ok_or_else(|| StoreError::invalid("a team needs a name"))?;
        let desc: String = r.description.chars().take(500).collect();
        let id = TeamId::new();
        let mut tx = self.pool.begin().await?;
        let n = sqlx::query("INSERT INTO teams (id,name,description) VALUES ($1,$2,$3) ON CONFLICT (name) DO NOTHING").bind(id.0).bind(&name).bind(&desc).execute(&mut *tx).await?.rows_affected();
        if n == 0 {
            return Err(StoreError::Conflict("a team with this name exists already".into()));
        }
        if let Some(u) = creator {
            sqlx::query("INSERT INTO team_members (team_id,user_id,role,own_role) VALUES ($1,$2,'admin','admin')").bind(id.0).bind(u.id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(TeamInfo { id, name, description: desc, my_role: creator.map(|_| Role::Admin) })
    }
    pub async fn teams_of(&self, user: Uuid) -> Result<Vec<TeamInfo>> {
        sqlx::query("SELECT t.id,name,description,role FROM teams t JOIN team_members m ON m.team_id = t.id WHERE user_id = $1 ORDER BY name").bind(user).fetch_all(&self.pool).await?
            .iter().map(|r| Ok(TeamInfo { id: TeamId(r.try_get("id")?), name: r.try_get("name")?, description: r.try_get("description")?, my_role: Some(parse(r.try_get("role")?)?) })).collect()
    }
    /// All teams with the number of their members and channels, for administrators.
    pub async fn all_teams(&self, q: &str, offset: i64, limit: i64) -> Result<Page<TeamRow>> {
        let rows = sqlx::query("SELECT t.id,name,description,(SELECT count(*) FROM team_members m WHERE m.team_id = t.id) AS n,(SELECT count(*) FROM channels c WHERE c.team_id = t.id) AS c, count(*) OVER () AS total
             FROM teams t WHERE name ILIKE $1 ORDER BY lower(name) OFFSET $2 LIMIT $3").bind(like(q)).bind(offset.max(0)).bind(limit).fetch_all(&self.pool).await?;
        page(&rows, |r| Ok(TeamRow { id: TeamId(r.try_get("id")?), name: r.try_get("name")?, description: r.try_get("description")?, members: r.try_get("n")?, channels: r.try_get("c")? }))
    }
    pub async fn update_team(&self, team: TeamId, r: &CreateTeam) -> Result<()> {
        let name = clean_name(&r.name).ok_or_else(|| StoreError::invalid("a team needs a name"))?;
        let desc: String = r.description.chars().take(500).collect();
        let n = sqlx::query("UPDATE teams SET name = $2, description = $3 WHERE id = $1").bind(team.0).bind(name).bind(desc).execute(&self.pool).await.map_err(|e| taken(e, "a team with this name exists already"))?.rows_affected();
        if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
    }
    /// Only empty teams go, because the messages in the channels would go with it.
    pub async fn delete_team(&self, team: TeamId) -> Result<()> {
        let n = sqlx::query("DELETE FROM teams t WHERE id = $1 AND NOT EXISTS (SELECT 1 FROM channels c WHERE c.team_id = t.id)").bind(team.0).execute(&self.pool).await?.rows_affected();
        if n == 0 { Err(StoreError::Conflict("delete the channels of this team first".into())) } else { Ok(()) }
    }
    pub async fn team_role(&self, team: TeamId, user: Uuid) -> Result<Option<Role>> {
        let r: Option<String> = sqlx::query_scalar("SELECT role FROM team_members WHERE team_id = $1 AND user_id = $2").bind(team.0).bind(user).fetch_optional(&self.pool).await?;
        r.map(|r| parse(&r)).transpose()
    }
    pub async fn team_members(&self, team: TeamId, q: &str, offset: i64, limit: i64) -> Result<Page<Member>> {
        let rows = sqlx::query("SELECT username,display_name,m.role AS team_role,u.role,avatar, count(*) OVER () AS total FROM team_members m JOIN users u ON u.id = m.user_id
             WHERE team_id = $1 AND (username ILIKE $2 OR display_name ILIKE $2) ORDER BY username OFFSET $3 LIMIT $4").bind(team.0).bind(like(q)).bind(offset.max(0)).bind(limit).fetch_all(&self.pool).await?;
        page(&rows, |r| {
            let s: &str = r.try_get("role")?;
            Ok(Member { user: self.addr(r.try_get("username")?)?, display_name: r.try_get("display_name")?, role: parse(r.try_get("team_role")?)?, bot: s == "bot", guest: s == "guest", avatar: avatar(r)? })
        })
    }
    /// Adds, changes or removes (`role: None`) somebody. Leaving a team also means leaving its
    /// channels, or access would quietly outlive the membership.
    pub async fn set_team_member(&self, team: TeamId, username: &str, role: Option<Role>) -> Result<()> {
        let u = self.user(username).await?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT 1 FROM teams WHERE id = $1 FOR UPDATE").bind(team.0).fetch_optional(&mut *tx).await?.ok_or(StoreError::NotFound)?;
        let through: Option<i32> = sqlx::query_scalar("SELECT rank FROM team_group_roles WHERE team_id = $1 AND user_id = $2").bind(team.0).bind(u.id).fetch_optional(&mut *tx).await?;
        let was: Option<String> = sqlx::query_scalar("SELECT role FROM team_members WHERE team_id = $1 AND user_id = $2").bind(team.0).bind(u.id).fetch_optional(&mut *tx).await?;
        match role {
            Some(r) => {
                if through.is_some_and(|t| t > r as i32 + 1) {
                    return Err(StoreError::ByGroup);
                }
                sqlx::query("INSERT INTO team_members (team_id,user_id,role,own_role) VALUES ($1,$2,$3,$3) ON CONFLICT (team_id,user_id) DO UPDATE SET role = EXCLUDED.role, own_role = EXCLUDED.own_role").bind(team.0).bind(u.id).bind(r.as_str()).execute(&mut *tx).await?;
            }
            None => {
                if through.is_some() {
                    return Err(StoreError::ByGroup);
                }
                sqlx::query("DELETE FROM team_members WHERE team_id = $1 AND user_id = $2").bind(team.0).bind(u.id).execute(&mut *tx).await?;
                self.leave_team_channels(&mut tx, team, &[u.id]).await?;
            }
        }
        let admins: i64 = sqlx::query_scalar("SELECT count(*) FROM team_members WHERE team_id = $1 AND role = 'admin'").bind(team.0).fetch_one(&mut *tx).await?;
        if was.as_deref() == Some("admin") && admins == 0 {
            return Err(StoreError::Conflict("make somebody else an administrator of this team first".into()));
        }
        tx.commit().await?;
        Ok(())
    }
}
