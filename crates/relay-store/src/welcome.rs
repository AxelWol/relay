//! The conversation of each person with the welcome bot. It is a private channel that the server
//! can read, because a letter would stay closed for the bot. The bot has no account: nobody can
//! sign in as it or add it anywhere else.

use crate::{channels::{bump, erase_channel, insert_event, notify}, *};
use chrono::Utc;
use relay_proto::*;
use serde_json::json;
use sqlx::{PgConnection, Row};
use uuid::Uuid;

impl Store {
    pub fn welcome_bot(&self) -> Result<UserAddr> {
        self.addr(WELCOME_BOT)
    }

    /// The conversation of a person with the bot, and whether it is new. `name` is what the bot is
    /// called in it.
    pub async fn welcome_channel(&self, user: &User, name: &str) -> Result<(ChannelId, bool)> {
        let bot = self.welcome_bot()?.to_string();
        let mut tx = self.pool.begin().await?;
        // Two devices that ask at the same moment get the same conversation.
        sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR UPDATE").bind(user.id).execute(&mut *tx).await?;
        let have: Option<Uuid> = sqlx::query_scalar("SELECT c.id FROM channel_members m JOIN channels c ON c.id = m.channel_id WHERE m.member = $1 AND c.created_by = $2 AND c.hub = $3 ORDER BY c.created_at LIMIT 1")
            .bind(user.info.user.to_string()).bind(&bot).bind(&self.server).fetch_optional(&mut *tx).await?;
        if let Some(id) = have {
            return Ok((ChannelId(id), false));
        }
        let id = ChannelId::new();
        sqlx::query("INSERT INTO channels (id,hub,kind,name,topic,visibility,level,federated,created_by,retention_days) VALUES ($1,$2,'channel',$3,'','private','open',false,$4,$5)")
            .bind(id.0).bind(&self.server).bind(name).bind(&bot).bind(self.settings().retention_days.map(|d| d as i32)).execute(&mut *tx).await?;
        self.upsert_member(&mut tx, id, &user.info.user, Role::Member).await?;
        sqlx::query("INSERT INTO channel_members (channel_id,member,server,display_name,role,own_role,bot) VALUES ($1,$2,$3,$4,'member','member',true)")
            .bind(id.0).bind(&bot).bind(&self.server).bind(name).execute(&mut *tx).await?;
        bump(&mut tx, id).await?;
        tx.commit().await?;
        Ok((id, true))
    }

    pub async fn is_welcome_channel(&self, id: ChannelId) -> Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM channels WHERE id = $1 AND created_by = $2 AND hub = $3)")
            .bind(id.0).bind(self.welcome_bot()?.to_string()).bind(&self.server).fetch_one(&self.pool).await?)
    }
    pub async fn post_as_bot(&self, id: ChannelId, body: &str) -> Result<Event> {
        self.post(id, self.welcome_bot()?, None, body).await
    }

    /// Posts without a person. `via` names the integration that wrote it.
    pub(crate) async fn post(&self, channel: ChannelId, sender: UserAddr, via: Option<&str>, body: &str) -> Result<Event> {
        let content = Content::text(body);
        content.validate().map_err(StoreError::invalid)?;
        let mut tx = self.pool.begin().await?;
        let r = sqlx::query("SELECT level, hub, archived FROM channels WHERE id = $1 FOR UPDATE").bind(channel.0).fetch_optional(&mut *tx).await?.ok_or(StoreError::NotFound)?;
        if r.try_get::<&str, _>("level")? != "open" || r.try_get::<&str, _>("hub")? != self.server || r.try_get("archived")? {
            return Err(StoreError::Forbidden("integrations can only post in open channels of this server"));
        }
        let mut payload = serde_json::to_value(&content)?;
        if let Some(name) = via { payload["via"] = json!(name); }
        let seq: i64 = sqlx::query_scalar("UPDATE channels SET last_seq = last_seq + 1, message_seq = last_seq + 1 WHERE id = $1 RETURNING last_seq").bind(channel.0).fetch_one(&mut *tx).await?;
        let e = Event { id: EventId::new(), channel, seq, kind: EventKind::Message, sender, device: None, at: Utc::now(), payload };
        insert_event(&mut tx, &e, Some(body)).await?;
        notify(&mut tx, channel).await?;
        tx.commit().await?;
        Ok(e)
    }

    /// Erases a conversation with the bot that the person has left. Nobody could read it again.
    pub(crate) async fn erase_left_welcome(&self, c: &mut PgConnection, id: ChannelId) -> Result<()> {
        let bot = self.welcome_bot()?.to_string();
        let left: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM channels WHERE id = $1 AND created_by = $2 AND hub = $3) AND NOT EXISTS (SELECT 1 FROM channel_members WHERE channel_id = $1 AND member <> $2)")
            .bind(id.0).bind(bot).bind(&self.server).fetch_one(&mut *c).await?;
        if left { erase_channel(c, id).await?; }
        Ok(())
    }
}
