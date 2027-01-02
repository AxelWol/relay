//! What protects people from strangers, and the server from too much: with the limits and defaults
//! that people get, not with those of the other tests.

use relay_proto::*;
use relay_server::testing::{Mailbox, TestServer, as_delivered, no_limits};
use relay_store::{Limits, Rate, sqlx, testing::{message, registration}};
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
        let http = Client::new();
        let a: SessionResponse = http.post(format!("{}/v1/register", s.url)).json(&registration(&s.app.cfg.server, name, None)).send().await.unwrap().json().await.unwrap();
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
    async fn get(&self, path: &str) -> Value { self.ok(Method::GET, path, Value::Null).await }
    async fn status(&self, m: Method, path: &str, body: impl Serialize) -> u16 { self.call(m, path, body).await.0.as_u16() }
    /// Writes to somebody for the first time. Returns the channel.
    async fn write_to(&self, who: &UserAddr, intro: &str) -> (StatusCode, Value) {
        self.call(Method::POST, "/v1/channels", json!({ "team": null, "kind": "direct", "name": "", "visibility": "private", "level": "protected", "federated": who.server() != self.addr.server(), "members": [who], "intro": intro })).await
    }
    async fn channel(&self, extra: Value) -> String {
        let mut c = json!({ "team": null, "kind": "channel", "name": "Test", "visibility": "private", "level": "open" });
        c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        self.ok(Method::POST, "/v1/channels", c).await["id"].as_str().unwrap().into()
    }
    async fn add(&self, ch: &str, who: &UserAddr) -> Value { self.ok(Method::PUT, &format!("/v1/channels/{ch}/members"), json!({ "user": who, "role": "member" })).await }
    async fn say(&self, ch: &str, text: &str) { self.ok(Method::POST, &format!("/v1/channels/{ch}/events"), message(text)).await; }
    /// Something encrypted. The server cannot tell a message from a reaction.
    async fn whisper(&self, ch: &str) { self.ok(Method::POST, &format!("/v1/channels/{ch}/events"), SendEvent::Encrypted { id: EventId::new(), payload: EncryptedPayload { epoch: 1, ciphertext: B64(vec![1; 40]) }, blobs: vec![] }).await; }
    async fn requests(&self) -> Vec<Value> { self.get("/v1/sync").await["requests"].as_array().unwrap().clone() }
    async fn privacy(&self, c: Value) { self.ok(Method::PATCH, "/v1/me/privacy", c).await; }
    async fn keys(&self, who: &UserAddr, channel: Option<&str>) -> usize {
        let (s, v) = self.call(Method::POST, "/v1/keys/claim", json!({ "user": who, "channel": channel })).await;
        if s.is_success() { v["devices"].as_array().unwrap().len() } else { 0 }
    }
}
fn id(v: &Value) -> String { v["id"].as_str().unwrap().into() }
/// As if an app had set up the encryption.
async fn set_up(s: &TestServer) { sqlx::query("UPDATE channels SET epoch = 1 WHERE level <> 'open'").execute(&s.app.store.pool).await.unwrap(); }
async fn eventually<F: Future<Output = bool>>(what: &str, f: impl Fn() -> F) {
    let end = Instant::now() + Duration::from_secs(15);
    while !f().await {
        assert!(Instant::now() < end, "never happened: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
async fn make_admin(s: &TestServer, m: &Me) {
    sqlx::query("UPDATE users SET role = 'admin' WHERE username = $1").bind(m.addr.name()).execute(&s.app.store.pool).await.unwrap();
}

#[tokio::test]
async fn strangers_ask_first() {
    let s = TestServer::with("a.test", as_delivered).await;
    let (anna, eve) = (Me::new(&s, "anna").await, Me::new(&s, "eve").await);
    let (status, ch) = eve.write_to(&anna.addr, "  Hallo,\n ich bin \u{202e}Eve  ").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!((ch["members"].as_array().unwrap().len(), &ch["invited"][0]["user"]), (1, &json!(anna.addr)));
    let c = id(&ch);
    set_up(&s).await;
    eve.whisper(&c).await;

    // Anna sees who it is, but nothing of the conversation.
    let r = anna.requests().await;
    assert_eq!((r.len(), &r[0]["intro"], &r[0]["by"]["user"], r[0]["by"]["avatar"].is_null()), (1, &json!("Hallo, ich bin Eve"), &json!(eve.addr), true));
    assert!(anna.get("/v1/sync").await["channels"].as_array().unwrap().is_empty());
    assert_eq!(anna.status(Method::GET, &format!("/v1/channels/{c}/events"), Value::Null).await, 404);
    // Declined: Eve cannot tell, and asking once more changes nothing.
    let before = eve.get(&format!("/v1/channels/{c}")).await;
    anna.ok(Method::DELETE, &format!("/v1/requests/{c}"), Value::Null).await;
    assert_eq!(eve.get(&format!("/v1/channels/{c}")).await, before);
    eve.add(&c, &anna.addr).await;
    assert_eq!(eve.write_to(&anna.addr, "Bitte").await.0, StatusCode::OK);
    assert!(anna.requests().await.is_empty(), "no is no");
    assert_eq!(anna.status(Method::POST, &format!("/v1/requests/{c}/accept"), Value::Null).await, 404);

    // Somebody else gets a yes, and both can write.
    let ben = Me::new(&s, "ben").await;
    let c = id(&ben.write_to(&anna.addr, "").await.1);
    assert_eq!(anna.ok(Method::POST, &format!("/v1/requests/{c}/accept"), Value::Null).await["waiting"], false);
    assert!(anna.requests().await.is_empty());
    set_up(&s).await;
    anna.whisper(&c).await;
    let info = ben.get(&format!("/v1/channels/{c}")).await;
    assert_eq!((info["members"].as_array().unwrap().len(), info["invited"].is_null()), (2, true));
    let added = ben.get(&format!("/v1/channels/{c}/events")).await;
    assert!(added.as_array().unwrap().iter().any(|e| e["kind"] == "membership" && e["sender"] == json!(anna.addr)), "everybody sees that Anna joined on her own");
    // Now they know each other, but channels still need a yes.
    let team = ben.channel(json!({})).await;
    assert_eq!(ben.add(&team, &anna.addr).await["invited"][0]["user"], json!(anna.addr));
    assert_eq!(anna.requests().await[0]["name"], "Test");
    // Taken back: the request goes.
    ben.ok(Method::PUT, &format!("/v1/channels/{team}/members"), json!({ "user": anna.addr, "role": null })).await;
    assert!(anna.requests().await.is_empty());

    anna.privacy(json!({ "write_first": "nobody" })).await;
    let carl = Me::new(&s, "carl").await;
    assert_eq!(carl.write_to(&anna.addr, "").await.0, StatusCode::OK, "the answer gives nothing away");
    assert!(anna.requests().await.is_empty());
    anna.privacy(json!({ "write_first": "everybody", "add_me": "shared" })).await;
    let dora = Me::new(&s, "dora").await;
    assert_eq!(dora.write_to(&anna.addr, "").await.1["members"].as_array().unwrap().len(), 2);
    assert!(ben.add(&team, &anna.addr).await["invited"].is_null(), "they have a conversation in common");
    s.stop().await;
}

#[tokio::test]
async fn blocked_people_are_out_of_sight() {
    let s = TestServer::with("a.test", as_delivered).await;
    let (anna, ben) = (Me::new(&s, "anna").await, Me::new(&s, "ben").await);
    anna.privacy(json!({ "write_first": "everybody" })).await;
    let c = id(&ben.write_to(&anna.addr, "").await.1);
    set_up(&s).await;
    ben.whisper(&c).await;
    let state = async || anna.get("/v1/sync").await["channels"].as_array().unwrap().iter().find(|x| x["id"] == c.as_str()).unwrap().clone();
    let before = state().await;
    anna.ok(Method::PUT, "/v1/me/blocks", json!({ "who": ben.addr, "blocked": true })).await;
    ben.whisper(&c).await;
    ben.ok(Method::POST, &format!("/v1/channels/{c}/typing"), json!({})).await;
    assert_eq!(state().await["last_seq"], before["last_seq"], "nothing new for Anna");
    assert!(anna.get("/v1/sync").await["typing"].as_array().unwrap().is_empty());
    assert_eq!(ben.get(&format!("/v1/channels/{c}")).await["members"].as_array().unwrap().len(), 2, "and Ben sees nothing of it");
    let team = ben.channel(json!({})).await;
    ben.add(&team, &anna.addr).await;
    assert!(anna.requests().await.is_empty());
    anna.ok(Method::PUT, "/v1/me/blocks", json!({ "who": ben.addr, "blocked": false })).await;
    assert!(state().await["last_seq"].as_i64() > before["last_seq"].as_i64());

    for who in ["a.test", "@anna:a.test", "nonsense !"] { assert_eq!(anna.status(Method::PUT, "/v1/me/blocks", json!({ "who": who, "blocked": true })).await, 400, "{who}"); }
    anna.ok(Method::PUT, "/v1/me/blocks", json!({ "who": "spam.example", "blocked": true })).await;
    assert_eq!(anna.get("/v1/sync").await["blocked"], json!(["spam.example"]));
    s.stop().await;
}

#[tokio::test]
async fn nobody_gets_keys_of_strangers() {
    let s = TestServer::with("a.test", |c| { as_delivered(c); c.limits = no_limits(); }).await;
    let (anna, ben, eve) = (Me::new(&s, "anna").await, Me::new(&s, "ben").await, Me::new(&s, "eve").await);
    let packages: Vec<B64> = (0..90u8).map(|i| B64(vec![i; 40])).collect();
    let device = anna.get("/v1/devices").await[0]["id"].as_str().unwrap().parse().unwrap();
    s.app.store.add_key_packages(device, &KeyPackageUpload { packages, last_resort: Some(B64(vec![200; 40])), replace: false }).await.unwrap();
    let left = async || s.app.store.key_package_count(device).await.unwrap();
    let all = left().await;

    // For a stranger the answer is the same as for a name nobody has.
    let ask = async |who: &str, ch: Option<&str>| { let (s, mut v) = eve.call(Method::POST, "/v1/keys/claim", json!({ "user": who, "channel": ch })).await; v["user"] = Value::Null; (s, v) };
    assert_eq!(ask("@anna:a.test", None).await, ask("@niemand:a.test", None).await);
    let c = id(&eve.write_to(&anna.addr, "").await.1);
    assert_eq!(eve.keys(&anna.addr, Some(&c)).await, 0, "asking is not enough");
    assert_eq!(left().await, all);

    // Ben has something to do with her. Ten an hour, then only the reusable one.
    anna.privacy(json!({ "add_me": "everybody" })).await;
    let c = ben.channel(json!({ "level": "protected" })).await;
    ben.add(&c, &anna.addr).await;
    for _ in 0..15 { assert_eq!(ben.keys(&anna.addr, Some(&c)).await, 1); }
    assert_eq!(left().await, 80, "the others find enough");
    assert_eq!(eve.keys(&anna.addr, Some(&c)).await, 0, "a channel of others");
    assert!(anna.get("/v1/sync").await["needs_keys"] == false);
    assert_eq!(s.app.store.audit_log(None, 50).await.unwrap().iter().filter(|a| a.action == "keys.limited").count(), 1, "administrators can see it, once");
    s.stop().await;
}

#[tokio::test]
async fn profiles_are_for_people_with_something_in_common() {
    let s = TestServer::with("a.test", as_delivered).await;
    let (anna, ben) = (Me::new(&s, "anna").await, Me::new(&s, "ben").await);
    make_admin(&s, &anna).await;
    anna.ok(Method::PUT, "/v1/me/avatar", json!({ "kind": "drawn", "seed": "blau" })).await;
    let found = async || { let v = ben.get("/v1/users?q=anna").await; (v[0]["avatar"].clone(), v[0]["role"].clone()) };
    assert_eq!(found().await, (Value::Null, json!("member")));
    let p = ben.get("/v1/users/@anna:a.test").await;
    assert!(p["user"]["avatar"].is_null() && p["since"].as_str().unwrap().contains("T00:00:00"), "{p}");
    assert_eq!(ben.status(Method::GET, "/v1/users/@niemand:a.test", Value::Null).await, 404);
    let hidden = ben.http.get(format!("{}/v1/avatars/@anna:a.test/00", s.url)).bearer_auth(&ben.token).send().await.unwrap().status();
    assert_eq!(hidden, 404);

    ben.privacy(json!({ "add_me": "everybody" })).await;
    let c = anna.channel(json!({})).await;
    anna.add(&c, &ben.addr).await;
    assert_eq!(found().await.1, "admin");
    assert!(!found().await.0.is_null());

    // Administrators can set stricter defaults, nothing looser, and nobody's own choice changes.
    assert_eq!(anna.status(Method::PUT, "/v1/admin/settings", json!({ "privacy": { "profile": "everybody" } })).await, 400);
    anna.ok(Method::PUT, "/v1/admin/settings", json!({ "privacy": { "write_first": "nobody", "typing": false } })).await;
    let p = ben.get("/v1/me/privacy").await;
    assert_eq!((&p["write_first"], &p["typing"], &p["add_me"]), (&json!("nobody"), &json!(false), &json!("everybody")));
    s.stop().await;
}

#[tokio::test]
async fn typing_and_silent_news() {
    let s = TestServer::with("a.test", |c| { as_delivered(c); c.limits = no_limits(); }).await;
    let (anna, ben) = (Me::new(&s, "anna").await, Me::new(&s, "ben").await);
    anna.privacy(json!({ "write_first": "everybody" })).await;
    let c = id(&ben.write_to(&anna.addr, "").await.1);
    let typing = async |open: bool| anna.get(&format!("/v1/sync?open={open}")).await["typing"].as_array().unwrap().len();
    ben.ok(Method::POST, &format!("/v1/channels/{c}/typing"), json!({})).await;
    assert_eq!((typing(true).await, typing(false).await), (1, 0), "nobody is looking");
    ben.privacy(json!({ "typing": false })).await;
    eventually("typing ends", async || typing(true).await == 0).await;
    ben.ok(Method::POST, &format!("/v1/channels/{c}/typing"), json!({})).await;
    assert_eq!(typing(true).await, 0);

    // A phone that somebody keeps waking up asks not to hear about this channel. Others still arrive.
    let other = id(&Me::new(&s, "carl").await.write_to(&anna.addr, "").await.1);
    let wait = async |since: &str, seconds: u32| {
        let t = Instant::now();
        let v = anna.get(&format!("/v1/sync?since={since}&wait={seconds}&open=false&slow={c}")).await;
        (v["cursor"].as_str().unwrap().to_owned(), t.elapsed())
    };
    let (cursor, _) = wait("", 0).await;
    let noise = async { for _ in 0..8 { tokio::time::sleep(Duration::from_millis(200)).await; ben.whisper(&c).await; } };
    set_up(&s).await;
    let ((same, t), ()) = tokio::join!(wait(&cursor, 2), noise);
    assert!(same == cursor && t >= Duration::from_millis(1900), "woken up after {t:?}");
    let news = async { tokio::time::sleep(Duration::from_millis(300)).await; anna.whisper(&other).await };
    let ((new, t), ()) = tokio::join!(wait(&cursor, 20), news);
    assert!(new != cursor && t < Duration::from_secs(3));
    s.stop().await;
}

#[tokio::test]
async fn limits_for_what_one_person_does() {
    // Small bursts and hardly anything afterwards: whoever goes on is refused, not held back.
    let r = |burst| Rate { burst, per_minute: 0.01 };
    let s = TestServer::with("a.test", |c| { as_delivered(c); c.limits = Limits { send: r(6.0), create: r(3.0), add: r(4.0), search: r(5.0), group: r(4.0), upload: r(3.0), group_mb: 1.0 }; c.rules.space = 250_000; c.rules.privacy.add_me = Reach::Everybody; }).await;
    let (anna, ben) = (Me::new(&s, "anna").await, Me::new(&s, "ben").await);
    let c = anna.channel(json!({ "visibility": "public" })).await;
    macro_rules! times { ($n:expr, $e:expr) => {{ let mut v = vec![]; for _ in 0..$n { v.push($e.await); } v }} }
    let fits = |v: Vec<u16>, n: usize| { assert!(v[..n].iter().all(|s| *s < 300) && v[n..].iter().all(|s| *s == 429), "{v:?}, expected {n}"); };

    fits(times!(7, anna.status(Method::GET, "/v1/search?q=abc", Value::Null)), 5);
    assert_eq!(anna.status(Method::GET, "/v1/users?q=b", Value::Null).await, 429, "one limit for all kinds of search");
    let events = format!("/v1/channels/{c}/events");
    let mut v = times!(3, anna.status(Method::POST, &events, json!({ "kind": "message", "id": EventId::new(), "content": { "type": "reaction", "target": EventId::new(), "emoji": "x", "remove": false } })));
    assert_eq!(v.pop(), Some(429), "a third of the limit for what nobody sees: {v:?}");
    assert!(times!(8, anna.status(Method::POST, &events, message("hallo"))).contains(&429));
    fits(times!(4, anna.status(Method::POST, "/v1/channels", json!({ "team": null, "kind": "channel", "name": "x", "visibility": "private", "level": "open" }))), 2);
    for i in 0..5 { Me::new(&s, &format!("p{i}")).await; }
    let members = format!("/v1/channels/{c}/members");
    let mut v = vec![];
    for i in 0..5 { v.push(anna.status(Method::PUT, &members, json!({ "user": format!("@p{i}:a.test"), "role": "member" })).await); }
    fits(v, 4);
    assert_eq!(ben.status(Method::GET, "/v1/search?q=abc", Value::Null).await, 200, "others are not concerned");

    // Files: so many at once, and so much in total.
    let up = async |n: usize| anna.http.post(format!("{}/v1/channels/{c}/files", s.url)).bearer_auth(&anna.token).body(vec![1u8; n]).send().await.unwrap();
    assert_eq!(up(200_000).await.status(), 200);
    let full = up(100_000).await;
    assert_eq!((full.status().as_u16(), full.json::<Value>().await.unwrap()["code"].clone()), (413, json!("storage_full")));
    let facts = anna.get("/v1/privacy").await;
    assert_eq!((&facts["used_bytes"], &facts["max_bytes"], &facts["session_days"]), (&json!(200_000), &json!(250_000), &json!(30)));
    s.app.store.change_settings(&ServerSettings { session_days: Some(7), ..Default::default() }).await.unwrap();
    assert_eq!(anna.get("/v1/privacy").await["session_days"], 7, "what the administrators have set");
    assert_eq!((up(10).await.status(), up(10).await.status()), (StatusCode::OK, StatusCode::TOO_MANY_REQUESTS));
    s.stop().await;
}

#[tokio::test]
async fn limits_for_all_devices_and_for_a_network() {
    let s = TestServer::with("a.test", |c| { as_delivered(c); c.requests_per_minute = 40.0; }).await;
    let anna = Me::new(&s, "anna").await;
    let pc = login(&s, "anna", 1).await.json::<SessionResponse>().await.unwrap().token.unwrap();
    let ask = async |t: &str| Client::new().get(format!("{}/v1/me", s.url)).bearer_auth(t).send().await.unwrap().status().as_u16();
    // Both devices together have ten at once. The next ones wait, and then they are refused.
    let t = Instant::now();
    let mut both = vec![];
    for _ in 0..3 { both.extend([ask(&anna.token).await, ask(&pc).await]); }
    assert!(both.iter().all(|s| *s == 200) && t.elapsed() < Duration::from_secs(2));
    let many = futures_util::future::join_all((0..60).map(|i| if i % 2 == 0 { ask(&anna.token) } else { ask(&pc) })).await;
    assert!(many.contains(&429), "{many:?}");

    // Guessing tokens does not reach the database for long, and does not lock out who is signed in.
    let ben = Me::new(&s, "ben").await;
    assert_eq!(ask(&ben.token).await, 200);
    let wrong = futures_util::future::join_all((0..200).map(|i| async move { i.to_string() })).await;
    let all = futures_util::future::join_all(wrong.iter().map(|t| ask(t))).await;
    assert!(all.contains(&401) && all.contains(&429));
    assert_eq!(ask(&ben.token).await, 200);
    s.stop().await;
}

async fn login(s: &TestServer, name: &str, key: u8) -> reqwest::Response {
    Client::new().post(format!("{}/v1/login", s.url)).json(&json!({ "username": name, "kind": "password", "auth_key": B64(vec![key; 32]), "device_name": "x" })).send().await.unwrap()
}

#[tokio::test]
async fn sign_in_says_nothing_about_who_has_an_account() {
    let s = TestServer::with("a.test", as_delivered).await;
    Me::new(&s, "anna").await;
    let try_in = async |name: &str| { let r = login(&s, name, 9).await; (r.status(), r.headers().get("retry-after").is_some(), r.json::<Value>().await.unwrap()) };
    let methods = async |name: &str| Client::new().post(format!("{}/v1/prelogin", s.url)).json(&json!({ "username": name })).send().await.unwrap().json::<Value>().await.unwrap();
    for i in 0..8 { assert_eq!(try_in("anna").await, try_in("niemand").await, "attempt {i}"); }
    let kinds = |v: &Value| v["credentials"].as_array().unwrap().iter().map(|c| c["kind"].clone()).collect::<Vec<_>>();
    let (a, b) = (methods("anna").await, methods("niemand").await);
    assert_eq!(kinds(&a), kinds(&b));
    assert_eq!(b, methods("niemand").await, "invented values stay the same");
    s.stop().await;

    // The answer takes as long, too. Measured alternately, so that a busy computer hits both.
    // Each attempt comes from another address; otherwise the limit for one network would answer.
    let s = TestServer::with("b.test", |c| { as_delivered(c); c.sign_ups_per_hour = 1e6; c.trust_proxy = true; }).await;
    for i in 0..60 { Me::new(&s, &format!("user{i}")).await; }
    let http = Client::new();
    let time = async |name: String, from: String| {
        let r = http.post(format!("{}/v1/login", s.url)).header("x-forwarded-for", from).json(&json!({ "username": name, "kind": "password", "auth_key": B64(vec![9; 32]), "device_name": "x" }));
        let t = Instant::now();
        assert_eq!(r.send().await.unwrap().status(), 401);
        t.elapsed().as_secs_f64() * 1000.0
    };
    let (mut there, mut not) = (vec![], vec![]);
    for i in 0..60 { there.push(time(format!("user{i}"), format!("10.1.0.{i}")).await); not.push(time(format!("nobody{i}"), format!("10.2.0.{i}")).await); }
    let middle = |v: &mut Vec<f64>| { v.sort_by(f64::total_cmp); v[v.len() / 2] };
    let (a, b) = (middle(&mut there), middle(&mut not));
    println!("{a:.2} ms with an account, {b:.2} ms without");
    assert!((a - b).abs() < a.max(b) * 0.25, "{a:.2} ms with an account, {b:.2} ms without");
    s.stop().await;
}

#[tokio::test]
async fn changes_to_the_account_need_a_fresh_proof_and_are_reported() {
    let post = Mailbox::open().await;
    let s = TestServer::with("a.test", |c| { as_delivered(c); c.mail = post.settings(); }).await;
    let anna = Me::new(&s, "anna").await;
    let pc = Me { http: Client::new(), url: s.url.clone(), token: login(&s, "anna", 1).await.json::<SessionResponse>().await.unwrap().token.unwrap(), addr: anna.addr.clone() };
    let old = async || { sqlx::query("UPDATE sessions SET confirmed_at = now() - interval '1 hour'").execute(&s.app.store.pool).await.unwrap(); };
    let proof = |k: u8| json!({ "kind": "password", "auth_key": B64(vec![k; 32]) });
    let phone = anna.get("/v1/devices").await[0]["id"].as_str().unwrap().to_owned();

    // Somebody finds an open app and tries everything.
    old().await;
    let all: [(Method, String, Value); 6] = [
        (Method::DELETE, format!("/v1/devices/{phone}"), Value::Null), (Method::POST, "/v1/me/totp".into(), json!({ "secret": "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP", "code": "000000" })), (Method::DELETE, "/v1/me/passkeys/x".into(), Value::Null),
        (Method::PUT, "/v1/me/org-recovery".into(), json!({ "sealed": null })), (Method::DELETE, "/v1/me/mail".into(), Value::Null), (Method::DELETE, format!("/v1/me/retired/{}", uuid::Uuid::nil()), Value::Null),
    ];
    for (m, path, body) in &all {
        let (st, v) = pc.call(m.clone(), path, body).await;
        assert!(st == 403 && v["code"] == "confirm_needed", "{m} {path}: {st} {v}");
    }
    assert_eq!(pc.status(Method::POST, "/v1/me/confirm", proof(7)).await, 403);
    pc.ok(Method::POST, "/v1/me/confirm", proof(1)).await;
    pc.ok(Method::DELETE, &format!("/v1/devices/{phone}"), Value::Null).await;
    let n = pc.get("/v1/sync").await["notes"].clone();
    assert!(n.as_array().unwrap().iter().any(|n| n["kind"] == "device_removed" && n["detail"] == "Laptop"), "{n}");
    for n in n.as_array().unwrap() { pc.ok(Method::DELETE, &format!("/v1/me/notes/{}", n["id"].as_str().unwrap()), Value::Null).await; }
    assert!(pc.get("/v1/sync").await["notes"].as_array().unwrap().is_empty());
    assert!(post.all().is_empty(), "nobody has given an address");

    // Many wrong passwords: the owner hears about it once and can still get in from elsewhere.
    for _ in 0..12 { login(&s, "anna", 9).await; sqlx::query("UPDATE sign_in_tries SET locked_until = NULL").execute(&s.app.store.pool).await.unwrap(); }
    let notes = pc.get("/v1/sync").await["notes"].clone();
    assert_eq!(notes.as_array().unwrap().iter().filter(|n| n["kind"] == "attempts").count(), 1, "{notes}");
    assert_eq!(login(&s, "anna", 1).await.status(), 200);

    // Not more than twenty devices.
    let add = async || {
        let t = login(&s, "anna", 1).await.json::<SessionResponse>().await.unwrap().token.unwrap();
        let me = Me { http: Client::new(), url: s.url.clone(), token: t, addr: anna.addr.clone() };
        let mut d = registration("a.test", "anna", None).device;
        (d.name, d.certificate.device) = ("Neu".into(), d.id);
        me.status(Method::POST, "/v1/devices", &d).await
    };
    assert!(add().await < 300);
    sqlx::query("INSERT INTO devices (id,user_id,name,certificate) SELECT gen_random_uuid(), user_id, name, certificate FROM (SELECT * FROM devices LIMIT 1) d CROSS JOIN generate_series(1,18)").execute(&s.app.store.pool).await.unwrap();
    assert_eq!((add().await, add().await), (204, 409));
    sqlx::query("UPDATE devices SET last_seen = now() - interval '60 days' WHERE id = (SELECT id FROM devices LIMIT 1)").execute(&s.app.store.pool).await.unwrap();
    assert!(add().await < 300, "one that nobody uses any more makes room");
    s.stop().await;
}

#[tokio::test]
async fn reports_show_what_was_really_written() {
    let s = TestServer::with("a.test", as_delivered).await;
    let (anna, eve) = (Me::new(&s, "anna").await, Me::new(&s, "eve").await);
    make_admin(&s, &anna).await;
    anna.privacy(json!({ "add_me": "everybody" })).await;
    let c = eve.channel(json!({})).await;
    eve.add(&c, &anna.addr).await;
    eve.say(&c, "Schick mir den Code").await;
    let event = anna.get(&format!("/v1/channels/{c}/events")).await.as_array().unwrap().iter().find(|e| e["kind"] == "message").unwrap()["id"].clone();
    anna.ok(Method::POST, "/v1/reports", json!({ "accused": eve.addr, "channel": c, "events": [event], "reason": "Betrug" })).await;
    assert_eq!(eve.status(Method::POST, "/v1/reports", json!({ "reason": "x" })).await, 400);
    assert_eq!(eve.status(Method::GET, "/v1/admin/reports", Value::Null).await, 403);
    let r = anna.get("/v1/admin/reports").await;
    let first = r.as_array().or_else(|| r["items"].as_array()).unwrap()[0].clone();
    assert_eq!((&first["accused"], &first["messages"][0]["text"], &first["messages"][0]["proven"]), (&json!(eve.addr), &json!("Schick mir den Code"), &json!(true)), "{r}");
    anna.ok(Method::DELETE, &format!("/v1/admin/reports/{}", first["id"].as_str().unwrap()), Value::Null).await;
    s.stop().await;
}

#[tokio::test]
async fn people_of_other_servers_ask_as_well() {
    let (a, b) = tokio::join!(TestServer::with("a.test", as_delivered), TestServer::with("b.test", as_delivered));
    a.connect(&b).await;
    let (anna, ben, eve) = (Me::new(&a, "anna").await, Me::new(&b, "ben").await, Me::new(&b, "eve").await);
    assert_eq!(ben.status(Method::GET, "/v1/users/@anna:a.test", Value::Null).await, 404, "people are not found from elsewhere");
    assert_eq!(ben.keys(&anna.addr, None).await, 0);
    let peer = b.app.store.peer("a.test").await.unwrap();
    assert!(b.app.fed.keys(&peer, &anna.addr, &ben.addr, None).await.unwrap().devices.is_empty());

    let c = id(&ben.write_to(&anna.addr, "Ich bin Ben aus der Werkstatt").await.1);
    eventually("the request arrives", async || anna.requests().await.len() == 1).await;
    assert_eq!(anna.requests().await[0]["intro"], "Ich bin Ben aus der Werkstatt");
    assert_eq!(anna.status(Method::GET, &format!("/v1/channels/{c}"), Value::Null).await, 404);
    let yes = anna.ok(Method::POST, &format!("/v1/requests/{c}/accept"), Value::Null).await;
    assert_eq!(yes["waiting"], false, "{yes}");
    eventually("both are in", async || ben.get(&format!("/v1/channels/{c}")).await["members"].as_array().unwrap().len() == 2).await;
    assert!(ben.get(&format!("/v1/channels/{c}")).await["invited"].is_null());

    // A whole server can be blocked. Nobody there can tell.
    anna.ok(Method::PUT, "/v1/me/blocks", json!({ "who": "b.test", "blocked": true })).await;
    assert_eq!(eve.write_to(&anna.addr, "").await.0, StatusCode::OK);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(anna.requests().await.is_empty());
    anna.ok(Method::PUT, "/v1/me/blocks", json!({ "who": "b.test", "blocked": false })).await;
    // Somebody who wants to be found is found by the full address, without a picture. That comes
    // with a common conversation, unless the person keeps it here.
    let carla = Me::new(&a, "carla").await;
    carla.ok(Method::PUT, "/v1/me/avatar", json!({ "kind": "drawn", "seed": "blau" })).await;
    assert_eq!(eve.status(Method::GET, "/v1/users/@carla:a.test", Value::Null).await, 404);
    carla.privacy(json!({ "found_elsewhere": true })).await;
    let p = eve.get("/v1/users/@carla:a.test").await;
    assert!(p["user"]["display_name"] == "carla" && p["user"]["avatar"].is_null(), "{p}");
    tokio::join!(a.stop(), b.stop());
}

#[tokio::test]
async fn ten_strangers_a_day_and_a_word_to_the_administrators() {
    let s = TestServer::with("a.test", |c| { as_delivered(c); c.limits = no_limits(); }).await;
    let eve = Me::new(&s, "eve").await;
    let mut people = vec![];
    for i in 0..12 { people.push(Me::new(&s, &format!("p{i:02}")).await); }
    let mut n = vec![];
    for p in &people[..5] { n.push(eve.write_to(&p.addr, "").await.0.as_u16()); }
    assert_eq!(n, [200, 200, 200, 429, 429], "a new account");
    let (st, v) = eve.write_to(&people[4].addr, "").await;
    assert_eq!((st.as_u16(), &v["code"]), (429, &json!("too_many_people")));
    assert_eq!(eve.write_to(&people[0].addr, "").await.0, 200, "the same person again");
    // A week later.
    sqlx::query("UPDATE users SET created_at = now() - interval '8 days' WHERE username = 'eve'").execute(&s.app.store.pool).await.unwrap();
    let mut n = vec![];
    for p in &people[3..] { n.push(eve.write_to(&p.addr, "").await.0.as_u16()); }
    assert_eq!(n.iter().filter(|s| **s == 200).count(), 7, "{n:?}: ten in total");
    sqlx::query("UPDATE first_contacts SET at = now() - interval '2 days'").execute(&s.app.store.pool).await.unwrap();
    for p in &people[10..] { assert_eq!(eve.write_to(&p.addr, "").await.0, 200, "the next day"); }

    // Ten of them say no.
    for p in &people {
        for r in p.requests().await { p.ok(Method::DELETE, &format!("/v1/requests/{}", r["channel"].as_str().unwrap()), Value::Null).await; }
    }
    make_admin(&s, &people[0]).await;
    let r = people[0].get("/v1/admin/reports").await;
    let list = r.as_array().or_else(|| r["items"].as_array()).unwrap();
    assert!(list.len() == 1 && list[0]["accused"] == json!(eve.addr), "{r}");
    s.stop().await;
}

/// Somebody recorded a request of another server and sends it again, also after this server restarted.
#[tokio::test]
async fn a_recorded_request_of_a_server_is_worth_nothing() {
    let (a, b) = tokio::join!(TestServer::start("a.test"), TestServer::start("b.test"));
    a.connect(&b).await;
    let key = relay_federation::ServerKey::derive(&a.app.cfg.master_key);
    let s = relay_federation::sign(&key, "a.test", "b.test", "/fed/v1/discover", b"\"x\"");
    let (url, http) = (b.url.clone(), Client::new());
    let send = async || {
        use relay_federation::*;
        http.post(format!("{url}/fed/v1/discover")).header(HEADER_ORIGIN, &s.origin).header(HEADER_TIME, s.time).header(HEADER_NONCE, &s.nonce).header(HEADER_SIGNATURE, &s.signature).body("\"x\"").send().await.unwrap().status()
    };
    assert_eq!(send().await, StatusCode::OK);
    assert!(send().await.is_client_error());
    let b = b.restart(None).await;
    assert!(send().await.is_client_error(), "a restart forgets nothing");
    a.stop().await; b.stop().await;
}
