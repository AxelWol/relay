//! The Relay chat server.

pub mod admin;
pub mod auth;
pub mod blobs;
pub mod error;
pub mod federation;
pub mod jobs;
pub mod limit;
pub mod mail;
pub mod plugins;
pub mod routes;
pub mod sync;
#[cfg(feature = "testing")]
pub mod testing;

use relay_federation::{Client, Guard, ServerKey};
use relay_proto::*;
use relay_store::{Config, Store};
use std::{collections::HashMap, sync::{Arc, Mutex}, time::Instant};
use tokio::sync::{broadcast, watch};

pub use routes::router;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub channel: ChannelId,
    /// Settings or members changed, so people who are not members yet may be concerned too.
    pub access: bool,
}

pub struct App {
    pub cfg: Config,
    pub store: Store,
    pub changes: broadcast::Sender<Change>,
    pub typing: Mutex<HashMap<(ChannelId, UserAddr), Instant>>,
    pub limits: limit::Limits,
    pub fed: Client,
    pub guard: Guard,
    pub fed_public: Vec<u8>,
    pub plugins: plugins::Plugins,
    pub mail: Option<mail::Mailer>,
    pub stopping: watch::Sender<bool>,
}
pub type Shared = Arc<App>;

impl App {
    pub async fn start(cfg: Config) -> Result<Shared, Box<dyn std::error::Error + Send + Sync>> {
        let store = Store::connect(&cfg.database_url, &cfg.master_key, &cfg.server).await?;
        cfg.check_profile(&store).await?;
        tokio::fs::create_dir_all(cfg.data_dir.join("files")).await?;
        let key = ServerKey::derive(&cfg.master_key);
        let app = Arc::new(Self {
            fed_public: key.public(),
            fed: Client::new(key, &cfg.server),
            guard: Guard::default(),
            changes: broadcast::channel(1024).0,
            typing: Mutex::default(),
            limits: limit::Limits::default(),
            plugins: plugins::Plugins::default(),
            mail: mail::Mailer::new(&cfg)?,
            stopping: watch::channel(false).0,
            cfg,
            store,
        });
        app.plugins.reload(&app.store).await?;
        jobs::spawn(&app).await?;
        Ok(app)
    }

    pub async fn info(&self) -> error::Answer<ServerInfo> {
        let e = self.effective();
        Ok(ServerInfo {
            server: self.cfg.server.clone(),
            display_name: e.display_name.unwrap_or_default(),
            protocol: PROTOCOL_VERSION,
            crypto_profile: self.cfg.profile,
            federation_key: self.fed_public.clone().into(),
            open_registration: self.registration() != Registration::Invite,
            starts_as_newcomer: self.registration() == Registration::Newcomer,
            email_notices: self.email_notices(),
            email_reset: self.email_reset(),
            teams_by_admins: e.teams_by_admins == Some(true),
            channels_by_admins: e.channels_by_admins == Some(true),
            retention_days: e.retention_days,
            max_upload_bytes: self.max_upload(),
            imprint_url: e.imprint_url,
            privacy_url: e.privacy_url,
            org_recovery: self.store.setting("org_recovery").await?,
        })
    }
}
