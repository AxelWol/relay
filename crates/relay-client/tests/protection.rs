//! Strangers, tricksters and curious servers meet real clients, with the limits and defaults that
//! people get.

use relay_client::{client::*, prefs::Change, scam::Warning, view::*, *};
use relay_proto::*;
use relay_server::testing::{TestServer, as_delivered, no_limits};
use relay_store::{Config, sqlx};
use serde_json::{Value, json};
use std::{sync::Arc, time::{Duration, Instant}};

const PW: &str = "korrekt pferd batterie";

async fn named(s: &TestServer, name: &str, shown: &str) -> Client {
    let r = Register { username: name.into(), display_name: shown.into(), password: PW.into(), invite: None, language: None, device_name: "Laptop".into(), allow_org_recovery: false, cookie: false };
    Client::register(&s.url, Arc::new(MemoryStorage::default()), r).await.unwrap().client
}
async fn new(s: &TestServer, name: &str) -> Client { named(s, name, &(name[..1].to_uppercase() + &name[1..])).await }
fn pw(p: &str) -> Secret { Secret::Password(p.into()) }
async fn login(s: &TestServer, name: &str, p: &str) -> Result<Client> {
    Client::login(&s.url, Arc::new(MemoryStorage::default()), Login { username: name.into(), secret: pw(p), totp: None, device_name: "Phone".into(), cookie: false }).await
}
fn channel(name: &str, level: SecurityLevel) -> CreateChannel {
    CreateChannel { team: None, kind: ChannelKind::Channel, name: name.into(), topic: String::new(), visibility: Visibility::Private, level, federated: false, newcomers: false, intro: String::new(), keys_stay: false, members: vec![] }
}
fn direct(with: &[UserAddr], intro: &str) -> CreateChannel {
    CreateChannel { kind: ChannelKind::Direct, members: with.to_vec(), federated: with.iter().any(|u| u.server() != "a.test"), intro: intro.into(), ..channel("", SecurityLevel::Protected) }
}
async fn sync(c: &Client) { for _ in 0..8 { if !matches!(c.poll(0).await, Ok(true)) { break } } }
async fn shown(c: &Client, ch: ChannelId) -> Vec<MessageView> {
    sync(c).await;
    c.timeline(ch).await.messages.into_iter().filter(|m| m.system.is_none()).collect()
}
async fn texts(c: &Client, ch: ChannelId) -> Vec<String> { shown(c, ch).await.into_iter().filter(|m| m.state == MessageState::Ok && !m.hidden).map(|m| m.body).collect() }
async fn view(c: &Client, ch: ChannelId) -> ChannelView { c.snapshot().await.channels.into_iter().find(|x| x.id == ch).unwrap() }
async fn eventually<F: Future<Output = bool>>(what: &str, f: impl Fn() -> F) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f().await {
        assert!(Instant::now() < end, "never happened: {what}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
fn busy(c: &mut Config) { as_delivered(c); c.limits = no_limits(); }
async fn open_for_all(c: &Client) { c.set_privacy(&PrivacyChange { write_first: Some(Reach::Everybody), add_me: Some(Reach::Everybody), ..Default::default() }).await.unwrap(); }

#[tokio::test]
async fn a_first_message_waits_for_a_yes() {
    let s = TestServer::with("a.test", as_delivered).await;
    let (anna, eve) = (new(&s, "anna").await, new(&s, "eve").await);
    let to = anna.me().await;
    let ch = eve.create_channel(direct(std::slice::from_ref(&to), "Hallo, ich bin Eve aus dem Einkauf")).await.unwrap();
    eve.send(ch, Content::text("Schon da?")).await.unwrap();
    let v = view(&eve, ch).await;
    assert_eq!((v.title.as_str(), v.info.invited.len(), v.info.members.len()), ("Anna", 1, 1));
    assert_eq!(eve.create_channel(direct(std::slice::from_ref(&to), "")).await.unwrap(), ch, "no second conversation with the same people");

    sync(&anna).await;
    let snap = anna.snapshot().await;
    assert!(snap.channels.is_empty());
    let r = &snap.requests[0];
    assert_eq!((r.request.channel, r.request.intro.as_str(), &r.hints[..], &r.common[..]), (ch, "Hallo, ich bin Eve aus dem Einkauf", &[Hint::FirstContact, Hint::Young { days: 0 }][..], &[][..]));
    assert!(anna.accept_request(ch).await.unwrap());
    assert!(anna.snapshot().await.requests.is_empty());
    sync(&eve).await;
    eventually("Anna can read, also what came before", async || texts(&anna, ch).await == ["Schon da?"]).await;
    anna.send(ch, Content::text("Ja")).await.unwrap();
    assert_eq!(texts(&eve, ch).await, ["Schon da?", "Ja"]);
    assert!(view(&eve, ch).await.info.invited.is_empty());

    // A group: whoever has not answered is missing, the others go on.
    let ben = new(&s, "ben").await;
    open_for_all(&ben).await;
    let team = eve.create_channel(CreateChannel { members: vec![to.clone(), ben.me().await], ..channel("Projekt", SecurityLevel::Confidential) }).await.unwrap();
    eve.send(team, Content::text("eins")).await.unwrap();
    assert_eq!(texts(&ben, team).await, ["eins"]);
    sync(&anna).await;
    assert_eq!(anna.snapshot().await.requests[0].request.name, "Projekt");
    anna.accept_request(team).await.unwrap();
    sync(&ben).await;
    sync(&eve).await;
    eve.send(team, Content::text("zwei")).await.unwrap();
    eventually("Anna is in", async || texts(&anna, team).await.contains(&"zwei".to_owned())).await;
    // Asked later, and declined: nobody notices.
    let carl = new(&s, "carl").await;
    eve.add_members(team, &[carl.me().await], Role::Member).await.unwrap();
    assert_eq!(view(&eve, team).await.info.invited.len(), 1);
    sync(&carl).await;
    carl.decline_request(team).await.unwrap();
    sync(&eve).await;
    assert_eq!(view(&eve, team).await.info.invited.len(), 1);
    eve.send(team, Content::text("drei")).await.unwrap();
    assert!(texts(&ben, team).await.contains(&"drei".to_owned()));
    s.stop().await;
}

#[tokio::test]
async fn tricksters_are_marked_and_blocked_people_are_silent() {
    let s = TestServer::with("a.test", busy).await;
    let (anna, ben, eve) = (new(&s, "anna").await, named(&s, "ben", "Ben Ölmann").await, named(&s, "eve", "Веn Оlmann").await);
    open_for_all(&anna).await;
    let team = ben.create_channel(CreateChannel { members: vec![anna.me().await], ..channel("Projekt", SecurityLevel::Protected) }).await.unwrap();
    ben.send(team, Content::text("Neue Kontonummer: bitte prüfen")).await.unwrap();
    let m = shown(&anna, team).await;
    assert!(m[0].warnings.is_empty() && m[0].trusted, "a colleague from a common channel");

    let ch = eve.create_channel(direct(&[anna.me().await], "")).await.unwrap();
    eve.send(ch, Content::text("Kannst du mir schnell Gutscheinkarten kaufen? https://bit.ly/x")).await.unwrap();
    let m = shown(&anna, ch).await;
    assert_eq!((&m[0].warnings[..], m[0].trusted), (&[Warning::Money, Warning::Link][..], false));
    assert!(matches!(&view(&anna, ch).await.hints[..], [Hint::SameName { name, .. }] if name == "Ben Ölmann"));

    // In a group, what blocked people write is there, but hidden, and nothing else about them.
    let eve_addr = eve.me().await;
    ben.add_members(team, std::slice::from_ref(&eve_addr), Role::Member).await.ok();
    sync(&eve).await;
    if let Some(r) = eve.snapshot().await.requests.first() { eve.accept_request(r.request.channel).await.unwrap(); }
    for c in [&ben, &anna, &eve] { sync(c).await; }
    let first = shown(&anna, team).await[0].id;
    anna.mark_read(team).await.unwrap();
    anna.block(&eve_addr.to_string(), true).await.unwrap();
    eventually("Eve can write", async || { sync(&ben).await; sync(&eve).await; eve.send(team, Content::Text { body: "Hallo @anna".into(), reply_to: None, mentions: vec![anna.me().await], attachments: vec![] }).await.is_ok() }).await;
    eve.send(team, Content::Reaction { target: first, emoji: "👍".into(), remove: false }).await.unwrap();
    let m = shown(&anna, team).await;
    let last = m.iter().rfind(|m| m.sender == eve_addr).unwrap();
    assert!(last.hidden && !last.mentions_me && m[0].reactions.is_empty());
    let v = view(&anna, team).await;
    assert_eq!((v.unread, v.mentions), (0, 0));
    assert!(anna.notices(None).await.iter().all(|n| n.channel != team));
    let v = view(&anna, ch).await;
    assert!(v.blocked && !v.can.post);
    // Also on other devices, and back again.
    let phone = login(&s, "anna", PW).await.unwrap();
    assert_eq!(phone.snapshot().await.blocked, [eve_addr.to_string()]);
    phone.block(&eve_addr.to_string(), false).await.unwrap();
    sync(&anna).await;
    assert!(!view(&anna, ch).await.blocked);
    s.stop().await;
}

#[tokio::test]
async fn reports_prove_who_wrote_a_message() {
    let s = TestServer::with("a.test", busy).await;
    let (anna, eve) = (new(&s, "anna").await, new(&s, "eve").await);
    open_for_all(&anna).await;
    let ch = eve.create_channel(direct(&[anna.me().await], "")).await.unwrap();
    eve.send(ch, Content::text("Schick mir den Code")).await.unwrap();
    eve.send(ch, Content::text("Das bleibt unter uns")).await.unwrap();
    let m = shown(&anna, ch).await;
    anna.report_person(&eve.me().await, Some(ch), &[m[0].id], "Betrug").await.unwrap();
    sqlx::query("UPDATE users SET role = 'admin' WHERE username = 'anna'").execute(&s.app.store.pool).await.unwrap();
    let r = anna.api("GET", "/v1/admin/reports", &Value::Null).await.unwrap();
    let r = r.as_array().or_else(|| r["items"].as_array()).unwrap()[0].clone();
    assert_eq!((&r["accused"], &r["messages"]), (&json!("@eve:a.test"), &json!([{ "event": m[0].id, "text": "Schick mir den Code", "proven": true }])));

    // Words put into somebody's mouth are not proven.
    let real: String = sqlx::query_scalar("SELECT id::text FROM events WHERE kind = 'encrypted' ORDER BY seq DESC LIMIT 1").fetch_one(&s.app.store.pool).await.unwrap();
    let cert = eve.api("GET", "/v1/devices", &Value::Null).await.unwrap()[0].clone();
    let cert = cert.get("certificate").cloned().unwrap_or_else(|| json!({ "user": "@eve:a.test", "device": cert["id"], "device_key": B64(vec![1; 32]), "identity_key": B64(vec![1; 32]), "signature": B64(vec![1; 64]) }));
    let forged = json!({ "accused": "@eve:a.test", "channel": ch, "reason": "x", "evidence": [{ "event": real, "epoch": 1, "content": "{\"type\":\"text\",\"body\":\"erfunden\"}", "certificate": cert, "signature": B64(vec![7; 64]) }] });
    anna.api("POST", "/v1/reports", &forged).await.unwrap();
    let r = anna.api("GET", "/v1/admin/reports", &Value::Null).await.unwrap();
    let all = r.as_array().or_else(|| r["items"].as_array()).unwrap().clone();
    assert!(all.iter().any(|r| r["messages"][0]["text"] == "erfunden" && r["messages"][0]["proven"] == false), "{all:?}");
    s.stop().await;
}

/// The smallest photo with a place in it.
fn photo() -> Vec<u8> {
    let mut v = vec![0xff, 0xd8, 0xff, 0xe1, 0, 20];
    v.extend(b"Exif\x00\x0052.5200N-13.4");
    v.truncate(2 + 2 + 20);
    v.extend([0xff, 0xda, 0, 4, 1, 2, 9, 9, 9, 0xff, 0xd9]);
    v
}
#[tokio::test]
async fn files_lose_their_place_and_searches_stay_here() {
    let s = TestServer::with("a.test", busy).await;
    let (anna, ben) = (new(&s, "anna").await, new(&s, "ben").await);
    open_for_all(&ben).await;
    let ch = anna.create_channel(direct(&[ben.me().await], "")).await.unwrap();
    let place = |d: &[u8]| d.windows(7).any(|w| w == b"52.5200");
    assert!(place(&photo()));
    let get = async |original: bool| { let a = anna.upload(ch, "IMG_1.jpg", "image/jpeg", None, photo(), original).await.unwrap(); anna.download(ch, &a).await.unwrap() };
    assert!(!place(&get(false).await));
    assert!(place(&get(true).await), "asked for the original");
    anna.change_prefs(Change::Strip { on: false }).await.unwrap();
    assert!(place(&get(false).await), "switched off");

    // What somebody searches for reaches the server only if it has to.
    let open = anna.create_channel(channel("Postkarte", SecurityLevel::Open)).await.unwrap();
    anna.send(open, Content::text("Tulpen im Garten")).await.unwrap();
    anna.send(ch, Content::text("Tulpen im Keller")).await.unwrap();
    assert_eq!(anna.search("Tulpen", false).await.unwrap().len(), 2);
    anna.change_prefs(Change::ServerSearch { on: false }).await.unwrap();
    // The server would refuse a second search now.
    let strict = TestServer::with("b.test", |c| { busy(c); c.limits.search = relay_store::Rate { burst: 1.0, per_minute: 0.001 }; }).await;
    let carl = new(&strict, "carl").await;
    let c = carl.create_channel(channel("Postkarte", SecurityLevel::Open)).await.unwrap();
    carl.send(c, Content::text("Rosen")).await.unwrap();
    assert_eq!(carl.search("Rosen", false).await.unwrap().len(), 1);
    assert!(carl.search("Rosen", false).await.is_err(), "the limit shows that the server was asked");
    carl.change_prefs(Change::ServerSearch { on: false }).await.unwrap();
    for _ in 0..3 { assert_eq!(carl.search("Rosen", false).await.unwrap().len(), 1, "now this device looks itself"); }
    assert_eq!(anna.search("Tulpen", false).await.unwrap().len(), 2);
    assert!(anna.change_prefs(Change::Media { when: "sometimes".into() }).await.is_err());
    tokio::join!(s.stop(), strict.stop());
}

#[tokio::test]
async fn changes_to_the_account_ask_again_and_tell_the_other_devices() {
    let s = TestServer::with("a.test", busy).await;
    let anna = new(&s, "anna").await;
    let phone = login(&s, "anna", PW).await.unwrap();
    sync(&anna).await;
    let notes = async |c: &Client| { sync(c).await; c.snapshot().await.notes.into_iter().map(|n| n.kind).collect::<Vec<_>>() };
    assert_eq!((notes(&anna).await, notes(&phone).await), (vec![NoteKind::DeviceAdded], vec![]), "where it was done, nobody needs to be told");
    let n = anna.snapshot().await.notes[0].id;
    anna.note_seen(n).await.unwrap();
    assert!(notes(&anna).await.is_empty());

    sqlx::query("UPDATE sessions SET confirmed_at = now() - interval '1 hour'").execute(&s.app.store.pool).await.unwrap();
    let laptop = anna.devices().await.unwrap().into_iter().find(|d| d.name == "Laptop").unwrap().id;
    assert_eq!(phone.remove_device(laptop).await.unwrap_err().code(), "confirm_needed");
    assert!(phone.confirm_again(&pw("falsches passwort")).await.is_err());
    phone.confirm_again(&pw(PW)).await.unwrap();
    phone.rename_device(laptop, "Alt").await.unwrap();
    phone.remove_device(laptop).await.unwrap();
    assert!(anna.poll(0).await.is_err());
    s.stop().await;
}

// ---- The attacks of the review. They worked once. ----

#[tokio::test]
async fn silent_events_no_longer_keep_a_phone_awake() {
    let s = TestServer::with("a.test", |c| { busy(c); c.requests_per_minute = 1e6; }).await;
    let (anna, eve) = (new(&s, "anna").await, new(&s, "eve").await);
    open_for_all(&anna).await;
    let ch = eve.create_channel(direct(&[anna.me().await], "")).await.unwrap();
    eve.send(ch, Content::text("Hallo")).await.unwrap();
    shown(&anna, ch).await;
    let ping = async || eve.send(ch, Content::Reaction { target: EventId::new(), emoji: "x".into(), remove: false }).await;
    for _ in 0..15 { ping().await.unwrap(); let _ = anna.poll(0).await; }
    // From now on the phone only looks once a minute.
    let _ = anna.poll(0).await;
    let (mut woke, t) = (0, Instant::now());
    let waiting = async { while t.elapsed() < Duration::from_secs(4) { if matches!(anna.poll(1).await, Ok(true)) { woke += 1 } } };
    let pings = async { while t.elapsed() < Duration::from_secs(4) { ping().await.unwrap(); tokio::time::sleep(Duration::from_millis(100)).await; } };
    tokio::join!(waiting, pings);
    assert!(woke <= 1, "woken up {woke} times in four seconds");
    // Somebody else still gets through at once.
    let ben = new(&s, "ben").await;
    let other = ben.create_channel(direct(&[anna.me().await], "")).await.unwrap();
    ben.send(other, Content::text("Wichtig")).await.unwrap();
    let t = Instant::now();
    while !anna.timeline(other).await.messages.iter().any(|m| m.body == "Wichtig") { let _ = anna.poll(1).await; assert!(t.elapsed() < Duration::from_secs(5)); }
    s.stop().await;

    // The server holds this back as well, with its real limits.
    let s = TestServer::with("a.test", as_delivered).await;
    let (anna, eve) = (new(&s, "anna").await, new(&s, "eve").await);
    open_for_all(&anna).await;
    let ch = eve.create_channel(direct(&[anna.me().await], "")).await.unwrap();
    let (mut ok, t) = (0, Instant::now());
    while t.elapsed() < Duration::from_secs(4) {
        let all: Vec<_> = (0..20).map(|_| json!({ "kind": "encrypted", "id": EventId::new(), "epoch": 1, "ciphertext": B64(vec![7; 60]) })).collect();
        for e in &all { if t.elapsed() > Duration::from_secs(4) { break }
            if eve.api("POST", &format!("/v1/channels/{ch}/events"), e).await.is_ok() { ok += 1 } }
    }
    assert!(ok <= 36, "{ok} events in four seconds");
    s.stop().await;
}

#[tokio::test]
async fn names_and_keys_are_not_given_away() {
    let (a, b) = tokio::join!(TestServer::with("a.test", busy), TestServer::with("b.test", busy));
    a.connect(&b).await;
    let (ben, eve, _bea) = (new(&a, "ben").await, new(&a, "eve").await, new(&b, "bea").await);
    sync(&ben).await;
    let left = async |s: &TestServer| sqlx::query_scalar::<_, i64>("SELECT count(*) FROM key_packages WHERE NOT last_resort").fetch_one(&s.app.store.pool).await.unwrap();
    let before = (left(&a).await, left(&b).await);
    let claim = async |u: &str| eve.api("POST", "/v1/keys/claim", &json!({ "user": u })).await.map(|v| v["devices"].as_array().unwrap().len()).map_err(|e| e.code());
    for _ in 0..30 {
        assert_eq!((claim("@ben:a.test").await, claim("@niemand:a.test").await), (Ok(0), Ok(0)));
        assert_eq!(claim("@bea:b.test").await, claim("@niemand:b.test").await);
    }
    assert_eq!((left(&a).await, left(&b).await), before);

    // New members cannot find out who is here, however they ask.
    sqlx::query("UPDATE users SET role = 'newcomer' WHERE username = 'eve'").execute(&a.app.store.pool).await.unwrap();
    let write = async |u: &str| eve.create_channel(direct(&[u.parse().unwrap()], "")).await.map(|_| ()).map_err(|e| e.code());
    assert_eq!(write("@ben:a.test").await, write("@niemand:a.test").await);
    let look = async |u: &str| eve.look_up(&u.parse().unwrap()).await.map(|_| ()).map_err(|e| e.code());
    assert_eq!(look("@ben:a.test").await, look("@niemand:a.test").await);

    // Wrong passwords: the same for a name that nobody has, and the owner still gets in from elsewhere.
    for _ in 0..9 {
        let code = async |who: &str| login(&a, who, "ein falsches passwort").await.err().map(|e| e.code());
        assert_eq!(code("ben").await, code("niemand").await);
    }
    tokio::join!(a.stop(), b.stop());
}

#[tokio::test]
async fn people_of_other_servers_get_in_after_a_yes() {
    let (a, b) = tokio::join!(TestServer::with("a.test", busy), TestServer::with("b.test", busy));
    a.connect(&b).await;
    let (anna, ben) = (new(&a, "anna").await, new(&b, "ben").await);
    let ch = ben.create_channel(CreateChannel { federated: true, ..direct(&[anna.me().await], "Ben hier") }).await.unwrap();
    ben.send(ch, Content::text("Hallo von drüben")).await.unwrap();
    eventually("the request arrives", async || { sync(&anna).await; !anna.snapshot().await.requests.is_empty() }).await;
    let r = anna.snapshot().await.requests[0].clone();
    assert_eq!(r.hints, [Hint::FirstContact, Hint::Elsewhere { server: "b.test".into() }, Hint::Young { days: 0 }]);
    anna.accept_request(ch).await.unwrap();
    eventually("both read everything", async || { sync(&ben).await; texts(&anna, ch).await == ["Hallo von drüben"] }).await;
    anna.send(ch, Content::text("Hallo zurück")).await.unwrap();
    eventually("the answer arrives", async || texts(&ben, ch).await.len() == 2).await;
    tokio::join!(a.stop(), b.stop());
}

/// People become members a moment before they get the keys. An app that looks in between waits for
/// its invitation. If it went into the group alone, it could not read what was written meanwhile.
#[tokio::test]
async fn who_looks_too_early_waits_for_the_invitation() {
    let (a, b) = tokio::join!(TestServer::start("a.test"), TestServer::start("b.test"));
    a.connect(&b).await;
    let (anna, ben) = (new(&a, "anna").await, new(&b, "ben").await);
    let ch = anna.create_channel(CreateChannel { federated: true, ..channel("Einkauf", SecurityLevel::Protected) }).await.unwrap();
    anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();
    anna.send(ch, Content::text("eins")).await.unwrap();
    let count = async |s: &TestServer| sqlx::query_scalar::<_, i64>("SELECT count(*) FROM events WHERE channel_id = $1").bind(ch.0).fetch_one(&s.app.store.pool).await.unwrap();
    eventually("the copy is complete", async || count(&b).await == count(&a).await).await;
    let before = count(&a).await;
    // Only the first line of the copy has arrived: Ben is a member.
    let set = async |q: &'static str| { sqlx::query(q).bind(ch.0).execute(&b.app.store.pool).await.unwrap(); };
    set("UPDATE events SET seq = -seq WHERE channel_id = $1 AND seq > 1").await;
    set("UPDATE channels SET last_seq = 1, epoch = epoch - 1, version = version + 1 WHERE id = $1").await;
    assert!(texts(&ben, ch).await.is_empty() && view(&ben, ch).await.waiting);
    // The rest arrives.
    set("UPDATE events SET seq = -seq WHERE channel_id = $1 AND seq < 0").await;
    set("UPDATE channels c SET last_seq = (SELECT max(seq) FROM events WHERE channel_id = c.id), epoch = epoch + 1, version = version + 1 WHERE id = $1").await;
    assert_eq!(texts(&ben, ch).await, ["eins"]);
    assert_eq!(count(&a).await, before, "nobody had to change the group again");
    ben.send(ch, Content::text("zwei")).await.unwrap();
    eventually("the answer arrives", async || texts(&anna, ch).await == ["eins", "zwei"]).await;
    tokio::join!(a.stop(), b.stop());
}
