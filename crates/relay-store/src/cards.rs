//! The cards people publish about themselves, and the channel "Community" that collects them. Only
//! the server writes there: a card appears as a message in the name of its owner, changes in place,
//! and disappears without a trace.

use crate::{accounts::avatar, channels::{bump, erase_event, insert_event, notify}, *};
use chrono::Utc;
use relay_proto::*;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, types::Json};
use uuid::Uuid;

/// The cards a member may see. Newcomers and guests get no list of people either.
const SEEN: &str = "FROM cards c JOIN users u ON u.id = c.user_id WHERE c.published AND NOT u.deactivated AND NOT u.erased";

/// Cards are no news that somebody has to hear about at once.
pub(crate) async fn quiet(c: &mut PgConnection, ch: ChannelId, u: &UserAddr) -> Result<()> {
    sqlx::query("UPDATE channel_members SET notify_app = 'off', notify_mail = 'off' WHERE channel_id = $1 AND member = $2").bind(ch.0).bind(u.to_string()).execute(c).await?;
    Ok(())
}

impl Store {
    /// Addresses in whose name the server itself creates channels.
    pub(crate) fn own(&self) -> Result<[String; 2]> {
        Ok([self.welcome_bot()?.to_string(), self.system()?.to_string()])
    }
    fn cards_on(&self) -> Result<()> {
        if self.settings().cards == Some(false) { Err(StoreError::NotFound) } else { Ok(()) }
    }

    /// The channel "Community". It is made when somebody needs it for the first time.
    async fn community_in(&self, c: &mut PgConnection) -> Result<ChannelId> {
        let by = self.system()?.to_string();
        // Two people who publish at the same moment get the same channel.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext('relay community'))").execute(&mut *c).await?;
        let have: Option<Uuid> = sqlx::query_scalar("SELECT id FROM channels WHERE created_by = $1 AND hub = $2").bind(&by).bind(&self.server).fetch_optional(&mut *c).await?;
        if let Some(id) = have { return Ok(ChannelId(id)); }
        let id = ChannelId::new();
        sqlx::query("INSERT INTO channels (id,hub,kind,name,topic,visibility,level,federated,created_by) VALUES ($1,$2,'channel','Community','','public','open',false,$3)").bind(id.0).bind(&self.server).bind(&by).execute(&mut *c).await?;
        Ok(id)
    }
    async fn admit(&self, c: &mut PgConnection, ch: ChannelId, u: &UserInfo) -> Result<()> {
        if u.role.is_limited() || u.role == ServerRole::Bot { return Ok(()); }
        if sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM channel_members WHERE channel_id = $1 AND member = $2)").bind(ch.0).bind(u.user.to_string()).fetch_one(&mut *c).await? { return Ok(()); }
        self.upsert_member(c, ch, &u.user, Role::Reader).await?;
        quiet(c, ch, &u.user).await?;
        bump(c, ch).await
    }
    /// Lets somebody into the channel with the cards.
    pub async fn join_community(&self, u: &User) -> Result<ChannelId> {
        self.cards_on()?;
        if u.info.role.is_limited() || u.info.role == ServerRole::Bot {
            return Err(StoreError::Forbidden("guests, new members and bots cannot see the cards of others"));
        }
        let mut tx = self.pool.begin().await?;
        let ch = self.community_in(&mut tx).await?;
        self.admit(&mut tx, ch, &u.info).await?;
        tx.commit().await?;
        Ok(ch)
    }
    /// Switched off, the channel is closed and nobody is in it. The cards stay, so that everything
    /// is as before when an administrator changes their mind.
    pub(crate) async fn switch_community(&self, on: bool) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let changed: Option<Uuid> = sqlx::query_scalar("UPDATE channels SET archived = NOT $3, visibility = CASE WHEN $3 THEN 'public' ELSE 'private' END WHERE created_by = $1 AND hub = $2 AND archived = $3 RETURNING id")
            .bind(self.system()?.to_string()).bind(&self.server).bind(on).fetch_optional(&mut *tx).await?;
        let Some(ch) = changed.map(ChannelId) else { return Ok(()) };
        if on {
            for r in sqlx::query("SELECT u.id,username,display_name,role,deactivated,avatar FROM cards c JOIN users u ON u.id = c.user_id WHERE c.published").fetch_all(&mut *tx).await? {
                self.admit(&mut tx, ch, &self.user_row(&r)?.info).await?;
            }
        } else {
            sqlx::query("DELETE FROM channel_members WHERE channel_id = $1").bind(ch.0).execute(&mut *tx).await?;
        }
        bump(&mut tx, ch).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn my_card(&self, user: Uuid) -> Result<Option<MyCard>> {
        self.cards_on()?;
        sqlx::query("SELECT data, published, updated_at FROM cards WHERE user_id = $1").bind(user).fetch_optional(&self.pool).await?
            .map(|r| Ok(MyCard { card: r.try_get::<Json<Card>, _>("data")?.0, published: r.try_get("published")?, updated_at: r.try_get("updated_at")? })).transpose()
    }

    pub async fn save_card(&self, u: &User, card: &Card, publish: bool) -> Result<MyCard> {
        self.cards_on()?;
        if u.info.role == ServerRole::Bot { return Err(StoreError::Forbidden("cards are for people")); }
        let card = card.tidy().map_err(|e| StoreError::invalid(e.to_string()))?;
        if publish && card.is_empty() { return Err(StoreError::invalid(CardProblem("card_empty", String::new()).to_string())); }
        let mut tx = self.pool.begin().await?;
        // Two devices that save at the same moment publish one card, not two.
        let active: bool = sqlx::query_scalar("SELECT NOT deactivated AND NOT erased FROM users WHERE id = $1 FOR UPDATE").bind(u.id).fetch_one(&mut *tx).await?;
        if !active { return Err(StoreError::NotFound); }
        let event: Option<Uuid> = sqlx::query_scalar("SELECT event_id FROM cards WHERE user_id = $1").bind(u.id).fetch_optional(&mut *tx).await?.flatten();
        let event = match (publish, event) {
            (false, None) => None,
            (false, Some(_)) => { self.retract_cards(&mut tx, &[u.id]).await?; None }
            (true, e) => Some(self.show_card(&mut tx, &u.info, e.map(EventId), &card).await?.0),
        };
        let words = format!("{}\n{}", card.body(), card.languages.join(" "));
        let at = sqlx::query_scalar("INSERT INTO cards (user_id,data,words,published,event_id) VALUES ($1,$2,$3,$4,$5) ON CONFLICT (user_id) DO UPDATE SET data = $2, words = $3, published = $4, event_id = $5, updated_at = now() RETURNING updated_at")
            .bind(u.id).bind(Json(&card)).bind(words).bind(publish).bind(event).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(MyCard { card, published: publish, updated_at: at })
    }

    /// Writes a card into the channel, or changes the one that is there.
    async fn show_card(&self, c: &mut PgConnection, u: &UserInfo, old: Option<EventId>, card: &Card) -> Result<EventId> {
        let ch = self.community_in(c).await?;
        self.admit(c, ch, u).await?;
        // A card may hold nothing that needs no words, such as languages. A message needs some.
        let body = Some(card.body()).filter(|b| !b.is_empty()).unwrap_or_else(|| u.display_name.clone());
        let Some(id) = old else {
            let a = Actor { addr: u.user.clone(), role: u.role, device: None };
            let e = self.append(c, ch, &a, EventId::new(), EventKind::Message, serde_json::to_value(Content::text(&body))?, Some(&body)).await?;
            return Ok(e.id);
        };
        let before: Option<Value> = sqlx::query_scalar("SELECT payload FROM events WHERE channel_id = $1 AND id = $2").bind(ch.0).bind(id.0).fetch_optional(&mut *c).await?;
        if before.is_some_and(|p| p["body"] == body.as_str()) { return Ok(id); }
        sqlx::query("UPDATE events SET payload = jsonb_set(payload, '{body}', to_jsonb($3::text)), search = to_tsvector('simple', $3) WHERE channel_id = $1 AND id = $2").bind(ch.0).bind(id.0).bind(&body).execute(&mut *c).await?;
        // Earlier versions may contain what the person does not want to show any more.
        sqlx::query("UPDATE events SET kind = 'deleted', payload = jsonb_build_object('target', id) WHERE channel_id = $1 AND kind = 'message' AND payload->>'type' = 'edit' AND payload->>'target' = $2::text").bind(ch.0).bind(id.0).execute(&mut *c).await?;
        // Apps that have the old version hear about the new one. It does not count as unread.
        let seq: i64 = sqlx::query_scalar("UPDATE channels SET last_seq = last_seq + 1 WHERE id = $1 RETURNING last_seq").bind(ch.0).fetch_one(&mut *c).await?;
        let e = Event { id: EventId::new(), channel: ch, seq, kind: EventKind::Message, sender: u.user.clone(), device: None, at: Utc::now(), payload: serde_json::to_value(Content::Edit { target: id, body })? };
        insert_event(c, &e, None).await?;
        notify(c, ch).await?;
        Ok(id)
    }

    /// Takes cards out of the channel. Their owners keep them as drafts.
    pub(crate) async fn retract_cards(&self, c: &mut PgConnection, users: &[Uuid]) -> Result<u64> {
        let found = sqlx::query("SELECT e.channel_id, e.id FROM cards c JOIN events e ON e.id = c.event_id WHERE c.user_id = ANY($1) AND e.channel_id = (SELECT id FROM channels WHERE created_by = $2 AND hub = $3)")
            .bind(users).bind(self.system()?.to_string()).bind(&self.server).fetch_all(&mut *c).await?;
        let a = Actor { addr: self.system()?, role: ServerRole::Member, device: None };
        for r in &found {
            let (ch, id) = (ChannelId(r.try_get("channel_id")?), EventId(r.try_get("id")?));
            erase_event(c, ch, id).await?;
            self.append(c, ch, &a, EventId::new(), EventKind::Deleted, json!({ "target": id }), None).await?;
        }
        Ok(found.len() as u64)
    }
    pub async fn delete_card(&self, user: Uuid) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR UPDATE").bind(user).execute(&mut *tx).await?;
        self.retract_cards(&mut tx, &[user]).await?;
        let n = sqlx::query("DELETE FROM cards WHERE user_id = $1").bind(user).execute(&mut *tx).await?.rows_affected();
        tx.commit().await?;
        Ok(n > 0)
    }
    /// An administrator takes an unsuitable card out of the channel.
    pub async fn hide_card(&self, username: &str) -> Result<()> {
        let u = self.user(username).await?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR UPDATE").bind(u.id).execute(&mut *tx).await?;
        if self.retract_cards(&mut tx, &[u.id]).await? == 0 { return Err(StoreError::NotFound); }
        tx.commit().await?;
        Ok(())
    }

    fn card_row(&self, r: &PgRow) -> Result<CardEntry> {
        Ok(CardEntry { user: self.addr(r.try_get("username")?)?, display_name: r.try_get("display_name")?, avatar: avatar(r)?, card: r.try_get::<Json<Card>, _>("data")?.0, updated_at: r.try_get("updated_at")? })
    }
    /// A published card.
    pub async fn card_of(&self, username: &str) -> Result<Option<CardEntry>> {
        self.cards_on()?;
        sqlx::query(sqlx::AssertSqlSafe(format!("SELECT u.username, u.display_name, u.avatar, c.data, c.updated_at {SEEN} AND u.username = $1"))).bind(username).fetch_optional(&self.pool).await?
            .map(|r| self.card_row(&r)).transpose()
    }
    pub async fn cards(&self, f: &CardFilter, offset: i64, limit: i64) -> Result<Page<CardEntry>> {
        self.cards_on()?;
        let words: Vec<String> = f.q.split_whitespace().take(20).map(like).collect();
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT u.username, u.display_name, u.avatar, c.data, c.updated_at, count(*) OVER () AS total {SEEN}
                AND NOT EXISTS (SELECT 1 FROM unnest($1::text[]) w WHERE (u.display_name || ' ' || u.username || ' ' || c.words) NOT ILIKE w)
                AND ($2 = '' OR lower(c.data->>'organization') = lower($2))
                AND ($3 = '' OR lower($3) IN (lower(c.data->>'city'), lower(c.data->>'country')))
                AND ($4 = '' OR EXISTS (SELECT 1 FROM jsonb_array_elements_text(coalesce(c.data->'skills', '[]') || coalesce(c.data->'interests', '[]')) s WHERE lower(s) = lower($4)))
                AND ($5 = '' OR c.data->'languages' ? $5) AND ($6 = '' OR c.data->'open_to' ? $6)
            ORDER BY lower(u.display_name), u.username OFFSET $7 LIMIT $8")))
            .bind(words).bind(f.organization.trim()).bind(f.place.trim()).bind(f.skill.trim()).bind(f.language.trim()).bind(f.open_to.trim()).bind(offset.max(0)).bind(limit.clamp(1, 100)).fetch_all(&self.pool).await?;
        page(&rows, |r| self.card_row(r))
    }
    pub async fn card_filters(&self) -> Result<CardFilters> {
        self.cards_on()?;
        // The same word in capital and small letters is one choice.
        let count = async |from: &str| -> Result<Vec<Count>> {
            sqlx::query(sqlx::AssertSqlSafe(format!("SELECT min(v) AS v, count(DISTINCT id) AS n FROM (SELECT u.id, x.v {}) a WHERE v <> '' GROUP BY lower(v) ORDER BY n DESC, v LIMIT 200", SEEN.replace(" WHERE", &format!(" CROSS JOIN LATERAL ({from}) x(v) WHERE")))))
                .fetch_all(&self.pool).await?.iter().map(|r| Ok(Count { value: r.try_get("v")?, count: r.try_get("n")? })).collect()
        };
        let list = |k: &str| format!("SELECT jsonb_array_elements_text(coalesce(c.data->'{k}', '[]'))");
        Ok(CardFilters {
            organizations: count("SELECT c.data->>'organization'").await?,
            places: count("SELECT c.data->>'city' UNION ALL SELECT c.data->>'country'").await?,
            skills: count(&format!("{} UNION ALL {}", list("skills"), list("interests"))).await?,
            languages: count(&list("languages")).await?,
            open_to: count(&list("open_to")).await?,
        })
    }
}
