//! Runs the real program against real servers.

use base64::{Engine, engine::general_purpose::STANDARD};
use relay_client::{Client, Login, MemoryStorage, Register, Secret};
use relay_proto::*;
use relay_server::testing::TestServer;
use serde_json::Value;
use std::{io::Write, process::{Command, Stdio}, sync::Arc};

fn command(s: &TestServer, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_relay-admin"));
    c.args(args).env("RELAY_SERVER_NAME", &s.app.cfg.server).env("RELAY_DATABASE_URL", &s.app.cfg.database_url)
        .env("RELAY_MASTER_KEY", STANDARD.encode(s.app.cfg.master_key.as_bytes())).env("RELAY_CRYPTO_PROFILE", s.app.cfg.profile.as_str())
        .env("RELAY_ADMIN_NAME", "tester").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    c
}
/// Runs a command with answers typed in. `Err` holds what was printed as an error.
async fn admin(s: &TestServer, args: &[&str], typed: &str) -> Result<String, String> {
    let (mut c, typed) = (command(s, args), typed.to_owned());
    tokio::task::spawn_blocking(move || {
        let mut p = c.spawn().unwrap();
        let _ = p.stdin.take().unwrap().write_all(typed.as_bytes());
        let o = p.wait_with_output().unwrap();
        let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
        if o.status.success() { Ok(text(o.stdout)) } else { Err(text(o.stderr)) }
    }).await.unwrap()
}
async fn json(s: &TestServer, args: &[&str]) -> Value {
    let out = admin(s, &[&["--json"], args].concat(), "").await.unwrap();
    serde_json::from_str(&out).unwrap()
}
async fn register(s: &TestServer, name: &str, invite: Option<String>, allow: bool) -> relay_client::Result<Client> {
    let r = Register { username: name.into(), display_name: name.into(), password: "korrekt pferd batterie".into(), invite, device_name: "PC".into(), allow_org_recovery: allow, cookie: false };
    Ok(Client::register(&s.url, Arc::new(MemoryStorage::default()), r).await?.client)
}

#[tokio::test]
async fn first_start_people_and_teams() {
    let s = TestServer::with("a.test", |c| c.open_registration = false).await;
    let k = admin(&s, &["master-key"], "").await.unwrap();
    assert_eq!(STANDARD.decode(k.trim()).unwrap().len(), 32);
    assert!(admin(&s, &["doctor"], "").await.unwrap().contains("invite --role admin"));

    assert!(register(&s, "anna", None, false).await.is_err(), "registration needs an invitation");
    json(&s, &["team", "create", "Vertrieb"]).await;
    let i = json(&s, &["invite", "--role", "admin", "--team", "Vertrieb"]).await;
    let token = i["invite"].as_str().unwrap().to_owned();
    let anna = register(&s, "anna", Some(token.clone()), false).await.unwrap();
    assert!(register(&s, "eve", Some(token), false).await.is_err(), "it works only once");
    assert_eq!(anna.snapshot().await.me.role, ServerRole::Admin);
    assert_eq!(json(&s, &["team", "members", "Vertrieb"]).await[0]["user"], "@anna:a.test");

    let ben_invite = json(&s, &["invite"]).await["invite"].as_str().unwrap().to_owned();
    let ben = register(&s, "ben", Some(ben_invite), false).await.unwrap();
    admin(&s, &["user", "role", "@ben:a.test", "guest"], "").await.unwrap();
    admin(&s, &["team", "add", "Vertrieb", "ben", "--role", "reader"], "").await.unwrap();
    assert!(admin(&s, &["user", "list"], "").await.unwrap().contains("guest"));
    admin(&s, &["user", "block", "ben"], "").await.unwrap();
    assert!(ben.poll(0).await.is_err(), "blocked people are signed out at once");
    assert!(admin(&s, &["user", "block", "nobody"], "").await.unwrap_err().contains("no account 'nobody'"));
    admin(&s, &["user", "unblock", "ben"], "").await.unwrap();

    assert!(admin(&s, &["privacy", "export", "ben"], "").await.unwrap().contains("\"username\": \"ben\""));
    assert!(admin(&s, &["privacy", "erase", "ben"], "no\n").await.unwrap_err().contains("nothing was changed"));
    admin(&s, &["privacy", "erase", "ben"], "ben\n").await.unwrap();
    assert_eq!(json(&s, &["user", "list"]).await.as_array().unwrap().iter().filter(|u| u["user"] == "@ben:a.test").count(), 0);

    assert!(admin(&s, &["audit", "verify"], "").await.unwrap().contains("intact"));
    let log = json(&s, &["audit", "show"]).await;
    let actions: Vec<_> = log.as_array().unwrap().iter().map(|e| e["action"].as_str().unwrap()).collect();
    for a in ["team.create", "invite.create", "user.role", "user.block", "privacy.export", "privacy.erase"] {
        assert!(actions.contains(&a), "{a} is missing in the audit log");
    }
    assert!(log[0]["actor"] == "cli:tester");
    json(&s, &["cleanup"]).await;
    json(&s, &["stats"]).await;
    json(&s, &["channels"]).await;
    s.stop().await;
}

#[tokio::test]
async fn two_administrators_recover_an_account() {
    for profile in [CryptoProfile::HybridPq, CryptoProfile::BsiC1] {
        let s = TestServer::with("a.test", |c| c.profile = profile).await;
        let early = register(&s, "early", None, true).await.unwrap();
        assert!(admin(&s, &["recovery", "setup"], "no\n").await.is_err());
        let parts: Vec<String> = serde_json::from_value(json(&s, &["recovery", "setup", "--yes"]).await["shares"].clone()).unwrap();
        assert_eq!(parts.len(), 3);
        assert!(admin(&s, &["recovery", "setup", "--yes"], "").await.is_err(), "a second setup would lock everybody out");

        let anna = register(&s, "anna", None, true).await.unwrap();
        let ben = register(&s, "ben", None, false).await.unwrap();
        let r = CreateChannel { team: None, kind: ChannelKind::Direct, name: String::new(), topic: String::new(), visibility: Visibility::Private, level: SecurityLevel::Protected, federated: false, members: vec![ben.me().await] };
        let ch = anna.create_channel(r).await.unwrap();
        anna.send(ch, Content::text("Bitte nicht verlieren")).await.unwrap();

        // One administrator alone gets nowhere, not even by typing the same part twice.
        assert!(admin(&s, &["recovery", "recover", "anna"], &format!("{0}\n{0}\n", parts[0])).await.is_err());
        // Ben and the early account never agreed.
        for who in ["ben", "early"] {
            assert!(admin(&s, &["recovery", "recover", who], &format!("{}\n{}\n", parts[0], parts[1])).await.unwrap_err().contains("did not agree"));
        }
        let out = admin(&s, &["--json", "recovery", "recover", "anna"], &format!("{}\n{}\n", parts[2], parts[0])).await.unwrap();
        let code = serde_json::from_str::<Value>(&out).unwrap()["recovery_code"].as_str().unwrap().to_owned();
        assert!(anna.poll(0).await.is_err(), "old sessions end");
        let l = Login { username: "anna".into(), secret: Secret::RecoveryCode(code), totp: None, device_name: "New".into(), cookie: false };
        let anna = Client::login(&s.url, Arc::new(MemoryStorage::default()), l).await.unwrap();
        assert!(anna.timeline(ch).await.messages.iter().any(|m| m.body == "Bitte nicht verlieren"));

        // Somebody who agrees later is covered, too; switching off removes everything.
        early.allow_org_recovery().await.unwrap();
        admin(&s, &["recovery", "disable", "--yes"], "").await.unwrap();
        assert!(admin(&s, &["recovery", "recover", "early"], "").await.is_err());
        let left: i64 = relay_store::sqlx::query_scalar("SELECT count(*) FROM users WHERE org_recovery IS NOT NULL").fetch_one(&s.app.store.pool).await.unwrap();
        assert_eq!(left, 0);
        s.stop().await;
    }
}

#[tokio::test]
async fn servers_and_plugins() {
    let (a, b) = tokio::join!(TestServer::start("a.test"), TestServer::start("b.test"));
    let fp = json(&b, &["peer", "identity"]).await["fingerprint"].as_str().unwrap().to_owned();
    let wrong = fp.chars().rev().collect::<String>();
    assert!(admin(&a, &["peer", "add", &b.url, "--fingerprint", &wrong], "").await.unwrap_err().contains("does not match"));
    assert!(admin(&a, &["peer", "add", &b.url], "no\n").await.is_err());
    assert!(admin(&a, &["peer", "add", "http://chat.example.org"], "").await.unwrap_err().contains("https"));
    assert!(admin(&a, &["peer", "list"], "").await.unwrap().contains("Nothing found"));
    admin(&a, &["peer", "add", &b.url, "--fingerprint", &fp.to_uppercase()], "").await.unwrap();
    assert_eq!(json(&a, &["peer", "list"]).await[0]["enabled"], true);
    admin(&a, &["peer", "disable", "b.test"], "").await.unwrap();
    assert_eq!(json(&a, &["peer", "list"]).await[0]["enabled"], false);

    let junk = std::env::temp_dir().join(format!("relay-junk-{}.wasm", DeviceId::new()));
    std::fs::write(&junk, b"not wasm").unwrap();
    assert!(admin(&a, &["plugin", "install", junk.to_str().unwrap()], "").await.is_err());
    let _ = std::fs::remove_file(junk);
    assert!(admin(&a, &["plugin", "enable", "poll"], "").await.is_err());
    tokio::join!(a.stop(), b.stop());
}

#[tokio::test]
async fn a_wrong_encryption_profile_is_refused() {
    let s = TestServer::start("a.test").await;
    let mut c = command(&s, &["stats"]);
    let o = tokio::task::spawn_blocking(move || c.env("RELAY_CRYPTO_PROFILE", "bsi-c1").output().unwrap()).await.unwrap();
    assert!(!o.status.success());
    s.stop().await;
}
