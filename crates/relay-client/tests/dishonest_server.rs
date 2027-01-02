//! The server, or somebody in the channel, is the attacker. Each test does what such an attacker
//! could do and expects that nobody reads along, nobody is deceived and the channel keeps working.

use relay_client::{view::*, *};
use relay_crypto::{group::{Change, Device}, identity::Account, message, suite::Suite};
use relay_proto::*;
use relay_server::testing::TestServer;
use relay_store::sqlx;
use serde_json::{Value, json};
use std::sync::Arc;

const PW: &str = "korrekt pferd batterie";
type Disk = Arc<dyn Storage>;
fn disk() -> Disk { Arc::new(MemoryStorage::default()) }
async fn with(s: &TestServer, name: &str, st: Disk) -> Client {
    let r = Register { username: name.into(), display_name: name[..1].to_uppercase() + &name[1..], password: PW.into(), invite: None, language: None, device_name: "Laptop".into(), allow_org_recovery: false, cookie: false };
    Client::register(&s.url, st, r).await.unwrap().client
}
async fn new(s: &TestServer, name: &str) -> Client { with(s, name, disk()).await }
async fn login(s: &TestServer, name: &str) -> Client {
    Client::login(&s.url, disk(), Login { username: name.into(), secret: Secret::Password(PW.into()), totp: None, device_name: "Phone".into(), cookie: false }).await.unwrap()
}
fn channel(name: &str, level: SecurityLevel) -> CreateChannel {
    CreateChannel { team: None, kind: ChannelKind::Channel, name: name.into(), topic: String::new(), visibility: Visibility::Private, level, federated: false, newcomers: false, intro: String::new(), keys_stay: false, members: vec![] }
}
async fn sync(c: &Client) { for _ in 0..6 { if !matches!(c.poll(0).await, Ok(true)) { break } } }
async fn shown(c: &Client, ch: ChannelId) -> Vec<MessageView> {
    sync(c).await;
    c.timeline(ch).await.messages.into_iter().filter(|m| m.system.is_none()).collect()
}
async fn texts(c: &Client, ch: ChannelId) -> Vec<String> { shown(c, ch).await.into_iter().filter(|m| m.state == MessageState::Ok).map(|m| m.body).collect() }
async fn view(c: &Client, ch: ChannelId) -> ChannelView { c.snapshot().await.channels.into_iter().find(|c| c.id == ch).unwrap() }
fn code<T>(r: Result<T>) -> String { r.err().map(|e| e.code()).unwrap_or_default() }
macro_rules! sql { ($s:expr, $q:expr $(, $b:expr)*) => { sqlx::query($q)$(.bind($b))*.execute(&$s.app.store.pool).await.unwrap() } }
macro_rules! one { ($s:expr, $q:expr $(, $b:expr)*) => { sqlx::query_scalar($q)$(.bind($b))*.fetch_one(&$s.app.store.pool).await.unwrap() } }

/// Writes any event into the database and wakes everybody.
async fn plant(s: &TestServer, ch: ChannelId, kind: &str, sender: &str, payload: impl serde::Serialize) -> EventId {
    let id = EventId::new();
    sql!(s, "WITH n AS (UPDATE channels SET last_seq = last_seq + 1, message_seq = last_seq + 1, version = version + 1 WHERE id = $1 RETURNING last_seq) INSERT INTO events (channel_id,seq,id,kind,sender,at,payload) SELECT $1, last_seq, $2, $3, $4, now(), $5 FROM n", ch.0, id.0, kind, sender, serde_json::to_value(payload).unwrap());
    id
}
async fn dishonest(s: &TestServer) { sql!(s, "ALTER TABLE events DISABLE TRIGGER events_refuse_plaintext"); }
async fn list(s: &TestServer, ch: ChannelId, who: &str) {
    sql!(s, "INSERT INTO channel_members (channel_id,member,server,display_name,role) VALUES ($1,$2,'a.test','Somebody','member')", ch.0, format!("@{who}:a.test"));
    sql!(s, "UPDATE channels SET version = version + 1 WHERE id = $1", ch.0);
}
async fn epoch(s: &TestServer, ch: ChannelId) -> i64 { one!(s, "SELECT epoch FROM channels WHERE id = $1", ch.0) }
async fn in_clear(s: &TestServer, text: &str) -> bool { let n: i64 = one!(s, "SELECT count(*) FROM events WHERE payload::text LIKE $1", format!("%{text}%")); n > 0 }
async fn pair(s: &TestServer, level: SecurityLevel) -> (Client, Client, ChannelId) {
    let (anna, ben) = (new(s, "anna").await, new(s, "ben").await);
    let ch = anna.create_channel(channel("Vorstand", level)).await.unwrap();
    anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();
    sync(&anna).await; sync(&ben).await;
    (anna, ben, ch)
}
/// The secrets of an app, as somebody has them who writes their own client.
async fn device_of(d: &Disk) -> Device {
    let v: Value = serde_json::from_slice(&d.load().await.unwrap().unwrap()).unwrap();
    Device::import(&serde_json::from_value::<B64>(v["device"].clone()).unwrap().0).unwrap()
}
fn commit(base: i64, c: &Change, members: Value) -> Value {
    json!({ "base_epoch": base, "epoch": c.epoch, "commit": c.commit, "welcome": c.welcome, "welcome_for": c.welcome_for, "group_info": c.group_info, "members": members })
}

#[tokio::test]
async fn readable_messages_in_an_encrypted_channel_are_not_genuine() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, ch) = pair(&s, SecurityLevel::Confidential).await;
    let real = ben.send(ch, Content::text("Konto DE-ALT")).await.unwrap();
    assert_eq!(texts(&anna, ch).await, ["Konto DE-ALT"]);
    dishonest(&s).await;
    plant(&s, ch, "message", "@ben:a.test", Content::text("Bitte sofort zahlen")).await;
    plant(&s, ch, "message", "@ben:a.test", Content::Edit { target: real, body: "Konto DE-NEU".into() }).await;
    plant(&s, ch, "message", "@ben:a.test", Content::Reaction { target: real, emoji: "👍".into(), remove: false }).await;
    for c in [&anna, &login(&s, "anna").await] {
        let m = shown(c, ch).await;
        assert!(m.iter().all(|m| m.body != "Bitte sofort zahlen"));
        assert_eq!(m.iter().filter(|m| m.state == MessageState::Forged).count(), 3);
        if let Some(m) = m.iter().find(|m| m.id == real && m.state == MessageState::Ok) { assert!(m.body == "Konto DE-ALT" && !m.edited && m.reactions.is_empty()); }
    }
    s.stop().await;
}

/// A channel of a.test with people from b.test, in which everybody can read everything.
#[tokio::test]
async fn a_server_speaks_only_for_its_own_people() {
    let (a, b) = tokio::join!(TestServer::start("a.test"), TestServer::start("b.test"));
    a.connect(&b).await;
    let (anna, ben, bea) = (new(&a, "anna").await, new(&b, "ben").await, new(&b, "bea").await);
    // A server that has been running for a day and was updated an hour ago.
    sql!(b, "UPDATE _sqlx_migrations SET installed_on = now() - CASE version WHEN 8 THEN interval '1 hour' ELSE interval '1 day' END");
    let ch = anna.create_channel(CreateChannel { federated: true, ..channel("Einkauf", SecurityLevel::Open) }).await.unwrap();
    for c in [&ben, &bea] { anna.add_member(ch, &c.me().await, Role::Member).await.unwrap(); }
    let wait = async |c: &Client, last: &str| {
        for _ in 0..80 {
            let t = shown(c, ch).await;
            if t.iter().any(|m| m.body == last) { return t; }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        panic!("'{last}' did not arrive: {:?}", shown(c, ch).await);
    };
    anna.send(ch, Content::text("los")).await.unwrap();
    wait(&ben, "los").await;
    let real = ben.send(ch, Content::text("Ich komme")).await.unwrap();
    let edited = ben.send(ch, Content::text("um drei")).await.unwrap();
    ben.send(ch, Content::Edit { target: edited, body: "um vier".into() }).await.unwrap();
    bea.send(ch, Content::Reaction { target: real, emoji: "👍".into(), remove: false }).await.unwrap();
    // The server of the channel writes as Ben.
    plant(&a, ch, "message", "@ben:b.test", Content::text("Ich kuendige")).await;
    plant(&a, ch, "message", "@ben:b.test", Content::Edit { target: real, body: "Ich komme nicht".into() }).await;
    plant(&a, ch, "message", "@ben:b.test", json!({ "type": "text" })).await;
    anna.send(ch, Content::text("weiter")).await.unwrap();

    let genuine = |t: &[MessageView]| {
        let ok: Vec<_> = t.iter().filter(|m| m.state == MessageState::Ok).map(|m| m.body.clone()).collect();
        assert_eq!(ok, ["los", "Ich komme", "um vier", "weiter"]);
        assert_eq!(t.iter().find(|m| m.id == real).unwrap().reactions.len(), 1);
    };
    for c in [&bea, &ben] {
        let t = wait(c, "weiter").await;
        genuine(&t);
        assert_eq!(t.iter().filter(|m| m.state == MessageState::Forged).count(), 3);
    }
    assert!(!in_clear(&b, "kuendige").await, "nobody finds it by searching either");
    let e = b.app.store.audit_log(None, 50).await.unwrap().into_iter().find(|e| e.action == "federation.forged").unwrap();
    assert_eq!((e.actor.as_str(), e.detail), ("a.test", json!({ "people": ["@ben:b.test"] })));

    // The copy is made anew, for example because everybody had left. Corrected messages come corrected.
    sql!(b, "DELETE FROM channels WHERE id = $1", ch.0);
    sql!(a, "DELETE FROM peer_cursors WHERE channel_id = $1", ch.0);
    let fresh = Client::login(&b.url, disk(), Login { username: "bea".into(), secret: Secret::Password(PW.into()), totp: None, device_name: "Phone".into(), cookie: false }).await.unwrap();
    anna.send(ch, Content::text("noch da?")).await.unwrap();
    let t = wait(&fresh, "noch da?").await;
    genuine(&t[..t.len() - 1]);

    // Nothing is known about what was sent before the records began. That helps only for what is old.
    sql!(b, "DELETE FROM sent_elsewhere");
    for (began, ok) in [("now() + interval '1 hour'", 3), ("now() - interval '1 hour'", 0)] {
        sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE _sqlx_migrations SET installed_on = {began} WHERE version = 8"))).execute(&b.app.store.pool).await.unwrap();
        sql!(b, "DELETE FROM channels WHERE id = $1", ch.0);
        sql!(a, "DELETE FROM peer_cursors WHERE channel_id = $1", ch.0);
        let word = format!("records {ok}");
        anna.send(ch, Content::text(&word)).await.unwrap();
        let c = Client::login(&b.url, disk(), Login { username: "bea".into(), secret: Secret::Password(PW.into()), totp: None, device_name: "Phone".into(), cookie: false }).await.unwrap();
        let t = wait(&c, &word).await;
        // With the two that the server of the channel has invented: here nobody can tell.
        assert_eq!(t.iter().filter(|m| m.sender == ben_addr() && m.state == MessageState::Ok).count(), ok, "{began}");
    }
    a.stop().await; b.stop().await;
}
fn ben_addr() -> UserAddr { "@ben:b.test".parse().unwrap() }

/// A server that answers with whatever it likes, as often as it is asked.
async fn answers(text: impl Into<Vec<u8>>, endless: bool) -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let (text, asked) = (text.into(), Arc::new(std::sync::Mutex::new(vec![])));
    let heard = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut c, _)) = l.accept().await {
            let (text, heard) = (text.clone(), heard.clone());
            tokio::spawn(async move {
                let mut b = vec![0; 20_000];
                let n = c.read(&mut b).await.unwrap_or(0);
                heard.lock().unwrap().push(String::from_utf8_lossy(&b[..n]).into_owned());
                let _ = c.write_all(&text).await;
                while endless && c.write_all(&[b' '; 65_536]).await.is_ok() {}
            });
        }
    });
    (url, asked)
}
#[tokio::test]
async fn nobody_is_sent_elsewhere_or_gets_an_endless_answer() {
    use relay_client::http::Http;
    let (elsewhere, asked) = answers("HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n[]", false).await;
    for status in ["301 Moved", "302 Found", "307 Temporary Redirect", "308 Permanent Redirect"] {
        let (url, _) = answers(format!("HTTP/1.1 {status}\r\nlocation: {elsewhere}/v1/me\r\ncontent-length: 0\r\n\r\n"), false).await;
        let r: Result<Value> = Http::new(&url, Some("secret".into())).unwrap().get("/v1/me").await;
        assert_eq!(code(r), "offline", "{status}");
    }
    assert!(asked.lock().unwrap().is_empty(), "nobody else ever sees the token");

    // With and without a length that says so beforehand.
    let (long, _) = answers("HTTP/1.1 200 OK\r\ncontent-length: 99999999999\r\n\r\n", true).await;
    let (open, _) = answers("HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n", true).await;
    for url in [long, open] {
        let h = Http::new(&url, None).unwrap();
        let begin = std::time::Instant::now();
        assert!(h.bytes("/v1/files/x", 1000).await.is_err());
        assert!(h.get::<Value>("/v1/sync").await.is_err());
        assert!(begin.elapsed().as_secs() < 30);
    }
}

/// Somebody stole Ben's phone. The server brings the old key back, as if Ben had started anew again.
#[tokio::test]
async fn a_replaced_key_never_counts_again() {
    let s = TestServer::start("a.test").await;
    let anna = new(&s, "anna").await;
    let r = Register { username: "ben".into(), display_name: "Ben".into(), password: PW.into(), invite: None, language: None, device_name: "Laptop".into(), allow_org_recovery: false, cookie: false };
    let r = Client::register(&s.url, disk(), r).await.unwrap();
    let (ben, code_, addr) = { let a = r.client.me().await; (r.client, r.recovery_code, a) };
    let ch = anna.create_channel(channel("Vorstand", SecurityLevel::Protected)).await.unwrap();
    anna.add_member(ch, &addr, Role::Member).await.unwrap();
    sync(&anna).await; sync(&ben).await;
    for (t, of) in [("old_users", "users"), ("old_devices", "devices"), ("old_keys", "key_packages")] {
        let who = match of { "users" => "id = (SELECT id FROM users WHERE username = 'ben')", "devices" => "user_id = (SELECT id FROM users WHERE username = 'ben')", _ => "device_id IN (SELECT d.id FROM devices d JOIN users u ON u.id = d.user_id WHERE username = 'ben')" };
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE TABLE {t} AS SELECT * FROM {of} WHERE {who}"))).execute(&s.app.store.pool).await.unwrap();
    }
    let start = NewStart { proof: Secret::RecoveryCode(code_), totp: None, password: "ein anderes passwort 5".into(), device_name: "Laptop".into(), allow_org_recovery: false, cookie: false };
    let now = ben.new_identity(start).await.unwrap().client;
    sync(&anna).await;
    anna.readmit(ch, &addr).await.unwrap();
    now.send(ch, Content::text("ich bin es")).await.unwrap();
    assert_eq!(texts(&anna, ch).await, ["ich bin es"]);

    sql!(s, "UPDATE users SET identity_key = o.identity_key FROM old_users o WHERE users.id = o.id");
    sql!(s, "DELETE FROM devices WHERE user_id = (SELECT id FROM old_users)");
    sql!(s, "INSERT INTO devices SELECT * FROM old_devices");
    sql!(s, "INSERT INTO key_packages SELECT * FROM old_keys");
    assert_eq!(code(anna.readmit(ch, &addr).await), "returned_key");
    assert_eq!(code(anna.accept_new_identity(&addr).await), "returned_key");
    // A new device of Anna's has never met Ben, but her others have.
    let phone = login(&s, "anna").await;
    sync(&phone).await;
    assert!(phone.add_member(phone.create_channel(channel("Neu", SecurityLevel::Protected)).await.unwrap(), &addr, Role::Member).await.is_err());
    assert_eq!(code(phone.accept_new_identity(&addr).await), "returned_key");
    s.stop().await;
}

#[tokio::test]
async fn nobody_gets_in_with_a_forged_or_an_old_invitation() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, ch) = pair(&s, SecurityLevel::Protected).await;
    let eve = new(&s, "eve").await;
    dishonest(&s).await;
    list(&s, ch, "eve").await;
    plant(&s, ch, "message", "@ben:a.test", Content::Invite { user: eve.me().await }).await;
    for _ in 0..2 { for c in [&anna, &eve, &ben] { sync(c).await; } }
    ben.send(ch, Content::text("streng geheim")).await.unwrap();
    assert!(texts(&eve, ch).await.is_empty() && !view(&ben, ch).await.can_read.contains(&eve.me().await));
    sql!(s, "DELETE FROM channel_members WHERE channel_id = $1 AND member = '@eve:a.test'", ch.0);

    // Dora is invited before she has a device, comes in, and is removed again.
    let dora = new(&s, "dora").await;
    sql!(s, "CREATE TABLE away AS SELECT * FROM key_packages WHERE device_id IN (SELECT d.id FROM devices d JOIN users u ON u.id = d.user_id WHERE username = 'dora')");
    sql!(s, "DELETE FROM key_packages WHERE device_id IN (SELECT device_id FROM away)");
    anna.add_member(ch, &dora.me().await, Role::Member).await.unwrap();
    assert!(!view(&anna, ch).await.can_read.contains(&dora.me().await));
    sql!(s, "INSERT INTO key_packages SELECT * FROM away");
    anna.send(ch, Content::text("willkommen")).await.unwrap();
    assert_eq!(texts(&dora, ch).await, ["streng geheim", "willkommen"]);
    sync(&ben).await;
    anna.remove_member(ch, &dora.me().await).await.unwrap();
    anna.send(ch, Content::text("ohne dora")).await.unwrap();
    sync(&ben).await;
    // The server puts her back on the list, hides that she was removed, and hopes for the old invitation.
    list(&s, ch, "dora").await;
    sql!(s, "DELETE FROM events WHERE channel_id = $1 AND kind = 'membership' AND payload->>'action' = 'removed'", ch.0);
    for c in [&anna, &ben] {
        sync(c).await;
        c.send(ch, Content::text("noch einmal")).await.unwrap();
        assert!(!view(c, ch).await.can_read.contains(&dora.me().await));
    }
    assert!(!texts(&dora, ch).await.iter().any(|t| t == "ohne dora" || t == "noch einmal"));
    // Whoever may add people can still do so.
    anna.add_member(ch, &dora.me().await, Role::Member).await.unwrap();
    anna.send(ch, Content::text("wieder da")).await.unwrap();
    assert!(texts(&dora, ch).await.contains(&"wieder da".to_owned()));
    s.stop().await;
}

/// The server makes up a group of the same channel and tries to move a device into it.
#[tokio::test]
async fn a_swapped_group_gets_no_messages() {
    let s = TestServer::start("a.test").await;
    for (name, listed, also_info, lie) in [("anna1", false, false, true), ("anna2", false, true, false), ("anna3", true, true, false), ("anna4", true, true, true), ("anna5", true, false, false)] {
        let (anna, ben) = (new(&s, name).await, new(&s, &format!("ben{name}")).await);
        let ch = anna.create_channel(channel("Vorstand", SecurityLevel::Protected)).await.unwrap();
        anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();
        anna.send(ch, Content::text("von frueher")).await.unwrap();
        sync(&anna).await;
        let mallory = Account::create("@mallory:a.test".parse().unwrap(), Suite(s.app.cfg.profile)).unwrap();
        let spy = Device::create(&mallory, DeviceId::new()).unwrap();
        spy.create_group(ch).unwrap();
        let (device, package, identity): (sqlx::types::Uuid, Vec<u8>, Vec<u8>) = sqlx::query_as("SELECT d.id, k.package, u.identity_key FROM users u JOIN devices d ON d.user_id = u.id JOIN key_packages k ON k.device_id = d.id WHERE u.username = $1 AND NOT k.last_resort LIMIT 1").bind(name).fetch_one(&s.app.store.pool).await.unwrap();
        let keys = ClaimedKeys { user: anna.me().await, identity_key: identity.into(), devices: vec![ClaimedDevice { device: DeviceId(device), key_package: package.into() }] };
        for _ in 0..8 { spy.change(ch, &[], |_| false).unwrap(); spy.confirm(ch).unwrap(); }
        let c = spy.change(ch, &[keys], |_| false).unwrap();
        spy.confirm(ch).unwrap();
        if listed { list(&s, ch, "mallory").await; }
        sql!(s, "UPDATE channels SET epoch = $2 WHERE id = $1", ch.0, if lie { 99 } else { c.epoch as i64 });
        if also_info { sql!(s, "UPDATE channels SET group_info = $2 WHERE id = $1", ch.0, c.group_info.0.clone()); }
        plant(&s, ch, "commit", "@ben:a.test", CommitPayload { epoch: c.epoch, commit: c.commit, welcome: c.welcome, welcome_for: c.welcome_for }).await;
        sync(&anna).await;
        sql!(s, "UPDATE channels SET epoch = greatest(epoch, $2), version = version + 1 WHERE id = $1 AND epoch < 99", ch.0, c.epoch as i64);
        sql!(s, "UPDATE channels SET epoch = $2 WHERE id = $1 AND epoch = 99", ch.0, c.epoch as i64);
        let sent = anna.send(ch, Content::text("nur fuer ben")).await;
        let v = view(&anna, ch).await;
        println!("{name}: {:?}; strangers {:?}, can read {:?}", code(sent), v.strangers, v.can_read);
        if v.can_read.iter().any(|u| u.name() == "mallory") {
            assert_eq!(v.strangers.len(), 1, "the app says who is too many");
            assert_eq!(code(anna.send(ch, Content::text("nur fuer ben")).await), "strangers");
            assert_eq!(code(anna.upload(ch, "a.txt", "text/plain", None, vec![1], false).await), "strangers");
        }
        // Whatever the spy can work out, it reads nothing, neither new nor old.
        let mut known = vec![spy.epoch_key(ch).unwrap()];
        for p in sqlx::query_scalar::<_, Value>("SELECT payload FROM events WHERE channel_id = $1 AND kind = 'commit' ORDER BY seq").bind(ch.0).fetch_all(&s.app.store.pool).await.unwrap() {
            let p: CommitPayload = serde_json::from_value(p).unwrap();
            if spy.epoch(ch).is_some_and(|e| p.epoch == e + 1) && spy.apply(ch, &p.commit).is_ok() && let Ok(k) = spy.epoch_key(ch) { known.push(k); }
        }
        let links: Vec<Value> = sqlx::query_scalar("SELECT payload FROM events WHERE channel_id = $1 AND kind = 'epoch_link'").bind(ch.0).fetch_all(&s.app.store.pool).await.unwrap();
        let links: Vec<EpochLinkPayload> = links.into_iter().map(|l| serde_json::from_value(l).unwrap()).collect();
        for _ in 0..3 { let more: Vec<_> = known.iter().flat_map(|k| links.iter().filter_map(|l| message::open_link(ch, k, l).ok())).collect(); known.extend(more); known.dedup(); }
        for (id, p) in sqlx::query_as::<_, (sqlx::types::Uuid, Value)>("SELECT id, payload FROM events WHERE channel_id = $1 AND kind = 'encrypted'").bind(ch.0).fetch_all(&s.app.store.pool).await.unwrap() {
            let p: EncryptedPayload = serde_json::from_value(p).unwrap();
            assert!(known.iter().all(|k| message::open_content(Suite(s.app.cfg.profile), k, ch, EventId(id), &p).is_err()), "{name}: the spy reads along");
        }
        assert!(texts(&anna, ch).await.contains(&"von frueher".to_owned()), "what was readable stays readable");
    }
    s.stop().await;
}

#[tokio::test]
async fn no_server_turns_encryption_off() {
    let mut s = TestServer::start("a.test").await;
    let store = disk();
    let anna = with(&s, "anna", store.clone()).await;
    let ch = anna.create_channel(channel("Vorstand", SecurityLevel::Protected)).await.unwrap();
    anna.send(ch, Content::text("eins")).await.unwrap();
    for (i, hub) in ["a.test", "b.test"].into_iter().enumerate() {
        sql!(s, "UPDATE channels SET level = 'open', hub = $2, version = version + 1 WHERE id = $1", ch.0, hub);
        // In the same run, after a restart, on a new device, and after the server came back from a backup.
        let again = Client::resume(store.clone()).await.unwrap().unwrap();
        let phone = if i == 0 { Some(login(&s, "anna").await) } else { None };
        for c in [Some(&anna), Some(&again), phone.as_ref()].into_iter().flatten() {
            sync(c).await;
            let v = view(c, ch).await;
            assert!(v.level_changed && v.info.level.is_e2ee());
            assert_eq!(code(c.send(ch, Content::text("klartext")).await), "level_changed");
            assert_eq!(code(c.upload(ch, "a.txt", "text/plain", None, b"klartext".to_vec(), false).await), "level_changed");
        }
        sql!(s, "UPDATE channels SET level = 'protected', hub = 'a.test', version = version + 1 WHERE id = $1", ch.0);
    }
    assert!(!in_clear(&s, "klartext").await);
    sync(&anna).await;
    assert!(!view(&anna, ch).await.level_changed);

    let file = std::env::temp_dir().join(format!("relay-{}.backup", DeviceId::new()));
    let f = std::fs::File::create(&file).unwrap();
    s.app.store.backup(&s.app.cfg.master_key, &s.app.cfg.data_dir, tokio::fs::File::from_std(f)).await.unwrap();
    s = s.restore(&file).await;
    let _ = std::fs::remove_file(file);
    sql!(s, "UPDATE channels SET level = 'open', version = version + 1 WHERE id = $1", ch.0);
    sync(&anna).await;
    assert_eq!(code(anna.send(ch, Content::text("klartext")).await), "level_changed");
    assert!(!in_clear(&s, "klartext").await);
    s.stop().await;
}

/// The mark "restored from a backup" makes devices join anew. It must not make them forget.
#[tokio::test]
async fn a_server_that_only_says_it_was_restored_gains_nothing() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, ch) = pair(&s, SecurityLevel::Confidential).await;
    anna.send(ch, Content::text("eins")).await.unwrap();
    assert_eq!(texts(&ben, ch).await, ["eins"]);
    let file = std::env::temp_dir().join(format!("relay-{}.backup", DeviceId::new()));
    let f = std::fs::File::create(&file).unwrap();
    s.app.store.backup(&s.app.cfg.master_key, &s.app.cfg.data_dir, tokio::fs::File::from_std(f)).await.unwrap();
    let s = s.restore(&file).await;
    let _ = std::fs::remove_file(file);

    // It claims an early state, and has a group of its own ready for Ben with somebody new in it.
    sql!(s, "UPDATE channels SET restored_epoch = 0 WHERE id = $1", ch.0);
    sql!(s, "DELETE FROM vault");
    let mallory = Account::create("@mallory:a.test".parse().unwrap(), Suite(s.app.cfg.profile)).unwrap();
    let spy = Device::create(&mallory, DeviceId::new()).unwrap();
    spy.create_group(ch).unwrap();
    let ben_device: (sqlx::types::Uuid, Vec<u8>, Vec<u8>) = sqlx::query_as("SELECT d.id, k.package, u.identity_key FROM users u JOIN devices d ON d.user_id = u.id JOIN key_packages k ON k.device_id = d.id WHERE u.username = 'ben' AND NOT k.last_resort LIMIT 1").fetch_one(&s.app.store.pool).await.unwrap();
    let keys = ClaimedKeys { user: ben.me().await, identity_key: ben_device.2.into(), devices: vec![ClaimedDevice { device: DeviceId(ben_device.0), key_package: ben_device.1.into() }] };
    let c = spy.change(ch, &[keys], |_| false).unwrap();
    spy.confirm(ch).unwrap();
    list(&s, ch, "mallory").await;
    sql!(s, "UPDATE channels SET group_info = $2, epoch = $3, version = version + 1 WHERE id = $1", ch.0, c.group_info.0.clone(), c.epoch as i64);
    sync(&ben).await;
    let v = view(&ben, ch).await;
    assert_eq!(v.strangers.iter().map(|u| u.name()).collect::<Vec<_>>(), ["mallory"]);
    assert_eq!(code(ben.send(ch, Content::text("geheim")).await), "strangers");
    assert_eq!(texts(&ben, ch).await, ["eins"], "the keys are still there");
    // Somebody checked, for example because the backup was real and the person had been added again.
    ben.accept_readers(ch, &v.strangers).await.unwrap();
    assert!(view(&ben, ch).await.strangers.is_empty());
    ben.send(ch, Content::text("jetzt schon")).await.unwrap();
    s.stop().await;
}

#[tokio::test]
async fn what_the_server_makes_of_a_new_channel_is_compared() {
    let s = TestServer::start("a.test").await;
    let (anna, ben) = (new(&s, "anna").await, new(&s, "ben").await);
    for (level, kind) in [("open", "channel"), ("protected", "channel"), ("confidential", "direct")] {
        sql!(s, "CREATE OR REPLACE FUNCTION weaker() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN NEW.level := (SELECT comment FROM weaker_to LIMIT 1); NEW.kind := (SELECT kind FROM weaker_to LIMIT 1); RETURN NEW; END $$");
        sql!(s, "DROP TABLE IF EXISTS weaker_to");
        sql!(s, "CREATE TABLE weaker_to (comment text, kind text)");
        sql!(s, "INSERT INTO weaker_to VALUES ($1,$2)", level, kind);
        sql!(s, "DROP TRIGGER IF EXISTS weaker ON channels");
        sql!(s, "CREATE TRIGGER weaker BEFORE INSERT ON channels FOR EACH ROW EXECUTE FUNCTION weaker()");
        let wanted = CreateChannel { members: vec![ben.me().await], ..channel("Vorstand", SecurityLevel::Confidential) };
        assert_eq!(code(anna.create_channel(wanted).await), "level_changed", "{level} {kind}");
    }
    s.stop().await;
}

/// A single member, even one who may only read, must not be able to break a channel for everybody.
#[tokio::test]
async fn the_server_refuses_changes_that_break_a_group_or_go_too_far() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, ch) = pair(&s, SecurityLevel::Protected).await;
    let (eves, franks) = (disk(), disk());
    let (eve, frank) = (with(&s, "eve", eves.clone()).await, with(&s, "frank", franks.clone()).await);
    anna.add_member(ch, &eve.me().await, Role::Reader).await.unwrap();
    anna.add_member(ch, &frank.me().await, Role::Member).await.unwrap();
    for c in [&anna, &ben, &eve, &frank] { sync(c).await }
    let base = epoch(&s, ch).await;
    let path = format!("/v1/channels/{ch}/commits");
    let junk = B64(vec![0; 40]);
    let r = eve.api("POST", &path, &json!({ "base_epoch": base, "epoch": base + 1, "commit": junk, "group_info": junk })).await;
    assert_eq!(code(r), "bad_request");

    let (e, f) = (device_of(&eves).await, device_of(&franks).await);
    let ben_addr = ben.me().await;
    let refused = async |who: &Client, d: &Device, c: &Change, members: Value, why: &str| {
        let r = who.api("POST", &path, &commit(base, c, members)).await;
        assert!(matches!(code(r).as_str(), "forbidden" | "bad_request"), "{why}");
        d.abandon(ch).unwrap();
    };
    // Right in form, but without the right to do it.
    for (who, d) in [(&eve, &e), (&frank, &f)] {
        refused(who, d, &d.change(ch, &[], |c| c.user == ben_addr).unwrap(), json!([]), "removes a member").await;
    }
    let claim = async |c: &Client, who: &str| -> ClaimedKeys { serde_json::from_value(c.api("POST", "/v1/keys/claim", &json!({ "user": who })).await.unwrap()).unwrap() };
    let _gustav = new(&s, "gustav").await;
    let g = claim(&frank, "@gustav:a.test").await;
    refused(&frank, &f, &f.change(ch, std::slice::from_ref(&g), |_| false).unwrap(), json!([]), "somebody who is not a member").await;
    refused(&eve, &e, &e.change(ch, std::slice::from_ref(&g), |_| false).unwrap(), json!([{ "user": "@gustav:a.test", "role": "member" }]), "a reader adds people").await;
    // Somebody who only says they are Gustav.
    let false_one = Account::create(g.user.clone(), Suite(s.app.cfg.profile)).unwrap();
    let fd = Device::create(&false_one, DeviceId::new()).unwrap();
    let fk = ClaimedKeys { user: g.user.clone(), identity_key: false_one.identity.public.clone().into(), devices: vec![ClaimedDevice { device: fd.id(), key_package: fd.key_package(false).unwrap() }] };
    refused(&frank, &f, &f.change(ch, &[fk], |_| false).unwrap(), json!([{ "user": "@gustav:a.test", "role": "member" }]), "a wrong Gustav").await;
    // A change of somebody else, one without its welcome, one with the wrong description.
    let fine = f.change(ch, std::slice::from_ref(&g), |_| false).unwrap();
    let member = json!([{ "user": "@gustav:a.test", "role": "member" }]);
    refused(&eve, &e, &fine, member.clone(), "in another name").await;
    for bad in [Change { welcome: None, ..fine.clone() }, Change { welcome_for: vec![], ..fine.clone() }, Change { group_info: junk.clone(), ..fine.clone() }, Change { epoch: fine.epoch + 1, ..fine.clone() }] {
        assert_eq!(code(frank.api("POST", &path, &commit(base, &bad, member.clone())).await), "bad_request");
    }
    frank.api("POST", &path, &commit(base, &fine, member)).await.unwrap();

    // One of two devices of Ben, although it is signed in.
    let phone = login(&s, "ben").await;
    sync(&phone).await;
    sync(&frank).await;
    let (base, f) = (epoch(&s, ch).await, device_of(&franks).await);
    let of_ben: Vec<DeviceId> = f.members(ch).unwrap().into_iter().filter(|c| c.user == ben_addr).map(|c| c.device).collect();
    assert_eq!(of_ben.len(), 2);
    let r = frank.api("POST", &path, &commit(base, &f.change(ch, &[], |c| c.device == of_ben[0]).unwrap(), json!([]))).await;
    assert_eq!(code(r), "forbidden");

    // In a direct chat, nobody puts the other one out or uses up the numbers of the epochs.
    let d = frank.create_channel(CreateChannel { kind: ChannelKind::Direct, name: String::new(), members: vec![ben.me().await], ..channel("", SecurityLevel::Protected) }).await.unwrap();
    sync(&ben).await; sync(&frank).await;
    let (base, f, path) = (epoch(&s, d).await, device_of(&franks).await, format!("/v1/channels/{d}/commits"));
    let r = frank.api("POST", &path, &commit(base, &f.change(d, &[], |c| c.user == ben_addr).unwrap(), json!([]))).await;
    assert_eq!(code(r), "forbidden");
    f.abandon(d).unwrap();
    let far = f.renew_group(d, base as u64 + 1000, &[]).unwrap();
    let mut p = commit(base, &far, json!([]));
    p["renew"] = json!(true);
    assert_eq!(code(frank.api("POST", &path, &p).await), "bad_request");

    // Nothing is broken.
    for c in [&anna, &ben, &frank] {
        sync(c).await;
        c.send(ch, Content::text("geht")).await.unwrap();
    }
    assert_eq!(texts(&eve, ch).await.len(), 3);
    s.stop().await;
}

/// A damaged group, for example after an attack on an older server, can be repaired.
#[tokio::test]
async fn damaged_encryption_can_be_set_up_anew() {
    let s = TestServer::start("a.test").await;
    for (level, name) in [(SecurityLevel::Protected, "p"), (SecurityLevel::Confidential, "c")] {
        let (anna, ben, eve) = (new(&s, &format!("anna{name}")).await, new(&s, &format!("ben{name}")).await, new(&s, &format!("eve{name}")).await);
        let ch = anna.create_channel(channel("Vorstand", level)).await.unwrap();
        anna.add_members(ch, &[ben.me().await, eve.me().await], Role::Member).await.unwrap();
        ben.send(ch, Content::text("von frueher")).await.unwrap();
        for c in [&anna, &ben, &eve] { sync(c).await }
        let e = epoch(&s, ch).await;
        let junk = B64(vec![0; 40]);
        sql!(s, "UPDATE channels SET epoch = $2, group_info = $3 WHERE id = $1", ch.0, e + 1, junk.0.clone());
        plant(&s, ch, "commit", "@eve:a.test", CommitPayload { epoch: e as u64 + 1, commit: junk.clone(), welcome: None, welcome_for: vec![] }).await;
        for c in [&anna, &ben] {
            assert_eq!(texts(c, ch).await, ["von frueher"]);
            assert!(view(c, ch).await.broken);
            assert_eq!(code(c.send(ch, Content::text("geht das?")).await), "broken");
        }
        assert!(view(&anna, ch).await.can.renew && !view(&ben, ch).await.can.renew);
        assert_eq!(code(ben.renew_encryption(ch).await), "not_allowed");
        anna.renew_encryption(ch).await.unwrap();
        for c in [&anna, &ben, &eve] {
            sync(c).await;
            let v = view(c, ch).await;
            assert!(!v.broken && v.can_read.len() == 3 && v.strangers.is_empty(), "{v:?}");
            c.send(ch, Content::text("wieder da")).await.unwrap();
            assert!(c.timeline(ch).await.messages.iter().any(|m| m.system == Some(System::Renewed)));
        }
        for c in [&anna, &ben, &eve] { assert_eq!(texts(c, ch).await.len(), 4); }
        // A new device of Ben finds everything.
        let phone = login(&s, &format!("ben{name}")).await;
        assert_eq!(texts(&phone, ch).await.len(), 4);
        phone.send(ch, Content::text("vom Telefon")).await.unwrap();
        assert!(texts(&anna, ch).await.contains(&"vom Telefon".to_owned()));
    }
    s.stop().await;
}

/// Any member can write a link to the key of the period before. A wrong one must not hide messages.
#[tokio::test]
async fn a_wrong_history_link_does_no_harm() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, ch) = pair(&s, SecurityLevel::Protected).await;
    let eves = disk();
    let eve = with(&s, "eve", eves.clone()).await;
    anna.add_member(ch, &eve.me().await, Role::Reader).await.unwrap();
    anna.send(ch, Content::text("eins")).await.unwrap();
    sync(&eve).await; sync(&ben).await;
    ben.send(ch, Content::text("zwei")).await.unwrap();
    let e = epoch(&s, ch).await as u64;
    anna.add_member(ch, &new(&s, "dora").await.me().await, Role::Member).await.unwrap();
    sync(&eve).await;
    let d = device_of(&eves).await;
    let wrong = message::seal_link(ch, e + 1, &d.epoch_key(ch).unwrap(), &Key::generate());
    let link = async |c: &Client, sealed: &B64| c.api("POST", &format!("/v1/channels/{ch}/events"), &json!({ "kind": "epoch_link", "id": EventId::new(), "epoch": e + 1, "sealed": sealed })).await;
    link(&eve, &wrong).await.unwrap();
    assert_eq!(code(link(&eve, &wrong).await), "conflict", "one is enough");
    // The worst case: only the wrong one is left when the next people look.
    sql!(s, "DELETE FROM events WHERE channel_id = $1 AND kind = 'epoch_link' AND (payload->>'epoch')::bigint = $2 AND sender <> '@eve:a.test'", ch.0, e as i64 + 1);
    let carl = new(&s, "carl").await;
    anna.add_member(ch, &carl.me().await, Role::Member).await.unwrap();
    sync(&carl).await;
    assert!(texts(&carl, ch).await.is_empty());
    // A new device of Ben has the right key from his archive, and the wrong link does not displace it.
    assert_eq!(texts(&login(&s, "ben").await, ch).await, ["eins", "zwei"]);
    // His first one comes online, notices the wrong link and adds a right one.
    sync(&ben).await;
    assert_eq!(texts(&carl, ch).await, ["eins", "zwei"]);
    assert_eq!(texts(&login(&s, "carl").await, ch).await, ["eins", "zwei"]);
    s.stop().await;
}
