use crate::*;
use relay_proto::*;
use sqlx::Row;
use uuid::Uuid;

impl Store {
    pub async fn create_team(&self, r: &CreateTeam, creator: Option<&User>) -> Result<TeamInfo> {
        if creator.is_some_and(|u| !policy::may_create_channel(u.info.role)) {
            return Err(StoreError::Forbidden("guests and bots cannot create teams"));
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
            sqlx::query("INSERT INTO team_members (team_id,user_id,role) VALUES ($1,$2,'admin')").bind(id.0).bind(u.id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(TeamInfo { id, name, description: desc, my_role: creator.map(|_| Role::Admin) })
    }
    pub async fn teams_of(&self, user: Uuid) -> Result<Vec<TeamInfo>> {
        sqlx::query("SELECT t.id,name,description,role FROM teams t JOIN team_members m ON m.team_id = t.id WHERE user_id = $1 ORDER BY name").bind(user).fetch_all(&self.pool).await?
            .iter().map(|r| Ok(TeamInfo { id: TeamId(r.try_get("id")?), name: r.try_get("name")?, description: r.try_get("description")?, my_role: Some(parse(r.try_get("role")?)?) })).collect()
    }
    pub async fn all_teams(&self) -> Result<Vec<(TeamInfo, i64)>> {
        sqlx::query("SELECT t.id,name,description,(SELECT count(*) FROM team_members m WHERE m.team_id = t.id) AS n FROM teams t ORDER BY name").fetch_all(&self.pool).await?
            .iter().map(|r| Ok((TeamInfo { id: TeamId(r.try_get("id")?), name: r.try_get("name")?, description: r.try_get("description")?, my_role: None }, r.try_get("n")?))).collect()
    }
    pub async fn team_role(&self, team: TeamId, user: Uuid) -> Result<Option<Role>> {
        let r: Option<String> = sqlx::query_scalar("SELECT role FROM team_members WHERE team_id = $1 AND user_id = $2").bind(team.0).bind(user).fetch_optional(&self.pool).await?;
        r.map(|r| parse(&r)).transpose()
    }
    pub async fn team_members(&self, team: TeamId) -> Result<Vec<Member>> {
        sqlx::query("SELECT username,display_name,m.role AS team_role,u.role FROM team_members m JOIN users u ON u.id = m.user_id WHERE team_id = $1 ORDER BY username").bind(team.0).fetch_all(&self.pool).await?
            .iter().map(|r| {
                let s: String = r.try_get("role")?;
                Ok(Member { user: self.addr(r.try_get("username")?)?, display_name: r.try_get("display_name")?, role: parse(r.try_get("team_role")?)?, bot: s == "bot", guest: s == "guest" })
            }).collect()
    }
    /// Adds, changes or removes (`role: None`) somebody. Leaving a team also means leaving its
    /// channels, or access would quietly outlive the membership.
    pub async fn set_team_member(&self, team: TeamId, username: &str, role: Option<Role>) -> Result<()> {
        let u = self.user(username).await?;
        let mut tx = self.pool.begin().await?;
        match role {
            Some(r) => {
                sqlx::query("INSERT INTO team_members (team_id,user_id,role) SELECT id,$2,$3 FROM teams WHERE id = $1 ON CONFLICT (team_id,user_id) DO UPDATE SET role = EXCLUDED.role").bind(team.0).bind(u.id).bind(r.as_str()).execute(&mut *tx).await?;
            }
            None => {
                sqlx::query("DELETE FROM team_members WHERE team_id = $1 AND user_id = $2").bind(team.0).bind(u.id).execute(&mut *tx).await?;
                let ids: Vec<Uuid> = sqlx::query_scalar("DELETE FROM channel_members WHERE member = $2 AND channel_id IN (SELECT id FROM channels WHERE team_id = $1) RETURNING channel_id")
                    .bind(team.0).bind(u.info.user.to_string()).fetch_all(&mut *tx).await?;
                for id in ids {
                    bump(&mut tx, ChannelId(id)).await?;
                }
            }
        }
        tx.commit().await?;
        Ok(())
    }
}
