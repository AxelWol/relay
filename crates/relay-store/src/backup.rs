//! One encrypted file with everything: database and attachments.
//!
//! The file is a stream of records, cut into chunks and sealed with a key derived from the master
//! key. Missing, swapped, altered or cut-off parts are detected. The master key is not in it, so
//! keep that one in another place: without it, a backup is worthless, and that is the point.

use crate::*;
use futures_util::StreamExt;
use relay_crypto::{attachment::{CHUNK, FileCipher, SEALED_CHUNK}, random_array};
use relay_proto::BlobId;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use std::path::{Path, PathBuf};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const MAGIC: &[u8; 8] = b"RELAYBK1";
/// Every table, each after those it refers to. A test compares this with the database.
pub const TABLES: &[&str] = &[
    "settings", "users", "cards", "credentials", "teams", "groups", "invites", "devices", "sessions", "key_packages", "team_members", "channels", "channel_members", "events", "blobs", "blob_trash", "vault", "peers", "peer_cursors", "plugins",
    "plugin_data", "webhooks", "reports", "audit", "email_codes", "retired_keys", "retired_credentials", "retired_vault", "group_members", "team_groups", "channel_groups", "avatars", "profile_news", "deleted_channels",
    "blocks", "requests", "first_contacts", "invited", "sign_in_tries", "security_notes", "codes_sent",
    "sent_elsewhere", "peer_requests",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Record {
    Start { server: String, at: chrono::DateTime<chrono::Utc>, schema: i64, version: String },
    /// Followed by rows in the text format of `COPY`.
    Table { name: String, columns: Vec<String> },
    /// Followed by the content of an attachment.
    File { id: BlobId },
    End { rows: u64, files: u64 },
}
/// What a backup contains.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub server: String,
    pub at: chrono::DateTime<chrono::Utc>,
    pub version: String,
    pub rows: u64,
    pub files: u64,
    pub bytes: u64,
    /// Attachments the database knows but the disk does not have.
    #[serde(default)]
    pub missing_files: u64,
}
/// Marks a database that came out of a backup, so that devices notice they are ahead of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Restored {
    pub id: String,
    pub backup_from: chrono::DateTime<chrono::Utc>,
    pub at: chrono::DateTime<chrono::Utc>,
}

/// Where the content of an attachment lies.
pub fn blob_path(data_dir: &Path, id: BlobId) -> PathBuf {
    let s = id.0.simple().to_string();
    // The end of the id is random, the start is the time; use the end to spread the files.
    data_dir.join("files").join(&s[30..]).join(s)
}

fn cipher(master: &Key, id: &[u8; 16]) -> FileCipher {
    let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
    FileCipher::new(&master.derive(&format!("relay backup v1 {hex}")))
}
fn damaged() -> StoreError {
    StoreError::Corrupt("this backup is damaged, incomplete, or belongs to another master key".into())
}

struct Writer<W> {
    to: W,
    cipher: FileCipher,
    index: u64,
    buf: Vec<u8>,
    bytes: u64,
}
impl<W: AsyncWrite + Unpin> Writer<W> {
    async fn new(mut to: W, master: &Key) -> Result<Self> {
        let id = random_array::<16>();
        to.write_all(MAGIC).await?;
        to.write_all(&id).await?;
        Ok(Self { to, cipher: cipher(master, &id), index: 0, buf: Vec::with_capacity(2 * CHUNK), bytes: 24 })
    }
    async fn chunk(&mut self, n: usize, last: bool) -> Result<()> {
        let sealed = self.cipher.seal_chunk(self.index, last, &self.buf[..n]);
        self.to.write_all(&sealed).await?;
        self.buf.drain(..n);
        (self.index, self.bytes) = (self.index + 1, self.bytes + sealed.len() as u64);
        Ok(())
    }
    async fn put(&mut self, mut b: &[u8]) -> Result<()> {
        while !b.is_empty() {
            let n = b.len().min(2 * CHUNK - self.buf.len());
            self.buf.extend_from_slice(&b[..n]);
            b = &b[n..];
            // One byte stays for the last chunk, which must not be empty.
            while self.buf.len() > CHUNK {
                self.chunk(CHUNK, false).await?;
            }
        }
        Ok(())
    }
    async fn block(&mut self, b: &[u8]) -> Result<()> {
        for part in b.chunks(CHUNK) {
            self.put(&(part.len() as u32).to_be_bytes()).await?;
            self.put(part).await?;
        }
        Ok(())
    }
    /// An empty block ends the data of a record.
    async fn end_data(&mut self) -> Result<()> {
        self.put(&[0; 4]).await
    }
    async fn record(&mut self, r: &Record) -> Result<()> {
        self.block(&serde_json::to_vec(r)?).await
    }
    async fn finish(mut self) -> Result<u64> {
        self.chunk(self.buf.len(), true).await?;
        self.to.shutdown().await?;
        Ok(self.bytes)
    }
}

struct Reader<R> {
    from: R,
    cipher: FileCipher,
    index: u64,
    /// The next sealed chunk; read ahead, because the last one is marked.
    next: Vec<u8>,
    open: Vec<u8>,
    at: usize,
    bytes: u64,
}
async fn fill(from: &mut (impl AsyncRead + Unpin)) -> Result<Vec<u8>> {
    let mut b = Vec::with_capacity(SEALED_CHUNK);
    from.take(SEALED_CHUNK as u64).read_to_end(&mut b).await?;
    Ok(b)
}
impl<R: AsyncRead + Unpin> Reader<R> {
    async fn new(mut from: R, master: &Key) -> Result<Self> {
        let mut head = [0; 24];
        from.read_exact(&mut head).await.map_err(|_| damaged())?;
        let (magic, id) = head.split_at(8);
        if magic != MAGIC {
            return Err(StoreError::invalid("this file is not a backup made by relay-admin"));
        }
        let next = fill(&mut from).await?;
        Ok(Self { from, cipher: cipher(master, id.try_into().map_err(|_| damaged())?), index: 0, next, open: vec![], at: 0, bytes: 24 })
    }
    async fn take(&mut self, mut n: usize) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(n);
        while n > 0 {
            if self.at == self.open.len() {
                if self.next.is_empty() {
                    return Err(damaged());
                }
                let after = fill(&mut self.from).await?;
                self.open = self.cipher.open_chunk(self.index, after.is_empty(), &self.next).map_err(|_| damaged())?;
                (self.index, self.bytes, self.at) = (self.index + 1, self.bytes + self.next.len() as u64, 0);
                self.next = after;
                continue;
            }
            let k = n.min(self.open.len() - self.at);
            out.extend_from_slice(&self.open[self.at..self.at + k]);
            (self.at, n) = (self.at + k, n - k);
        }
        Ok(out)
    }
    /// The next block of data; empty at the end of a record.
    async fn block(&mut self) -> Result<Vec<u8>> {
        let n = u32::from_be_bytes(self.take(4).await?.try_into().map_err(|_| damaged())?) as usize;
        if n > CHUNK { Err(damaged()) } else { self.take(n).await }
    }
    async fn record(&mut self) -> Result<Record> {
        Ok(serde_json::from_slice(&self.block().await?)?)
    }
    async fn skip(&mut self) -> Result<u64> {
        let mut lines = 0;
        loop {
            let b = self.block().await?;
            if b.is_empty() {
                return Ok(lines);
            }
            lines += b.iter().filter(|c| **c == b'\n').count() as u64;
        }
    }
    fn at_end(&self) -> bool {
        self.next.is_empty() && self.at == self.open.len()
    }
    async fn start(&mut self) -> Result<(String, chrono::DateTime<chrono::Utc>, i64, String)> {
        match self.record().await? {
            Record::Start { server, at, schema, version } => Ok((server, at, schema, version)),
            _ => Err(damaged()),
        }
    }
}

fn quoted(names: &[String]) -> String {
    names.iter().map(|c| format!("\"{}\"", c.replace('"', "\"\""))).collect::<Vec<_>>().join(",")
}

impl Store {
    /// Writes everything as it is at this moment. People can go on working meanwhile.
    pub async fn backup(&self, master: &Key, data_dir: &Path, to: impl AsyncWrite + Unpin) -> Result<Summary> {
        let mut w = Writer::new(to, master).await?;
        let mut tx = self.pool.begin().await?;
        sqlx::raw_sql("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY; SET LOCAL datestyle = 'ISO, YMD'").execute(&mut *tx).await?;
        let schema: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations").fetch_one(&mut *tx).await?;
        let at: chrono::DateTime<chrono::Utc> = sqlx::query_scalar("SELECT now()").fetch_one(&mut *tx).await?;
        w.record(&Record::Start { server: self.server.clone(), at, schema, version: env!("CARGO_PKG_VERSION").into() }).await?;
        let mut rows = 0;
        for t in TABLES {
            let columns: Vec<String> = sqlx::query_scalar("SELECT column_name::text FROM information_schema.columns WHERE table_schema = 'public' AND table_name = $1 AND is_generated = 'NEVER' ORDER BY ordinal_position").bind(*t).fetch_all(&mut *tx).await?;
            w.record(&Record::Table { name: (*t).into(), columns: columns.clone() }).await?;
            let mut data = tx.copy_out_raw(&format!("COPY \"{t}\" ({}) TO STDOUT", quoted(&columns))).await?;
            while let Some(b) = data.next().await {
                let b = b?;
                rows += b.iter().filter(|c| **c == b'\n').count() as u64;
                w.block(&b).await?;
            }
            w.end_data().await?;
        }
        let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM blobs ORDER BY id").fetch_all(&mut *tx).await?;
        tx.commit().await?;
        let (mut files, mut missing) = (0, 0);
        let mut buf = vec![0; CHUNK];
        for id in ids.into_iter().map(BlobId) {
            let mut f = match tokio::fs::File::open(blob_path(data_dir, id)).await {
                Ok(f) => f,
                // Deleted a moment ago, or lost before.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => { missing += 1; continue; }
                Err(e) => return Err(e.into()),
            };
            w.record(&Record::File { id }).await?;
            loop {
                let n = f.read(&mut buf).await?;
                if n == 0 { break; }
                w.block(&buf[..n]).await?;
            }
            w.end_data().await?;
            files += 1;
        }
        w.record(&Record::End { rows, files }).await?;
        Ok(Summary { server: self.server.clone(), at, version: env!("CARGO_PKG_VERSION").into(), rows, files, bytes: w.finish().await?, missing_files: missing })
    }
}

/// Reads a backup completely and checks every byte, without changing anything.
pub async fn verify(master: &Key, from: impl AsyncRead + Unpin) -> Result<Summary> {
    let mut r = Reader::new(from, master).await?;
    let (server, at, _, version) = r.start().await?;
    let (mut rows, mut files) = (0, 0);
    loop {
        match r.record().await? {
            Record::Table { .. } => rows += r.skip().await?,
            Record::File { .. } => { r.skip().await?; files += 1; }
            Record::End { rows: a, files: b } if a == rows && b == files && r.at_end() => return Ok(Summary { server, at, version, rows, files, bytes: r.bytes, missing_files: 0 }),
            _ => return Err(damaged()),
        }
    }
}

/// Fills an empty database and an empty folder. With `replace`, what is there is thrown away
/// first. The server must not run meanwhile.
pub async fn restore(url: &str, master: &Key, server: &str, data_dir: &Path, replace: bool, from: impl AsyncRead + Unpin) -> Result<Summary> {
    let mut r = Reader::new(from, master).await?;
    let (of, at, schema, version) = r.start().await?;
    if of != server {
        return Err(StoreError::invalid(format!("this backup is from {of}, but this server is called {server}; accounts and keys belong to the name")));
    }
    if schema > MIGRATIONS.iter().map(|m| m.version).max().unwrap_or(0) {
        return Err(StoreError::invalid(format!("this backup was made by Relay {version}, which is newer; update first")));
    }
    let mut db = PgConnection::connect(url).await?;
    // A server that was stopped a moment ago may still be saying goodbye.
    let mut tries = 0;
    while sqlx::query_scalar::<_, i64>("SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND pid <> pg_backend_pid() AND backend_type = 'client backend'").fetch_one(&mut db).await? > 0 {
        if tries == 10 {
            return Err(StoreError::Conflict("the database is in use; stop the server first".into()));
        }
        tries += 1;
        sqlx::query("SELECT pg_sleep(0.2)").execute(&mut db).await?;
    }
    empty(&mut db, replace).await?;
    db.close().await?;
    // The tables as they were when the backup was made; newer steps follow after loading.
    let pool = PgPoolOptions::new().max_connections(1).connect(url).await?;
    MIGRATIONS.run_to(schema, &pool).await.map_err(|e| StoreError::Db(e.into()))?;
    pool.close().await;

    let mut db = PgConnection::connect(url).await?;
    let mut tx = db.begin().await?;
    sqlx::raw_sql("SET LOCAL datestyle = 'ISO, YMD'").execute(&mut *tx).await?;
    let (mut rows, mut files) = (0, 0);
    let dir = data_dir.join("files");
    let old = data_dir.join("files.before-restore");
    if tokio::fs::try_exists(&dir).await? {
        // The volume of a container cannot be renamed, but what is in it can.
        let _ = tokio::fs::remove_dir_all(&old).await;
        tokio::fs::rename(&dir, &old).await?;
    }
    let load = async {
        loop {
            match r.record().await? {
                Record::Table { name, columns } => {
                    if !TABLES.contains(&name.as_str()) {
                        return Err(damaged());
                    }
                    let mut c = tx.copy_in_raw(&format!("COPY \"{name}\" ({}) FROM STDIN", quoted(&columns))).await?;
                    loop {
                        match r.block().await {
                            Ok(b) if b.is_empty() => break,
                            Ok(b) => { c.send(b).await?; }
                            Err(e) => { c.abort("damaged backup").await?; return Err(e); }
                        }
                    }
                    rows += c.finish().await?;
                }
                Record::File { id } => {
                    let p = blob_path(data_dir, id);
                    if let Some(d) = p.parent() {
                        tokio::fs::create_dir_all(d).await?;
                    }
                    let mut f = tokio::fs::File::create(p).await?;
                    loop {
                        let b = r.block().await?;
                        if b.is_empty() { break; }
                        f.write_all(&b).await?;
                    }
                    f.sync_all().await?;
                    files += 1;
                }
                Record::End { files: n, .. } if n == files && r.at_end() => return Ok(()),
                _ => return Err(damaged()),
            }
        }
    };
    if let Err(e) = load.await {
        // Back to what was there. The database forgets the transaction on its own.
        let _ = tokio::fs::remove_dir_all(&dir).await;
        let _ = tokio::fs::rename(&old, &dir).await;
        return Err(e);
    }
    tx.commit().await?;
    db.close().await?;

    // It belongs to what was there before. The server writes it down anew.
    let _ = tokio::fs::remove_file(data_dir.join(crate::audit::HEAD_FILE)).await;
    let s = Store::connect(url, master, server).await?;
    let mark = Restored { id: Uuid::new_v4().simple().to_string(), backup_from: at, at: chrono::Utc::now() };
    s.set_setting("restored", Some(&mark)).await?;
    // Devices know keys from after the backup. This tells them which ones are void.
    sqlx::query("UPDATE channels SET restored_epoch = epoch, version = version + 1 WHERE epoch IS NOT NULL").execute(&s.pool).await?;
    s.pool.close().await;
    let _ = tokio::fs::remove_dir_all(&old).await;
    Ok(Summary { server: of, at, version, rows, files, bytes: r.bytes, missing_files: 0 })
}

/// Makes room. Refuses to throw accounts away unless told to, and never touches a database that
/// contains something else.
async fn empty(db: &mut PgConnection, replace: bool) -> Result<()> {
    let have: Vec<String> = sqlx::query_scalar("SELECT table_name::text FROM information_schema.tables WHERE table_schema = 'public' AND table_type = 'BASE TABLE'").fetch_all(&mut *db).await?;
    if have.is_empty() {
        return Ok(());
    }
    if let Some(t) = have.iter().find(|t| *t != "_sqlx_migrations" && !TABLES.contains(&t.as_str())) {
        return Err(StoreError::Conflict(format!("the database contains the table '{t}', which is not from Relay; use an empty database")));
    }
    if !replace && have.iter().any(|t| t == "users") && sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM users)").fetch_one(&mut *db).await? {
        return Err(StoreError::Conflict("the database already contains accounts; use --replace to throw everything away that is stored now".into()));
    }
    sqlx::raw_sql(AssertSqlSafe("DROP SCHEMA public CASCADE; CREATE SCHEMA public")).execute(&mut *db).await?;
    Ok(())
}
