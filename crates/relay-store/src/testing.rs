//! A fresh PostgreSQL database per test. Set `RELAY_TEST_DATABASE_URL` to use another server.

use crate::*;
use relay_crypto::random;
use relay_proto::*;

pub const TEST_KEY: [u8; 32] = [7; 32];

pub fn admin_url() -> String {
    std::env::var("RELAY_TEST_DATABASE_URL").unwrap_or_else(|_| "postgres://postgres:postgres@127.0.0.1:5432".into())
}

pub struct TestDb {
    pub store: Store,
    pub url: String,
    name: String,
}

impl TestDb {
    pub async fn new(server: &str) -> Self {
        let admin = PgPool::connect(&format!("{}/postgres", admin_url())).await.expect("PostgreSQL is needed for this test");
        let now = chrono::Utc::now().timestamp();
        // Failed tests leave their database behind for inspection; sweep it an hour later. PostgreSQL
        // refuses if somebody is still connected, for example a demo server that runs for hours.
        let old: Vec<String> = sqlx::query_scalar("SELECT datname FROM pg_database WHERE datname ~ '^relay_test_[0-9]+_[0-9a-f]+$'").fetch_all(&admin).await.unwrap();
        for d in old {
            if d.split('_').nth(2).and_then(|t| t.parse::<i64>().ok()).is_some_and(|t| t < now - 3600) {
                let _ = sqlx::query(sqlx::AssertSqlSafe(format!("DROP DATABASE IF EXISTS {d}"))).execute(&admin).await;
            }
        }
        let name = format!("relay_test_{now}_{}", random(6).iter().map(|b| format!("{b:02x}")).collect::<String>());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}"))).execute(&admin).await.unwrap();
        admin.close().await;
        let url = format!("{}/{name}", admin_url());
        let mut store = Store::connect(&url, &Key::from_slice(&TEST_KEY).unwrap(), server).await.unwrap();
        store.rules = open_rules();
        Self { store, url, name }
    }

    pub async fn close(self) {
        self.store.pool.close().await;
        let admin = PgPool::connect(&format!("{}/postgres", admin_url())).await.unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name))).execute(&admin).await.unwrap();
    }

    /// An account with made-up keys. Enough for everything that does not decrypt.
    pub async fn user(&self, name: &str, role: ServerRole) -> User {
        let (token, _) = self.store.create_invite("test", role, None, None, 1, 1).await.unwrap();
        self.store.register(&registration(&self.store.server, name, Some(token)), Registration::Invite).await.unwrap()
    }
}

/// Everybody reaches everybody. Tests of privacy and limits use the real defaults instead.
pub fn open_rules() -> Rules {
    let privacy = Privacy { write_first: Reach::Everybody, add_me: Reach::Everybody, found_elsewhere: true, profile: Audience::Everybody, picture_elsewhere: true, typing: true, mail_names: true };
    Rules { privacy, strangers: (1000, 1000), trusting: true, ..Rules::default() }
}

impl Store {
    /// Accounts that nobody can sign in to: `user0001` is "Person 1" and so on. Some are guests or
    /// newcomers.
    pub async fn fill(&self, people: i32) {
        sqlx::query("INSERT INTO users (id,username,display_name,role,identity_key,sealed_identity) SELECT gen_random_uuid(), 'user' || lpad(i::text, 4, '0'), 'Person ' || i, CASE WHEN i % 50 = 0 THEN 'guest' WHEN i % 77 = 0 THEN 'newcomer' ELSE 'member' END, '\\x01', '\\x01' FROM generate_series(1, $1) i")
            .bind(people).execute(&self.pool).await.unwrap();
        sqlx::query("ANALYZE users").execute(&self.pool).await.unwrap();
    }
}

pub fn registration(server: &str, name: &str, invite: Option<String>) -> RegisterRequest {
    let user = UserAddr::new(name, server).unwrap();
    let cred = |kind, b: u8| CredentialSetup { kind, label: String::new(), salt: B64(vec![b; 32]), kdf: KdfParams::default(), auth_key: B64(vec![b; 32]), sealed_account_key: B64(vec![b; 96]) };
    let (identity_key, id) = (B64(name.as_bytes().to_vec()), DeviceId::new());
    RegisterRequest {
        username: name.into(), display_name: name.into(), invite, language: None, identity_key: identity_key.clone(), sealed_identity: B64(vec![3]), org_recovery: None, cookie: false,
        credentials: vec![cred(CredentialKind::Password, 1), cred(CredentialKind::RecoveryCode, 2)],
        device: DeviceSetup { id, name: "Laptop".into(), certificate: DeviceCertificate { user, device: id, device_key: B64(vec![9; 32]), identity_key, signature: B64(vec![]) } },
    }
}

pub fn actor(u: &User) -> Actor {
    Actor { addr: u.info.user.clone(), role: u.info.role, device: None }
}
pub fn channel(level: SecurityLevel, visibility: Visibility) -> CreateChannel {
    CreateChannel { team: None, kind: ChannelKind::Channel, name: "Test".into(), topic: String::new(), visibility, level, federated: false, members: vec![], newcomers: false, keys_stay: false, intro: String::new() }
}
pub fn message(text: &str) -> SendEvent {
    SendEvent::Message { id: EventId::new(), content: Content::text(text) }
}
