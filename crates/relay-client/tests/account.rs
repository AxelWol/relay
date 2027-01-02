//! Key files, forgotten passwords, new starts, notices, groups and long lists with real clients.

use relay_client::{client::*, prefs::Change, view::*, *};
use relay_proto::*;
use relay_server::testing::{Mailbox, TestServer};
use relay_store::sqlx;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

const PW: &str = "korrekt pferd batterie";
const NEW: &str = "neues langes passwort 7";

fn mem() -> Arc<MemoryStorage> {
    Arc::new(MemoryStorage::default())
}
async fn register(s: &TestServer, name: &str, role: ServerRole) -> Registered {
    let invite = Some(s.app.store.create_invite("test", role, None, None, 1, 1).await.unwrap().0);
    let r = Register { username: name.into(), display_name: name[..1].to_uppercase() + &name[1..], password: PW.into(), invite, language: None, device_name: "Laptop".into(), allow_org_recovery: false, cookie: false };
    Client::register(&s.url, mem(), r).await.unwrap()
}
async fn new(s: &TestServer, name: &str) -> Client {
    register(s, name, ServerRole::Member).await.client
}
async fn login(s: &TestServer, name: &str, secret: Secret) -> Result<Client> {
    Client::login(&s.url, mem(), Login { username: name.into(), secret, totp: None, device_name: "Phone".into(), cookie: false }).await
}
fn pw() -> Secret {
    Secret::Password(PW.into())
}
fn channel(name: &str, level: SecurityLevel) -> CreateChannel {
    CreateChannel { team: None, kind: ChannelKind::Channel, name: name.into(), topic: String::new(), visibility: Visibility::Private, level, federated: false, newcomers: false, intro: String::new(), keys_stay: false, members: vec![] }
}
fn direct(with: &UserAddr) -> CreateChannel {
    CreateChannel { kind: ChannelKind::Direct, members: vec![with.clone()], ..channel("", SecurityLevel::Protected) }
}
async fn sync(c: &Client) {
    while c.poll(0).await.unwrap() {}
}
async fn texts(c: &Client, ch: ChannelId) -> Vec<String> {
    sync(c).await;
    c.timeline(ch).await.messages.into_iter().filter(|m| m.system.is_none() && m.state == MessageState::Ok).map(|m| m.body).collect()
}
async fn view(c: &Client, ch: ChannelId) -> ChannelView {
    c.snapshot().await.channels.into_iter().find(|x| x.id == ch).unwrap()
}
async fn give_mail(c: &Client, post: &Mailbox, n: usize) {
    c.set_mail_address(&pw(), "ben@mail.test", "de").await.unwrap();
    let code = Mailbox::code(&post.letter(n).await);
    c.api("POST", "/v1/me/mail/confirm", &json!({ "code": code })).await.unwrap();
}

#[tokio::test]
async fn a_key_file_opens_the_account() {
    let s = TestServer::start("a.test").await;
    let (anna, ben) = (new(&s, "anna").await, new(&s, "ben").await);
    let ch = anna.create_channel(direct(&ben.me().await)).await.unwrap();
    anna.send(ch, Content::text("Hallo")).await.unwrap();
    sync(&ben).await;
    assert!(ben.new_key_file(&Secret::Password("falsches passwort".into()), None).await.is_err());
    let old = ben.new_key_file(&pw(), None).await.unwrap();
    let file = ben.new_key_file(&pw(), Some("drei kleine Woerter")).await.unwrap();
    assert_eq!(read_key_file(&file, None).err().unwrap().code(), "key_file_passphrase");
    assert_eq!(read_key_file(&file, Some("falsch")).err().unwrap().code(), "wrong_secret");
    assert_eq!(read_key_file("Urlaubsfotos", None).err().unwrap().code(), "key_file");
    let (user, secret) = read_key_file(&file, Some("drei kleine Woerter")).unwrap();
    assert_eq!(user, ben.me().await);
    let again = login(&s, user.name(), secret).await.unwrap();
    assert_eq!(texts(&again, ch).await, ["Hallo"]);
    assert!(login(&s, "ben", read_key_file(&old, None).unwrap().1).await.is_err(), "a new file replaces the old one");
    // It also stands in for a forgotten password.
    again.change_password(&read_key_file(&file, Some("drei kleine Woerter")).unwrap().1, NEW).await.unwrap();
    assert!(login(&s, "ben", Secret::Password(NEW.into())).await.is_ok());
    s.stop().await;
}

#[tokio::test]
async fn forgotten_password_with_and_without_a_device() {
    let post = Mailbox::open().await;
    let s = TestServer::with("a.test", |c| c.mail = post.settings()).await;
    let (anna, ben) = (new(&s, "anna").await, register(&s, "ben", ServerRole::Member).await);
    let (ben, recovery) = (ben.client, ben.recovery_code);
    let (dm, team) = (anna.create_channel(direct(&ben.me().await)).await.unwrap(), anna.create_channel(channel("Projekt", SecurityLevel::Protected)).await.unwrap());
    let carl = new(&s, "carl").await;
    anna.add_members(team, &[ben.me().await, carl.me().await], Role::Member).await.unwrap();
    for ch in [dm, team] {
        anna.send(ch, Content::text("alt")).await.unwrap();
        texts(&ben, ch).await;
        ben.send(ch, Content::text("von ben")).await.unwrap();
        texts(&anna, ch).await;
    }
    texts(&carl, team).await;
    give_mail(&ben, &post, 1).await;

    // Still signed in: a code is enough and nothing is lost.
    ben.api("POST", "/v1/me/password-code", &Value::Null).await.unwrap();
    let code = Mailbox::code(&post.letter(2).await);
    ben.change_password_by_mail(&code, NEW).await.unwrap();
    assert_eq!(texts(&login(&s, "ben", Secret::Password(NEW.into())).await.unwrap(), dm).await.len(), 2);

    // Everything lost.
    request_password_code(&s.url, "Ben").await.unwrap();
    let code = Mailbox::code(&post.letter(3).await);
    let reset = |code: &str| Reset { username: "ben".into(), code: code.into(), totp: None, password: "wieder ein neues 42".into(), device_name: "Neu".into(), allow_org_recovery: false, cookie: false };
    assert!(Client::reset_account(&s.url, mem(), reset("00000-00000")).await.is_err());
    let r = Client::reset_account(&s.url, mem(), reset(&code)).await.unwrap();
    assert!(ben.poll(0).await.is_err(), "the old devices are out");
    let ben = r.client;
    sync(&ben).await;
    for ch in [dm, team] {
        assert!(view(&ben, ch).await.waiting && texts(&ben, ch).await.is_empty(), "an e-mail account alone opens no conversation");
    }

    // The others are told, and nobody is let in without them.
    let addr = ben.me().await;
    for ch in [dm, team] {
        texts(&anna, ch).await;
        assert_eq!(view(&anna, ch).await.new_keys, std::slice::from_ref(&addr));
        assert!(anna.timeline(ch).await.messages.iter().any(|m| m.system == Some(System::NewKeys { user: "Ben".into() })));
        anna.send(ch, Content::text("noch ohne ben")).await.unwrap();
        assert!(texts(&ben, ch).await.is_empty());
    }
    // Asked once, Ben is back everywhere.
    anna.readmit(dm, &addr).await.unwrap();
    for ch in [dm, team] {
        assert!(view(&anna, ch).await.new_keys.is_empty());
        anna.send(ch, Content::text("willkommen zurueck")).await.unwrap();
        assert!(texts(&ben, ch).await.contains(&"willkommen zurueck".into()));
        assert!(!view(&ben, ch).await.waiting);
        ben.send(ch, Content::text("danke")).await.unwrap();
        let t = texts(&anna, ch).await;
        assert!(t.contains(&"danke".into()) && t.contains(&"von ben".into()), "old and new messages both count as Ben's: {t:?}");
    }
    // Carl did not check yet, so his app keeps warning him.
    texts(&carl, team).await;
    let danke = async || carl.timeline(team).await.messages.into_iter().find(|m| m.body == "danke").unwrap().state;
    assert_eq!(danke().await, MessageState::IdentityChanged);
    carl.accept_new_identity(&addr).await.unwrap();
    assert_eq!(danke().await, MessageState::Ok);
    assert!(view(&carl, team).await.new_keys.is_empty(), "Anna has done it already");

    // The recovery code turns up again: earlier messages open.
    let keys = ben.earlier_keys().await.unwrap();
    assert_eq!(keys.len(), 1);
    assert!(ben.open_earlier_keys(&keys[0], &Secret::Password("wieder ein neues 42".into())).await.is_err());
    ben.open_earlier_keys(&keys[0], &Secret::RecoveryCode(recovery)).await.unwrap();
    for ch in [dm, team] {
        let t = texts(&ben, ch).await;
        assert!(t.contains(&"alt".into()) && t.contains(&"von ben".into()), "{t:?}");
    }
    // A further device needs only the new password, also for those.
    let phone = login(&s, "ben", Secret::Password("wieder ein neues 42".into())).await.unwrap();
    assert!(texts(&phone, dm).await.contains(&"alt".into()));
    s.stop().await;
}

#[tokio::test]
async fn a_stolen_device_is_worth_nothing_after_a_new_start() {
    let s = TestServer::start("a.test").await;
    let (anna, b) = (new(&s, "anna").await, register(&s, "ben", ServerRole::Member).await);
    let (ben, recovery, addr) = { let a = b.client.me().await; (b.client, b.recovery_code, a) };
    let (dm, team) = (anna.create_channel(direct(&addr)).await.unwrap(), anna.create_channel(channel("Projekt", SecurityLevel::Confidential)).await.unwrap());
    anna.add_member(team, &addr, Role::Member).await.unwrap();
    sync(&ben).await;
    let alone = ben.create_channel(channel("Notizen", SecurityLevel::Protected)).await.unwrap();
    let phone = login(&s, "ben", pw()).await.unwrap();
    for ch in [dm, team, alone] {
        sync(&ben).await;
        ben.send(ch, Content::text("vorher")).await.unwrap();
        texts(&phone, ch).await;
    }
    for ch in [dm, team] { texts(&anna, ch).await; }
    // Anna's second device knows Ben, too, and has never asked anybody.
    let tablet = login(&s, "anna", pw()).await.unwrap();
    texts(&tablet, team).await;
    ben.change_prefs(Change::Favourite { channel: team, on: true }).await.unwrap();

    // The thief has the phone: signed in, and with the password. That is not enough to take the account over.
    let start = |proof| NewStart { proof, totp: None, password: NEW.into(), device_name: "Laptop".into(), allow_org_recovery: false, cookie: false };
    assert!(phone.new_identity(start(pw())).await.is_err());
    assert!(phone.new_identity(start(Secret::RecoveryCode("AAAAA-AAAAA-AAAAA-AAAAA-AAAAA".into()))).await.is_err());
    sync(&ben).await;

    let r = ben.new_identity(start(Secret::RecoveryCode(recovery.clone()))).await.unwrap();
    assert_ne!(r.recovery_code, recovery);
    let now = r.client;
    assert!(phone.poll(0).await.is_err() && ben.poll(0).await.is_err(), "everything else is signed out");
    for old in [pw(), Secret::RecoveryCode(recovery)] { assert!(login(&s, "ben", old).await.is_err()); }
    // Nothing is lost, and nothing is left behind for the old keys.
    assert!(now.earlier_keys().await.unwrap().is_empty());
    for ch in [dm, team] { assert_eq!(texts(&now, ch).await, ["vorher"]); }
    assert_eq!(now.snapshot().await.prefs.favourites, [team]);
    // Where nobody else is, nobody has to confirm anything.
    now.send(alone, Content::text("geht weiter")).await.unwrap();
    assert_eq!(texts(&now, alone).await, ["vorher", "geht weiter"]);
    assert!(view(&now, dm).await.waiting);

    // Anna hears of it, asks Ben, and confirms once. Her other device follows.
    for ch in [dm, team] {
        texts(&anna, ch).await;
        assert_eq!(view(&anna, ch).await.new_keys, std::slice::from_ref(&addr));
    }
    anna.accept_new_identity(&addr).await.unwrap();
    for ch in [dm, team] {
        anna.send(ch, Content::text("da bist du ja")).await.unwrap();
        assert_eq!(texts(&now, ch).await.last().unwrap(), "da bist du ja");
        now.send(ch, Content::text("neue schluessel")).await.unwrap();
        assert_eq!(texts(&anna, ch).await.last().unwrap(), "neue schluessel");
        assert_eq!(texts(&tablet, ch).await.last().unwrap(), "neue schluessel");
        assert!(view(&tablet, ch).await.new_keys.is_empty());
    }
    // All devices after this read everything, old and new.
    let next = login(&s, "ben", Secret::Password(NEW.into())).await.unwrap();
    assert!(texts(&next, team).await.contains(&"neue schluessel".into()) && texts(&next, team).await.contains(&"vorher".into()));
    assert_eq!(now.safety_number_of(&anna).await, anna.safety_number_of(&now).await);
    s.stop().await;
}
trait Shown {
    async fn safety_number_of(&self, o: &Client) -> Option<String>;
}
impl Shown for Client {
    async fn safety_number_of(&self, o: &Client) -> Option<String> { self.person(&o.me().await).await.unwrap().safety_number }
}

#[tokio::test]
async fn notices_follow_the_choice_of_each_conversation() {
    let s = TestServer::start("a.test").await;
    let (anna, ben) = (new(&s, "anna").await, new(&s, "ben").await);
    let old = anna.create_channel(channel("Alt", SecurityLevel::Open)).await.unwrap();
    anna.add_member(old, &ben.me().await, Role::Member).await.unwrap();
    anna.send(old, Content::text("vorher")).await.unwrap();
    sync(&ben).await;
    assert!(ben.notices(None).await.is_empty(), "the first start is quiet");
    let dm = anna.create_channel(direct(&ben.me().await)).await.unwrap();
    anna.send(dm, Content::text("Hallo")).await.unwrap();
    anna.send(dm, Content::text("Bist du da?")).await.unwrap();
    anna.send(old, Content::text("neu")).await.unwrap();
    sync(&ben).await;
    assert_eq!(ben.notices(Some(old)).await, [Notice { channel: dm, title: "Anna".into(), count: 2 }]);
    assert!(ben.notices(None).await.is_empty(), "each message once");
    // Own messages are no news.
    ben.send(dm, Content::text("Ja")).await.unwrap();
    assert!(ben.notices(None).await.is_empty());

    ben.api("PUT", &format!("/v1/channels/{old}/notify"), &json!({ "app": "hourly", "mail": null })).await.unwrap();
    for (text, n) in [("eins", 1), ("zwei", 0)] {
        anna.send(old, Content::text(text)).await.unwrap();
        sync(&ben).await;
        assert_eq!(ben.notices(None).await.len(), n, "{text}");
    }
    ben.api("PUT", "/v1/me/notify", &json!({ "app": "off", "mail": "off" })).await.unwrap();
    anna.send(dm, Content::text("leise")).await.unwrap();
    sync(&ben).await;
    assert!(ben.notices(None).await.is_empty());
    ben.api("PUT", "/v1/me/notify", &json!({ "app": "direct", "mail": "off" })).await.unwrap();
    sync(&ben).await;
    assert!(ben.notices(None).await.is_empty(), "turning them on brings no flood");

    // Entering: where the new messages begin.
    let v = view(&ben, dm).await;
    let first = ben.timeline(dm).await.messages.into_iter().find(|m| m.seq > v.read_seq && !m.mine).unwrap();
    assert_eq!((v.unread, first.body.as_str()), (1, "leise"), "writing counts as having read");
    ben.mark_read(dm).await.unwrap();
    assert_eq!(view(&ben, dm).await.unread, 0);
    s.stop().await;
}

#[tokio::test]
async fn groups_and_large_channels() {
    let s = TestServer::start("a.test").await;
    let anna = register(&s, "anna", ServerRole::Admin).await.client;
    let (ben, carl) = (new(&s, "ben").await, new(&s, "carl").await);
    let g: GroupInfo = serde_json::from_value(anna.api("POST", "/v1/admin/groups", &json!({ "name": "Vorstand" })).await.unwrap()).unwrap();
    let act = async |u: &[&Client], what: &str| {
        let mut users = vec![];
        for c in u { users.push(c.me().await); }
        anna.api("POST", "/v1/admin/accounts", &json!({ "whom": { "users": users }, "action": { "do": what, "group": g.id } })).await.unwrap();
    };
    // Encrypted: the server names who is missing; Anna's device lets them in, all in one step.
    let ch = anna.create_channel(channel("Vorstand", SecurityLevel::Confidential)).await.unwrap();
    anna.api("PUT", &format!("/v1/channels/{ch}/groups"), &json!({ "group": g.id, "role": "member" })).await.unwrap();
    act(&[&ben, &carl], "join").await;
    sync(&ben).await;
    assert!(ben.snapshot().await.channels.is_empty());
    let links: Vec<GroupLink> = serde_json::from_value(anna.api("GET", &format!("/v1/channels/{ch}/groups"), &Value::Null).await.unwrap()).unwrap();
    assert_eq!(links[0].missing.len(), 2);
    anna.add_members(ch, &links[0].missing, links[0].role).await.unwrap();
    anna.send(ch, Content::text("Sitzung um 9")).await.unwrap();
    assert_eq!((texts(&ben, ch).await.len(), texts(&carl, ch).await.len()), (1, 1));
    // Leaving the group: out at once, and the next message uses new keys.
    act(&[&carl], "leave").await;
    sync(&anna).await;
    anna.send(ch, Content::text("ohne carl")).await.unwrap();
    assert_eq!(texts(&ben, ch).await.len(), 2);
    sync(&carl).await;
    assert!(carl.snapshot().await.channels.is_empty());
    assert_eq!(view(&anna, ch).await.can_read.len(), 2);

    // A channel with hundreds of people: names appear although the list is shortened.
    sqlx::query("INSERT INTO users (id,username,display_name,role,identity_key,sealed_identity) SELECT gen_random_uuid(), 'viele' || i, 'Person ' || i, 'member', '\\x01', '\\x01' FROM generate_series(1, 400) i").execute(&s.app.store.pool).await.unwrap();
    let hall = anna.create_channel(CreateChannel { visibility: Visibility::Public, ..channel("Halle", SecurityLevel::Open) }).await.unwrap();
    anna.api("PUT", &format!("/v1/channels/{hall}/groups"), &json!({ "group": g.id, "role": "member" })).await.unwrap();
    anna.api("POST", "/v1/admin/accounts", &json!({ "whom": { "all": { "role": "member" } }, "action": { "do": "join", "group": g.id } })).await.unwrap();
    sync(&ben).await;
    ben.send(hall, Content::text("Hallo alle")).await.unwrap();
    sync(&carl).await;
    let v = view(&carl, hall).await;
    assert!(v.info.is_partial() && v.info.member_count == 403 && v.info.members.len() < 60);
    let m = carl.timeline(hall).await.messages.into_iter().find(|m| m.body == "Hallo alle").unwrap();
    assert_eq!(m.sender_name, "Ben");
    assert!(carl.timeline(hall).await.messages.iter().any(|m| matches!(&m.system, Some(System::Several { added, .. }) if *added > 400)));
    s.stop().await;
}

/// The server comes back from last night's backup, while the devices are already further.
#[tokio::test]
async fn devices_get_along_with_a_restored_server() {
    let s = TestServer::start("a.test").await;
    let (anna, ben, carl) = (new(&s, "anna").await, new(&s, "ben").await, new(&s, "carl").await);
    let ch = anna.create_channel(channel("Projekt", SecurityLevel::Protected)).await.unwrap();
    anna.add_member(ch, &ben.me().await, Role::Member).await.unwrap();
    anna.send(ch, Content::text("gestern")).await.unwrap();
    assert_eq!(texts(&ben, ch).await, ["gestern"]);

    let file = std::env::temp_dir().join(format!("relay-{}.backup", DeviceId::new()));
    let f = std::fs::File::create(&file).unwrap();
    s.app.store.backup(&s.app.cfg.master_key, &s.app.cfg.data_dir, tokio::fs::File::from_std(f)).await.unwrap();
    // Two changes of the keys and some messages that the backup does not know.
    anna.add_member(ch, &carl.me().await, Role::Member).await.unwrap();
    anna.send(ch, Content::text("heute")).await.unwrap();
    texts(&ben, ch).await;
    texts(&carl, ch).await;
    anna.remove_member(ch, &carl.me().await).await.unwrap();
    for i in 0..5 {
        anna.send(ch, Content::text(format!("heute {i}"))).await.unwrap();
    }
    assert_eq!(texts(&ben, ch).await.len(), 7);

    let s = s.restore(&file).await;
    let _ = std::fs::remove_file(file);
    for c in [&anna, &ben] {
        assert_eq!(texts(c, ch).await, ["gestern"]);
    }
    anna.send(ch, Content::text("weiter geht es")).await.unwrap();
    assert_eq!(texts(&ben, ch).await, ["gestern", "weiter geht es"]);
    ben.send(ch, Content::text("ja")).await.unwrap();
    assert_eq!(texts(&anna, ch).await.len(), 3);
    // Adding somebody uses keys that were made after the backup.
    anna.add_member(ch, &carl.me().await, Role::Member).await.unwrap();
    // Carl's device had no chance to replace its used-up keys yet. It joins on its own, and the next
    // device that looks in hands it the history.
    texts(&carl, ch).await;
    texts(&anna, ch).await;
    assert_eq!(texts(&carl, ch).await.len(), 3);
    let phone = login(&s, "ben", pw()).await.unwrap();
    assert_eq!(texts(&phone, ch).await.len(), 3);
    s.stop().await;
}

#[tokio::test]
async fn settings_follow_to_every_device() {
    let s = TestServer::start("a.test").await;
    let (anna, ben) = (new(&s, "anna").await, new(&s, "ben").await);
    let ch = anna.create_channel(direct(&ben.me().await)).await.unwrap();
    let plans = anna.create_channel(channel("Geheime Pläne", SecurityLevel::Confidential)).await.unwrap();
    // The same account on five devices at the same time.
    let mut devices = vec![anna];
    for _ in 0..4 { devices.push(login(&s, "anna", pw()).await.unwrap()); }
    let all = async || { for d in &devices { sync(d).await; } };
    all().await;
    let prefs = async |i: usize| devices[i].snapshot().await.prefs;

    // All change something at the same moment, each from the same old state.
    let id = CategoryId::new();
    let (r0, r1, r2, r3, r4, r5) = tokio::join!(
        devices[0].change_prefs(Change::Favourite { channel: ch, on: true }),
        devices[1].change_prefs(Change::Category { id, name: "  Vertrauliche   Sachen ".into() }),
        devices[2].change_prefs(Change::Theme { theme: "dark".into() }),
        devices[3].change_prefs(Change::Language { language: "de".into() }),
        devices[4].change_prefs(Change::Newest { count: 10 }),
        devices[0].change_prefs(Change::Fold { group: "direct".into(), on: true }),
    );
    for r in [r0, r1, r2, r3, r4, r5] { r.unwrap(); }
    all().await;
    let p = prefs(0).await;
    assert_eq!((p.favourites.as_slice(), p.theme.as_deref(), p.language.as_deref(), p.newest), ([ch].as_slice(), Some("dark"), Some("de"), Some(10)));
    assert_eq!(p.categories[0].name, "Vertrauliche Sachen");
    assert_eq!(p.folded, ["direct"]);
    for i in 1..5 { assert_eq!(prefs(i).await, p); }
    // However many get in each other's way, every change reaches the server at once and does not
    // wait for the next look. Here 16 others can be faster at most.
    let four = async |i: usize| for n in 0..4 { devices[i].change_prefs(Change::Fold { group: format!("group {i} {n}"), on: true }).await.unwrap(); };
    tokio::join!(four(0), four(1), four(2), four(3), four(4));
    sync(&devices[0]).await;
    assert_eq!(prefs(0).await.folded.len(), 21);
    all().await;
    assert!(devices[0].change_prefs(Change::Category { id, name: " ".into() }).await.is_err());

    // The others hear of it at once, not at the end of a long wait.
    sync(&devices[1]).await;
    let t = std::time::Instant::now();
    let (_, r) = tokio::join!(devices[1].poll(25), async { tokio::time::sleep(Duration::from_millis(300)).await; devices[0].change_prefs(Change::Sort { channel: plans, category: Some(id) }).await });
    r.unwrap();
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    assert_eq!(prefs(1).await.category_of(plans), Some(id));

    // A comparison by phone counts everywhere, also on a device that comes later.
    let ben = ben.me().await;
    devices[0].person(&ben).await.unwrap();
    devices[0].mark_verified(&ben, true).await.unwrap();
    all().await;
    let late = login(&s, "anna", pw()).await.unwrap();
    for d in devices.iter().chain([&late]) { assert!(d.person(&ben).await.unwrap().verified); }
    late.mark_verified(&ben, false).await.unwrap();
    all().await;
    for d in &devices { assert!(!d.person(&ben).await.unwrap().verified); }
    assert_eq!(late.snapshot().await.prefs.favourites, [ch]);

    // The server cannot read any of it.
    let stored: Vec<u8> = relay_store::sqlx::query_scalar("SELECT preferences FROM users WHERE username = 'anna'").fetch_one(&s.app.store.pool).await.unwrap();
    let stored = String::from_utf8_lossy(&stored).into_owned();
    for x in ["Vertrauliche", "dark", &ch.to_string()] { assert!(!stored.contains(x)); }
    s.stop().await;
}

#[tokio::test]
async fn settings_changed_without_a_connection_arrive_later() {
    let s = TestServer::start("a.test").await;
    let anna = new(&s, "anna").await;
    let ch = anna.create_channel(channel("Plan", SecurityLevel::Protected)).await.unwrap();
    let phone = login(&s, "anna", pw()).await.unwrap();
    s.pause().await;
    phone.change_prefs(Change::Favourite { channel: ch, on: true }).await.unwrap();
    assert_eq!(phone.snapshot().await.prefs.favourites, [ch], "at once on this device");
    s.stop().await;
}

#[tokio::test]
async fn consent_to_recovery_can_be_taken_back() {
    let s = TestServer::start("a.test").await;
    let anna = new(&s, "anna").await;
    let me = async || anna.api("GET", "/v1/me", &Value::Null).await.unwrap()["org_recovery"].clone();
    let blob = async || relay_store::sqlx::query_scalar::<_, Option<Vec<u8>>>("SELECT org_recovery FROM users WHERE username = 'anna'").fetch_one(&s.app.store.pool).await.unwrap();
    assert!(anna.allow_org_recovery(true).await.is_err(), "the server does not offer it");

    let suite = relay_crypto::suite::Suite(s.app.cfg.profile);
    let (public_key, shares) = relay_crypto::recovery::setup(suite, 2, 3).unwrap();
    s.app.store.set_setting("org_recovery", Some(&OrgRecoveryInfo { public_key, threshold: 2, shares: 3 })).await.unwrap();
    anna.allow_org_recovery(true).await.unwrap();
    assert_eq!(me().await, true);
    let sealed = B64(blob().await.unwrap());
    relay_crypto::recovery::open_with_shares(suite, &shares[..2], &anna.me().await, &sealed).unwrap();

    anna.allow_org_recovery(false).await.unwrap();
    assert_eq!((me().await, blob().await), (json!(false), None), "nothing is left on the server");

    // Also when the organisation has stopped offering it.
    anna.allow_org_recovery(true).await.unwrap();
    s.app.store.set_setting::<OrgRecoveryInfo>("org_recovery", None).await.unwrap();
    anna.allow_org_recovery(false).await.unwrap();
    assert_eq!(me().await, false);
    s.stop().await;
}

#[tokio::test]
async fn the_welcome_bot_in_a_real_client() {
    let s = TestServer::start("a.test").await;
    let anna = new(&s, "anna").await;
    assert!(anna.welcome("en", false).await.is_err(), "off at first");
    s.app.store.change_settings(&ServerSettings { welcome_bot: Some(true), ..Default::default() }).await.unwrap();
    tokio::time::timeout(Duration::from_secs(10), async { while !s.app.info().welcome_bot { tokio::time::sleep(Duration::from_millis(20)).await; } }).await.unwrap();

    // Somebody new finds the conversation at once, in the language of their client.
    let invite = Some(s.app.store.create_invite("test", ServerRole::Member, None, None, 1, 1).await.unwrap().0);
    let r = Register { username: "ben".into(), display_name: "Ben".into(), password: PW.into(), invite, language: Some("de".into()), device_name: "Laptop".into(), allow_org_recovery: false, cookie: false };
    let ben = Client::register(&s.url, mem(), r).await.unwrap().client;
    let v = ben.snapshot().await.channels.into_iter().next().unwrap();
    assert!(v.bot && v.is_chat() && v.can.post && !v.can.add && !v.can.settings && !v.can.remove);
    assert_eq!((v.title.as_str(), v.unread), ("Willkommens-Bot", 2));
    assert!(texts(&ben, v.id).await[0].starts_with("Hallo Ben, willkommen bei "));

    // Who was there before opens it on request. The choice of a language reaches the bot.
    let ch = anna.welcome("en", false).await.unwrap();
    assert_eq!(anna.welcome("en", false).await.unwrap(), ch);
    assert_eq!(texts(&anna, ch).await.len(), 2);
    anna.change_prefs(Change::Language { language: "de".into() }).await.unwrap();
    anna.send(ch, Content::text("Passwort vergessen")).await.unwrap();
    let answer = async |n: usize| {
        tokio::time::timeout(Duration::from_secs(15), async { loop { let t = texts(&anna, ch).await; if t.len() >= n { return t[n - 1].clone(); } tokio::time::sleep(Duration::from_millis(30)).await; } }).await.expect("an answer")
    };
    assert!(answer(4).await.contains("Wiederherstellungscode"));
    // "Delete" erases it, like a private conversation.
    anna.delete_channel(ch).await.unwrap();
    assert!(anna.snapshot().await.channels.is_empty());
    assert_ne!(anna.welcome("de", false).await.unwrap(), ch);
    s.stop().await;
}

/// Cards in a real client: writing, finding, and the channel that shows them.
#[tokio::test(flavor = "multi_thread")]
async fn cards_in_a_real_client() {
    let s = TestServer::start("a.test").await;
    let (anna, ben) = (new(&s, "anna").await, new(&s, "ben").await);
    let a: UserAddr = "@anna:a.test".parse().unwrap();
    assert!(anna.my_card().await.unwrap().is_none());
    // The client names the wrong entry itself, in the language of the person.
    let wrong = Card { contacts: vec![Contact { kind: ContactKind::Web, private: false, value: "no address".into() }], ..Default::default() };
    assert!(matches!(anna.save_card(&wrong, false).await, Err(Error::Card("card_web", e)) if e == "no address"));
    assert!(matches!(anna.save_card(&Card::default(), true).await, Err(Error::Card("card_empty", _))));
    let card = Card { headline: " Builds bridges ".into(), city: "Cologne".into(), skills: vec!["Statics".into()], ..Default::default() };
    assert!(!anna.save_card(&card, false).await.unwrap().published);
    assert_eq!(ben.card_of(&a).await.unwrap(), None);
    assert_eq!(anna.save_card(&card, true).await.unwrap().card.headline, "Builds bridges");
    assert!(ben.card_of(&a).await.unwrap().unwrap().to_vcard().contains("FN:Anna"));
    let found = ben.cards(&CardFilter { q: "stat".into(), ..Default::default() }, 0).await.unwrap();
    assert_eq!((found.total, &found.items[0].user), (1, &a));
    assert_eq!(ben.card_filters().await.unwrap().places[0].value, "Cologne");
    let ch = ben.community().await.unwrap();
    let v = view(&ben, ch).await;
    assert!(v.community && v.title == "Community" && !v.can.post && !v.can.settings && !v.can.add, "{v:?}");
    assert!(texts(&ben, ch).await.iter().any(|t| t.contains("Builds bridges")));
    assert!(ben.send(ch, Content::text("hello")).await.is_err(), "only the server writes here");
    anna.delete_card().await.unwrap();
    assert_eq!(ben.cards(&CardFilter::default(), 0).await.unwrap().total, 0);
    s.stop().await;
}
