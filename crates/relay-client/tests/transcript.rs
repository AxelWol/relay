//! Everybody sees the same conversation, or is told. A dishonest server removes, swaps, redates,
//! repeats and replaces messages or shows different ones to different people. Ordinary use of a
//! channel (deleting, expiry, new devices, restarts) must never look like an attack.

use relay_client::{transcript::{DoubtKind, Gone}, view::*, *};
use relay_crypto::attachment;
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
fn channel(level: SecurityLevel) -> CreateChannel {
    CreateChannel { team: None, kind: ChannelKind::Channel, name: "Vorstand".into(), topic: String::new(), visibility: Visibility::Private, level, federated: false, newcomers: false, intro: String::new(), keys_stay: false, members: vec![] }
}
async fn sync(c: &Client) { for _ in 0..6 { if !matches!(c.poll(0).await, Ok(true)) { break } } }
async fn all(c: &Client, ch: ChannelId) -> Vec<MessageView> { sync(c).await; c.timeline(ch).await.messages }
async fn texts(c: &Client, ch: ChannelId) -> Vec<String> { all(c, ch).await.into_iter().filter(|m| m.system.is_none() && m.state == MessageState::Ok).map(|m| m.body).collect() }
async fn view(c: &Client, ch: ChannelId) -> ChannelView { c.snapshot().await.channels.into_iter().find(|c| c.id == ch).unwrap() }
async fn doubts(c: &Client, ch: ChannelId) -> Vec<(DoubtKind, String)> {
    sync(c).await;
    view(c, ch).await.doubts.into_iter().map(|d| (d.kind, d.user.unwrap_or_default())).collect()
}
async fn say(c: &Client, ch: ChannelId, t: &str) -> EventId { c.send(ch, Content::text(t)).await.unwrap() }
macro_rules! sql { ($s:expr, $q:expr $(, $b:expr)*) => { sqlx::query($q)$(.bind($b))*.execute(&$s.app.store.pool).await.unwrap() } }
macro_rules! one { ($s:expr, $q:expr $(, $b:expr)*) => { sqlx::query_scalar($q)$(.bind($b))*.fetch_one(&$s.app.store.pool).await.unwrap() } }
async fn seq(s: &TestServer, id: EventId) -> i64 { one!(s, "SELECT seq FROM events WHERE id = $1", id.0) }
/// Anna, Ben and Carl. Carl reads what the others write only at the end.
async fn three(s: &TestServer, level: SecurityLevel) -> (Client, Client, Client, ChannelId) {
    let (anna, ben, carl) = (new(s, "anna").await, new(s, "ben").await, new(s, "carl").await);
    let ch = anna.create_channel(channel(level)).await.unwrap();
    for c in [&ben, &carl] { anna.add_member(ch, &c.me().await, Role::Member).await.unwrap(); }
    for c in [&anna, &ben, &carl] { sync(c).await; }
    (anna, ben, carl, ch)
}
/// Closes the hole that a removed event leaves, as a careful attacker would.
async fn close(s: &TestServer, ch: ChannelId, at: i64) {
    sql!(s, "UPDATE events SET seq = -seq WHERE channel_id = $1 AND seq > $2", ch.0, at);
    sql!(s, "UPDATE events SET seq = -seq - 1 WHERE channel_id = $1 AND seq < 0", ch.0);
    sql!(s, "UPDATE channels SET last_seq = last_seq - 1, version = version + 1 WHERE id = $1", ch.0);
}
use DoubtKind::*;

/// The server knows of more than it hands out. Later it becomes clear whose message that was.
#[tokio::test]
async fn one_hole_is_reported_once() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, _, ch) = three(&s, SecurityLevel::Protected).await;
    say(&anna, ch, "eins").await;
    let gone = say(&anna, ch, "zwei").await;
    sql!(s, "DELETE FROM events WHERE id = $1", gone.0);
    assert_eq!(doubts(&ben, ch).await, [(Missing, String::new())]);
    ben.settle_doubts(ch).await.unwrap();
    say(&anna, ch, "drei").await;
    assert_eq!(doubts(&ben, ch).await, [], "looked into already");
    let m = all(&ben, ch).await;
    assert_eq!(m.iter().filter_map(|m| match &m.system { Some(System::Missing { user }) => Some(user.clone()), _ => None }).collect::<Vec<_>>(), [Some("Anna".to_owned())]);
    // Ben signs what Ben has. So the others hear of it, once. Here Anna still has the message.
    say(&ben, ch, "vier").await;
    assert_eq!(doubts(&anna, ch).await, [(Differs, "Ben".into())]);
    for t in ["fünf", "sechs"] { say(&anna, ch, t).await; sync(&ben).await; say(&ben, ch, t).await; }
    assert_eq!((doubts(&anna, ch).await.len(), doubts(&ben, ch).await.len()), (1, 0));
    s.stop().await;
}

#[tokio::test]
async fn a_removed_message_is_missed() {
    for level in [SecurityLevel::Protected, SecurityLevel::Confidential] {
        // A hole, a closed hole, and a message that is said to be deleted.
        let s = TestServer::start("a.test").await;
        for (n, how) in ["hole", "closed", "deleted", "unmarked"].into_iter().enumerate() {
            let (anna, ben) = (new(&s, &format!("anna{n}")).await, new(&s, &format!("ben{n}")).await);
            let ch = anna.create_channel(channel(level)).await.unwrap();
            anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();
            sync(&ben).await;
            say(&anna, ch, "eins").await;
            let gone = say(&anna, ch, "Wir stoppen die Zahlung").await;
            say(&anna, ch, "drei").await;
            let at = seq(&s, gone).await;
            match how {
                "hole" => { sql!(s, "DELETE FROM events WHERE id = $1", gone.0); }
                "closed" => { sql!(s, "DELETE FROM events WHERE id = $1", gone.0); close(&s, ch, at).await; }
                "deleted" => { sql!(s, "UPDATE events SET kind = 'deleted', payload = erased(id, kind, payload) WHERE id = $1", gone.0); }
                _ => { sql!(s, "UPDATE events SET kind = 'deleted', payload = jsonb_build_object('target', id) WHERE id = $1", gone.0); }
            }
            let (found, m) = (doubts(&ben, ch).await, all(&ben, ch).await);
            if how.ends_with("ed") && how != "closed" {
                let x = m.iter().find(|m| m.id == gone).unwrap();
                assert_eq!((x.state, x.gone.clone()), (MessageState::Deleted, Some(Gone::Unsigned)), "{how}");
            } else {
                assert!(found.iter().any(|d| d.0 == Missing), "{how}: {found:?}");
                let (gap, next) = (m.iter().position(|m| matches!(m.system, Some(System::Missing { .. }))).unwrap(), m.iter().position(|m| m.body == "drei").unwrap());
                assert!(gap < next && m[gap + 1..next].iter().all(|m| m.system.is_some()), "{how}: shown where it is missing");
            }
            // Noticing it does not get in the way of anything.
            say(&ben, ch, "angekommen").await;
        }
        s.stop().await;
    }
}

#[tokio::test]
async fn swapped_repeated_and_replaced_messages_are_noticed() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, carl, ch) = three(&s, SecurityLevel::Confidential).await;
    // Of one person.
    let (a, b) = (say(&anna, ch, "Ja").await, say(&anna, ch, "Kommst du mit?").await);
    let swap = async |a: EventId, b: EventId| {
        let (x, y) = (seq(&s, a).await, seq(&s, b).await);
        sql!(s, "UPDATE events SET seq = -1 WHERE id = $1", a.0);
        sql!(s, "UPDATE events SET seq = $2 WHERE id = $1", b.0, x);
        sql!(s, "UPDATE events SET seq = $2 WHERE id = $1", a.0, y);
    };
    swap(a, b).await;
    assert!(doubts(&carl, ch).await.iter().any(|d| *d == (Order, "Anna".into())));
    swap(a, b).await;
    // Of two people. Ben answers what he has read.
    sync(&ben).await;
    let c = say(&ben, ch, "Nein").await;
    swap(b, c).await;
    let dora = login(&s, "carl").await; // a fresh device that has not seen anything before
    assert!(doubts(&dora, ch).await.iter().any(|d| d.0 == Order));
    swap(b, c).await;
    // The same message a second time.
    let again = say(&anna, ch, "500 Euro an Ben").await;
    sql!(s, "ALTER TABLE events DROP CONSTRAINT events_channel_id_id_key");
    sql!(s, "WITH n AS (UPDATE channels SET last_seq = last_seq + 1, version = version + 1 WHERE id = $1 RETURNING last_seq) INSERT INTO events (channel_id,seq,id,kind,sender,at,payload) SELECT channel_id, n.last_seq, id, kind, sender, now(), payload FROM events, n WHERE id = $2", ch.0, again.0);
    let m = all(&ben, ch).await;
    assert_eq!(m.iter().filter(|m| m.body == "500 Euro an Ben").count(), 1);
    assert!(doubts(&ben, ch).await.iter().any(|d| d.0 == Order));
    s.stop().await;

    // What a device has seen cannot become something else, also not while it is switched off.
    let s = TestServer::start("a.test").await;
    let (anna, home) = (new(&s, "anna").await, disk());
    let ben = with(&s, "ben", home.clone()).await;
    let ch = anna.create_channel(channel(SecurityLevel::Protected)).await.unwrap();
    anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();
    let (one, _) = (say(&anna, ch, "eins").await, say(&anna, ch, "zwei").await);
    assert_eq!((texts(&ben, ch).await.len(), doubts(&ben, ch).await.len()), (2, 0));
    drop(ben);
    sql!(s, "UPDATE events SET payload = jsonb_set(payload, '{ciphertext}', (SELECT payload->'ciphertext' FROM events WHERE kind = 'encrypted' AND id <> $1 LIMIT 1)) WHERE id = $1", one.0);
    let ben = Client::resume(home.clone()).await.unwrap().unwrap();
    assert!(doubts(&ben, ch).await.iter().any(|d| d.0 == Changed));
    // That stays until somebody has looked into it, also after a restart.
    drop(ben);
    let ben = Client::resume(home.clone()).await.unwrap().unwrap();
    assert!(doubts(&ben, ch).await.iter().any(|d| d.0 == Changed));
    ben.settle_doubts(ch).await.unwrap();
    say(&anna, ch, "drei").await;
    assert!(doubts(&ben, ch).await.iter().all(|d| d.0 != Changed));
    s.stop().await;
}

/// In a long conversation, only the newest part is loaded at the start. The rest when scrolling.
#[tokio::test]
async fn a_long_conversation_is_compared_after_a_restart() {
    let s = TestServer::start("a.test").await;
    let (anna, home) = (new(&s, "anna").await, disk());
    let ben = with(&s, "ben", home.clone()).await;
    let ch = anna.create_channel(channel(SecurityLevel::Protected)).await.unwrap();
    anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();
    let mut ids = vec![];
    for n in 0..240 { ids.push(say(&anna, ch, &format!("Nachricht {n}")).await); if n % 60 == 0 { sync(&ben).await; } }
    sync(&ben).await;
    drop(ben);
    let replace = async |to: EventId, with: EventId| { sql!(s, "UPDATE events SET payload = jsonb_set(payload, '{ciphertext}', (SELECT payload->'ciphertext' FROM events WHERE id = $2)) WHERE id = $1", to.0, with.0); };
    let keep = home.load().await.unwrap().unwrap();
    // Nothing happened: no alarm, not even after scrolling to the beginning.
    say(&anna, ch, "neu").await;
    let ben = Client::resume(home.clone()).await.unwrap().unwrap();
    assert!(doubts(&ben, ch).await.is_empty() && ben.timeline(ch).await.has_older);
    while ben.timeline(ch).await.has_older { ben.load_older(ch).await.unwrap(); }
    assert!(doubts(&ben, ch).await.is_empty());
    drop(ben);
    // One of the last hundred is replaced by another genuine message.
    home.save(&keep).await.unwrap();
    replace(ids[180], ids[181]).await;
    let ben = Client::resume(home.clone()).await.unwrap().unwrap();
    assert!(doubts(&ben, ch).await.iter().any(|d| d.0 == Changed));
    s.stop().await;
}

/// Copies on another server, and deletions that travel there.
#[tokio::test]
async fn two_servers_raise_no_alarm() {
    let (a, b) = tokio::join!(TestServer::start("a.test"), TestServer::start("b.test"));
    a.connect(&b).await;
    let (anna, ben) = (new(&a, "anna").await, new(&b, "ben").await);
    let ch = anna.create_channel(CreateChannel { federated: true, ..channel(SecurityLevel::Protected) }).await.unwrap();
    anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();
    let arrives = async |c: &Client, t: &str| { for _ in 0..100 { if texts(c, ch).await.iter().any(|x| x == t) { return } tokio::time::sleep(std::time::Duration::from_millis(100)).await; } panic!("{t}") };
    let mut mine = None;
    for n in 0..6 {
        let (c, other) = if n % 2 == 0 { (&anna, &ben) } else { (&ben, &anna) };
        let id = say(c, ch, &format!("Nachricht {n}")).await;
        if n == 3 { mine = Some(id); }
        arrives(other, &format!("Nachricht {n}")).await;
    }
    ben.delete(ch, mine.unwrap()).await.unwrap();
    say(&ben, ch, "danach").await;
    arrives(&anna, "danach").await;
    arrives(&ben, "danach").await;
    let phone = login(&b, "ben").await;
    arrives(&phone, "danach").await;
    for c in [&anna, &ben, &phone] {
        assert_eq!(doubts(c, ch).await, []);
        assert_eq!(all(c, ch).await.iter().find(|m| Some(m.id) == mine).unwrap().gone, Some(Gone::Deleted));
    }
    assert!(anna.comparison(ch).await.is_some() && anna.comparison(ch).await == phone.comparison(ch).await);
    tokio::join!(a.stop(), b.stop());
}

/// The server shows one half of the channel something else than the other half.
#[tokio::test]
async fn a_split_conversation_is_noticed() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, carl, ch) = three(&s, SecurityLevel::Protected).await;
    for (c, t) in [(&anna, "Hallo"), (&ben, "Hallo Anna"), (&carl, "Hallo ihr")] { sync(c).await; say(c, ch, t).await; }
    for c in [&anna, &ben, &carl] { assert!(doubts(c, ch).await.is_empty()); }
    // Ben and Anna see that the meeting is cancelled. For Carl, something else is at this place.
    let id = say(&anna, ch, "Treffen faellt aus").await;
    sync(&ben).await;
    sql!(s, "CREATE TABLE kept AS SELECT * FROM events WHERE id = $1", id.0);
    sql!(s, "UPDATE events SET payload = jsonb_set(payload, '{ciphertext}', '\"AAAA\"') WHERE id = $1", id.0);
    sync(&carl).await;
    sql!(s, "UPDATE events e SET payload = k.payload FROM kept k WHERE e.id = k.id");
    say(&ben, ch, "Schade").await;
    let d = doubts(&carl, ch).await;
    assert!(d.contains(&(Differs, "Ben".into())), "{d:?}");
    assert!(doubts(&anna, ch).await.is_empty());
    // By phone: a different number for Carl, the same for the others.
    let (a, b, c) = (anna.comparison(ch).await.unwrap(), { sync(&ben).await; ben.comparison(ch).await.unwrap() }, carl.comparison(ch).await.unwrap());
    assert!(a == b && a.number != c.number && a.number.len() == 23, "{a:?} {b:?} {c:?}");
    // Carl writes: now the others hear of it, each once and not with every further message.
    say(&carl, ch, "Bis gleich").await; say(&carl, ch, "Ich bin da").await;
    for c in [&anna, &ben] { assert_eq!(doubts(c, ch).await, [(Differs, "Carl".into())]); }
    anna.settle_doubts(ch).await.unwrap();
    say(&carl, ch, "Wo seid ihr?").await;
    assert!(doubts(&anna, ch).await.is_empty(), "known already");
    assert_eq!(all(&anna, ch).await.iter().filter(|m| matches!(&m.system, Some(System::Differs { user }) if user.as_deref() == Some("Carl"))).count(), 1, "the place stays marked");
    s.stop().await;
}

#[tokio::test]
async fn another_time_is_shown() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, _, ch) = three(&s, SecurityLevel::Confidential).await;
    let (old, _) = (say(&anna, ch, "Ich kuendige").await, say(&anna, ch, "gerade eben").await);
    sql!(s, "UPDATE events SET at = at - interval '3 days' WHERE id = $1", old.0);
    let m = all(&ben, ch).await;
    let (x, y) = (m.iter().find(|m| m.id == old).unwrap(), m.last().unwrap());
    assert!((x.written.unwrap() - x.at).num_minutes() >= 71 * 60 && y.written.is_none());
    s.stop().await;
}

#[tokio::test]
async fn an_older_edit_does_not_come_back() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, _, ch) = three(&s, SecurityLevel::Confidential).await;
    let id = say(&anna, ch, "Konto 1").await;
    let mut edits = vec![];
    for n in [2, 3] { edits.push(anna.send(ch, Content::Edit { target: id, body: format!("Konto {n}") }).await.unwrap()); }
    let (x, y) = (seq(&s, edits[0]).await, seq(&s, edits[1]).await);
    sql!(s, "UPDATE events SET seq = -1 WHERE id = $1", edits[0].0);
    sql!(s, "UPDATE events SET seq = $2 WHERE id = $1", edits[1].0, x);
    sql!(s, "UPDATE events SET seq = $2 WHERE id = $1", edits[0].0, y);
    assert_eq!(texts(&ben, ch).await, ["Konto 3"]);
    assert!(doubts(&ben, ch).await.iter().any(|d| d.0 == Order));
    s.stop().await;
}

/// A recipient knows the key of a file, and the server stores whatever it wants.
#[tokio::test]
async fn a_swapped_file_does_not_open() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, carl, ch) = three(&s, SecurityLevel::Confidential).await;
    let f = anna.upload(ch, "Rechnung.pdf", "application/pdf", None, b"Konto DE-ALT".to_vec(), false).await.unwrap();
    anna.send(ch, Content::Text { body: "Rechnung".into(), reply_to: None, mentions: vec![], attachments: vec![f] }).await.unwrap();
    let file = |m: Vec<MessageView>| m.into_iter().find(|m| m.body == "Rechnung").unwrap().attachments.remove(0);
    let seen = file(all(&ben, ch).await);
    assert_eq!(ben.download(ch, &seen).await.unwrap(), b"Konto DE-ALT");
    let fake = attachment::seal_file(&Key::from_slice(&seen.key.clone().unwrap().0).unwrap(), b"Konto DE-NEU");
    std::fs::write(relay_store::backup::blob_path(&s.app.cfg.data_dir, seen.blob), fake).unwrap();
    assert_eq!(carl.download(ch, &file(all(&carl, ch).await)).await.unwrap_err().code(), "file_changed");
    s.stop().await;
}

#[tokio::test]
async fn whoever_deletes_signs_for_it() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, carl, ch) = three(&s, SecurityLevel::Confidential).await;
    let (own, other, old) = (say(&ben, ch, "vertippt").await, say(&ben, ch, "unfreundlich").await, say(&ben, ch, "von einer alten App geloescht").await);
    say(&ben, ch, "bleibt").await;
    sync(&anna).await;
    ben.delete(ch, own).await.unwrap();
    anna.delete(ch, other).await.unwrap();
    // Older apps send no proof.
    ben.api("DELETE", &format!("/v1/channels/{ch}/events/{old}"), &Value::Null).await.unwrap();
    let phone = login(&s, "carl").await;
    for c in [&anna, &ben, &carl, &phone] {
        let m = all(c, ch).await;
        let why = |id| m.iter().find(|m| m.id == id).unwrap().gone.clone().unwrap();
        // The new device of Carl has no key from before in a sealed letter, unless it is archived.
        assert_eq!((why(own), why(other), why(old)), (Gone::Deleted, Gone::By { user: "Anna".into() }, Gone::Unsigned));
        assert!(doubts(c, ch).await.is_empty());
    }
    // A proof for one message is none for another.
    let p: Value = one!(s, "SELECT payload->'proof' FROM events WHERE kind = 'deleted' AND payload->>'target' = $1 AND payload ? 'proof'", own.to_string());
    let more = say(&ben, ch, "wichtig").await;
    carl.api("DELETE", &format!("/v1/channels/{ch}/events/{more}"), &json!({ "proof": p })).await.unwrap_err();
    ben.api("DELETE", &format!("/v1/channels/{ch}/events/{more}"), &json!({ "proof": p })).await.unwrap();
    assert_eq!(all(&carl, ch).await.iter().find(|m| m.id == more).unwrap().gone, Some(Gone::Unsigned));
    s.stop().await;
}

/// 260 messages with everything that happens in a channel. Nothing of it is an attack.
#[tokio::test]
async fn ordinary_use_raises_no_alarm() {
    let s = TestServer::start("a.test").await;
    let (home, anna) = (disk(), new(&s, "anna").await);
    let mut ben = with(&s, "ben", home.clone()).await;
    let ch = anna.create_channel(channel(SecurityLevel::Protected)).await.unwrap();
    anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();
    let mut ids = vec![];
    let mut late = None;
    for n in 0..260 {
        let c = if n % 3 == 1 { &ben } else { &anna };
        // Not everybody has read everything before writing.
        if n % 4 == 0 { sync(c).await; }
        ids.push(say(c, ch, &format!("Nachricht {n}")).await);
        match n {
            20 | 90 | 170 => { let t = ids[ids.len() - 7]; sync(&anna).await; anna.delete(ch, t).await.unwrap(); }
            30 | 200 => { anna.send(ch, Content::Edit { target: ids[n - n % 3], body: "anders".into() }).await.ok(); }
            40 => { ben.send(ch, Content::Reaction { target: ids[3], emoji: "👍".into(), remove: false }).await.unwrap(); }
            60 => { anna.update_channel(ch, &UpdateChannel { retention_days: Some(Some(30)), ..Default::default() }).await.unwrap(); }
            // The first fifty expire, and one person restarts the app.
            100 => {
                sql!(s, "UPDATE events SET at = at - interval '40 days' WHERE seq < 50 AND kind = 'encrypted'");
                s.app.store.cleanup(365).await.unwrap();
                drop(ben);
                ben = Client::resume(home.clone()).await.unwrap().unwrap();
            }
            120 => { let c = new(&s, "carl").await; anna.add_member(ch, &c.me().await, Role::Member).await.unwrap(); sync(&c).await; late = Some(c); }
            130 => { say(late.as_ref().unwrap(), ch, "neu hier").await; }
            150 => { let p = login(&s, "anna").await; sync(&p).await; say(&p, ch, "vom Telefon").await; }
            210 => { sync(&anna).await; anna.remove_member(ch, &late.as_ref().unwrap().me().await).await.unwrap(); }
            _ => {}
        }
    }
    let phone = login(&s, "ben").await;
    for c in [&anna, &ben, &phone] {
        sync(c).await;
        while c.timeline(ch).await.has_older { c.load_older(ch).await.unwrap(); }
        let m = all(c, ch).await;
        assert_eq!(doubts(c, ch).await, []);
        assert!(m.iter().filter(|m| m.system.is_none()).count() >= 262 && m.iter().all(|m| !matches!(m.state, MessageState::Forged | MessageState::NoKey)));
        let gone: Vec<_> = m.iter().filter_map(|m| m.gone.clone()).collect();
        assert!(gone.len() >= 3 && !gone.contains(&Gone::Unsigned), "{gone:?}");
        // Anna's app was open the whole time and shows what it has until it starts again.
        assert_eq!(gone.iter().filter(|g| **g == Gone::Expired).count() > 30, c.me().await.name() == "ben");
    }
    let numbers = [anna.comparison(ch).await, ben.comparison(ch).await, phone.comparison(ch).await];
    assert!(numbers.iter().all(|n| n == &numbers[0]));
    s.stop().await;
}

/// Messages of older clients are shown as before. The comparison begins with the first new message.
#[tokio::test]
async fn messages_of_older_clients_raise_no_alarm() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, _, ch) = three(&s, SecurityLevel::Protected).await;
    let gone = say(&anna, ch, "frueher").await;
    say(&anna, ch, "auch frueher").await;
    // As if an older server had deleted it, before anybody compared.
    sql!(s, "UPDATE events SET kind = 'deleted', payload = jsonb_build_object('target', id) WHERE id = $1", gone.0);
    // A new member whose first message comes after that.
    let dora = new(&s, "dora").await;
    anna.add_member(ch, &dora.me().await, Role::Member).await.unwrap();
    sync(&dora).await;
    say(&dora, ch, "neu").await;
    for c in [&dora, &ben] { sync(c).await; say(c, ch, "weiter").await; }
    for c in [&anna, &ben, &dora] { assert!(doubts(c, ch).await.iter().all(|d| d.0 != Differs && d.0 != Changed), "{:?}", doubts(c, ch).await); }
    s.stop().await;
}

/// After a backup was restored, numbers are used a second time.
#[tokio::test]
async fn a_restored_server_raises_no_alarm() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, _, ch) = three(&s, SecurityLevel::Protected).await;
    for n in 0..4 { say(&anna, ch, &format!("vorher {n}")).await; sync(&ben).await; say(&ben, ch, "ja").await; }
    let file = std::env::temp_dir().join(format!("relay-{}.backup", DeviceId::new()));
    s.app.store.backup(&s.app.cfg.master_key, &s.app.cfg.data_dir, tokio::fs::File::from_std(std::fs::File::create(&file).unwrap())).await.unwrap();
    for n in 0..4 { say(&anna, ch, &format!("geht verloren {n}")).await; sync(&ben).await; say(&ben, ch, "ja").await; }
    let s = s.restore(&file).await;
    let _ = std::fs::remove_file(file);
    for c in [&anna, &ben] { sync(c).await; }
    for c in [&anna, &ben, &anna] { sync(c).await; say(c, ch, "nachher").await; }
    for c in [&anna, &ben] { assert_eq!(doubts(c, ch).await, []); }
    s.stop().await;
}

#[tokio::test]
async fn keys_are_renewed_and_can_stay_on_the_devices() {
    let s = TestServer::start("a.test").await;
    let (home, ben) = (disk(), new(&s, "ben").await);
    let anna = with(&s, "anna", home.clone()).await;
    let ch = anna.create_channel(CreateChannel { keys_stay: true, ..channel(SecurityLevel::Confidential) }).await.unwrap();
    anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();
    say(&anna, ch, "nur hier").await;
    let epoch = async || -> i64 { one!(s, "SELECT epoch FROM channels WHERE id = $1", ch.0) };
    let before = epoch().await;
    // Eight days later, by the clock of the device.
    drop(anna);
    let mut v: Value = serde_json::from_slice(&home.load().await.unwrap().unwrap()).unwrap();
    let t = &mut v["known"][ch.to_string()]["turned"]["at"];
    *t = json!(t.as_str().unwrap().parse::<chrono::DateTime<chrono::Utc>>().unwrap() - chrono::Duration::days(8));
    home.save(&serde_json::to_vec(&v).unwrap()).await.unwrap();
    let anna = Client::resume(home.clone()).await.unwrap().unwrap();
    say(&anna, ch, "neuer Schluessel").await; say(&anna, ch, "derselbe").await;
    assert_eq!(epoch().await, before + 1);
    assert_eq!(texts(&ben, ch).await, ["nur hier", "neuer Schluessel", "derselbe"]);
    // Nothing in the archive, and a new device reads only what comes from now on.
    let n: i64 = one!(s, "SELECT count(*) FROM vault WHERE channel_id = $1", ch.0);
    assert_eq!(n, 0);
    let phone = login(&s, "anna").await;
    sync(&phone).await;
    say(&ben, ch, "fuer alle").await;
    assert_eq!(texts(&phone, ch).await, ["fuer alle"]);
    assert_eq!(texts(&anna, ch).await.len(), 4);
    for c in [&anna, &ben, &phone] { assert_eq!(doubts(c, ch).await, []); }
    // The server tells the next device something else. This person's other devices know better.
    sql!(s, "UPDATE channels SET level = 'protected', keys_stay = false, version = version + 1 WHERE id = $1", ch.0);
    let tablet = login(&s, "anna").await;
    sync(&tablet).await;
    let v = view(&tablet, ch).await;
    assert!(v.level_changed && v.info.level == SecurityLevel::Confidential && v.info.keys_stay);
    sql!(s, "UPDATE channels SET level = 'confidential', keys_stay = true, version = version + 1 WHERE id = $1", ch.0);
    // Only for sealed letters, and the server cannot switch it off.
    assert!(anna.create_channel(CreateChannel { keys_stay: true, ..channel(SecurityLevel::Protected) }).await.is_err());
    sql!(s, "UPDATE channels SET keys_stay = false, version = version + 1 WHERE id = $1", ch.0);
    ben.remove_member(ch, &ben.me().await).await.ok();
    say(&anna, ch, "weiter").await;
    let n: i64 = one!(s, "SELECT count(*) FROM vault v JOIN users u ON u.id = v.user_id WHERE channel_id = $1 AND username = 'anna'", ch.0);
    assert!(view(&anna, ch).await.info.keys_stay && n == 0);
    s.stop().await;
}
