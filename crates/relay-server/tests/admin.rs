//! Administration, groups, newcomers and e-mail over real HTTP.

use relay_proto::*;
use relay_server::{mail::send_notices, testing::{Mailbox, TestServer}};
use relay_store::{sqlx, testing::{message, registration}};
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

struct Me {
    http: Client,
    url: String,
    token: String,
    addr: UserAddr,
}
impl Me {
    async fn new(s: &TestServer, name: &str, role: ServerRole) -> Self {
        let invite = if role == ServerRole::Newcomer { None } else { Some(s.app.store.create_invite("test", role, None, None, 1, 1).await.unwrap().0) };
        let http = Client::new();
        let r = http.post(format!("{}/v1/register", s.url)).json(&registration("a.test", name, invite)).send().await.unwrap();
        let a: SessionResponse = r.json().await.unwrap();
        assert_eq!(a.user.role, role);
        Self { http, url: s.url.clone(), token: a.token.unwrap(), addr: a.user.user }
    }
    async fn call(&self, m: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let mut r = self.http.request(m.clone(), format!("{}{path}", self.url)).bearer_auth(&self.token);
        if m != Method::GET { r = r.json(&body); }
        let r = r.send().await.unwrap();
        (r.status(), r.json().await.unwrap_or(Value::Null))
    }
    async fn ok(&self, m: Method, path: &str, body: Value) -> Value {
        let (s, v) = self.call(m, path, body).await;
        assert!(s.is_success(), "{path}: {s} {v}");
        v
    }
    async fn get(&self, path: &str) -> Value {
        self.ok(Method::GET, path, Value::Null).await
    }
    async fn channel(&self, extra: Value) -> String {
        let mut c = json!({ "team": null, "kind": "channel", "name": "Test", "visibility": "private", "level": "open" });
        c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        self.ok(Method::POST, "/v1/channels", c).await["id"].as_str().unwrap().into()
    }
}
fn proof(key: u8) -> Value {
    json!({ "kind": "password", "auth_key": B64(vec![key; 32]) })
}

#[tokio::test]
async fn only_administrators_manage_the_server() {
    let s = TestServer::with("a.test", |c| c.registration = Registration::Newcomer).await;
    let (root, anna, neu) = (Me::new(&s, "root", ServerRole::Admin).await, Me::new(&s, "anna", ServerRole::Member).await, Me::new(&s, "neu", ServerRole::Newcomer).await);
    let id = GroupId::new();
    for (m, p) in [(Method::GET, "overview"), (Method::GET, "settings"), (Method::PUT, "settings"), (Method::GET, "accounts"), (Method::POST, "accounts"), (Method::POST, "groups"), (Method::PATCH, &format!("groups/{id}")), (Method::DELETE, &format!("groups/{id}")),
        (Method::GET, "teams"), (Method::PATCH, &format!("teams/{id}")), (Method::DELETE, &format!("teams/{id}")), (Method::GET, "channels"), (Method::PATCH, &format!("channels/{id}")), (Method::POST, &format!("channels/{id}/delete")), (Method::GET, "audit"), (Method::POST, "mail-test")] {
        for u in [&anna, &neu] {
            assert_eq!(u.call(m.clone(), &format!("/v1/admin/{p}"), json!({})).await.0, 403, "{m} {p}");
        }
        let r = Client::new().request(m.clone(), format!("{}/v1/admin/{p}", s.url)).json(&json!({})).send().await.unwrap();
        assert_eq!(r.status(), 401, "{m} {p}");
    }
    for p in ["/v1/groups", "/v1/users?q=a"] {
        assert_eq!(neu.call(Method::GET, p, Value::Null).await.0, 403);
    }

    // Settings work at once, for everybody.
    let info = async || Client::new().get(format!("{}/.well-known/relay", s.url)).send().await.unwrap().json::<ServerInfo>().await.unwrap();
    let i = info().await;
    assert!(i.open_registration && i.starts_as_newcomer && !i.email_reset);
    root.ok(Method::PUT, "/v1/admin/settings", json!({ "display_name": "Gartenfreunde", "registration": "invite", "max_upload_mb": 1, "email_reset": true })).await;
    let i = info().await;
    assert!(i.display_name == "Gartenfreunde" && !i.open_registration && i.max_upload_bytes == 1024 * 1024 && !i.email_reset, "without a mail server there is no reset");
    assert_eq!(Client::new().post(format!("{}/v1/register", s.url)).json(&registration("a.test", "eve", None)).send().await.unwrap().status(), 403);
    let ch = anna.channel(json!({})).await;
    let r = anna.http.post(format!("{}/v1/channels/{ch}/files", s.url)).bearer_auth(&anna.token).body(vec![0; 1024 * 1024 + 1]).send().await;
    assert_eq!(r.map(|r| r.status().as_u16()).unwrap_or(413), 413);
    assert_eq!(root.call(Method::PUT, "/v1/admin/settings", json!({ "session_days": 0 })).await.0, 400);
    assert_eq!(root.call(Method::PUT, "/v1/admin/settings", json!({ "smtp_password": "x" })).await.0, 400, "unknown settings are refused");

    // The look of the organisation is there before anybody signs in.
    assert_eq!((i.title(), &i.colors, &i.logo), ("Relay", &None, &None));
    root.ok(Method::PUT, "/v1/admin/settings", json!({ "display_name": "Gartenfreunde", "registration": "invite", "brand_color": "#ffcc00" })).await;
    let logo = |data: &[u8]| json!({ "data": B64(data.to_vec()) });
    let png = b"\x89PNG\r\n\x1a\nlogo";
    root.ok(Method::PUT, "/v1/admin/logo", logo(png)).await;
    let i = info().await;
    assert_eq!(i.title(), "Gartenfreunde");
    let c = i.colors.unwrap();
    assert!(c.light != "#ffcc00" && c.dark == "#ffcc00", "yellow is darker on paper: {c:?}");
    let r = Client::new().get(format!("{}/v1/logo/{}", s.url, i.logo.unwrap())).send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.headers()["content-type"].to_str().unwrap()), (200, "image/png"));
    assert_eq!(r.bytes().await.unwrap().as_ref(), png);
    assert_eq!(Client::new().get(format!("{}/v1/logo/x", s.url)).send().await.unwrap().status(), 404);
    for bad in [logo(b"<svg onload='x'/>"), logo(&[&png[..], &vec![0; 128 * 1024]].concat())] { assert_eq!(root.call(Method::PUT, "/v1/admin/logo", bad).await.0, 400); }
    assert_eq!(anna.call(Method::PUT, "/v1/admin/logo", logo(png)).await.0, 403);
    assert_eq!(root.call(Method::PUT, "/v1/admin/settings", json!({ "brand_color": "red" })).await.0, 400);
    root.ok(Method::PUT, "/v1/admin/logo", json!({ "data": null })).await;
    assert_eq!(info().await.logo, None);

    // Appointing an administrator needs the password.
    let make = json!({ "whom": { "users": [anna.addr] }, "action": { "do": "role", "role": "admin" } });
    assert_eq!(root.call(Method::POST, "/v1/admin/accounts", make.clone()).await.0, 400);
    let with = |k| { let mut m = make.clone(); m["confirm"] = proof(k); m };
    assert_eq!(root.call(Method::POST, "/v1/admin/accounts", with(9)).await.0, 403);
    assert_eq!(root.ok(Method::POST, "/v1/admin/accounts", with(1)).await["changed"], 1);
    assert_eq!(anna.get("/v1/me").await["user"]["role"], "admin");
    anna.ok(Method::POST, "/v1/admin/accounts", json!({ "whom": { "users": [root.addr] }, "action": { "do": "block" } })).await;
    assert_eq!(root.call(Method::GET, "/v1/me", Value::Null).await.0, 401);
    assert_eq!(anna.call(Method::POST, "/v1/admin/accounts", json!({ "whom": { "all": {} }, "action": { "do": "block" } })).await.0, 409, "somebody stays in charge");

    // Everything is written down.
    let log = anna.get("/v1/admin/audit").await;
    let seen: Vec<_> = log.as_array().unwrap().iter().filter_map(|e| e["action"].as_str()).collect();
    assert!(seen.contains(&"settings.changed") && seen.iter().filter(|a| **a == "accounts.changed").count() == 2, "{seen:?}");
    assert!(s.app.store.verify_audit(None).await.unwrap().is_ok());
    let o = anna.get("/v1/admin/overview").await;
    assert_eq!((o["newcomers"].as_i64(), o["mail"].is_null()), (Some(1), true));
    s.stop().await;
}

#[tokio::test]
async fn signing_out_and_blocking_end_waiting_requests() {
    let s = TestServer::start("a.test").await;
    let (root, anna, ben, carl) = (Me::new(&s, "root", ServerRole::Admin).await, Me::new(&s, "anna", ServerRole::Member).await, Me::new(&s, "ben", ServerRole::Member).await, Me::new(&s, "carl", ServerRole::Member).await);
    for (who, action) in [(&anna, "sign_out"), (&ben, "block")] {
        let since = who.get("/v1/sync").await["cursor"].as_str().unwrap().to_owned();
        let (t, url) = (Instant::now(), format!("/v1/sync?since={since}&wait=20"));
        let ((status, body), _) = tokio::join!(who.call(Method::GET, &url, Value::Null), async {
            tokio::time::sleep(Duration::from_millis(500)).await;
            root.ok(Method::POST, "/v1/admin/accounts", json!({ "whom": { "users": [who.addr] }, "action": { "do": action } })).await
        });
        assert!(status == 401 && body["channels"].is_null() && t.elapsed() < Duration::from_secs(3), "{action}: {status} after {:?}", t.elapsed());
    }
    carl.get("/v1/sync").await;
    s.stop().await;
}

#[tokio::test]
async fn groups_open_channels_and_teams() {
    let s = TestServer::start("a.test").await;
    let (root, anna, ben) = (Me::new(&s, "root", ServerRole::Admin).await, Me::new(&s, "anna", ServerRole::Member).await, Me::new(&s, "ben", ServerRole::Member).await);
    let g = root.ok(Method::POST, "/v1/admin/groups", json!({ "name": "Vertrieb" })).await["id"].clone();
    let ch = anna.channel(json!({})).await;
    assert_eq!(ben.call(Method::GET, &format!("/v1/channels/{ch}/groups"), Value::Null).await.0, 404);
    assert_eq!(root.call(Method::PUT, &format!("/v1/channels/{ch}/groups"), json!({ "group": g, "role": "member" })).await.0, 404, "administrators of the server have no way in");
    anna.ok(Method::PUT, &format!("/v1/channels/{ch}/groups"), json!({ "group": g, "role": "member" })).await;
    // Joining the group ends a waiting request at once.
    let cursor = ben.get("/v1/sync").await["cursor"].as_str().unwrap().to_owned();
    let (t, sync) = (Instant::now(), format!("/v1/sync?since={cursor}&wait=20"));
    let (r, _) = tokio::join!(ben.get(&sync), async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        root.ok(Method::POST, "/v1/admin/accounts", json!({ "whom": { "users": [ben.addr] }, "action": { "do": "join", "group": g } })).await
    });
    assert!(r["channels"].as_array().unwrap().len() == 1 && t.elapsed() < Duration::from_secs(5));
    assert_eq!(anna.call(Method::PUT, &format!("/v1/channels/{ch}/members"), json!({ "user": ben.addr, "role": null })).await.0, 409);
    let m = anna.get(&format!("/v1/channels/{ch}/members?q=ben&limit=5")).await;
    assert_eq!((m["total"].as_i64(), m["items"][0]["user"].as_str()), (Some(1), Some("@ben:a.test")));

    // A server administrator looks after every team.
    let team = anna.ok(Method::POST, "/v1/teams", json!({ "name": "Einkauf" })).await["id"].as_str().unwrap().to_owned();
    assert_eq!(ben.call(Method::PUT, &format!("/v1/teams/{team}/groups"), json!({ "group": g, "role": "member" })).await.0, 404);
    root.ok(Method::PUT, &format!("/v1/teams/{team}/groups"), json!({ "group": g, "role": "member" })).await;
    assert_eq!(ben.get(&format!("/v1/teams/{team}/members")).await["total"], 2);
    assert_eq!(root.get("/v1/admin/teams?q=eink").await["items"][0]["members"], 2);

    // Channels: switches and deletion, but no look inside.
    let rows = root.get("/v1/admin/channels").await;
    assert_eq!(rows["total"], 1);
    assert_eq!(root.call(Method::GET, &format!("/v1/channels/{ch}/events"), Value::Null).await.0, 404);
    assert_eq!(root.call(Method::PATCH, &format!("/v1/admin/channels/{ch}"), json!({ "admin": root.addr })).await.0, 403);
    root.ok(Method::PATCH, &format!("/v1/admin/channels/{ch}"), json!({ "admin": ben.addr })).await;
    assert_eq!(root.call(Method::POST, &format!("/v1/admin/channels/{ch}/delete"), json!({ "confirm": proof(7) })).await.0, 403);
    root.ok(Method::POST, &format!("/v1/admin/channels/{ch}/delete"), json!({ "confirm": proof(1) })).await;
    assert_eq!(anna.call(Method::GET, &format!("/v1/channels/{ch}"), Value::Null).await.0, 404);
    s.stop().await;
}

#[tokio::test]
async fn letters() {
    let post = Mailbox::open().await;
    let s = TestServer::with("a.test", |c| c.mail = post.settings()).await;
    let (anna, ben) = (Me::new(&s, "anna", ServerRole::Admin).await, Me::new(&s, "ben", ServerRole::Member).await);
    anna.ok(Method::POST, "/v1/admin/mail-test", json!({ "address": "anna@mail.test" })).await;
    assert!(post.letter(1).await.contains("RCPT TO:<anna@mail.test>"));

    // Whoever finds an unlocked screen cannot take the account over with their own address.
    let set = |k| json!({ "confirm": proof(k), "address": "ben@mail.test", "language": "de" });
    assert_eq!(ben.call(Method::POST, "/v1/me/mail", set(5)).await.0, 403);
    let bad = json!({ "confirm": proof(1), "address": "ben@mail.test>\r\nRCPT TO:<eve@mail.test", "language": "de" });
    assert_eq!(ben.call(Method::POST, "/v1/me/mail", bad).await.0, 400);
    ben.ok(Method::POST, "/v1/me/mail", set(1)).await;
    let l = post.letter(2).await;
    assert!(l.contains("Auto-Submitted: auto-generated") && l.contains("Hallo ben"), "{l}");
    ben.ok(Method::POST, "/v1/me/mail/confirm", json!({ "code": Mailbox::code(&l) })).await;
    assert_eq!(ben.get("/v1/me/mail").await["address"], "ben@mail.test");

    // A notice names the open channel, but neither the sender nor the text.
    let ch = anna.channel(json!({ "name": "Gartenplanung" })).await;
    anna.ok(Method::PUT, &format!("/v1/channels/{ch}/members"), json!({ "user": ben.addr, "role": "member" })).await;
    ben.ok(Method::PUT, "/v1/me/notify", json!({ "app": "off", "mail": "daily" })).await;
    assert_eq!(ben.get("/v1/sync").await["notify"], json!({ "app": "off", "mail": "daily" }));
    anna.ok(Method::POST, &format!("/v1/channels/{ch}/events"), serde_json::to_value(message("Die Tulpen sind da")).unwrap()).await;
    sqlx::query("UPDATE events SET at = now() - interval '5 minutes'").execute(&s.app.store.pool).await.unwrap();
    tokio::join!(send_notices(&s.app), send_notices(&s.app));
    let l = post.letter(3).await;
    assert!(l.contains("- Gartenplanung: 1") && !l.contains("Tulpen") && !l.contains("Anna"), "{l}");
    ben.ok(Method::PUT, &format!("/v1/channels/{ch}/notify"), json!({ "app": null, "mail": "off" })).await;
    anna.ok(Method::POST, &format!("/v1/channels/{ch}/events"), serde_json::to_value(message("Noch mehr")).unwrap()).await;
    sqlx::query("UPDATE events SET at = now() - interval '5 minutes'").execute(&s.app.store.pool).await.unwrap();
    sqlx::query("UPDATE channel_members SET mailed_at = NULL").execute(&s.app.store.pool).await.unwrap();
    send_notices(&s.app).await;

    // Asking for a new password: the same answer for everybody, a letter only for the owner.
    let ask = async |u: &str| Client::new().post(format!("{}/v1/password-code", s.url)).json(&json!({ "username": u })).send().await.unwrap().status();
    assert_eq!((ask("ben").await, ask("anna").await, ask("niemand").await), (StatusCode::NO_CONTENT, StatusCode::NO_CONTENT, StatusCode::NO_CONTENT));
    let l = post.letter(4).await;
    let code = Mailbox::code(&l);
    let set = |confirm: Value, kind: &str| {
        let c = CredentialSetup { auth_key: B64(vec![42; 32]), kind: kind.parse().unwrap(), ..registration("a.test", "ben", None).credentials.remove(0) };
        json!({ "confirm": confirm, "credential": c })
    };
    let mail = |c: &str| json!({ "email_code": c });
    assert_eq!(ben.call(Method::POST, "/v1/me/credentials", set(mail(&code), "recovery_code")).await.0, 403, "only for a password");
    assert_eq!(ben.call(Method::POST, "/v1/me/credentials", set(mail("AAAAA-AAAAA"), "password")).await.0, 403);
    ben.ok(Method::POST, "/v1/me/credentials", set(mail(&code), "password")).await;
    assert_eq!(ben.call(Method::POST, "/v1/me/credentials", set(mail(&code), "password")).await.0, 403, "used up");
    let login = |k: u8| Client::new().post(format!("{}/v1/login", s.url)).json(&json!({ "username": "ben", "kind": "password", "auth_key": B64(vec![k; 32]), "device_name": "x" })).send();
    assert_eq!((login(1).await.unwrap().status(), login(42).await.unwrap().status()), (StatusCode::UNAUTHORIZED, StatusCode::OK));

    // Switched off by an administrator.
    anna.ok(Method::PUT, "/v1/admin/settings", json!({ "email_reset": false })).await;
    ask("ben").await;
    assert_eq!(ben.call(Method::POST, "/v1/me/password-code", json!({})).await.0, 400);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(post.others().len(), 4);
    // Each change came with a letter of its own. The first address got the news that it no longer counts.
    let notes: Vec<String> = post.all().into_iter().filter(|l| l.contains("Sicherheit Ihres Kontos")).collect();
    assert!(notes.iter().any(|l| l.contains("Passwort wurde ge")) && notes.iter().all(|l| l.contains("RCPT TO:<ben@mail.test>") && !l.contains(&code)), "{notes:?}");
    s.stop().await;
}

#[tokio::test]
async fn the_welcome_bot_greets_and_answers() {
    let s = TestServer::with("a.test", |c| c.registration = Registration::Newcomer).await;
    let root = Me::new(&s, "root", ServerRole::Admin).await;
    let texts = async |u: &Me, ch: &str| -> Vec<String> {
        let v = u.get(&format!("/v1/channels/{ch}/events")).await;
        v.as_array().unwrap().iter().filter(|e| e["sender"] == "@welcome-bot:a.test").filter_map(|e| e["payload"]["body"].as_str().map(str::to_owned)).collect()
    };
    let arrives = async |u: &Me, ch: &str, n: usize| -> String {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            let t = texts(u, ch).await;
            if t.len() >= n { return t[n - 1].clone(); }
            assert!(Instant::now() < end, "no answer {n}: {t:?}");
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    };

    // Off until an administrator wants it.
    assert!(!s.app.info().welcome_bot);
    assert_eq!(root.call(Method::POST, "/v1/welcome", json!({})).await.0, 404);
    assert!(root.get("/v1/sync?wait=0").await["channels"].as_array().is_none_or(Vec::is_empty));
    for bad in [json!({ "welcome_message": "" }), json!({ "welcome_message": "x".repeat(4001) })] {
        assert_eq!(root.call(Method::PUT, "/v1/admin/settings", bad).await.0, 400);
    }
    root.ok(Method::PUT, "/v1/admin/settings", json!({ "welcome_bot": true, "welcome_message": "# Hi {name}\n\nThis is **{server}**. {other}" })).await;
    assert!(s.app.info().welcome_bot);

    // The message is there as soon as somebody has an account, also for newcomers and guests.
    let (anna, neu, gast) = (Me::new(&s, "anna", ServerRole::Member).await, Me::new(&s, "neu", ServerRole::Newcomer).await, Me::new(&s, "gast", ServerRole::Guest).await);
    for u in [&anna, &neu, &gast] {
        let ch = u.ok(Method::POST, "/v1/welcome", json!({})).await["channel"].as_str().unwrap().to_owned();
        let t = texts(u, &ch).await;
        assert_eq!(t.len(), 2, "{t:?}");
        let (name, server) = (u.get("/v1/me").await["user"]["display_name"].as_str().unwrap().to_owned(), s.app.name());
        assert_eq!(t[0], format!("# Hi {name}\n\nThis is **{server}**. {{other}}"));
        assert!(t[1].contains("not a person") && t[1].contains("`/start`"), "{}", t[1]);
    }

    let ch = anna.ok(Method::POST, "/v1/welcome", json!({})).await["channel"].as_str().unwrap().to_owned();
    assert!(neu.call(Method::GET, &format!("/v1/channels/{ch}/events"), json!({})).await.0 == 404, "only for this person");
    let names = async |path: &str| anna.get(path).await.as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(names(&format!("/v1/commands?channel={ch}")).await, ["start", "guide", "ask", "card", "cards", "welcome"]);
    let other = anna.channel(json!({})).await;
    assert!(names("/v1/commands").await.is_empty() && names(&format!("/v1/commands?channel={other}")).await.is_empty(), "plugins only");
    assert_eq!(neu.call(Method::GET, &format!("/v1/commands?channel={ch}"), json!({})).await.0, 404);

    let say = async |t: &str| anna.ok(Method::POST, &format!("/v1/channels/{ch}/events"), json!(message(t))).await;
    say("How do I mention somebody?").await;
    assert!(arrives(&anna, &ch, 3).await.contains("@anna"));
    say("/guide").await;
    assert!(arrives(&anna, &ch, 4).await.starts_with("# Topics of the manual\n\n1. "));
    say("/welcome").await;
    assert!(arrives(&anna, &ch, 5).await.starts_with("# Hi "));
    arrives(&anna, &ch, 6).await;
    // Its language is that of the person.
    anna.ok(Method::PATCH, "/v1/me", json!({ "language": "de" })).await;
    say("/start").await;
    assert!(arrives(&anna, &ch, 7).await.contains("Wiederherstellungscode"));
    assert_eq!(anna.call(Method::PATCH, "/v1/me", json!({ "language": "a language" })).await.0, 400);
    anna.ok(Method::POST, "/v1/welcome", json!({ "language": "fr", "again": true })).await;
    assert!(arrives(&anna, &ch, 9).await.contains("Je suis un programme"));
    // In other conversations it stays silent.
    anna.ok(Method::POST, &format!("/v1/channels/{other}/events"), json!(message("/start"))).await;

    // Switched off, it says so, and nobody new is greeted.
    root.ok(Method::PUT, "/v1/admin/settings", json!({})).await;
    say("Bonjour ?").await;
    assert!(arrives(&anna, &ch, 10).await.contains("désactivé"));
    assert!(texts(&anna, &other).await.is_empty());
    let late = Me::new(&s, "late", ServerRole::Member).await;
    assert_eq!(late.call(Method::POST, "/v1/welcome", json!({})).await.0, 404);
    s.stop().await;
}

/// Everybody can publish a card, members find them, and the channel Community holds them.
#[tokio::test(flavor = "multi_thread")]
async fn people_publish_cards_and_find_each_other() {
    let s = TestServer::with("a.test", |c| c.registration = Registration::Newcomer).await;
    let root = Me::new(&s, "root", ServerRole::Admin).await;
    let (anna, ben, neu, gast) = (Me::new(&s, "anna", ServerRole::Member).await, Me::new(&s, "ben", ServerRole::Member).await, Me::new(&s, "neu", ServerRole::Newcomer).await, Me::new(&s, "gast", ServerRole::Guest).await);
    let save = async |u: &Me, card: Value, published: bool| u.call(Method::PUT, "/v1/me/card", json!({ "card": card, "published": published })).await;
    let found = async |u: &Me, q: &str| -> Vec<String> { u.get(&format!("/v1/cards{q}")).await["items"].as_array().unwrap().iter().map(|e| e["user"].as_str().unwrap().to_owned()).collect() };
    assert!(s.app.info().cards);
    assert!(anna.get("/v1/me/card").await.is_null() && ben.get("/v1/cards/@anna:a.test").await.is_null());

    // A draft is for its owner only.
    let card = json!({ "headline": "Builds bridges", "organization": "City of Cologne", "city": "Cologne", "country": "Germany", "skills": ["Statics"], "languages": ["de", "en"], "open_to": ["questions"], "contacts": [{ "kind": "email", "value": "anna@example.org" }, { "kind": "phone", "value": "+49 30 23125000", "private": true }] });
    assert_eq!(save(&anna, card.clone(), false).await.0, 200);
    assert!(ben.get("/v1/cards/@anna:a.test").await.is_null() && anna.get("/v1/cards/@anna:a.test").await.is_null() && found(&ben, "").await.is_empty());
    // The message names the wrong entry.
    for (bad, says, entry) in [
        (json!({ "contacts": [{ "kind": "web", "value": "javascript:alert(1)" }] }), "web address", "javascript"), (json!({ "contacts": [{ "kind": "email", "value": "nobody" }] }), "e-mail address", "nobody"),
        (json!({ "languages": ["xx"] }), "language", "xx"), (json!({ "headline": "x".repeat(121) }), "too long", "xxx"),
    ] {
        let (status, v) = save(&anna, bad, true).await;
        assert!(status == 400 && v.to_string().contains(says) && v.to_string().contains(entry), "{v}");
    }
    assert_eq!(save(&ben, json!({}), true).await.0, 400, "nothing to show");

    assert_eq!(save(&anna, card.clone(), true).await.0, 200);
    assert_eq!(save(&neu, json!({ "headline": "New here", "city": "Bonn" }), true).await.0, 200);
    assert_eq!(save(&gast, json!({ "headline": "Visiting", "city": "Bonn" }), true).await.0, 200);
    assert_eq!(found(&ben, "?q=bridges%20cologne").await, ["@anna:a.test"]);
    assert_eq!(found(&ben, "?place=Bonn").await, ["@gast:a.test", "@neu:a.test"]);
    assert_eq!(found(&ben, "?skill=statics&language=de&open_to=questions").await, ["@anna:a.test"]);
    assert_eq!(ben.get("/v1/cards?limit=1&offset=1").await["total"], 3);
    assert_eq!(ben.get("/v1/cards/filters").await["places"][0]["count"], 2);
    assert_eq!(ben.get("/v1/cards/@anna:a.test").await["card"]["contacts"][1]["private"], true);
    // Guests and newcomers show themselves and do not see the others.
    for u in [&neu, &gast] {
        for path in ["/v1/cards", "/v1/cards/filters"] { assert_eq!(u.call(Method::GET, path, json!({})).await.0, 403); }
        assert!(u.get("/v1/cards/@anna:a.test").await.is_null());
        assert_eq!(u.call(Method::POST, "/v1/community", json!({})).await.0, 403);
    }

    // The channel has the cards as messages. Only the server writes there, and nobody manages it.
    let ch = ben.ok(Method::POST, "/v1/community", json!({})).await["channel"].as_str().unwrap().to_owned();
    let bodies = async || ben.get(&format!("/v1/channels/{ch}/events")).await.as_array().unwrap().iter().filter(|e| e["sender"] == "@anna:a.test").filter_map(|e| e["payload"]["body"].as_str().map(str::to_owned)).collect::<Vec<_>>();
    assert!(bodies().await.iter().any(|b| b.contains("Builds bridges")));
    for u in [&ben, &root] { assert_eq!(u.call(Method::POST, &format!("/v1/channels/{ch}/events"), json!(message("hello"))).await.0, 403); }

    // The bot does all of this, too.
    root.ok(Method::PUT, "/v1/admin/settings", json!({ "welcome_bot": true })).await;
    let bot = anna.ok(Method::POST, "/v1/welcome", json!({ "language": "de" })).await["channel"].as_str().unwrap().to_owned();
    let ask = async |t: &str| -> String {
        let all = async || anna.get(&format!("/v1/channels/{bot}/events")).await.as_array().unwrap().iter().filter(|e| e["sender"] == "@welcome-bot:a.test").filter_map(|e| e["payload"]["body"].as_str().map(str::to_owned)).collect::<Vec<_>>();
        let before = all().await.len();
        anna.ok(Method::POST, &format!("/v1/channels/{bot}/events"), json!(message(t))).await;
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(a) = all().await.get(before) { return a.clone(); }
            assert!(Instant::now() < end, "no answer to {t}");
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    };
    let a = ask("/card").await;
    assert!(a.contains("veröffentlicht") && a.contains("- **Ort**: Cologne") && a.contains("- **Sprachen**: Deutsch, Englisch") && a.contains("(privat)"), "{a}");
    assert!(ask("/card\nOrt: Bonn\nInteressen: Schach, Wandern\nTelefon:").await.starts_with("**Gespeichert.**"));
    let e = ben.get("/v1/cards/@anna:a.test").await;
    assert!(e["card"]["city"] == "Bonn" && e["card"]["interests"] == json!(["Schach", "Wandern"]) && e["card"]["contacts"].as_array().unwrap().len() == 1 && e["card"]["headline"] == "Builds bridges", "{e}");
    assert!(ask("/card\nE-Mail: falsch").await.contains("falsch") && ben.get("/v1/cards/@anna:a.test").await == e, "wrong lines change nothing");
    let a = ask("/cards bonn").await;
    assert!(a.contains("Passende Karten: 3") && a.contains("@neu:a.test"), "{a}");
    assert!(ask("/cards schach").await.contains("- **Interessen**: Schach, Wandern"));
    assert!(ask("/cards klingonisch").await.starts_with("Keine Karte passt"));
    ask("/card hide").await;
    assert!(ben.get("/v1/cards/@anna:a.test").await.is_null() && anna.get("/v1/me/card").await["published"] == false);
    ask("/card Veröffentlichen").await;
    assert!(ben.get("/v1/cards/@anna:a.test").await.is_object());
    assert!(ask("/card delete").await.contains("/card delete yes") && ben.get("/v1/cards/@anna:a.test").await.is_object());
    ask("/card delete yes").await;
    assert!(anna.get("/v1/me/card").await.is_null() && bodies().await.is_empty());

    // An administrator takes a card out. Its owner keeps it as a draft.
    assert_eq!(ben.call(Method::DELETE, "/v1/cards/@neu:a.test", json!({})).await.0, 403);
    root.ok(Method::DELETE, "/v1/cards/@neu:a.test", json!({})).await;
    assert!(found(&ben, "").await == ["@gast:a.test"] && neu.get("/v1/me/card").await["published"] == false);
    assert!(root.get("/v1/admin/audit").await.to_string().contains("card.hidden"));

    // Switched off, nothing is left to see. Switched on again, everything is back.
    root.ok(Method::PUT, "/v1/admin/settings", json!({ "cards": false, "welcome_bot": true })).await;
    assert!(!s.app.info().cards);
    for (m, path) in [(Method::GET, "/v1/me/card"), (Method::GET, "/v1/cards"), (Method::GET, "/v1/cards/@gast:a.test"), (Method::POST, "/v1/community")] { assert_eq!(ben.call(m.clone(), path, json!({})).await.0, 404, "{m} {path}"); }
    assert!(ask("/card").await.contains("abgeschaltet"));
    root.ok(Method::PUT, "/v1/admin/settings", json!({})).await;
    assert_eq!(found(&ben, "").await, ["@gast:a.test"]);
    s.stop().await;
}
