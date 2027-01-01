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
    assert!(s.app.store.verify_audit().await.unwrap().is_ok());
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
    assert_eq!(post.all().len(), 4);
    s.stop().await;
}
