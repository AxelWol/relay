//! The Relay chat server.

pub mod admin;
pub mod auth;
pub mod blobs;
mod card_talk;
mod cards;
pub mod error;
pub mod federation;
pub mod jobs;
pub mod limit;
pub mod mail;
mod groups;
pub mod manual;
pub mod plugins;
pub mod routes;
pub mod sync;
#[cfg(feature = "testing")]
pub mod testing;
mod texts;
mod welcome;

use relay_federation::{Client, ServerKey};
use relay_proto::*;
use relay_store::{Config, Store};
use std::{collections::{HashMap, HashSet}, sync::{Arc, Mutex}, time::Instant};
use tokio::sync::{broadcast, watch};

pub use routes::router;

/// Something is different now. Says as exactly as possible for whom, because every client that
/// wakes up asks the database.
#[derive(Debug, Clone)]
pub enum Change {
    /// Something new in a channel.
    News(ChannelId),
    /// Settings or members of a channel changed. The people are the members from now on: some of
    /// them may not know the channel yet.
    Access(ChannelId, Arc<HashSet<UserAddr>>),
    /// Somebody is typing in a channel.
    Typing(ChannelId, UserAddr),
    /// Something that only this person sees, on all their devices.
    Person(UserAddr),
    /// The session with this hash, in hexadecimal digits, is over.
    SignedOut(String),
    All,
}
impl Change {
    /// `channels` are those the person was in when they last looked.
    pub fn concerns(&self, person: &UserAddr, channels: &HashSet<ChannelId>) -> bool {
        match self {
            Self::News(c) | Self::Typing(c, _) => channels.contains(c),
            Self::Access(c, now) => channels.contains(c) || now.contains(person),
            Self::Person(p) => p == person,
            // Not the person, only one of their devices.
            Self::SignedOut(_) => false,
            Self::All => true,
        }
    }
}

pub struct App {
    pub cfg: Config,
    pub store: Store,
    pub changes: broadcast::Sender<Change>,
    pub typing: Mutex<HashMap<(ChannelId, UserAddr), Instant>>,
    pub limits: limit::Limits,
    pub fed: Client,
    pub fed_public: Vec<u8>,
    /// On which day the last entry of the audit log was written to the server's log.
    pub head_told: Mutex<Option<chrono::NaiveDate>>,
    pub plugins: plugins::Plugins,
    pub mail: Option<mail::Mailer>,
    pub stopping: watch::Sender<bool>,
}
pub type Shared = Arc<App>;

impl App {
    pub async fn start(cfg: Config) -> Result<Shared, Box<dyn std::error::Error + Send + Sync>> {
        let mut store = Store::connect(&cfg.database_url, &cfg.master_key, &cfg.server).await?;
        store.rules = cfg.rules;
        cfg.check_profile(&store).await?;
        tokio::fs::create_dir_all(cfg.data_dir.join("files")).await?;
        let key = ServerKey::derive(&cfg.master_key);
        let app = Arc::new(Self {
            fed_public: key.public(),
            head_told: Mutex::default(),
            fed: Client::new(key, &cfg.server),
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

    pub fn info(&self) -> ServerInfo {
        let e = self.effective();
        ServerInfo {
            server: self.cfg.server.clone(),
            display_name: e.display_name.unwrap_or_default(),
            protocol: PROTOCOL_VERSION,
            crypto_profile: self.cfg.profile,
            federation_key: self.fed_public.clone().into(),
            open_registration: self.registration() != Registration::Invite,
            starts_as_newcomer: self.registration() == Registration::Newcomer,
            email_notices: self.email_notices(),
            email_reset: self.email_reset(),
            welcome_bot: e.welcome_bot == Some(true),
            cards: e.cards == Some(true),
            teams_by_admins: e.teams_by_admins == Some(true),
            channels_by_admins: e.channels_by_admins == Some(true),
            retention_days: e.retention_days,
            colors: e.brand_color.as_deref().and_then(Colors::from),
            logo: self.store.logo().map(|l| l.hash.clone()),
            max_upload_bytes: self.max_upload(),
            imprint_url: e.imprint_url,
            privacy_url: e.privacy_url,
            org_recovery: self.store.org_recovery(),
        }
    }
}
