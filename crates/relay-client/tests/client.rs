//! Real clients against real servers.

use relay_client::{view::*, *};
use relay_proto::*;
use relay_server::testing::TestServer;
use relay_store::sqlx;
use std::{sync::Arc, time::{Duration, Instant}};

const PW: &str = "korrekt pferd batterie";

async fn register(s: &TestServer, name: &str) -> (Client, String) {
    let r = Register { username: name.into(), display_name: name[..1].to_uppercase() + &name[1..], password: PW.into(), invite: None, device_name: "Laptop".into(), allow_org_recovery: false, cookie: false };
    let r = Client::register(&s.url, Arc::new(MemoryStorage::default()), r).await.unwrap();
    (r.client, r.recovery_code)
}
async fn new(s: &TestServer, name: &str) -> Client {
    register(s, name).await.0
}
async fn login(s: &TestServer, name: &str, secret: Secret) -> Result<Client> {
    Client::login(&s.url, Arc::new(MemoryStorage::default()), Login { username: name.into(), secret, totp: None, device_name: "Phone".into(), cookie: false }).await
}
fn pw() -> Secret {
    Secret::Password(PW.into())
}
fn channel(name: &str, level: SecurityLevel) -> CreateChannel {
    CreateChannel { team: None, kind: ChannelKind::Channel, name: name.into(), topic: String::new(), visibility: Visibility::Private, level, federated: false, newcomers: false, members: vec![] }
}
fn direct(with: &[&UserAddr]) -> CreateChannel {
    CreateChannel { kind: ChannelKind::Direct, members: with.iter().map(|u| (*u).clone()).collect(), ..channel("", SecurityLevel::Protected) }
}
/// What somebody sees: only readable text.
async fn texts(c: &Client, ch: ChannelId) -> Vec<String> {
    while c.poll(0).await.unwrap() {}
    c.timeline(ch).await.messages.into_iter().filter(|m| m.system.is_none() && m.state == MessageState::Ok).map(|m| m.body).collect()
}
async fn eventually<F: Future<Output = bool>>(what: &str, f: impl Fn() -> F) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f().await {
        assert!(Instant::now() < end, "never happened: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
async fn everything_in_the_database(s: &TestServer) -> String {
    let tables: Vec<String> = sqlx::query_scalar("SELECT table_name::text FROM information_schema.tables WHERE table_schema = 'public'").fetch_all(&s.app.store.pool).await.unwrap();
    let mut out = String::new();
    for t in tables {
        out += &sqlx::query_scalar::<_, Option<String>>(sqlx::AssertSqlSafe(format!("SELECT string_agg(x::text, '\n') FROM \"{t}\" x"))).fetch_one(&s.app.store.pool).await.unwrap().unwrap_or_default();
    }
    out
}

#[tokio::test]
async fn private_conversation_on_several_devices() {
    for profile in [CryptoProfile::HybridPq, CryptoProfile::BsiC1] {
        let s = TestServer::with("a.test", |c| c.profile = profile).await;
        let ((anna, _), (ben, code)) = (register(&s, "anna").await, register(&s, "ben").await);
        let ch = anna.create_channel(direct(&[&ben.me().await])).await.unwrap();
        assert_eq!(anna.create_channel(direct(&[&ben.me().await])).await.unwrap(), ch, "no second conversation with the same people");
        anna.send(ch, Content::text("Streng geheim")).await.unwrap();
        assert_eq!(texts(&ben, ch).await, ["Streng geheim"]);
        ben.send(ch, Content::text("Verstanden")).await.unwrap();

        // A new phone needs nothing but the password, and shows everything. Nobody is online.
        let phone = login(&s, "ben", pw()).await.unwrap();
        assert_eq!(texts(&phone, ch).await, ["Streng geheim", "Verstanden"]);
        phone.send(ch, Content::text("Vom Handy")).await.unwrap();
        assert_eq!(texts(&anna, ch).await.len(), 3);
        assert_eq!(texts(&ben, ch).await.len(), 3);

        // Password forgotten: the recovery code opens the same account with all messages.
        let sloppy = code.to_lowercase().replace('-', " ");
        let recovered = login(&s, "ben", Secret::RecoveryCode(sloppy.clone())).await.unwrap();
        assert_eq!(texts(&recovered, ch).await.len(), 3);
        recovered.change_password(&Secret::RecoveryCode(sloppy), "ganz neues langes passwort").await.unwrap();
        assert!(login(&s, "ben", pw()).await.is_err());
        let again = login(&s, "ben", Secret::Password("ganz neues langes passwort".into())).await.unwrap();
        assert_eq!(texts(&again, ch).await.len(), 3);

        let db = everything_in_the_database(&s).await;
        assert!(!db.contains("geheim") && !db.contains("Verstanden") && !db.contains(PW), "the server knows neither messages nor passwords");
        s.stop().await;
    }
}

#[tokio::test]
async fn history_for_newcomers_depends_on_the_level() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, carl) = (new(&s, "anna").await, new(&s, "ben").await, new(&s, "carl").await);
    for (level, sees) in [(SecurityLevel::Protected, 4), (SecurityLevel::Confidential, 1)] {
        let ch = anna.create_channel(channel("Projekt", level)).await.unwrap();
        anna.send(ch, Content::text("eins")).await.unwrap();
        anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();
        texts(&ben, ch).await;
        ben.send(ch, Content::text("zwei")).await.unwrap();
        texts(&anna, ch).await;
        anna.send(ch, Content::text("drei")).await.unwrap();
        anna.add_member(ch, &carl.me().await, Role::Member).await.unwrap();
        anna.send(ch, Content::text("vier")).await.unwrap();
        assert_eq!(texts(&carl, ch).await.len(), sees, "{level}");
        let locked = carl.timeline(ch).await.messages.iter().filter(|m| m.state == MessageState::NoKey).count();
        assert_eq!(locked, 4 - sees);

        // Whoever leaves reads nothing more, even with help from the server.
        anna.remove_member(ch, &ben.me().await).await.unwrap();
        anna.send(ch, Content::text("ohne ben")).await.unwrap();
        while ben.poll(0).await.unwrap() {}
        assert!(ben.snapshot().await.channels.iter().all(|c| c.id != ch));
        sqlx::query("INSERT INTO channel_members (channel_id,member,server,display_name,role) VALUES ($1,'@ben:a.test','a.test','Ben','member')").bind(ch.0).execute(&s.app.store.pool).await.unwrap();
        sqlx::query("UPDATE channels SET version = version + 1 WHERE id = $1").bind(ch.0).execute(&s.app.store.pool).await.unwrap();
        assert!(!texts(&ben, ch).await.contains(&"ohne ben".into()));
        assert!(ben.snapshot().await.channels.iter().any(|c| c.id == ch && c.waiting));
    }
    s.stop().await;
}

/// The server is the attacker here.
#[tokio::test]
async fn a_hostile_server_cannot_listen_in() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, eve) = (new(&s, "anna").await, new(&s, "ben").await, new(&s, "eve").await);
    let ch = anna.create_channel(channel("Vorstand", SecurityLevel::Protected)).await.unwrap();
    anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();

    // It puts Eve on the member list.
    sqlx::query("INSERT INTO channel_members (channel_id,member,server,display_name,role) VALUES ($1,'@eve:a.test','a.test','Eve','admin')").bind(ch.0).execute(&s.app.store.pool).await.unwrap();
    sqlx::query("UPDATE channels SET version = version + 1 WHERE id = $1").bind(ch.0).execute(&s.app.store.pool).await.unwrap();
    for _ in 0..2 {
        texts(&anna, ch).await;
        texts(&ben, ch).await;
        texts(&eve, ch).await;
    }
    anna.send(ch, Content::text("nur fuer uns")).await.unwrap();
    assert!(!texts(&eve, ch).await.contains(&"nur fuer uns".into()));
    assert_eq!(texts(&ben, ch).await, ["nur fuer uns"]);
    let view = anna.snapshot().await.channels.into_iter().find(|c| c.id == ch).unwrap();
    assert!(view.info.members.len() == 3 && view.can_read.len() == 2, "the interface can show who is not really in");

    // It moves a message to another author.
    ben.send(ch, Content::text("von ben")).await.unwrap();
    sqlx::query("UPDATE events SET sender = '@eve:a.test' WHERE channel_id = $1 AND kind = 'encrypted' AND sender = '@ben:a.test'").bind(ch.0).execute(&s.app.store.pool).await.unwrap();
    texts(&anna, ch).await;
    assert!(anna.timeline(ch).await.messages.iter().any(|m| m.state == MessageState::Forged));

    // It tries to turn encryption off.
    sqlx::query("UPDATE channels SET level = 'open', version = version + 1 WHERE id = $1").bind(ch.0).execute(&s.app.store.pool).await.unwrap();
    let _ = anna.poll(0).await;
    assert!(anna.send(ch, Content::text("klartext?")).await.is_err() || !everything_in_the_database(&s).await.contains("klartext?"));
    assert!(!everything_in_the_database(&s).await.contains("klartext?"));

    // It replaces Ben's keys with its own to be added in his place.
    let fake = new(&s, "mallory").await;
    drop(fake);
    sqlx::query("UPDATE users SET identity_key = (SELECT identity_key FROM users WHERE username = 'mallory') WHERE username = 'ben'").execute(&s.app.store.pool).await.unwrap();
    let r = anna.create_channel(direct(&[&ben.me().await])).await;
    assert!(matches!(r, Err(Error::IdentityChanged(_)) | Err(Error::Crypto(_))), "{r:?}");
    s.stop().await;
}

#[tokio::test]
async fn everybody_talks_at_once_while_members_change() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, carl, dora) = (Arc::new(new(&s, "anna").await), Arc::new(new(&s, "ben").await), Arc::new(new(&s, "carl").await), new(&s, "dora").await);
    let ch = anna.create_channel(channel("Trubel", SecurityLevel::Protected)).await.unwrap();
    for c in [&ben, &carl] {
        anna.add_member(ch, &c.me().await, Role::Member).await.unwrap();
    }
    for c in [&ben, &carl] {
        texts(c, ch).await;
    }
    let mut jobs = vec![];
    for (n, c) in [("a", &anna), ("b", &ben), ("c", &carl)] {
        let c = c.clone();
        jobs.push(tokio::spawn(async move {
            for i in 0..12 {
                c.send(ch, Content::text(format!("{n}{i}"))).await.unwrap();
            }
        }));
    }
    let dora_addr = dora.me().await;
    for _ in 0..3 {
        anna.add_member(ch, &dora_addr, Role::Member).await.unwrap();
        anna.remove_member(ch, &dora_addr).await.unwrap();
    }
    anna.add_member(ch, &dora_addr, Role::Member).await.unwrap();
    for j in jobs {
        j.await.unwrap();
    }
    for c in [&*anna, &ben, &carl, &dora] {
        let t = texts(c, ch).await;
        assert_eq!(t.len(), 36, "{} misses messages", c.me().await);
        // Everybody's own order is kept.
        let mine: Vec<_> = t.iter().filter(|m| m.starts_with('b')).cloned().collect();
        assert_eq!(mine, (0..12).map(|i| format!("b{i}")).collect::<Vec<_>>());
    }
    s.stop().await;
}

#[tokio::test]
async fn edits_reactions_files_search_and_unread() {
    let s = TestServer::start("a.test").await;
    let (anna, ben) = (new(&s, "anna").await, new(&s, "ben").await);
    for level in [SecurityLevel::Open, SecurityLevel::Protected] {
        let ch = anna.create_channel(channel("Planung", level)).await.unwrap();
        anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();
        texts(&ben, ch).await;
        ben.mark_read(ch).await.unwrap();
        let data: Vec<u8> = (0..2_500_000u32).map(|i| (i % 253) as u8).collect();
        let file = anna.upload(ch, "Bericht Quartal.pdf", "application/pdf", Some("Quartalsbericht".into()), data.clone()).await.unwrap();
        assert_eq!(file.key.is_some(), level.is_e2ee());
        let ben_addr = ben.me().await;
        let id = anna.send(ch, Content::Text { body: "Bitte lesen".into(), reply_to: None, mentions: vec![ben_addr.clone()], attachments: vec![file] }).await.unwrap();
        texts(&ben, ch).await;
        let v = ben.snapshot().await.channels.into_iter().find(|c| c.id == ch).unwrap();
        assert_eq!((v.unread, v.mentions), (1, 1));
        ben.mark_read(ch).await.unwrap();
        let v = ben.snapshot().await.channels.into_iter().find(|c| c.id == ch).unwrap();
        assert_eq!((v.unread, v.mentions), (0, 0));
        let m = ben.timeline(ch).await.messages.into_iter().find(|m| m.id == id).unwrap();
        assert_eq!(ben.download(ch, &m.attachments[0]).await.unwrap(), data);

        ben.send(ch, Content::Reaction { target: id, emoji: "👍".into(), remove: false }).await.unwrap();
        anna.send(ch, Content::Edit { target: id, body: "Bitte bis Freitag lesen".into() }).await.unwrap();
        // Ben tries to change Anna's text.
        let _ = ben.send(ch, Content::Edit { target: id, body: "gefälscht".into() }).await;
        texts(&anna, ch).await;
        let m = anna.timeline(ch).await.messages.into_iter().find(|m| m.id == id).unwrap();
        assert_eq!((m.body.as_str(), m.edited, m.reactions.len()), ("Bitte bis Freitag lesen", true, 1));
        assert_eq!(ben.search("freitag").await.unwrap().iter().filter(|h| h.channel == ch).count(), 1);
        assert_eq!(ben.search("quartal bericht").await.unwrap().iter().filter(|h| h.channel == ch).count(), 1);

        anna.delete(ch, id).await.unwrap();
        texts(&ben, ch).await;
        let m = ben.timeline(ch).await.messages.into_iter().find(|m| m.id == id).unwrap();
        assert!(m.state == MessageState::Deleted && m.body.is_empty() && m.attachments.is_empty());
        assert!(ben.search("freitag").await.unwrap().iter().all(|h| h.channel != ch));
    }
    s.stop().await;
}

#[tokio::test]
async fn restart_lost_devices_and_late_arrivals() {
    let s = TestServer::start("a.test").await;
    let dir = std::env::temp_dir().join(format!("relay-client-{}", DeviceId::new()));
    let file = || Arc::new(storage::FileStorage { path: dir.join("state"), key: relay_crypto::Key::from_slice(&[5; 32]).unwrap() });
    let reg = Register { username: "anna".into(), display_name: "Anna".into(), password: PW.into(), invite: None, device_name: "PC".into(), allow_org_recovery: false, cookie: false };
    let anna = Client::register(&s.url, file(), reg).await.unwrap().client;
    let (ben, carl) = (new(&s, "ben").await, new(&s, "carl").await);
    let ch = anna.create_channel(channel("Team", SecurityLevel::Protected)).await.unwrap();
    anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();
    anna.send(ch, Content::text("vor dem Neustart")).await.unwrap();
    drop(anna);
    let raw = std::fs::read(dir.join("state")).unwrap();
    assert!(!raw.windows(6).any(|w| w == b"@anna:"), "the file on the disk is encrypted");
    let anna = Client::resume(file()).await.unwrap().unwrap();
    assert_eq!(texts(&anna, ch).await, ["vor dem Neustart"]);
    anna.send(ch, Content::text("danach")).await.unwrap();
    assert_eq!(texts(&ben, ch).await.len(), 2);

    // Ben loses his phone and locks it out.
    let phone = login(&s, "ben", pw()).await.unwrap();
    texts(&phone, ch).await;
    texts(&ben, ch).await;
    let lost = phone.devices().await.unwrap().into_iter().find(|d| d.current).unwrap().id;
    ben.remove_device(lost).await.unwrap();
    assert!(phone.poll(0).await.is_err());
    texts(&anna, ch).await;
    anna.send(ch, Content::text("ohne Handy")).await.unwrap();
    assert_eq!(texts(&ben, ch).await.len(), 3);

    // Carl signed out everywhere before he was added. He gets in once he is back and somebody
    // of the channel is online.
    let carl_addr = carl.me().await;
    carl.logout().await.unwrap();
    anna.add_member(ch, &carl_addr, Role::Member).await.unwrap();
    let carl = login(&s, "carl", pw()).await.unwrap();
    while carl.poll(0).await.unwrap() {}
    assert!(carl.snapshot().await.channels[0].waiting);
    texts(&ben, ch).await;
    ben.send(ch, Content::text("Willkommen")).await.unwrap();
    eventually("Carl reads everything", async || texts(&carl, ch).await.len() == 4).await;
    assert!(!carl.snapshot().await.channels[0].waiting, "the notice goes away");

    // Comparing safety numbers: the same on both sides.
    let (x, y) = (anna.person(&ben.me().await).await.unwrap(), ben.person(&anna.me().await).await.unwrap());
    assert!(x.safety_number.is_some() && x.safety_number == y.safety_number && !x.verified);
    anna.mark_verified(&ben.me().await, true).await.unwrap();
    assert!(anna.person(&ben.me().await).await.unwrap().verified);
    let _ = std::fs::remove_dir_all(dir);
    s.stop().await;
}

#[tokio::test]
async fn long_history_and_a_long_absence() {
    let s = TestServer::start("a.test").await;
    let (anna, ben) = (new(&s, "anna").await, new(&s, "ben").await);
    let ch = anna.create_channel(channel("Archiv", SecurityLevel::Protected)).await.unwrap();
    anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();
    // Ben has not opened the app since; his welcome message is far back by now.
    for i in 0..260 {
        anna.send(ch, Content::text(format!("Nachricht {i}"))).await.unwrap();
    }
    assert!(texts(&ben, ch).await.contains(&"Nachricht 259".to_owned()));
    for _ in 0..5 {
        ben.load_older(ch).await.unwrap();
    }
    assert_eq!(texts(&ben, ch).await.len(), 260);
    assert!(!ben.timeline(ch).await.has_older);
    let phone = login(&s, "ben", pw()).await.unwrap();
    assert!(phone.timeline(ch).await.messages.len() < 150, "only the newest part is loaded at first");
    assert_eq!(phone.search("\"Nachricht 7\"").await.unwrap().len(), 0);
    assert_eq!(phone.search("nachricht 77").await.unwrap().len(), 2); // 77 and 177
    s.stop().await;
}

#[tokio::test]
async fn encrypted_conversation_across_servers() {
    let (a, b) = tokio::join!(TestServer::start("a.test"), TestServer::start("b.test"));
    a.connect(&b).await;
    let (anna, ben) = (new(&a, "anna").await, new(&b, "ben").await);
    let ch = anna.create_channel(CreateChannel { federated: true, ..direct(&[&ben.me().await]) }).await.unwrap();
    anna.send(ch, Content::text("Hallo drueben")).await.unwrap();
    eventually("arrives", async || texts(&ben, ch).await == ["Hallo drueben"]).await;
    let f = ben.upload(ch, "foto.png", "image/png", Some("Ein Foto".into()), vec![9; 100_000]).await.unwrap();
    ben.send(ch, Content::Text { body: "Hallo zurueck".into(), reply_to: None, mentions: vec![], attachments: vec![f] }).await.unwrap();
    assert_eq!(texts(&anna, ch).await.len(), 2);
    let m = anna.timeline(ch).await.messages.into_iter().find(|m| !m.attachments.is_empty()).unwrap();
    assert_eq!(anna.download(ch, &m.attachments[0]).await.unwrap(), vec![9; 100_000]);
    // Ben's second device joins through the other server.
    let phone = login(&b, "ben", pw()).await.unwrap();
    eventually("second device reads", async || texts(&phone, ch).await.len() == 2).await;
    phone.send(ch, Content::text("Vom Handy")).await.unwrap();
    assert_eq!(texts(&anna, ch).await.len(), 3);
    for s in [&a, &b] {
        assert!(!everything_in_the_database(s).await.contains("Hallo"));
    }
    tokio::join!(a.stop(), b.stop());
}

/// Whoever is added while others write must stay in the group.
#[tokio::test]
async fn newcomers_are_never_locked_out() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, carl) = (Arc::new(new(&s, "anna").await), Arc::new(new(&s, "ben").await), Arc::new(new(&s, "carl").await));
    let ch = anna.create_channel(channel("Trubel", SecurityLevel::Protected)).await.unwrap();
    for c in [&ben, &carl] {
        anna.add_member(ch, &c.me().await, Role::Member).await.unwrap();
        texts(c, ch).await;
    }
    let mut people = vec![];
    for i in 0..8 {
        people.push(new(&s, &format!("neu{i}")).await);
    }
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let jobs: Vec<_> = [&ben, &carl].map(|c| {
        let (c, stop) = (c.clone(), stop.clone());
        tokio::spawn(async move {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                c.send(ch, Content::text("hallo")).await.unwrap();
                while c.poll(0).await.unwrap() {}
            }
        })
    }).into();
    for p in &people {
        anna.add_member(ch, &p.me().await, Role::Member).await.unwrap();
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    for j in jobs {
        j.await.unwrap();
    }
    anna.send(ch, Content::text("Alle da?")).await.unwrap();
    for p in &people {
        assert!(texts(p, ch).await.contains(&"Alle da?".into()), "{} was locked out", p.me().await);
    }
    s.stop().await;
}
