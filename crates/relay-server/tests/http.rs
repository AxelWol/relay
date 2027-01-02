//! Attacks and ordinary use over real HTTP.

use relay_proto::*;
use relay_server::testing::TestServer;
use relay_store::testing::{message, registration};
use reqwest::{Client, Method, StatusCode};
use serde::Serialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

struct Me {
    http: Client,
    url: String,
    token: String,
    addr: UserAddr,
}
impl Me {
    async fn new(s: &TestServer, name: &str) -> Self {
        let r = registration(&s.app.cfg.server, name, None);
        let http = Client::new();
        let a: SessionResponse = http.post(format!("{}/v1/register", s.url)).json(&r).send().await.unwrap().json().await.unwrap();
        Self { http, url: s.url.clone(), token: a.token.unwrap(), addr: a.user.user }
    }
    async fn call(&self, m: Method, path: &str, body: impl Serialize) -> (StatusCode, Value) {
        let r = self.http.request(m, format!("{}{path}", self.url)).bearer_auth(&self.token).json(&body).send().await.unwrap();
        (r.status(), r.json().await.unwrap_or(Value::Null))
    }
    async fn ok(&self, m: Method, path: &str, body: impl Serialize) -> Value {
        let (s, v) = self.call(m, path, body).await;
        assert!(s.is_success(), "{path}: {s} {v}");
        v
    }
    async fn get(&self, path: &str) -> (StatusCode, Value) {
        let r = self.http.get(format!("{}{path}", self.url)).bearer_auth(&self.token).send().await.unwrap();
        (r.status(), r.json().await.unwrap_or(Value::Null))
    }
    async fn channel(&self, extra: Value) -> String {
        let mut c = json!({ "team": null, "kind": "channel", "name": "Test", "visibility": "private", "level": "open" });
        c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        self.ok(Method::POST, "/v1/channels", c).await["id"].as_str().unwrap().into()
    }
    async fn bodies(&self, ch: &str) -> Vec<String> {
        let (_, v) = self.get(&format!("/v1/channels/{ch}/events")).await;
        v.as_array().unwrap().iter().filter_map(|e| e["payload"]["body"].as_str().map(str::to_owned)).collect()
    }
}
async fn eventually<F: Future<Output = bool>>(what: &str, f: impl Fn() -> F) {
    let end = Instant::now() + Duration::from_secs(15);
    while !f().await {
        assert!(Instant::now() < end, "never happened: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn sign_in_cookie_and_forged_requests() {
    let s = TestServer::start("a.test").await;
    let anna = Me::new(&s, "anna").await;
    let c = Client::new();
    let login = json!({ "username": "anna", "kind": "password", "auth_key": B64(vec![1; 32]), "device_name": "Browser", "cookie": true });
    let r = c.post(format!("{}/v1/login", s.url)).json(&login).send().await.unwrap();
    let cookie = r.headers()["set-cookie"].to_str().unwrap().to_owned();
    for part in ["__Host-relay=", "HttpOnly", "Secure", "SameSite=Strict"] {
        assert!(cookie.contains(part), "{cookie}");
    }
    assert!(r.json::<Value>().await.unwrap()["token"].is_null(), "scripts never see the token");
    let pair = cookie.split(';').next().unwrap();
    let me = |client: bool| {
        let mut r = c.get(format!("{}/v1/me", s.url)).header("cookie", pair);
        if client { r = r.header("x-relay-client", "web"); }
        r.send()
    };
    assert_eq!(me(true).await.unwrap().status(), 200);
    assert_eq!(me(false).await.unwrap().status(), 401, "a request from another site lacks the header");

    // Everything except the public pages needs a session.
    for p in ["/v1/me", "/v1/channels", "/v1/sync", "/v1/search?q=x", "/v1/vault", "/v1/users", "/v1/me/export", "/v1/devices", "/v1/teams"] {
        assert_eq!(c.get(format!("{}{p}", s.url)).send().await.unwrap().status(), 401, "{p}");
    }
    let r = c.get(format!("{}/.well-known/relay", s.url)).send().await.unwrap();
    assert_eq!(r.headers()["x-content-type-options"], "nosniff");
    assert!(r.headers()["content-security-policy"].to_str().unwrap().contains("default-src 'none'"));

    // Damaged input gives a clean answer.
    let r = c.post(format!("{}/v1/login", s.url)).header("content-type", "application/json").body("{").send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.json::<ApiError>().await.unwrap().code), (400, ErrorCode::BadRequest));

    // Only administrators invite.
    assert_eq!(anna.call(Method::POST, "/v1/invites", json!({ "role": "admin" })).await.0, 403);

    // Signing out works at once, and guessing gets slow.
    anna.ok(Method::POST, "/v1/logout", json!({})).await;
    assert_eq!(anna.get("/v1/me").await.0, 401);
    let mut limited = false;
    for _ in 0..40 {
        let r = c.post(format!("{}/v1/login", s.url)).json(&json!({ "username": "nobody", "kind": "password", "auth_key": B64(vec![0; 32]), "device_name": "x" })).send().await.unwrap();
        limited |= r.status() == 429;
    }
    assert!(limited);
    s.stop().await;
}

#[tokio::test]
async fn sensitive_changes_need_the_password() {
    let s = TestServer::start("a.test").await;
    let anna = Me::new(&s, "anna").await;
    let right = json!({ "kind": "password", "auth_key": B64(vec![1; 32]) });
    let wrong = json!({ "kind": "password", "auth_key": B64(vec![7; 32]) });
    let t = anna.ok(Method::GET, "/v1/me/totp", ()).await;
    let secret: B64 = serde_json::from_value(t["secret"].clone()).unwrap();
    let code = relay_crypto::totp::code_at(&secret.0, chrono::Utc::now().timestamp() as u64);
    anna.ok(Method::POST, "/v1/me/totp", json!({ "secret": t["secret"], "code": code })).await;
    assert_eq!(anna.call(Method::DELETE, "/v1/me/totp", &wrong).await.0, 403);
    anna.ok(Method::DELETE, "/v1/me/totp", &right).await;
    assert_eq!(anna.get("/v1/me/export").await.1["profile"][0]["username"], "anna");
    assert_eq!(anna.call(Method::POST, "/v1/me/erase", json!({ "confirm": wrong })).await.0, 403);
    anna.ok(Method::POST, "/v1/me/erase", json!({ "confirm": right })).await;
    assert_eq!(anna.get("/v1/me").await.0, 401);
    s.stop().await;
}

#[tokio::test]
async fn files() {
    let s = TestServer::start("a.test").await;
    let (anna, eve) = (Me::new(&s, "anna").await, Me::new(&s, "eve").await);
    let ch = anna.channel(json!({})).await;
    let other = eve.channel(json!({})).await;
    let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    let up = |m: &Me, ch: &str, d: Vec<u8>| m.http.post(format!("{}/v1/channels/{ch}/files", s.url)).bearer_auth(&m.token).body(d).send();
    let r: Value = up(&anna, &ch, data.clone()).await.unwrap().json().await.unwrap();
    let id = r["blob"].as_str().unwrap().to_owned();
    assert_eq!(up(&eve, &ch, vec![1]).await.unwrap().status(), 404);
    assert_eq!(up(&anna, &ch, vec![0; 21 * 1024 * 1024]).await.map(|r| r.status().as_u16()).unwrap_or(413), 413);

    let down = |m: &Me, ch: &str, range: Option<&str>| {
        let mut r = m.http.get(format!("{}/v1/files/{id}?channel={ch}", s.url)).bearer_auth(&m.token);
        if let Some(x) = range { r = r.header("range", x); }
        r.send()
    };
    let r = down(&anna, &ch, None).await.unwrap();
    assert_eq!((r.headers()["content-type"].to_str().unwrap(), r.headers()["content-disposition"].to_str().unwrap()), ("application/octet-stream", "attachment"));
    assert_eq!(r.bytes().await.unwrap(), data);
    let r = down(&anna, &ch, Some("bytes=100000-100099")).await.unwrap();
    assert_eq!((r.status().as_u16(), r.headers()["content-range"].to_str().unwrap().to_owned()), (206, "bytes 100000-100099/300000".into()));
    assert_eq!(r.bytes().await.unwrap(), data[100_000..100_100]);
    assert_eq!(down(&anna, &ch, Some("bytes=999999-")).await.unwrap().status(), 416);
    // Knowing the id of a file is not enough, not even with a channel of one's own.
    assert_eq!(down(&eve, &ch, None).await.unwrap().status(), 404);
    assert_eq!(down(&eve, &other, None).await.unwrap().status(), 404);

    // Deleting the message deletes the file from the disk.
    let m = EventId::new();
    let att = json!({ "blob": id, "server": "a.test", "name": "a.bin", "mime": "application/octet-stream", "size": 300000 });
    anna.ok(Method::POST, &format!("/v1/channels/{ch}/events"), json!({ "kind": "message", "id": m, "content": { "type": "text", "body": "", "attachments": [att] } })).await;
    let path = s.app.blob_path(id.parse().unwrap());
    assert!(path.exists());
    anna.ok(Method::DELETE, &format!("/v1/channels/{ch}/events/{m}"), ()).await;
    eventually("file removed", async || !path.exists()).await;
    s.stop().await;
}

#[tokio::test]
async fn sync_answers_immediately() {
    let s = TestServer::start("a.test").await;
    let (anna, ben) = (Me::new(&s, "anna").await, Me::new(&s, "ben").await);
    let ch = anna.channel(json!({})).await;
    let first: SyncResponse = serde_json::from_value(ben.get("/v1/sync").await.1).unwrap();
    assert!(first.channels.is_empty());
    let wait = |c: String| { let ben = &ben; async move { let t = Instant::now(); let r: SyncResponse = serde_json::from_value(ben.get(&format!("/v1/sync?since={c}")).await.1).unwrap(); (r, t.elapsed()) } };
    let act = |delay, f| async move { tokio::time::sleep(Duration::from_millis(delay)).await; f };

    // Being added, a new message, somebody typing: each ends the wait.
    let ((r, t), _) = tokio::join!(wait(first.cursor), async { act(300, ()).await; anna.ok(Method::PUT, &format!("/v1/channels/{ch}/members"), json!({ "user": ben.addr, "role": "member" })).await });
    assert!(r.channels.len() == 1 && t < Duration::from_secs(5), "{t:?}");
    let ((r2, t), _) = tokio::join!(wait(r.cursor), async { act(300, ()).await; anna.ok(Method::POST, &format!("/v1/channels/{ch}/events"), message("hi")).await });
    assert!(r2.channels[0].last_seq > r.channels[0].last_seq && t < Duration::from_secs(5));
    let ((r3, t), _) = tokio::join!(wait(r2.cursor), async { act(300, ()).await; anna.ok(Method::POST, &format!("/v1/channels/{ch}/typing"), ()).await });
    assert!(r3.typing.len() == 1 && t < Duration::from_secs(5));
    // The note disappears on its own.
    let (r4, _) = wait(r3.cursor).await;
    assert!(r4.typing.is_empty());
    // Nothing new: the answer comes after the requested time.
    let t = Instant::now();
    ben.get(&format!("/v1/sync?since={}&wait=1", r4.cursor)).await;
    assert!(t.elapsed() >= Duration::from_millis(900));
    s.stop().await;
}

#[tokio::test]
async fn signed_out_devices_stop_waiting() {
    let s = TestServer::start("a.test").await;
    let phone = Me::new(&s, "anna").await;
    let login = async || {
        let b = json!({ "username": "anna", "kind": "password", "auth_key": B64(vec![1; 32]), "device_name": "PC" });
        let a: SessionResponse = Client::new().post(format!("{}/v1/login", s.url)).json(&b).send().await.unwrap().json().await.unwrap();
        Me { http: Client::new(), url: s.url.clone(), token: a.token.unwrap(), addr: a.user.user }
    };
    let (pc, tablet) = (login().await, login().await);
    let waiting = async |me: &Me, seconds: u64| {
        let since = me.get("/v1/sync").await.1["cursor"].as_str().unwrap().to_owned();
        let t = Instant::now();
        let (status, body) = me.get(&format!("/v1/sync?since={since}&wait={seconds}")).await;
        (status.as_u16(), body, t.elapsed())
    };
    let soon = async || tokio::time::sleep(Duration::from_millis(700)).await;

    // The lost phone hears nothing more, not even the names of its channels. The others only hear that it is gone.
    let id = phone.get("/v1/devices").await.1[0]["id"].as_str().unwrap().to_owned();
    let (lost, other, ()) = tokio::join!(waiting(&phone, 20), waiting(&tablet, 3), async { soon().await; pc.ok(Method::DELETE, &format!("/v1/devices/{id}"), json!({})).await; });
    assert!(lost.0 == 401 && lost.2 < Duration::from_secs(3) && lost.1["channels"].is_null(), "{lost:?}");
    assert!(other.0 == 200 && other.1["notes"][0]["kind"] == "device_removed", "{other:?}");

    // Somebody signs out, or an administrator does it for them, here or with the command line.
    let (own, ()) = tokio::join!(waiting(&tablet, 20), async { soon().await; tablet.ok(Method::POST, "/v1/logout", json!({})).await; });
    assert!(own.0 == 401 && own.2 < Duration::from_secs(3), "{own:?}");
    let person = s.app.store.session(&pc.token).await.unwrap().user.id;
    let (all, ()) = tokio::join!(waiting(&pc, 20), async { soon().await; s.app.store.end_all_sessions(person).await.unwrap(); });
    assert!(all.0 == 401 && all.2 < Duration::from_secs(3), "{all:?}");
    s.stop().await;
}

#[tokio::test]
async fn only_people_concerned_are_woken() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, carl) = (Me::new(&s, "anna").await, Me::new(&s, "ben").await, Me::new(&s, "carl").await);
    let ch = anna.channel(json!({})).await;
    let member = format!("/v1/channels/{ch}/members");
    anna.ok(Method::PUT, &member, json!({ "user": ben.addr, "role": "member" })).await;
    let e = anna.ok(Method::POST, &format!("/v1/channels/{ch}/events"), message("hi")).await;
    // Notices from before must not count.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mine = |p: &Me| p.addr.clone();
    let (a, b, c) = (mine(&anna), mine(&ben), mine(&carl));
    let id: ChannelId = ch.parse().unwrap();
    let inside = std::collections::HashSet::from([id]);
    let outside = std::collections::HashSet::new();
    let mut changes = s.app.changes.subscribe();
    // Whom does the next notice wake: Anna and Ben, who are in the channel, or Carl, who is not?
    let mut next = async || {
        let n = tokio::time::timeout(Duration::from_secs(5), changes.recv()).await.unwrap().unwrap();
        [n.concerns(&a, &inside), n.concerns(&b, &inside), n.concerns(&c, &outside)]
    };
    ben.ok(Method::PUT, &format!("/v1/channels/{ch}/read"), json!({ "seq": e["seq"] })).await;
    assert_eq!(next().await, [false, true, false], "reading concerns only one's own devices");
    ben.ok(Method::PUT, &format!("/v1/channels/{ch}/notify"), json!({ "app": "off", "mail": null })).await;
    assert_eq!(next().await, [false, true, false]);
    anna.ok(Method::PATCH, &format!("/v1/channels/{ch}"), json!({ "topic": "News" })).await;
    assert_eq!(next().await, [true, true, false], "settings concern the members");
    anna.ok(Method::PUT, &member, json!({ "user": carl.addr, "role": "member" })).await;
    // Before it, there are notices for lines in the channel, which Carl does not know yet.
    while !next().await[2] {}
    s.stop().await;
}

#[tokio::test]
async fn webhooks_and_plugins() {
    let s = TestServer::start("a.test").await;
    let (anna, ben) = (Me::new(&s, "anna").await, Me::new(&s, "ben").await);
    let (ch, secret) = (anna.channel(json!({})).await, anna.channel(json!({ "level": "protected" })).await);
    assert_eq!(anna.call(Method::POST, &format!("/v1/channels/{secret}/webhooks"), json!({ "name": "CI" })).await.0, 400, "no webhooks in encrypted channels");
    assert_eq!(ben.call(Method::POST, &format!("/v1/channels/{ch}/webhooks"), json!({ "name": "CI" })).await.0, 404);
    let hook = anna.ok(Method::POST, &format!("/v1/channels/{ch}/webhooks"), json!({ "name": "CI" })).await["path"].as_str().unwrap().to_owned();
    assert_eq!(Client::new().post(format!("{}{hook}", s.url)).json(&json!({ "text": "Build ok" })).send().await.unwrap().status(), 204);
    assert_eq!(Client::new().post(format!("{}/hooks/wrong", s.url)).json(&json!({ "text": "x" })).send().await.unwrap().status(), 404);
    let (_, v) = anna.get(&format!("/v1/channels/{ch}/events")).await;
    let e = v.as_array().unwrap().last().unwrap();
    assert_eq!((e["payload"]["via"].as_str(), e["sender"].as_str()), (Some("CI"), Some("@relay.integration:a.test")), "an integration never looks like a person");
    let hooks = format!("/v1/channels/{ch}/webhooks");
    let (_, list) = anna.get(&hooks).await;
    assert_eq!((list.as_array().unwrap().len(), list[0]["name"].as_str()), (1, Some("CI")));
    assert!(!hook.contains(list[0]["id"].as_str().unwrap()), "the list does not contain the secret");
    let one = format!("{hooks}/{}", list[0]["id"].as_str().unwrap());
    assert_eq!(ben.get(&hooks).await.0, 404);
    assert_eq!(ben.call(Method::DELETE, &one, json!({})).await.0, 404);
    assert_eq!(anna.call(Method::DELETE, &one, json!({})).await.0, 204);
    assert_eq!(Client::new().post(format!("{}{hook}", s.url)).json(&json!({ "text": "x" })).send().await.unwrap().status(), 404, "a removed address stops working");

    // The real example plugin, compiled to WebAssembly.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = std::env::temp_dir().join("relay-plugin-build");
    let st = std::process::Command::new(env!("CARGO")).args(["build", "-q", "--release", "-p", "relay-plugin-poll", "--target", "wasm32-unknown-unknown", "--target-dir"]).arg(&out).current_dir(root).status().unwrap();
    assert!(st.success());
    let wasm = std::fs::read(out.join("wasm32-unknown-unknown/release/relay_plugin_poll.wasm")).unwrap();
    let p = relay_plugin_host::Plugin::load(&wasm).unwrap();
    s.app.store.put_plugin("poll", &serde_json::to_value(&p.manifest).unwrap(), &wasm).await.unwrap();
    assert!(anna.get("/v1/commands").await.1.as_array().unwrap().is_empty(), "installed is not yet enabled");
    s.app.store.set_plugin_enabled("poll", true).await.unwrap();
    eventually("plugin active", async || anna.get("/v1/commands").await.1.as_array().unwrap().len() == 3).await;
    let say = async |t: &str| anna.ok(Method::POST, &format!("/v1/channels/{ch}/events"), message(t)).await;
    say("/poll Lunch? | Pizza | Salad").await;
    eventually("poll started", async || anna.bodies(&ch).await.iter().any(|b| b.starts_with("Poll: Lunch?"))).await;
    say("/vote 2").await;
    eventually("vote counted", async || anna.bodies(&ch).await.iter().any(|b| b.contains("2. Salad: 1"))).await;
    s.stop().await;
}

#[tokio::test]
async fn two_connected_servers() {
    let (a, b) = tokio::join!(TestServer::start("a.test"), TestServer::start("b.test"));
    let (anna, ben) = (Me::new(&a, "anna").await, Me::new(&b, "ben").await);
    let ch = anna.channel(json!({ "federated": true })).await;
    let add = json!({ "user": ben.addr, "role": "member" });
    assert_eq!(anna.call(Method::PUT, &format!("/v1/channels/{ch}/members"), &add).await.0, 400, "servers must be connected first");
    a.connect(&b).await;
    anna.ok(Method::PUT, &format!("/v1/channels/{ch}/members"), &add).await;
    anna.ok(Method::POST, &format!("/v1/channels/{ch}/events"), message("Hallo Ben")).await;
    eventually("message arrives", async || ben.get(&format!("/v1/channels/{ch}")).await.0 == 200 && ben.bodies(&ch).await == ["Hallo Ben"]).await;

    // Ben answers through his own server and sends a file that stays there.
    let r: Value = ben.http.post(format!("{}/v1/channels/{ch}/files", b.url)).bearer_auth(&ben.token).body(vec![42u8; 5000]).send().await.unwrap().json().await.unwrap();
    let att = json!({ "blob": r["blob"], "server": "b.test", "name": "x", "mime": "image/png", "size": 5000 });
    ben.ok(Method::POST, &format!("/v1/channels/{ch}/events"), json!({ "kind": "message", "id": EventId::new(), "content": { "type": "text", "body": "Hallo Anna", "attachments": [att] } })).await;
    assert_eq!(anna.bodies(&ch).await, ["Hallo Ben", "Hallo Anna"]);
    let f = anna.http.get(format!("{}/v1/files/{}?channel={ch}&server=b.test", a.url, r["blob"].as_str().unwrap())).bearer_auth(&anna.token).header("range", "bytes=10-19").send().await.unwrap();
    assert_eq!((f.status().as_u16(), f.bytes().await.unwrap().len()), (206, 10));
    eventually("own answer comes back", async || ben.bodies(&ch).await.len() == 2).await;

    // Members can only do what their role allows, also from afar.
    assert_eq!(ben.call(Method::PATCH, &format!("/v1/channels/{ch}"), json!({ "name": "Hijacked" })).await.0, 403);
    assert_eq!(ben.call(Method::PUT, &format!("/v1/channels/{ch}/members"), json!({ "user": anna.addr, "role": null })).await.0, 403);

    // A server that is not connected, or signs badly, gets nowhere.
    let r = Client::new().post(format!("{}/fed/v1/keys", a.url)).json(&json!({ "user": anna.addr })).send().await.unwrap();
    assert_eq!(r.status(), 401);
    let evil = relay_federation::Client::new(relay_federation::ServerKey::derive(&relay_crypto::Key::generate()), "b.test");
    let peer = b.app.store.peer("a.test").await.unwrap();
    assert!(evil.keys(&peer, &anna.addr, &ben.addr, None).await.is_err());
    // A connected server cannot speak for people of others.
    let act = relay_federation::Act { user: anna.addr.clone(), device: None, channel: ch.parse().unwrap(), what: relay_federation::What::Send(message("forged")) };
    assert!(b.app.fed.act(&peer, &act).await.is_err());

    // Messages written while the other side is unreachable arrive later.
    a.app.store.set_peer_enabled("b.test", false).await.unwrap();
    anna.ok(Method::POST, &format!("/v1/channels/{ch}/events"), message("spaeter")).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(ben.bodies(&ch).await.len(), 2);
    a.app.store.set_peer_enabled("b.test", true).await.unwrap();
    eventually("delivered later", async || ben.bodies(&ch).await.len() == 3).await;
    tokio::join!(a.stop(), b.stop());
}

#[tokio::test]
async fn the_crypto_profile_cannot_change_silently() {
    let s = TestServer::start("a.test").await;
    let mut cfg = s.app.cfg.clone();
    cfg.profile = CryptoProfile::BsiC1;
    assert!(relay_server::App::start(cfg).await.is_err());
    s.stop().await;
}

#[tokio::test]
async fn names_and_pictures_reach_the_other_server() {
    let (a, b) = tokio::join!(TestServer::start("a.test"), TestServer::start("b.test"));
    let (anna, ben, carl) = (Me::new(&a, "anna").await, Me::new(&b, "ben").await, Me::new(&b, "carl").await);
    a.connect(&b).await;
    let ch = anna.channel(json!({ "federated": true })).await;
    anna.ok(Method::PUT, &format!("/v1/channels/{ch}/members"), json!({ "user": ben.addr, "role": "member" })).await;
    let member = async |who: &Me, of: &Me| -> Value {
        let c = who.get(&format!("/v1/channels/{ch}")).await.1;
        c["members"].as_array().and_then(|m| m.iter().find(|m| m["user"] == json!(of.addr)).cloned()).unwrap_or_default()
    };
    eventually("channel arrives", async || member(&ben, &anna).await["display_name"] == "anna").await;

    // The channel is managed by a.test, so Ben's server has to tell it.
    ben.ok(Method::PATCH, "/v1/me", json!({ "display_name": "Ben B." })).await;
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend([7; 500]);
    let image = |d: &[u8]| json!({ "kind": "image", "data": relay_proto::B64(d.to_vec()) });
    ben.ok(Method::PUT, "/v1/me/avatar", image(&png)).await;
    eventually("name and picture arrive", async || { let m = member(&anna, &ben).await; m["display_name"] == "Ben B." && m["avatar"].is_string() }).await;
    // The next news from there does not bring back the old name.
    anna.ok(Method::POST, &format!("/v1/channels/{ch}/events"), message("Hallo")).await;
    eventually("message arrives", async || ben.bodies(&ch).await == ["Hallo"]).await;
    assert_eq!(member(&ben, &ben).await["display_name"], "Ben B.");

    let hash = member(&anna, &ben).await["avatar"].as_str().unwrap().strip_prefix("image:").unwrap().to_owned();
    let fetch = async |who: &Me, u: &UserAddr, h: &str| who.http.get(format!("{}/v1/avatars/{u}/{h}", who.url)).bearer_auth(&who.token).send().await.unwrap();
    let r = fetch(&anna, &ben.addr, &hash).await;
    assert_eq!((r.status().as_u16(), r.headers()["content-type"].to_str().unwrap()), (200, "image/png"));
    assert_eq!(r.bytes().await.unwrap(), png);
    assert_eq!(fetch(&anna, &ben.addr, &"0".repeat(64)).await.status(), 404);
    // Carl shares nothing with a.test, so it learns nothing about him.
    carl.ok(Method::PUT, "/v1/me/avatar", image(&png)).await;
    assert_eq!(fetch(&anna, &carl.addr, &hash).await.status(), 404);
    assert_eq!(Client::new().get(format!("{}/v1/avatars/{}/{hash}", b.url, ben.addr)).send().await.unwrap().status(), 401);

    for bad in [image(b"<svg onload=alert(1)>"), image(&[&png[..], &[0; 200_000]].concat()), json!({ "kind": "drawn", "seed": "a\" onload=\"x" }), json!({ "kind": "drawn", "seed": "" })] {
        assert_eq!(ben.call(Method::PUT, "/v1/me/avatar", bad).await.0, 400);
    }
    assert_eq!(member(&ben, &ben).await["avatar"], format!("image:{hash}"), "a refused picture leaves the old one");
    ben.ok(Method::PUT, "/v1/me/avatar", json!({ "kind": "drawn", "seed": "k7" })).await;
    eventually("face arrives", async || member(&anna, &ben).await["avatar"] == "drawn:k7").await;
    // Copies that nobody shows any more disappear.
    a.app.store.cleanup(365).await.unwrap();
    assert!(a.app.store.avatar(&ben.addr, &hash).await.unwrap().is_none());
    ben.ok(Method::PUT, "/v1/me/avatar", json!({ "kind": "none" })).await;
    eventually("initials again", async || member(&anna, &ben).await["avatar"].is_null()).await;
    tokio::join!(a.stop(), b.stop());
}

#[tokio::test]
async fn deleted_channels_disappear_everywhere() {
    let (a, b) = tokio::join!(TestServer::start("a.test"), TestServer::start("b.test"));
    let (anna, ben) = (Me::new(&a, "anna").await, Me::new(&b, "ben").await);
    a.connect(&b).await;
    let ch = anna.channel(json!({ "federated": true })).await;
    let path = format!("/v1/channels/{ch}");
    anna.ok(Method::PUT, &format!("{path}/members"), json!({ "user": ben.addr, "role": "member" })).await;
    anna.ok(Method::POST, &format!("{path}/events"), message("Altes Projekt")).await;
    eventually("copy arrives", async || ben.get(&path).await.0 == 200 && ben.bodies(&ch).await == ["Altes Projekt"]).await;

    assert_eq!(anna.call(Method::DELETE, &path, json!({})).await.0, 409, "only from the archive");
    anna.ok(Method::PATCH, &path, json!({ "archived": true })).await;
    assert_eq!(ben.call(Method::DELETE, &path, json!({})).await.0, 403, "only administrators of the channel");
    // Ben's client waits for news and hears of it at once.
    eventually("archived there as well", async || ben.get(&path).await.1["archived"] == true).await;
    let since = ben.get("/v1/sync").await.1["cursor"].as_str().unwrap().to_owned();
    let t = Instant::now();
    let url = format!("/v1/sync?since={since}&wait=20");
    let (news, _) = tokio::join!(ben.get(&url), anna.ok(Method::DELETE, &path, json!({})));
    assert!(t.elapsed() < Duration::from_secs(6) && news.1["channels"].as_array().unwrap().is_empty(), "{:?}", t.elapsed());
    for me in [&anna, &ben] { assert_eq!(me.get(&path).await.0, 404); }
    for s in [&a, &b] {
        let left: i64 = relay_store::sqlx::query_scalar("SELECT count(*) FROM events").fetch_one(&s.app.store.pool).await.unwrap();
        assert_eq!(left, 0);
    }
    eventually("nothing left to tell", async || a.app.store.deleted_channels("b.test").await.unwrap().is_empty()).await;
    let log = a.app.store.audit_log(None, 5).await.unwrap();
    assert!(log.iter().any(|e| e.action == "channel.deleted" && e.actor == anna.addr.to_string()));
    tokio::join!(a.stop(), b.stop());
}

#[tokio::test]
async fn public_channels_of_connected_servers_can_be_found_and_joined() {
    let (a, b) = tokio::join!(TestServer::start("a.test"), TestServer::start("b.test"));
    let (anna, ben) = (Me::new(&a, "anna").await, Me::new(&b, "ben").await);
    a.connect(&b).await;
    let find = async |q: &str| ben.get(&format!("/v1/channels/discover/elsewhere?q={q}")).await.1;
    let make = async |name: &str, more: Value| { let mut v = json!({ "name": name, "visibility": "public", "level": "open" }); v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); anna.channel(v).await };
    let ch = make("AxelTest", json!({})).await;
    make("Axel intern", json!({ "visibility": "private", "federated": true })).await;
    anna.ok(Method::POST, &format!("/v1/channels/{ch}/events"), message("Hallo")).await;
    assert!(find("axel").await["channels"].as_array().unwrap().is_empty(), "not shared, or private");
    let join = format!("/v1/channels/{ch}/join");
    assert_eq!(ben.call(Method::POST, &join, json!({ "hub": "a.test" })).await.0, 404);

    // The setting can be changed later on.
    let path = format!("/v1/channels/{ch}");
    anna.ok(Method::PATCH, &path, json!({ "federated": true })).await;
    let f = find("axel").await;
    assert_eq!((f["channels"].as_array().unwrap().len(), &f["channels"][0]["name"], &f["channels"][0]["hub"]), (1, &json!("AxelTest"), &json!("a.test")));
    assert!(!f.to_string().contains("anna"), "names of people stay on their server");
    ben.ok(Method::POST, &join, json!({ "hub": "a.test" })).await;
    eventually("earlier messages arrive", async || ben.bodies(&ch).await == ["Hallo"]).await;
    ben.ok(Method::POST, &format!("{path}/events"), message("Hallo Anna")).await;
    assert_eq!(anna.bodies(&ch).await, ["Hallo", "Hallo Anna"]);
    ben.ok(Method::POST, &join, json!({ "hub": "a.test" })).await; // twice does no harm
    assert_eq!(anna.call(Method::PATCH, &path, json!({ "federated": false })).await.0, 409, "a copy cannot be taken back");

    b.stop().await;
    let t = Instant::now();
    let f = anna.get("/v1/channels/discover/elsewhere?q=x").await.1;
    assert!(f["silent"] == json!(["b.test"]) && t.elapsed() < Duration::from_secs(6));
    a.stop().await;
}
