//! Complete servers for tests: real database, real HTTP.

use crate::{App, Shared, router};
use relay_proto::*;
use relay_store::{Config, Limits, Rate, testing::{TEST_KEY, TestDb, open_rules}};
use std::net::SocketAddr;

pub struct TestServer {
    pub url: String,
    pub app: Shared,
    db: Option<TestDb>,
    task: tokio::task::JoinHandle<()>,
}

/// Tests are much faster than people.
pub fn no_limits() -> Limits {
    let r = Rate { burst: 1e6, per_minute: 1e6 };
    Limits { send: r, create: r, add: r, search: r, group: r, upload: r, group_mb: 1e6 }
}
/// A server as people get it, with the real limits and defaults.
pub fn as_delivered(c: &mut Config) {
    (c.limits, c.rules) = (Limits::default(), relay_store::Rules { open: true, ..Default::default() });
}

impl TestServer {
    pub async fn start(name: &str) -> Self {
        Self::with(name, |_| {}).await
    }
    pub async fn with(name: &str, change: impl FnOnce(&mut Config)) -> Self {
        let db = TestDb::new(name).await;
        let mut key = TEST_KEY;
        key[..name.len().min(8)].copy_from_slice(&name.as_bytes()[..name.len().min(8)]);
        let mut cfg = Config {
            server: name.into(), display_name: "Test".into(), database_url: db.url.clone(), master_key: relay_crypto::Key::from_slice(&key).unwrap(),
            listen: String::new(), data_dir: std::env::temp_dir().join(format!("relay-test-{}", DeviceId::new())), profile: CryptoProfile::default(),
            registration: Registration::Member, mail: None, max_upload: 20 * 1024 * 1024, imprint_url: None, privacy_url: None, trust_proxy: false, audit_days: 365, requests_per_minute: 1e6, sign_ups_per_hour: 120.0,
            limits: no_limits(), rules: open_rules(),
        };
        change(&mut cfg);
        let listener = tokio::net::TcpListener::bind(if cfg.listen.is_empty() { "127.0.0.1:0" } else { &cfg.listen }).await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = App::start(cfg).await.unwrap();
        let service = router(app.clone()).into_make_service_with_connect_info::<SocketAddr>();
        let task = tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
        Self { url, app, db: Some(db), task }
    }
    /// Connects two servers the way their administrators would.
    pub async fn connect(&self, other: &Self) {
        self.app.store.add_peer(&other.app.cfg.server, &other.url, &other.app.fed_public).await.unwrap();
        other.app.store.add_peer(&self.app.cfg.server, &self.url, &self.app.fed_public).await.unwrap();
    }
    /// Stops answering and lets go of the database.
    pub async fn pause(&self) {
        let _ = self.app.stopping.send(true);
        self.task.abort();
        self.app.store.pool.close().await;
        if let Some(db) = &self.db {
            db.store.pool.close().await;
        }
    }
    /// Stops, brings back a backup and starts again at the same address.
    pub async fn restore(self, file: &std::path::Path) -> Self {
        self.restart(Some(file)).await
    }
    /// Stops and starts again at the same address, with the same data or with that of a backup.
    pub async fn restart(mut self, backup: Option<&std::path::Path>) -> Self {
        self.pause().await;
        let _ = (&mut self.task).await;
        let cfg = self.app.cfg.clone();
        if let Some(file) = backup {
            let f = tokio::fs::File::open(file).await.unwrap();
            relay_store::backup::restore(&cfg.database_url, &cfg.master_key, &cfg.server, &cfg.data_dir, true, f).await.unwrap();
        }
        let listener = tokio::net::TcpListener::bind(self.url.trim_start_matches("http://")).await.unwrap();
        self.app = App::start(cfg).await.unwrap();
        let service = router(self.app.clone()).into_make_service_with_connect_info::<SocketAddr>();
        self.task = tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
        self
    }
    pub async fn stop(mut self) {
        let _ = self.app.stopping.send(true);
        self.task.abort();
        let _ = tokio::fs::remove_dir_all(&self.app.cfg.data_dir).await;
        self.app.store.pool.close().await;
        if let Some(db) = self.db.take() {
            db.close().await;
        }
    }
}

/// A mail server on this computer that keeps what it gets.
pub struct Mailbox {
    pub url: String,
    letters: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}
impl Mailbox {
    pub async fn open() -> Self {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("smtp://{}", l.local_addr().unwrap());
        let letters = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let all = letters.clone();
        let task = tokio::spawn(async move {
            while let Ok((s, _)) = l.accept().await {
                let all = all.clone();
                tokio::spawn(async move {
                    let (r, mut w) = s.into_split();
                    let mut lines = BufReader::new(r).lines();
                    let (mut data, mut text) = (false, String::new());
                    let _ = w.write_all(b"220 test\r\n").await;
                    while let Ok(Some(line)) = lines.next_line().await {
                        if data {
                            if line == "." {
                                data = false;
                                all.lock().unwrap().push(std::mem::take(&mut text));
                                let _ = w.write_all(b"250 ok\r\n").await;
                            } else {
                                text += &(line + "\n");
                            }
                            continue;
                        }
                        let answer: &[u8] = match line.split([' ', ':']).next().unwrap_or("").to_uppercase().as_str() {
                            "DATA" => { data = true; b"354 go\r\n" }
                            "QUIT" => b"221 bye\r\n",
                            "RCPT" => { text += &(line + "\n"); b"250 ok\r\n" }
                            _ => b"250 ok\r\n",
                        };
                        let _ = w.write_all(answer).await;
                    }
                });
            }
        });
        Self { url, letters, task }
    }
    pub fn settings(&self) -> Option<relay_store::Mail> {
        Some(relay_store::Mail { url: self.url.clone(), from: "Relay <relay@a.test>".into() })
    }
    pub fn all(&self) -> Vec<String> {
        self.letters.lock().unwrap().clone()
    }
    /// All letters apart from those about changes to an account.
    pub fn others(&self) -> Vec<String> {
        self.all().into_iter().filter(|l| !["Security of your account", "Sicherheit Ihres Kontos"].iter().any(|s| l.contains(s))).collect()
    }
    /// Waits until there are `n` letters, without those about changes, and returns the last one.
    pub async fn letter(&self, n: usize) -> String {
        for _ in 0..200 {
            if let Some(l) = self.others().into_iter().nth(n - 1) { return l; }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("letter {n} never came");
    }
    /// The code in a letter: the line that consists only of it.
    pub fn code(letter: &str) -> String {
        letter.lines().map(str::trim).find(|l| l.len() == 11 && l.as_bytes()[5] == b'-').expect("a code").into()
    }
}
impl Drop for Mailbox {
    fn drop(&mut self) {
        self.task.abort();
    }
}
