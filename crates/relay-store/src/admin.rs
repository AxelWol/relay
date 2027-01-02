use crate::*;
use chrono::{DateTime, Utc};
use relay_proto::*;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Row, types::Json};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize)]
pub struct AuditEntry {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub actor: String,
    pub action: String,
    pub target: String,
    pub detail: Value,
}
#[derive(Debug, Clone, Serialize)]
pub struct Stats {
    pub users: i64,
    pub teams: i64,
    pub channels: i64,
    pub encrypted_channels: i64,
    pub events: i64,
    pub files: i64,
    pub file_bytes: i64,
    pub peers: i64,
}
#[derive(Debug, Clone)]
pub struct PluginRow {
    pub name: String,
    pub manifest: Value,
    pub module: Vec<u8>,
    pub enabled: bool,
}
#[derive(Debug, Clone, Serialize)]
pub struct ReportRow {
    pub id: Uuid,
    pub reporter: String,
    pub channel: Option<ChannelId>,
    pub event: Option<EventId>,
    /// Address of the person the report is about; empty if nobody was named.
    pub accused: String,
    pub reason: String,
    pub excerpt: Option<String>,
    pub messages: Vec<Reported>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChannelRow {
    pub id: ChannelId,
    pub hub: String,
    pub kind: String,
    pub name: String,
    pub team: Option<String>,
    pub visibility: String,
    pub level: String,
    pub federated: bool,
    pub archived: bool,
    pub newcomers: bool,
    pub members: i64,
    pub admins: i64,
    pub events: i64,
}

fn audit_hash(prev: &[u8], e: &AuditEntry) -> Vec<u8> {
    let body = json!([e.id, e.at.timestamp_micros(), e.actor, e.action, e.target, e.detail]).to_string();
    Sha256::digest([prev, body.as_bytes()].concat()).to_vec()
}

impl Store {
    pub async fn audit(&self, actor: &str, action: &str, target: &str, detail: Value) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(7236001)").execute(&mut *tx).await?;
        let last = sqlx::query("SELECT id, hash FROM audit ORDER BY id DESC LIMIT 1").fetch_optional(&mut *tx).await?;
        let (id, prev) = match last {
            Some(r) => (r.try_get::<i64, _>("id")? + 1, r.try_get::<Vec<u8>, _>("hash")?),
            None => (1, vec![]),
        };
        let at = DateTime::from_timestamp_micros(Utc::now().timestamp_micros()).unwrap_or_default();
        let e = AuditEntry { id, at, actor: actor.into(), action: action.into(), target: target.into(), detail };
        sqlx::query("INSERT INTO audit (id,at,actor,action,target,detail,hash) VALUES ($1,$2,$3,$4,$5,$6,$7)")
            .bind(id).bind(at).bind(&e.actor).bind(&e.action).bind(&e.target).bind(&e.detail).bind(audit_hash(&prev, &e)).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    /// Newest first; `before` continues an earlier page.
    pub async fn audit_log(&self, before: Option<i64>, limit: i64) -> Result<Vec<AuditEntry>> {
        sqlx::query("SELECT * FROM audit WHERE $1::bigint IS NULL OR id < $1 ORDER BY id DESC LIMIT $2").bind(before).bind(limit).fetch_all(&self.pool).await?.iter().map(audit_row).collect()
    }
    /// Recomputes the chain. Returns the first entry that does not fit.
    pub async fn verify_audit(&self) -> Result<Result<i64, i64>> {
        let rows = sqlx::query("SELECT * FROM audit ORDER BY id").fetch_all(&self.pool).await?;
        let mut prev: Option<(i64, Vec<u8>)> = None;
        for r in &rows {
            let e = audit_row(r)?;
            let hash: Vec<u8> = r.try_get("hash")?;
            match &prev {
                Some((id, h)) if e.id != id + 1 || audit_hash(h, &e) != hash => return Ok(Err(e.id)),
                None if e.id == 1 && audit_hash(&[], &e) != hash => return Ok(Err(e.id)),
                _ => {}
            }
            prev = Some((e.id, hash));
        }
        Ok(Ok(rows.len() as i64))
    }

    pub async fn stats(&self) -> Result<Stats> {
        let r = sqlx::query("SELECT (SELECT count(*) FROM users WHERE NOT erased) u, (SELECT count(*) FROM teams) t, (SELECT count(*) FROM channels) c, (SELECT count(*) FROM channels WHERE level <> 'open') ec,
             (SELECT count(*) FROM events) e, (SELECT count(*) FROM blobs) b, (SELECT coalesce(sum(size),0)::bigint FROM blobs) bb, (SELECT count(*) FROM peers WHERE enabled) p").fetch_one(&self.pool).await?;
        Ok(Stats { users: r.try_get("u")?, teams: r.try_get("t")?, channels: r.try_get("c")?, encrypted_channels: r.try_get("ec")?, events: r.try_get("e")?, files: r.try_get("b")?, file_bytes: r.try_get("bb")?, peers: r.try_get("p")? })
    }

    pub async fn setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let v: Option<Value> = sqlx::query_scalar("SELECT value FROM settings WHERE key = $1").bind(key).fetch_optional(&self.pool).await?;
        Ok(v.map(serde_json::from_value).transpose()?)
    }
    pub async fn set_setting<T: Serialize>(&self, key: &str, value: Option<&T>) -> Result<()> {
        match value {
            Some(v) => sqlx::query("INSERT INTO settings (key,value) VALUES ($1,$2) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value").bind(key).bind(Json(v)).execute(&self.pool).await?,
            None => sqlx::query("DELETE FROM settings WHERE key = $1").bind(key).execute(&self.pool).await?,
        };
        sqlx::query("SELECT pg_notify($1, 'settings')").bind(NOTIFY).execute(&self.pool).await?;
        self.reload_settings().await?;
        Ok(())
    }

    pub async fn put_plugin(&self, name: &str, manifest: &Value, module: &[u8]) -> Result<()> {
        // A new version starts disabled, because its permissions have to be looked at again.
        sqlx::query("INSERT INTO plugins (name,manifest,module,sha256) VALUES ($1,$2,$3,$4) ON CONFLICT (name) DO UPDATE SET manifest = EXCLUDED.manifest, module = EXCLUDED.module, sha256 = EXCLUDED.sha256, enabled = false, installed_at = now()")
            .bind(name).bind(manifest).bind(module).bind(Sha256::digest(module).to_vec()).execute(&self.pool).await?;
        self.plugins_changed().await
    }
    pub async fn plugins(&self) -> Result<Vec<PluginRow>> {
        sqlx::query("SELECT name,manifest,module,enabled FROM plugins ORDER BY name").fetch_all(&self.pool).await?.iter()
            .map(|r| Ok(PluginRow { name: r.try_get("name")?, manifest: r.try_get("manifest")?, module: r.try_get("module")?, enabled: r.try_get("enabled")? })).collect()
    }
    pub async fn set_plugin_enabled(&self, name: &str, on: bool) -> Result<()> {
        let n = sqlx::query("UPDATE plugins SET enabled = $2 WHERE name = $1").bind(name).bind(on).execute(&self.pool).await?.rows_affected();
        if n == 0 { Err(StoreError::NotFound) } else { self.plugins_changed().await }
    }
    pub async fn remove_plugin(&self, name: &str) -> Result<()> {
        let n = sqlx::query("DELETE FROM plugins WHERE name = $1").bind(name).execute(&self.pool).await?.rows_affected();
        if n == 0 { Err(StoreError::NotFound) } else { self.plugins_changed().await }
    }
    async fn plugins_changed(&self) -> Result<()> {
        sqlx::query("SELECT pg_notify($1, 'plugins')").bind(NOTIFY).execute(&self.pool).await?;
        Ok(())
    }
    pub async fn plugin_state(&self, plugin: &str) -> Result<serde_json::Map<String, Value>> {
        let rows = sqlx::query("SELECT key,value FROM plugin_data WHERE plugin = $1").bind(plugin).fetch_all(&self.pool).await?;
        rows.iter().map(|r| Ok((r.try_get("key")?, r.try_get("value")?))).collect()
    }
    pub async fn set_plugin_state(&self, plugin: &str, key: &str, value: Option<&Value>) -> Result<()> {
        match value {
            Some(v) => sqlx::query("INSERT INTO plugin_data (plugin,key,value) VALUES ($1,$2,$3) ON CONFLICT (plugin,key) DO UPDATE SET value = EXCLUDED.value").bind(plugin).bind(key).bind(v).execute(&self.pool).await?,
            None => sqlx::query("DELETE FROM plugin_data WHERE plugin = $1 AND key = $2").bind(plugin).bind(key).execute(&self.pool).await?,
        };
        Ok(())
    }

    async fn channel_with_webhooks(&self, channel: ChannelId, a: &Actor) -> Result<ChannelInfo> {
        let ch = self.channel_for(channel, a).await?;
        if !policy::allowed(&ch, a.role, ch.role_of(&a.addr), policy::Action::ChangeSettings) || ch.hub != self.server {
            return Err(StoreError::Forbidden("only channel administrators can manage webhooks"));
        }
        Ok(ch)
    }
    /// The id is the hash of the secret, so it can be shown without giving the secret away.
    pub async fn webhooks(&self, channel: ChannelId, a: &Actor) -> Result<Vec<Value>> {
        self.channel_with_webhooks(channel, a).await?;
        Ok(sqlx::query_scalar("SELECT jsonb_build_object('id',encode(token_hash,'hex'),'name',name,'created_by',created_by,'created_at',created_at) FROM webhooks WHERE channel_id = $1 ORDER BY created_at").bind(channel.0).fetch_all(&self.pool).await?)
    }
    pub async fn remove_webhook(&self, channel: ChannelId, id: &str, a: &Actor) -> Result<()> {
        self.channel_with_webhooks(channel, a).await?;
        let n = sqlx::query("DELETE FROM webhooks WHERE channel_id = $1 AND encode(token_hash,'hex') = $2").bind(channel.0).bind(id).execute(&self.pool).await?.rows_affected();
        if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
    }
    pub async fn create_webhook(&self, channel: ChannelId, name: &str, a: &Actor) -> Result<String> {
        let ch = self.channel_with_webhooks(channel, a).await?;
        if ch.level.is_e2ee() {
            return Err(StoreError::invalid("webhooks cannot encrypt, so they only work in open channels"));
        }
        let token = new_token();
        let name = clean_name(name).ok_or_else(|| StoreError::invalid("a webhook needs a name"))?;
        sqlx::query("INSERT INTO webhooks (token_hash,channel_id,name,created_by) VALUES ($1,$2,$3,$4)").bind(token_hash(&token)).bind(channel.0).bind(name).bind(a.addr.to_string()).execute(&self.pool).await?;
        Ok(token)
    }
    /// Posts as the integration itself, so nobody can mistake it for a person.
    pub async fn post_as_integration(&self, channel: ChannelId, name: &str, body: &str) -> Result<Event> {
        self.post(channel, self.system()?, Some(name), body).await
    }
    pub async fn webhook(&self, token: &str) -> Result<(ChannelId, String)> {
        let r = sqlx::query("SELECT channel_id,name FROM webhooks WHERE token_hash = $1").bind(token_hash(token)).fetch_optional(&self.pool).await?.ok_or(StoreError::NotFound)?;
        Ok((ChannelId(r.try_get("channel_id")?), r.try_get("name")?))
    }

    /// `messages`: what the server has found out about the messages in the report.
    pub async fn add_report(&self, by: &UserAddr, r: &Report, messages: &[Reported]) -> Result<()> {
        if r.reason.trim().is_empty() || r.reason.len() > 2000 || r.excerpt.as_ref().is_some_and(|e| e.len() > MAX_BODY_BYTES) {
            return Err(StoreError::invalid("a report needs a short reason"));
        }
        // For messages, the server knows who wrote them, whatever the report says.
        let writer: Option<String> = match (r.channel, r.event) {
            (Some(c), Some(e)) => sqlx::query_scalar("SELECT sender FROM events WHERE channel_id = $1 AND id = $2").bind(c.0).bind(e.0).fetch_optional(&self.pool).await?,
            _ => None,
        };
        let accused = writer.or_else(|| r.accused.as_ref().map(UserAddr::to_string)).unwrap_or_default();
        sqlx::query("INSERT INTO reports (id,channel_id,event_id,reporter,reason,excerpt,accused,messages) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)").bind(Uuid::now_v7()).bind(r.channel.map(|c| c.0)).bind(r.event.map(|e| e.0)).bind(by.to_string()).bind(&r.reason).bind(&r.excerpt).bind(accused).bind(Json(messages)).execute(&self.pool).await?;
        Ok(())
    }
    /// One event, for checking a report.
    pub async fn event(&self, channel: ChannelId, id: EventId) -> Result<Event> {
        crate::channels::event_row(&sqlx::query("SELECT * FROM events WHERE channel_id = $1 AND id = $2").bind(channel.0).bind(id.0).fetch_optional(&self.pool).await?.ok_or(StoreError::NotFound)?)
    }
    pub async fn open_reports(&self) -> Result<Vec<ReportRow>> {
        sqlx::query("SELECT * FROM reports WHERE resolved_at IS NULL ORDER BY created_at").fetch_all(&self.pool).await?.iter().map(|r| Ok(ReportRow {
            id: r.try_get("id")?, reporter: r.try_get("reporter")?, channel: r.try_get::<Option<Uuid>, _>("channel_id")?.map(ChannelId), event: r.try_get::<Option<Uuid>, _>("event_id")?.map(EventId), accused: r.try_get("accused")?,
            reason: r.try_get("reason")?, excerpt: r.try_get("excerpt")?, messages: r.try_get::<Json<Vec<Reported>>, _>("messages")?.0, created_at: r.try_get("created_at")?,
        })).collect()
    }
    pub async fn resolve_report(&self, id: Uuid) -> Result<()> {
        let n = sqlx::query("UPDATE reports SET resolved_at = now(), excerpt = NULL, messages = '[]' WHERE id = $1 AND resolved_at IS NULL").bind(id).execute(&self.pool).await?.rows_affected();
        if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
    }
}

fn audit_row(r: &sqlx::postgres::PgRow) -> Result<AuditEntry> {
    Ok(AuditEntry { id: r.try_get("id")?, at: r.try_get("at")?, actor: r.try_get("actor")?, action: r.try_get("action")?, target: r.try_get("target")?, detail: r.try_get("detail")? })
}
