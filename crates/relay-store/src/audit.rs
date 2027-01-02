//! The audit log. Every entry is linked to the one before it, with a key that is not in the database:
//! whoever can only change the database cannot change, remove or add an entry without it showing.
//!
//! What the links cannot show is that the newest entries are missing. So the server writes down the
//! last entry outside the database, in a file and once a day in its own log.

use crate::*;
use chrono::{DateTime, Utc};
use relay_proto::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::{fmt, path::Path, str::FromStr};

/// An entry and its link: written down elsewhere, it proves everything up to this entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditHead {
    pub id: i64,
    pub hash: Vec<u8>,
}
impl fmt::Display for AuditHead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:", self.id)?;
        self.hash.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}
impl FromStr for AuditHead {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let bad = || "this looks like 123:4f2a…, as printed by: relay-admin audit head".to_owned();
        let (id, hash) = s.trim().split_once(':').filter(|(_, h)| h.len() == 64 && h.is_ascii()).ok_or_else(bad)?;
        let hash = (0..32).map(|i| u8::from_str_radix(&hash[2 * i..2 * i + 2], 16).map_err(|_| bad())).collect::<Result<_, _>>()?;
        Ok(Self { id: id.parse().map_err(|_| bad())?, hash })
    }
}
/// Where the server writes down the last entry.
pub const HEAD_FILE: &str = "audit-head";
pub async fn read_head(data_dir: &Path) -> std::io::Result<Option<AuditHead>> {
    match tokio::fs::read_to_string(data_dir.join(HEAD_FILE)).await {
        Ok(s) => s.parse().map(Some).map_err(std::io::Error::other),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
pub async fn write_head(data_dir: &Path, h: &AuditHead) -> std::io::Result<()> {
    // Never half a line, also if the computer stops right now.
    let new = data_dir.join(format!("{HEAD_FILE}.new"));
    tokio::fs::write(&new, format!("{h}\n")).await?;
    tokio::fs::rename(new, data_dir.join(HEAD_FILE)).await
}

impl Store {
    fn link(&self, prev: &[u8], e: &AuditEntry, keyed: bool) -> Vec<u8> {
        let body = json!([e.id, e.at.timestamp_micros(), e.actor, e.action, e.target, e.detail]).to_string();
        if keyed { self.mac("audit", &[prev, body.as_bytes()]) } else { Sha256::digest([prev, body.as_bytes()].concat()).to_vec() }
    }
    /// Proves that everything before this entry was removed because of its age.
    fn start_of(&self, id: i64) -> Value {
        json!({ "id": id, "proof": B64(self.mac("audit start", &[&id.to_be_bytes()])) })
    }
    async fn set_audit_start(&self, c: &mut sqlx::PgConnection) -> Result<()> {
        if let Some(id) = sqlx::query_scalar::<_, Option<i64>>("SELECT min(id) FROM audit").fetch_one(&mut *c).await?.filter(|i| *i > 1) {
            sqlx::query("INSERT INTO settings (key,value) VALUES ('audit_start',$1) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value").bind(self.start_of(id)).execute(c).await?;
        }
        Ok(())
    }

    pub async fn audit(&self, actor: &str, action: &str, target: &str, detail: Value) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(7236001)").execute(&mut *tx).await?;
        let last = sqlx::query("SELECT id, hash, keyed FROM audit ORDER BY id DESC LIMIT 1").fetch_optional(&mut *tx).await?;
        let (id, prev, keyed) = match last {
            Some(r) => (r.try_get::<i64, _>("id")? + 1, r.try_get::<Vec<u8>, _>("hash")?, r.try_get("keyed")?),
            None => (1, vec![], true),
        };
        // The first entry with a key vouches for what was there before it.
        if !keyed { self.set_audit_start(&mut tx).await?; }
        let at = DateTime::from_timestamp_micros(Utc::now().timestamp_micros()).unwrap_or_default();
        let e = AuditEntry { id, at, actor: actor.into(), action: action.into(), target: target.into(), detail };
        sqlx::query("INSERT INTO audit (id,at,actor,action,target,detail,hash,keyed) VALUES ($1,$2,$3,$4,$5,$6,$7,true)")
            .bind(id).bind(at).bind(&e.actor).bind(&e.action).bind(&e.target).bind(&e.detail).bind(self.link(&prev, &e, true)).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    /// Newest first; `before` continues an earlier page.
    pub async fn audit_log(&self, before: Option<i64>, limit: i64) -> Result<Vec<AuditEntry>> {
        sqlx::query("SELECT * FROM audit WHERE $1::bigint IS NULL OR id < $1 ORDER BY id DESC LIMIT $2").bind(before).bind(limit).fetch_all(&self.pool).await?.iter().map(audit_row).collect()
    }
    pub async fn audit_head(&self) -> Result<Option<AuditHead>> {
        sqlx::query("SELECT id, hash FROM audit WHERE keyed ORDER BY id DESC LIMIT 1").fetch_optional(&self.pool).await?.map(|r| Ok::<_, StoreError>(AuditHead { id: r.try_get("id")?, hash: r.try_get("hash")? })).transpose()
    }
    /// Whether an entry that was written down elsewhere is still there. Entries go away when they are
    /// too old, but never the last one.
    pub async fn audit_has(&self, h: &AuditHead) -> Result<bool> {
        let (first, last): (Option<i64>, Option<i64>) = sqlx::query_as("SELECT min(id), max(id) FROM audit").fetch_one(&self.pool).await?;
        let (Some(first), Some(last)) = (first, last) else { return Ok(false) };
        if h.id < first { return Ok(true); }
        Ok(h.id <= last && sqlx::query_scalar::<_, Vec<u8>>("SELECT hash FROM audit WHERE id = $1 AND keyed").bind(h.id).fetch_optional(&self.pool).await?.as_ref() == Some(&h.hash))
    }
    /// Checks all links. Returns the first entry that does not fit. `head`: the last entry as it was
    /// written down elsewhere.
    pub async fn verify_audit(&self, head: Option<&AuditHead>) -> Result<Result<i64, i64>> {
        let rows = sqlx::query("SELECT * FROM audit ORDER BY id").fetch_all(&self.pool).await?;
        let mut prev: Option<(i64, Vec<u8>, bool)> = None;
        for r in &rows {
            let e = audit_row(r)?;
            let (hash, keyed): (Vec<u8>, bool) = (r.try_get("hash")?, r.try_get("keyed")?);
            let fits = match &prev {
                // Without a key, everybody could write entries. So there is no way back.
                Some((id, h, k)) => e.id == id + 1 && (keyed || !k) && self.link(h, &e, keyed) == hash,
                None => e.id != 1 || self.link(&[], &e, keyed) == hash,
            };
            if !fits { return Ok(Err(e.id)); }
            prev = Some((e.id, hash, keyed));
        }
        let (Some(first), Some((last, _, keyed))) = (rows.first().map(|r| r.try_get::<i64, _>("id")).transpose()?, prev) else { return Ok(head.map_or(Ok(0), |h| Err(h.id))) };
        if keyed && first > 1 && self.setting::<Value>("audit_start").await? != Some(self.start_of(first)) { return Ok(Err(first)); }
        if let Some(h) = head {
            if !keyed { return Ok(Err(last)); }
            if !self.audit_has(h).await? { return Ok(Err(h.id)); }
        }
        Ok(Ok(rows.len() as i64))
    }
    /// Removes entries that are too old, but never the last one: numbers must go on from there.
    pub(crate) async fn prune_audit(&self, c: &mut sqlx::PgConnection, days: i32) -> Result<u64> {
        sqlx::query("SET LOCAL relay.audit_retention = 'on'").execute(&mut *c).await?;
        let n = sqlx::query("DELETE FROM audit WHERE at < now() - make_interval(days => $1) AND id < (SELECT max(id) FROM audit)").bind(days).execute(&mut *c).await?.rows_affected();
        if n > 0 { self.set_audit_start(c).await?; }
        Ok(n)
    }
}
