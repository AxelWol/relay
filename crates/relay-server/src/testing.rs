//! Complete servers for tests: real database, real HTTP.

use crate::{App, Shared, router};
use relay_proto::*;
use relay_store::{Config, testing::{TEST_KEY, TestDb}};
use std::net::SocketAddr;

pub struct TestServer {
    pub url: String,
    pub app: Shared,
    db: Option<TestDb>,
    task: tokio::task::JoinHandle<()>,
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
            open_registration: true, max_upload: 20 * 1024 * 1024, imprint_url: None, privacy_url: None, trust_proxy: false, audit_days: 365, requests_per_minute: 1e6, sign_ups_per_hour: 120.0,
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
