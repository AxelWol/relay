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
        .env("RELAY_DATA_DIR", &s.app.cfg.data_dir).env("RELAY_ADMIN_NAME", "tester").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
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
    let r = Register { username: name.into(), display_name: name.into(), password: "korrekt pferd batterie".into(), invite, language: None, device_name: "PC".into(), allow_org_recovery: allow, cookie: false };
    Ok(Client::register(&s.url, Arc::new(MemoryStorage::default()), r).await?.client)
}

#[tokio::test]
async fn first_start_people_and_teams() {
    let s = TestServer::with("a.test", |c| c.registration = Registration::Invite).await;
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
    // A value written down elsewhere shows that the end is missing, which the log itself cannot.
    let head = admin(&s, &["audit", "head"], "").await.unwrap().trim().to_owned();
    assert!(admin(&s, &["audit", "verify", "--head", &head], "").await.unwrap().contains("intact"));
    relay_server::jobs::clean(&s.app).await;
    let kept = std::fs::read_to_string(s.app.cfg.data_dir.join(relay_store::audit::HEAD_FILE)).unwrap();
    assert_eq!(kept.trim(), head);
    let cut = async |to: &'static str| { relay_store::sqlx::raw_sql(to).execute(&s.app.store.pool).await.unwrap(); };
    cut("CREATE TABLE cut AS SELECT * FROM audit; ALTER TABLE audit DISABLE TRIGGER ALL; DELETE FROM audit WHERE id = (SELECT max(id) FROM audit)").await;
    for args in [&["audit", "verify"][..], &["audit", "verify", "--head", &head]] { assert!(admin(&s, args, "").await.unwrap_err().contains("was changed")); }
    assert!(admin(&s, &["doctor"], "").await.unwrap_or_else(|e| e).contains("changed at entry"));
    relay_server::jobs::clean(&s.app).await;
    assert_eq!(std::fs::read_to_string(s.app.cfg.data_dir.join(relay_store::audit::HEAD_FILE)).unwrap().trim(), head, "the proof stays");
    cut("DELETE FROM audit; INSERT INTO audit SELECT * FROM cut; ALTER TABLE audit ENABLE TRIGGER ALL").await;
    assert!(admin(&s, &["audit", "verify"], "").await.unwrap().contains("intact"));
    let log = json(&s, &["audit", "show"]).await;
    let actions: Vec<_> = log.as_array().unwrap().iter().map(|e| e["action"].as_str().unwrap()).collect();
    for a in ["team.create", "invite.create", "user.role", "user.block", "privacy.export", "privacy.erase"] {
        assert!(actions.contains(&a), "{a} is missing in the audit log");
    }
    assert!(log[0]["actor"] == "cli:tester");
    json(&s, &["cleanup"]).await;
    json(&s, &["stats"]).await;
    json(&s, &["channel", "list"]).await;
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
        let r = CreateChannel { team: None, kind: ChannelKind::Direct, name: String::new(), topic: String::new(), visibility: Visibility::Private, level: SecurityLevel::Protected, federated: false, members: vec![ben.me().await], newcomers: false, intro: String::new(), keys_stay: false };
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
        early.allow_org_recovery(true).await.unwrap();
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

#[tokio::test]
async fn groups_settings_and_channels() {
    let s = TestServer::with("a.test", |c| c.registration = Registration::Invite).await;
    let ok = async |args: &[&str]| admin(&s, args, "").await.unwrap_or_else(|e| panic!("{args:?}: {e}"));

    // Settings apply in the running server at once.
    assert!(register(&s, "eve", None, false).await.is_err());
    ok(&["settings", "set", "registration", "newcomer"]).await;
    let v = json(&s, &["settings", "show"]).await;
    assert_eq!((&v["settings"]["registration"], &v["effective"]["session_days"], &v["settings"]["session_days"]), (&"newcomer".into(), &30.into(), &Value::Null));
    for bad in [["registration", "everybody"], ["session_days", "0"], ["colour", "red"], ["brand_color", "red"], ["imprint_url", "javascript:x"], ["teams_by_admins", "maybe"], ["default_groups", "Nobody"], ["welcome_bot", "maybe"]] {
        assert!(admin(&s, &["settings", "set", bad[0], bad[1]], "").await.is_err(), "{bad:?}");
    }
    tokio::time::timeout(std::time::Duration::from_secs(10), async { while s.app.registration() != Registration::Newcomer { tokio::time::sleep(std::time::Duration::from_millis(50)).await; } }).await.expect("the server hears about it");
    let eve = register(&s, "eve", None, false).await.unwrap();
    assert_eq!(eve.snapshot().await.me.role, ServerRole::Newcomer);

    let picture = std::env::temp_dir().join(format!("relay-logo-{}.png", std::process::id()));
    std::fs::write(&picture, b"\x89PNG\r\n\x1a\nlogo").unwrap();
    ok(&["settings", "logo", picture.to_str().unwrap()]).await;
    ok(&["settings", "set", "brand_color", "#0b5c6b"]).await;
    tokio::time::timeout(std::time::Duration::from_secs(10), async { while s.app.info().colors.is_none() || s.app.info().logo.is_none() { tokio::time::sleep(std::time::Duration::from_millis(50)).await; } }).await.expect("the look arrives");
    admin(&s, &["settings", "logo", "-"], "RIFF\0\0\0\0WEBPVP8 ").await.unwrap();
    assert!(admin(&s, &["settings", "logo", "-"], &"x".repeat(200_000)).await.is_err());
    ok(&["settings", "logo"]).await;
    std::fs::remove_file(&picture).unwrap();

    ok(&["settings", "set", "welcome_bot", "true"]).await;
    ok(&["settings", "set", "cards", "false"]).await;
    ok(&["settings", "set", "welcome_message", "Hello {name}"]).await;
    let v = json(&s, &["settings", "show"]).await;
    assert_eq!((&v["settings"]["welcome_bot"], &v["settings"]["cards"], &v["settings"]["welcome_message"]), (&true.into(), &false.into(), &"Hello {name}".into()));
    ok(&["settings", "reset", "welcome_bot"]).await;

    ok(&["group", "create", "Vertrieb Nord", "--description", "Alle im Norden"]).await;
    ok(&["settings", "set", "default_groups", "Vertrieb Nord"]).await;
    assert!(ok(&["settings", "show"]).await.contains("Vertrieb Nord"));
    for n in ["anna", "ben", "carl"] {
        register(&s, n, None, false).await.unwrap();
    }
    ok(&["user", "role", "anna", "admin"]).await;
    assert!(admin(&s, &["user", "change", "--with-role", "newcomer", "--role", "member"], "no\n").await.unwrap_err().contains("nothing was changed"));
    assert_eq!(serde_json::from_str::<Value>(&ok(&["--json", "user", "change", "--with-role", "newcomer", "--role", "member", "--yes"]).await).unwrap()["changed"], 3);
    assert_eq!(json(&s, &["group", "members", "vertrieb nord"]).await.as_array().unwrap().len(), 4, "members join the default groups");
    ok(&["group", "remove", "Vertrieb Nord", "eve", "carl"]).await;
    let list = std::env::temp_dir().join(format!("relay-people-{}.txt", DeviceId::new()));
    std::fs::write(&list, "# New colleagues\ncarl\n\n@eve:a.test\n").unwrap();
    ok(&["group", "add", "Vertrieb Nord", "--file", list.to_str().unwrap()]).await;
    std::fs::write(&list, "carl\nnobody\n").unwrap();
    assert!(admin(&s, &["group", "remove", "Vertrieb Nord", "--file", list.to_str().unwrap()], "").await.unwrap_err().contains("nobody"), "all or nothing");
    let _ = std::fs::remove_file(list);
    assert_eq!(json(&s, &["user", "list", "--group", "Vertrieb Nord"]).await.as_array().unwrap().len(), 4);

    ok(&["team", "create", "Norden"]).await;
    ok(&["group", "link", "Vertrieb Nord", "Norden", "--role", "reader"]).await;
    assert_eq!(json(&s, &["team", "members", "Norden"]).await.as_array().unwrap().len(), 4);
    assert_eq!(json(&s, &["team", "groups", "Norden"]).await[0]["role"], "reader");
    ok(&["group", "edit", "Vertrieb Nord", "--name", "Nord"]).await;
    ok(&["team", "edit", "Norden", "--description", "Hamburg"]).await;
    assert!(ok(&["team", "list"]).await.contains("Hamburg"));
    ok(&["group", "unlink", "Nord", "Norden"]).await;
    assert!(json(&s, &["team", "members", "Norden"]).await.as_array().unwrap().is_empty());
    ok(&["team", "delete", "Norden"]).await;
    ok(&["group", "delete", "Nord", "--yes"]).await;
    let i = json(&s, &["invite"]).await;
    assert!(admin(&s, &["invite", "--group", "Nord"], "").await.is_err() && i["link"].is_string());

    let l = Login { username: "anna".into(), secret: Secret::Password("korrekt pferd batterie".into()), totp: None, device_name: "PC".into(), cookie: false };
    let anna = Client::login(&s.url, Arc::new(MemoryStorage::default()), l).await.unwrap();
    let ch = |name: &str, visibility, level| CreateChannel { team: None, kind: ChannelKind::Channel, name: name.into(), topic: String::new(), visibility, level, federated: false, members: vec![], newcomers: false, intro: String::new(), keys_stay: false };
    anna.create_channel(ch("Halle", Visibility::Public, SecurityLevel::Open)).await.unwrap();
    anna.create_channel(ch("Tresor", Visibility::Private, SecurityLevel::Protected)).await.unwrap();
    ok(&["channel", "newcomers", "Halle", "on"]).await;
    assert!(admin(&s, &["channel", "newcomers", "Tresor", "on"], "").await.is_err());
    assert!(admin(&s, &["channel", "admin", "Tresor", "ben"], "").await.is_err(), "only people who are in it");
    ok(&["channel", "archive", "Halle"]).await;
    assert_eq!(json(&s, &["channel", "list", "Halle"]).await[0]["archived"], true);
    ok(&["channel", "restore", "Halle"]).await;
    assert!(admin(&s, &["channel", "delete", "Halle"], "yes\n").await.is_err());
    admin(&s, &["channel", "delete", "Halle"], "Halle\n").await.unwrap();
    assert_eq!(json(&s, &["channel", "list"]).await.as_array().unwrap().len(), 1);
    assert!(admin(&s, &["user", "change", "--role", "guest"], "").await.is_err(), "nobody named is not everybody");
    assert!(admin(&s, &["user", "change", "anna", "--block", "--yes"], "").await.unwrap_err().contains("administrator"));
    s.stop().await;
}

#[tokio::test]
async fn backup_mail_and_restore() {
    let mailbox = relay_server::testing::Mailbox::open().await;
    let m = mailbox.settings().unwrap();
    let s = TestServer::with("a.test", |c| c.mail = Some(m.clone())).await;
    assert!(admin(&s, &["mail", "test", "it@example.org"], "").await.unwrap_err().contains("RELAY_SMTP_URL"));
    let mut c = command(&s, &["mail", "test", "it@example.org", "--language", "de"]);
    let o = tokio::task::spawn_blocking(move || c.env("RELAY_SMTP_URL", &m.url).env("RELAY_MAIL_FROM", &m.from).output().unwrap()).await.unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(mailbox.all().len(), 1);

    register(&s, "anna", None, false).await.unwrap();
    let dir = std::env::temp_dir().join(format!("relay-backups-{}", DeviceId::new()));
    let d = dir.to_str().unwrap();
    assert!(admin(&s, &["doctor"], "").await.unwrap().contains("backup create"));
    std::fs::create_dir_all(&dir).unwrap();
    for n in ["relay-a.test-20200101T000000Z.relaybackup", "relay-a.test-20200102T000000Z.relaybackup", "relay-b.test-20200101T000000Z.relaybackup", "holiday.jpg"] {
        std::fs::write(dir.join(n), b"x").unwrap();
    }
    let b = json(&s, &["backup", "create", d, "--keep", "2"]).await;
    let file = b["file"].as_str().unwrap().to_owned();
    assert_eq!(b["removed"], 1);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 4, "other files stay");
    assert!(admin(&s, &["doctor"], "").await.unwrap().contains("less than a day"));
    assert!(admin(&s, &["backup", "verify", &file], "").await.unwrap().contains("intact"));
    assert!(admin(&s, &["backup", "verify", dir.join("holiday.jpg").to_str().unwrap()], "").await.is_err());

    // Through a pipe, as in a container.
    let mut c = command(&s, &["backup", "create", "-"]);
    let o = tokio::task::spawn_blocking(move || c.output().unwrap()).await.unwrap();
    assert!(o.status.success());
    let piped = dir.join("piped");
    std::fs::write(&piped, &o.stdout).unwrap();
    assert!(admin(&s, &["backup", "verify", piped.to_str().unwrap()], "").await.is_ok());

    register(&s, "ben", None, false).await.unwrap();
    assert!(admin(&s, &["backup", "restore", &file, "--replace", "--yes"], "").await.unwrap_err().contains("in use"));
    s.pause().await;
    assert!(admin(&s, &["backup", "restore", &file, "--yes"], "").await.unwrap_err().contains("--replace"));
    assert!(admin(&s, &["backup", "restore", &file, "--replace"], "no\n").await.unwrap_err().contains("nothing was changed"));
    let mut c = command(&s, &["backup", "restore", "-", "--replace", "--yes"]);
    let input = std::fs::File::open(&file).unwrap();
    let o = tokio::task::spawn_blocking(move || c.stdin(input).output().unwrap()).await.unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let users = admin(&s, &["user", "list"], "").await.unwrap();
    assert!(users.contains("anna") && !users.contains("ben"));
    assert!(json(&s, &["audit", "show"]).await.as_array().unwrap().iter().any(|e| e["action"] == "backup.restore"));
    let _ = std::fs::remove_dir_all(dir);
    s.stop().await;
}
