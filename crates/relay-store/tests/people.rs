//! Groups, newcomers, e-mail, notices and new keys, also with thousands of accounts.

use relay_proto::*;
use relay_store::{testing::*, *};
use std::time::{Duration, Instant};

fn add(u: &User, role: Role) -> MemberChange {
    MemberChange { user: u.info.user.clone(), role: Some(role) }
}
fn whom(u: &[&User]) -> Whom {
    Whom::Users(u.iter().map(|u| u.info.user.clone()).collect())
}
async fn join(s: &Store, g: &GroupInfo, u: &[&User]) {
    s.act_on_accounts(&whom(u), &AccountAction::Join { group: g.id }, &s.system().unwrap()).await.unwrap();
}
async fn leave(s: &Store, g: &GroupInfo, u: &[&User]) {
    s.act_on_accounts(&whom(u), &AccountAction::Leave { group: g.id }, &s.system().unwrap()).await.unwrap();
}
async fn role(s: &Store, c: ChannelId, u: &User) -> Option<Role> {
    s.channel(c).await.unwrap().role_of(&u.info.user)
}

#[tokio::test]
async fn groups_give_and_take_access() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    let (anna, ben, carl) = (db.user("anna", ServerRole::Member).await, db.user("ben", ServerRole::Member).await, db.user("carl", ServerRole::Member).await);
    let g = s.create_group("Vertrieb", "").await.unwrap();
    let leads = s.create_group("Leitung", "").await.unwrap();
    assert!(matches!(s.create_group("vertrieb", "").await, Err(StoreError::Conflict(_))));
    let ch = s.create_channel(&channel(SecurityLevel::Open, Visibility::Private), &actor(&anna)).await.unwrap().id;
    assert!(s.link_channel(ch, g.id, Some(Role::Member), &actor(&ben)).await.is_err(), "only administrators of the channel decide");
    s.link_channel(ch, g.id, Some(Role::Reader), &actor(&anna)).await.unwrap();
    s.link_channel(ch, leads.id, Some(Role::Admin), &actor(&anna)).await.unwrap();
    join(s, &g, &[&ben, &carl]).await;
    assert_eq!((role(s, ch, &ben).await, role(s, ch, &carl).await), (Some(Role::Reader), Some(Role::Reader)));
    // The highest of all roles counts, and it goes back down.
    join(s, &leads, &[&ben]).await;
    assert_eq!(role(s, ch, &ben).await, Some(Role::Admin));
    leave(s, &leads, &[&ben]).await;
    assert_eq!(role(s, ch, &ben).await, Some(Role::Reader));
    // Access through a group ends with the group, not by hand.
    assert!(matches!(s.change_member(ch, &MemberChange { user: ben.info.user.clone(), role: None }, &actor(&anna)).await, Err(StoreError::ByGroup)));
    // What somebody was given personally stays.
    s.change_member(ch, &add(&carl, Role::Member), &actor(&anna)).await.unwrap();
    leave(s, &g, &[&ben, &carl]).await;
    assert_eq!((role(s, ch, &ben).await, role(s, ch, &carl).await), (None, Some(Role::Member)));
    join(s, &g, &[&ben]).await;
    s.delete_group(g.id, &s.system().unwrap()).await.unwrap();
    assert_eq!(role(s, ch, &ben).await, None);

    // Teams: leaving takes the channels of the team along, unless another group still gives access.
    let g = s.create_group("Einkauf", "").await.unwrap();
    let team = s.create_team(&CreateTeam { name: "Einkauf".into(), description: String::new() }, Some(&anna)).await.unwrap().id;
    s.link_team(team, g.id, Some(Role::Member), &anna.info.user).await.unwrap();
    join(s, &g, &[&ben, &carl]).await;
    assert_eq!(s.team_role(team, ben.id).await.unwrap(), Some(Role::Member));
    let tc = s.create_channel(&CreateChannel { team: Some(team), ..channel(SecurityLevel::Open, Visibility::Team) }, &actor(&anna)).await.unwrap().id;
    for u in [&ben, &carl] {
        s.change_member(tc, &add(u, Role::Member), &actor(u)).await.unwrap();
    }
    s.link_channel(tc, leads.id, Some(Role::Reader), &actor(&anna)).await.unwrap();
    join(s, &leads, &[&carl]).await;
    leave(s, &g, &[&ben, &carl]).await;
    assert_eq!((s.team_role(team, ben.id).await.unwrap(), role(s, tc, &ben).await, role(s, tc, &carl).await), (None, None, Some(Role::Reader)));
    assert!(matches!(s.set_team_member(team, "anna", None).await, Err(StoreError::Conflict(_))), "a team keeps an administrator");

    // Encrypted channels: the server names who is missing, but never adds anybody.
    let sec = s.create_channel(&channel(SecurityLevel::Confidential, Visibility::Private), &actor(&anna)).await.unwrap().id;
    let bot = db.user("helfer", ServerRole::Bot).await;
    join(s, &g, &[&ben, &bot]).await;
    s.link_channel(sec, g.id, Some(Role::Member), &actor(&anna)).await.unwrap();
    assert_eq!(role(s, sec, &ben).await, None);
    assert_eq!(s.channel_groups(sec, &actor(&anna)).await.unwrap()[0].missing, std::slice::from_ref(&ben.info.user));
    s.change_member(sec, &add(&ben, Role::Member), &actor(&anna)).await.unwrap();
    assert!(s.channel_groups(sec, &actor(&anna)).await.unwrap()[0].missing.is_empty());
    leave(s, &g, &[&ben]).await;
    assert_eq!(role(s, sec, &ben).await, None, "taking away works without a member's device");
    db.close().await;
}

#[tokio::test]
async fn newcomers_and_settings() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    let anna = db.user("anna", ServerRole::Admin).await;
    let all = s.create_group("Alle", "").await.unwrap();
    s.change_settings(&ServerSettings { default_groups: vec![all.id], newcomer_days: Some(7), ..Default::default() }).await.unwrap();
    assert!(s.change_settings(&ServerSettings { default_groups: vec![GroupId::new()], ..Default::default() }).await.is_err());
    let make = async |name: &str, newcomers, visibility| s.create_channel(&CreateChannel { name: name.into(), newcomers, ..channel(SecurityLevel::Open, visibility) }, &actor(&anna)).await;
    let (hall, _staff) = (make("Willkommen", true, Visibility::Public).await.unwrap(), make("Personal", false, Visibility::Public).await.unwrap());
    let staff = _staff.id;
    assert!(make("Geheim", true, Visibility::Private).await.is_err(), "private channels cannot be open to strangers");

    assert!(matches!(s.register(&registration("a.test", "neu", None), Registration::Invite).await, Err(StoreError::Forbidden(_))));
    let neu = s.register(&registration("a.test", "neu", None), Registration::Newcomer).await.unwrap();
    assert_eq!(neu.info.role, ServerRole::Newcomer);
    let found: Vec<_> = s.discover(&actor(&neu), "").await.unwrap().into_iter().map(|c| c.id).collect();
    assert_eq!(found, [hall.id]);
    assert!(matches!(s.channel_for(staff, &actor(&neu)).await, Err(StoreError::NotFound)));
    assert!(matches!(s.change_member(staff, &add(&neu, Role::Member), &actor(&neu)).await, Err(StoreError::NotFound)));
    s.change_member(hall.id, &add(&neu, Role::Member), &actor(&neu)).await.unwrap();
    s.send(hall.id, &message("Hallo"), &actor(&neu)).await.unwrap();
    assert!(s.create_channel(&channel(SecurityLevel::Open, Visibility::Private), &actor(&neu)).await.is_err());

    // After the chosen time a newcomer becomes a member and joins the groups for everybody.
    assert_eq!(s.promote_newcomers().await.unwrap(), 0);
    sqlx::query("UPDATE users SET created_at = now() - interval '8 days' WHERE username = 'neu'").execute(&s.pool).await.unwrap();
    assert_eq!(s.promote_newcomers().await.unwrap(), 1);
    let neu = s.user("neu").await.unwrap();
    assert_eq!((neu.info.role, s.group(all.id).await.unwrap().members), (ServerRole::Member, 1));
    assert!(s.channel_for(staff, &actor(&neu)).await.is_ok());

    // Rules for creating.
    s.change_settings(&ServerSettings { teams_by_admins: Some(true), channels_by_admins: Some(true), retention_days: Some(90), ..Default::default() }).await.unwrap();
    assert!(s.create_channel(&channel(SecurityLevel::Open, Visibility::Private), &actor(&neu)).await.is_err());
    let t = CreateTeam { name: "Team".into(), description: String::new() };
    assert!(s.create_team(&t, Some(&neu)).await.is_err());
    let team = s.create_team(&t, Some(&anna)).await.unwrap().id;
    s.set_team_member(team, "neu", Some(Role::Admin)).await.unwrap();
    let c = s.create_channel(&CreateChannel { team: Some(team), ..channel(SecurityLevel::Open, Visibility::Team) }, &actor(&neu)).await.unwrap();
    assert_eq!(c.retention_days, Some(90));

    // Management without access: names and switches, never contents.
    assert!(matches!(s.delete_team(team).await, Err(StoreError::Conflict(_))));
    assert!(s.manage_channel(c.id, &ManageChannel { admin: Some(anna.info.user.clone()), ..Default::default() }, &anna.info.user).await.is_err(), "an administrator cannot appoint themself");
    s.manage_channel(c.id, &ManageChannel { archived: Some(true), ..Default::default() }, &anna.info.user).await.unwrap();
    assert!(s.send(c.id, &message("x"), &actor(&neu)).await.is_err());
    s.delete_channel(c.id).await.unwrap();
    s.delete_team(team).await.unwrap();

    // Somebody has to stay in charge.
    let r = s.act_on_accounts(&Whom::All(Filter::default()), &AccountAction::Block, &anna.info.user).await;
    assert!(matches!(r, Err(StoreError::Conflict(_))));
    assert!(s.set_role("anna", ServerRole::Member).await.is_err());
    assert!(!s.user("neu").await.unwrap().info.deactivated, "all or nothing");
    db.close().await;
}

#[tokio::test]
async fn five_thousand_accounts() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    let anna = db.user("anna", ServerRole::Admin).await;
    s.fill(5000).await;
    let quick = async |what: &str, limit: u64, f: &mut dyn FnMut() -> std::pin::Pin<Box<dyn Future<Output = ()>>>| {
        let t = Instant::now();
        f().await;
        println!("{what}: {:?}", t.elapsed());
        assert!(t.elapsed() < Duration::from_millis(limit), "{what} took {:?}", t.elapsed());
    };
    let p = s.accounts(&Filter { limit: Some(20), offset: 40, ..Default::default() }).await.unwrap();
    assert_eq!((p.total, p.items.len(), p.items[0].info.user.name()), (5001, 20, "user0040"));
    let p = s.accounts(&Filter { q: "person 49".into(), role: Some(ServerRole::Guest), ..Default::default() }).await.unwrap();
    assert_eq!(p.total, 2, "4900 and 4950");

    let g = s.create_group("Belegschaft", "").await.unwrap();
    let ch = s.create_channel(&CreateChannel { name: "Aktuelles".into(), ..channel(SecurityLevel::Open, Visibility::Public) }, &actor(&anna)).await.unwrap().id;
    let team = s.create_team(&CreateTeam { name: "Firma".into(), description: String::new() }, Some(&anna)).await.unwrap().id;
    s.link_channel(ch, g.id, Some(Role::Member), &actor(&anna)).await.unwrap();
    s.link_team(team, g.id, Some(Role::Member), &anna.info.user).await.unwrap();
    let (st, by, gid) = (s.clone(), anna.info.user.clone(), g.id);
    quick("everybody joins", 8000, &mut || { let (s, by) = (st.clone(), by.clone()); Box::pin(async move {
        assert_eq!(s.act_on_accounts(&Whom::All(Filter { role: Some(ServerRole::Member), ..Default::default() }), &AccountAction::Join { group: gid }, &by).await.unwrap(), 4837);
    }) }).await;
    let info = s.channel_for(ch, &actor(&anna)).await.unwrap();
    assert_eq!((info.member_count, info.members.len()), (4838, 1), "a large list is not sent as a whole");
    assert!(info.is_partial());
    // One line in the channel, not five thousand.
    assert_eq!(s.events(ch, 0, None, 500).await.unwrap().iter().filter(|e| e.kind == EventKind::Membership).count(), 1);
    let some = s.user("user0001").await.unwrap();
    s.send(ch, &message("Hallo zusammen"), &actor(&some)).await.unwrap();
    let st = s.clone();
    quick("page of members", 500, &mut || { let (s, a) = (st.clone(), actor(&some)); Box::pin(async move {
        let p = s.channel_members(ch, &a, "person 123", &[], 0, 5).await.unwrap();
        assert_eq!((p.total, p.items.len()), (10, 5));
        let p = s.channel_members(ch, &a, "", &["@user4999:a.test".parse().unwrap()], 0, 50).await.unwrap();
        assert_eq!(p.items[0].display_name, "Person 4999");
        assert_eq!(s.team_members(team, "", 100, 50).await.unwrap().items.len(), 50);
    }) }).await;
    let st = s.clone();
    quick("everybody leaves", 8000, &mut || { let (s, by) = (st.clone(), by.clone()); Box::pin(async move {
        s.act_on_accounts(&Whom::All(Filter { group: Some(gid), ..Default::default() }), &AccountAction::Leave { group: gid }, &by).await.unwrap();
    }) }).await;
    assert_eq!(s.channel(ch).await.unwrap().member_count, 1);
    db.close().await;
}

#[tokio::test]
async fn mail_codes_and_notices() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    let (anna, ben) = (db.user("anna", ServerRole::Member).await, db.user("ben", ServerRole::Member).await);
    let (to, code) = s.new_address(&ben, " ben@mail.test ", "de").await.unwrap();
    assert_eq!((to.address.as_str(), to.language.as_str()), ("ben@mail.test", "de"));
    assert!(s.new_address(&ben, "ben@mail.test", "de").await.is_err(), "nobody can flood a mailbox");
    assert!(s.mail_settings(ben.id).await.unwrap().address.is_none(), "not confirmed yet");
    assert!(s.confirm_address(anna.id, &code).await.is_err());
    assert!(s.confirm_address(ben.id, "AAAAA-AAAAA").await.is_err());
    s.confirm_address(ben.id, &code.to_lowercase()).await.unwrap();
    assert!(s.confirm_address(ben.id, &code).await.is_err(), "a code works once");
    assert_eq!(s.mail_settings(ben.id).await.unwrap().address.as_deref(), Some("ben@mail.test"));
    let leak: bool = sqlx::query_scalar("SELECT position('ben@mail'::bytea IN email) > 0 FROM users WHERE username = 'ben'").fetch_one(&s.pool).await.unwrap();
    assert!(!leak, "the database alone does not contain the address");

    let open = s.create_channel(&CreateChannel { name: "Garten".into(), ..channel(SecurityLevel::Open, Visibility::Private) }, &actor(&anna)).await.unwrap().id;
    let other = s.create_channel(&channel(SecurityLevel::Open, Visibility::Private), &actor(&anna)).await.unwrap().id;
    for c in [open, other] {
        s.change_member(c, &add(&ben, Role::Member), &actor(&anna)).await.unwrap();
        s.send(c, &message("alt"), &actor(&anna)).await.unwrap();
    }
    let old = async || { sqlx::query("UPDATE events SET at = now() - interval '2 minutes'").execute(&s.pool).await.unwrap(); };
    old().await;
    assert!(s.due_notices().await.unwrap().is_empty(), "off unless somebody wants it");
    s.set_channel_notify(open, &ben.info.user, &ChannelNotify { app: None, mail: Some(Notify::Hourly) }).await.unwrap();
    assert!(s.due_notices().await.unwrap().is_empty(), "only what comes from now on");
    s.send(open, &message("neu"), &actor(&anna)).await.unwrap();
    s.send(other, &message("neu"), &actor(&anna)).await.unwrap();
    assert!(s.due_notices().await.unwrap().is_empty(), "who is reading right now needs no e-mail");
    old().await;
    let d = s.due_notices().await.unwrap();
    assert_eq!((d.len(), d[0].to.address.as_str(), &d[0].items), (1, "ben@mail.test", &vec![(Some("Garten".to_owned()), 1)]));
    assert!(s.due_notices().await.unwrap().is_empty());
    s.undo_notice(&d[0]).await.unwrap();
    assert_eq!(s.due_notices().await.unwrap().len(), 1, "a failed e-mail is tried again");
    s.send(open, &message("noch eins"), &actor(&anna)).await.unwrap();
    old().await;
    assert!(s.due_notices().await.unwrap().is_empty(), "at most once an hour");
    sqlx::query("UPDATE channel_members SET mailed_at = now() - interval '61 minutes' WHERE mailed_at IS NOT NULL").execute(&s.pool).await.unwrap();
    assert_eq!(s.due_notices().await.unwrap()[0].items[0].1, 1);
    // What was read needs no notice.
    s.send(open, &message("gelesen"), &actor(&anna)).await.unwrap();
    old().await;
    sqlx::query("UPDATE channel_members SET mailed_at = NULL").execute(&s.pool).await.unwrap();
    s.set_read(open, &ben.info.user, 100).await.unwrap();
    assert!(s.due_notices().await.unwrap().is_empty());
    // For everything at once, with names only where the server can read along anyway.
    s.set_notify(&ben, &DefaultNotify { app: Notify::Off, mail: Notify::Direct }).await.unwrap();
    let dm = s.create_channel(&CreateChannel { kind: ChannelKind::Direct, name: String::new(), members: vec![ben.info.user.clone()], ..channel(SecurityLevel::Protected, Visibility::Private) }, &actor(&anna)).await.unwrap().id;
    s.commit(dm, &PostCommit { renew: false, base_epoch: None, payload: CommitPayload { epoch: 0, commit: B64(vec![]), welcome: None, welcome_for: vec![] }, group_info: B64(vec![6]), link: None, members: vec![] }, &actor(&anna)).await.unwrap();
    s.send(dm, &SendEvent::Encrypted { id: EventId::new(), payload: EncryptedPayload { epoch: 0, ciphertext: B64(vec![1]) }, blobs: vec![] }, &actor(&anna)).await.unwrap();
    old().await;
    let d = s.due_notices().await.unwrap();
    assert_eq!((&d[0].items, d[0].brief), (&vec![(None, 1)], false));
    // Or nothing at all except that there is something.
    sqlx::raw_sql("UPDATE users SET privacy = '{\"mail_names\":false}' WHERE username = 'ben'; UPDATE channel_members SET mailed_at = NULL, mailed_seq = 0").execute(&s.pool).await.unwrap();
    assert!(s.due_notices().await.unwrap()[0].brief);
    s.remove_address(ben.id).await.unwrap();
    assert_eq!(s.mail_settings(ben.id).await.unwrap().notify.mail, Notify::Off);
    db.close().await;
}

#[tokio::test]
async fn a_new_start_keeps_the_old_keys_locked_away() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    let (anna, ben) = (db.user("anna", ServerRole::Member).await, db.user("ben", ServerRole::Member).await);
    assert!(s.password_code("ben").await.unwrap().is_none() && s.password_code("niemand").await.unwrap().is_none());
    let (_, c) = s.new_address(&ben, "ben@mail.test", "de").await.unwrap();
    s.confirm_address(ben.id, &c).await.unwrap();
    let ch = s.create_channel(&channel(SecurityLevel::Protected, Visibility::Private), &actor(&anna)).await.unwrap().id;
    s.change_member(ch, &add(&ben, Role::Member), &actor(&anna)).await.unwrap();
    s.put_vault(ben.id, &[VaultEntry { channel: ch, epoch: 0, sealed: B64(vec![7]) }]).await.unwrap();
    let session = s.create_session(ben.id, None, "Alt").await.unwrap();
    let secret = relay_crypto::totp::new_secret();
    let now = chrono::Utc::now().timestamp() as u64;
    s.enable_totp(ben.id, &secret, &relay_crypto::totp::code_at(&secret, now - 30)).await.unwrap();

    let (_, _, code) = s.password_code("BEN").await.unwrap().unwrap();
    let reg = registration("a.test", "ben", None);
    let mut credentials = reg.credentials;
    for c in &mut credentials {
        c.auth_key = B64(vec![40; 32]);
    }
    let mut r = ResetRequest { username: "ben".into(), code: "00000-00000".into(), totp: None, keys: FreshKeys { credentials, identity_key: reg.identity_key, sealed_identity: B64(vec![4]), org_recovery: None, device: reg.device }, cookie: false };
    assert!(matches!(s.reset_account(&r).await.unwrap(), ResetOutcome::Denied));
    r.code = code;
    assert!(matches!(s.reset_account(&r).await.unwrap(), ResetOutcome::TotpNeeded), "the second factor still counts");
    r.totp = Some(relay_crypto::totp::code_at(&secret, chrono::Utc::now().timestamp() as u64));
    assert!(matches!(s.reset_account(&r).await.unwrap(), ResetOutcome::Ok(_)));
    assert!(matches!(s.reset_account(&r).await.unwrap(), ResetOutcome::Denied), "the code is used up");
    assert!(s.session(&session).await.is_err(), "all other devices are signed out");
    assert!(s.vault(ben.id).await.unwrap().is_empty());
    let last = s.events(ch, 0, None, 100).await.unwrap().pop().unwrap();
    assert_eq!(serde_json::from_value::<MembershipPayload>(last.payload).unwrap(), MembershipPayload::NewKeys { user: ben.info.user.clone() });

    let old = s.retired(ben.id).await.unwrap();
    assert_eq!(old[0].methods.len(), 2);
    assert!(s.open_retired(ben.id, old[0].id, CredentialKind::Password, &B64(vec![40; 32])).await.is_err(), "the new password does not open old keys");
    assert!(s.open_retired(anna.id, old[0].id, CredentialKind::Password, &B64(vec![1; 32])).await.is_err());
    let k = s.open_retired(ben.id, old[0].id, CredentialKind::Password, &B64(vec![1; 32])).await.unwrap();
    assert_eq!((k.sealed_account_key, k.vault.len()), (B64(vec![1; 96]), 1));
    s.forget_retired(ben.id, old[0].id).await.unwrap();
    assert!(s.retired(ben.id).await.unwrap().is_empty());

    // Guessing ends after five attempts, also with the right code afterwards.
    let (_, _, code) = s.password_code("ben").await.unwrap().unwrap();
    for _ in 0..5 {
        assert!(s.use_code(ben.id, CodeFor::Password, "11111-11111").await.unwrap().is_none());
    }
    assert!(s.use_code(ben.id, CodeFor::Password, &code).await.unwrap().is_none());
    db.close().await;
}

/// An existing database keeps everything when the server is updated.
#[tokio::test]
async fn updating_an_existing_database() {
    let db = TestDb::new("a.test").await;
    let pool = &db.store.pool;
    sqlx::raw_sql("DROP SCHEMA public CASCADE; CREATE SCHEMA public").execute(pool).await.unwrap();
    pool.close().await;
    let pool = sqlx::PgPool::connect(&db.url).await.unwrap();
    MIGRATIONS.run_to(1, &pool).await.unwrap();
    sqlx::raw_sql("INSERT INTO users (id,username,display_name,role,identity_key,sealed_identity) VALUES ('00000000-0000-0000-0000-000000000001','anna','Anna','admin','\\x01','\\x01');
        INSERT INTO teams (id,name) VALUES ('00000000-0000-0000-0000-000000000002','Team');
        INSERT INTO team_members VALUES ('00000000-0000-0000-0000-000000000002','00000000-0000-0000-0000-000000000001','admin');
        INSERT INTO channels (id,hub,kind,name,visibility,level,created_by) VALUES ('00000000-0000-0000-0000-000000000003','a.test','channel','Garten','public','open','@anna:a.test');
        INSERT INTO channel_members (channel_id,member,server,display_name,role) VALUES ('00000000-0000-0000-0000-000000000003','@anna:a.test','a.test','Anna','admin')").execute(&pool).await.unwrap();
    pool.close().await;
    let s = Store::connect(&db.url, &relay_crypto::Key::from_slice(&TEST_KEY).unwrap(), "a.test").await.unwrap();
    let anna = s.user("anna").await.unwrap();
    let ch = s.my_channels(&anna.info.user).await.unwrap().remove(0);
    // Everybody keeps the access they were given, also when a group comes and goes.
    let g = s.create_group("Alle", "").await.unwrap();
    s.link_channel(ch.id, g.id, Some(Role::Member), &actor(&anna)).await.unwrap();
    join(&s, &g, &[&anna]).await;
    leave(&s, &g, &[&anna]).await;
    assert_eq!(role(&s, ch.id, &anna).await, Some(Role::Admin));
    assert!(!ch.newcomers);
    s.pool.close().await;
    db.close().await;
}

#[tokio::test]
async fn the_conversation_with_the_welcome_bot() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    let (root, anna) = (db.user("root", ServerRole::Admin).await, db.user("anna", ServerRole::Member).await);
    for taken in ["welcome-bot", "relay.integration"] {
        assert!(matches!(s.register(&registration("a.test", taken, None), Registration::Member).await, Err(StoreError::Conflict(_))), "{taken}");
    }
    // Two devices that ask at the same moment get one conversation.
    let (x, y) = tokio::join!(s.welcome_channel(&anna, "Welcome bot"), s.welcome_channel(&anna, "Welcome bot"));
    let ((x, new_x), (y, new_y)) = (x.unwrap(), y.unwrap());
    assert!(x == y && new_x != new_y);
    let info = s.channel(x).await.unwrap();
    assert!(info.is_welcome("a.test") && !info.is_welcome("b.test") && info.level == SecurityLevel::Open && info.visibility == Visibility::Private && !info.federated);
    assert_eq!(info.members.iter().map(|m| (m.user.name(), m.bot, m.role)).collect::<Vec<_>>(), [("anna", false, Role::Member), ("welcome-bot", true, Role::Member)]);
    assert!(s.is_welcome_channel(x).await.unwrap());
    s.post_as_bot(x, "Hello").await.unwrap();

    // It belongs to this person alone. Administrators neither see nor change it.
    assert!(matches!(s.channel_for(x, &actor(&root)).await, Err(StoreError::NotFound)));
    for u in [&anna, &root] { assert!(s.change_member(x, &add(&root, Role::Member), &actor(u)).await.is_err()); }
    assert!(s.update_channel(x, &UpdateChannel { name: Some("Mine".into()), ..Default::default() }, &actor(&anna)).await.is_err());
    assert_eq!(s.all_channels("", 0, 50).await.unwrap().total, 0);

    // Whoever leaves erases it, and may begin again.
    let gone = async |id: ChannelId| matches!(s.channel(id).await, Err(StoreError::NotFound));
    s.change_member(x, &MemberChange { user: anna.info.user.clone(), role: None }, &actor(&anna)).await.unwrap();
    assert!(gone(x).await);
    let (z, new) = s.welcome_channel(&anna, "Welcome bot").await.unwrap();
    assert!(new && z != x);
    s.erase_user("anna", false).await.unwrap();
    assert!(gone(z).await);

    // An account that had the name before this version keeps it, and then there is no bot.
    let ben = db.user("ben", ServerRole::Member).await;
    sqlx::query("UPDATE users SET username = 'welcome-bot' WHERE id = $1").bind(ben.id).execute(&s.pool).await.unwrap();
    let on = ServerSettings { welcome_bot: Some(true), ..Default::default() };
    assert!(matches!(s.change_settings(&on).await, Err(StoreError::Conflict(_))));
    db.close().await;
}

#[tokio::test]
async fn cards_and_the_channel_that_collects_them() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    let (root, anna, ben, guest, new) = (db.user("root", ServerRole::Admin).await, db.user("anna", ServerRole::Member).await, db.user("ben", ServerRole::Member).await, db.user("gast", ServerRole::Guest).await, db.user("neu", ServerRole::Newcomer).await);
    let card = |head: &str, org: &str, skills: &[&str]| Card { headline: head.into(), organization: org.into(), skills: skills.iter().map(|s| (*s).into()).collect(), city: "Köln".into(), languages: vec!["de".into()], ..Default::default() };
    let phone = |n: &str| vec![Contact { kind: ContactKind::Phone, private: false, value: n.into() }];

    // A draft is nobody's business, and there is no channel yet.
    assert_eq!(s.my_card(anna.id).await.unwrap(), None);
    let c = s.save_card(&anna, &Card { contacts: phone("+49 221 1111"), ..card(" Builds  bridges ", "City of Cologne", &["Rust", "Chess"]) }, false).await.unwrap();
    assert!(!c.published && c.card.headline == "Builds bridges");
    assert_eq!((s.card_of("anna").await.unwrap(), s.cards(&CardFilter::default(), 0, 50).await.unwrap().total), (None, 0));
    assert!(s.discover(&actor(&ben), "Community").await.unwrap().is_empty());

    // Two who publish at the same moment share one channel. Each card is there once.
    let (x, y) = (card("Plans roads", "city of cologne", &["rust"]), Card { contacts: phone("+49 221 1111"), ..c.card.clone() });
    let (a, b) = tokio::join!(s.save_card(&anna, &y, true), s.save_card(&ben, &x, true));
    assert!(a.unwrap().published && b.unwrap().published);
    let ch = s.join_community(&root).await.unwrap();
    let info = s.channel(ch).await.unwrap();
    assert!(info.is_community("a.test") && !info.is_community("b.test") && !info.is_welcome("a.test") && info.name == "Community" && info.level == SecurityLevel::Open && info.visibility == Visibility::Public && !info.federated && !info.newcomers);
    assert_eq!(info.members.iter().map(|m| (m.user.name(), m.role)).collect::<Vec<_>>(), [("anna", Role::Reader), ("ben", Role::Reader), ("root", Role::Reader)]);
    let texts = async || -> Vec<String> { s.events(ch, 0, None, 100).await.unwrap().iter().filter_map(|e| e.payload["body"].as_str().map(str::to_owned)).collect() };
    assert_eq!(texts().await.len(), 2);
    assert!(s.search(&root.info.user, "bridges", None, 10).await.unwrap().len() == 1);

    // Nobody writes there, and nobody manages it, not even an administrator.
    for u in [&anna, &root] {
        assert!(matches!(s.send(ch, &message("Hi"), &actor(u)).await, Err(StoreError::Forbidden(_))));
        assert!(s.change_member(ch, &add(&guest, Role::Member), &actor(u)).await.is_err());
        assert!(s.update_channel(ch, &UpdateChannel { archived: Some(true), ..Default::default() }, &actor(u)).await.is_err());
    }
    assert!(s.delete_channel(ch).await.is_err() && s.manage_channel(ch, &relay_store::ManageChannel { archived: Some(true), ..Default::default() }, &root.info.user).await.is_err());
    assert_eq!(s.all_channels("", 0, 50).await.unwrap().total, 0);
    // People leave it and find it again, but only to read.
    s.change_member(ch, &MemberChange { user: ben.info.user.clone(), role: None }, &actor(&ben)).await.unwrap();
    assert_eq!(s.discover(&actor(&ben), "comm").await.unwrap().len(), 1);
    let info = s.change_member(ch, &add(&ben, Role::Member), &actor(&ben)).await.unwrap();
    assert_eq!(info.role_of(&ben.info.user), Some(Role::Reader));
    for u in [&guest, &new] {
        assert!(s.join_community(u).await.is_err() && s.channel_for(ch, &actor(u)).await.is_err() && s.change_member(ch, &add(u, Role::Member), &actor(u)).await.is_err());
    }

    // Everything can be searched and filtered, and the choices count the same word once.
    let find = async |f: CardFilter| -> Vec<String> { s.cards(&f, 0, 50).await.unwrap().items.into_iter().map(|e| e.user.name().to_owned()).collect() };
    let none = CardFilter::default();
    assert_eq!(find(none.clone()).await, ["anna", "ben"]);
    for (f, want) in [
        (CardFilter { q: "RUST bridges".into(), ..none.clone() }, vec!["anna"]), (CardFilter { q: "ben".into(), ..none.clone() }, vec!["ben"]), (CardFilter { q: "1111".into(), ..none.clone() }, vec!["anna"]), (CardFilter { q: "100%".into(), ..none.clone() }, vec![]),
        (CardFilter { organization: "City of Cologne".into(), ..none.clone() }, vec!["anna", "ben"]), (CardFilter { skill: "chess".into(), ..none.clone() }, vec!["anna"]), (CardFilter { place: "KÖLN".into(), ..none.clone() }, vec!["anna", "ben"]),
        (CardFilter { language: "de".into(), ..none.clone() }, vec!["anna", "ben"]), (CardFilter { language: "fr".into(), ..none.clone() }, vec![]), (CardFilter { open_to: "projects".into(), ..none.clone() }, vec![]),
    ] { assert_eq!(find(f.clone()).await, want, "{f:?}"); }
    let p = s.cards(&none, 1, 1).await.unwrap();
    assert_eq!((p.total, p.items[0].user.name()), (2, "ben"));
    let f = s.card_filters().await.unwrap();
    let pairs = |v: &[Count]| v.iter().map(|c| (c.value.to_lowercase(), c.count)).collect::<Vec<_>>();
    assert_eq!((pairs(&f.organizations), pairs(&f.skills), pairs(&f.places)), (vec![("city of cologne".into(), 2)], vec![("rust".into(), 2), ("chess".into(), 1)], vec![("köln".into(), 2)]));

    // A new version replaces the old one everywhere, also those in between, and is no news.
    let before = s.channel(ch).await.unwrap().last_seq;
    for n in ["+49 221 2222", "+49 221 3333"] { s.save_card(&anna, &Card { contacts: phone(n), ..c.card.clone() }, true).await.unwrap(); }
    s.save_card(&anna, &Card { contacts: phone("+49 221 3333"), ..c.card.clone() }, true).await.unwrap();
    assert_eq!(s.channel(ch).await.unwrap().last_seq, before + 2, "nothing to tell about the same card");
    let t = texts().await.join("\n");
    assert!(!t.contains("1111") && !t.contains("2222") && t.contains("3333"), "{t}");
    assert!(s.search(&root.info.user, "1111", None, 10).await.unwrap().is_empty());

    // Hidden, deleted, blocked: nothing of it stays in the channel, and only a deleted card is gone.
    s.hide_card("anna").await.unwrap();
    assert!(matches!(s.hide_card("anna").await, Err(StoreError::NotFound)));
    assert!(!texts().await.join("\n").contains("3333"));
    assert!(s.my_card(anna.id).await.unwrap().is_some_and(|c| !c.published && c.card.headline == "Builds bridges"));
    s.save_card(&anna, &c.card, true).await.unwrap();
    s.act_on_accounts(&whom(&[&anna]), &AccountAction::Block, &root.info.user).await.unwrap();
    assert!(s.card_of("anna").await.unwrap().is_none() && !texts().await.join("\n").contains("bridges"));
    assert!(s.save_card(&anna, &c.card, true).await.is_err());
    assert!(s.delete_card(ben.id).await.unwrap() && !s.delete_card(ben.id).await.unwrap() && texts().await.is_empty());
    assert_eq!(s.my_card(ben.id).await.unwrap(), None);

    // Guests and newcomers show themselves too. They do not become members by it.
    for u in [&guest, &new] { s.save_card(u, &card("Hello", "", &[]), true).await.unwrap(); }
    assert_eq!(find(none.clone()).await, ["gast", "neu"]);
    assert_eq!(s.channel(ch).await.unwrap().member_count, 3, "root, and anna and ben from before");
    assert_eq!(s.export_user(&guest).await.unwrap()["card"][0]["card"]["headline"], "Hello");
    // A card goes with the account, also where messages have to be kept.
    s.erase_user("gast", false).await.unwrap();
    assert_eq!(texts().await.len(), 1);
    // Deleting the message withdraws the card, by whatever way it happens.
    s.save_card(&ben, &card("Plans roads", "", &[]), true).await.unwrap();
    let e = s.events(ch, 0, None, 100).await.unwrap().into_iter().rfind(|e| e.sender == ben.info.user).unwrap();
    s.delete_event(ch, e.id, None, &actor(&ben)).await.unwrap();
    assert!(s.my_card(ben.id).await.unwrap().is_some_and(|c| !c.published));

    // Switched off, everything is hidden. Switched on again, it is back.
    s.save_card(&ben, &card("Plans roads", "", &[]), true).await.unwrap();
    s.change_settings(&ServerSettings { cards: Some(false), ..Default::default() }).await.unwrap();
    assert!(matches!(s.my_card(ben.id).await, Err(StoreError::NotFound)) && s.cards(&none, 0, 1).await.is_err() && s.join_community(&ben).await.is_err());
    assert!(s.channel_for(ch, &actor(&ben)).await.is_err() && s.channel_for(ch, &actor(&root)).await.is_err() && s.discover(&actor(&ben), "").await.unwrap().is_empty());
    s.change_settings(&ServerSettings::default()).await.unwrap();
    assert_eq!(s.channel_for(ch, &actor(&ben)).await.unwrap().role_of(&ben.info.user), Some(Role::Reader));
    assert_eq!(s.join_community(&ben).await.unwrap(), ch);
    assert_eq!(find(none).await, ["ben", "neu"]);
    db.close().await;
}

/// What was deleted must not live on in an edit of the message.
#[tokio::test]
async fn deleting_a_message_erases_its_edits() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    let anna = db.user("anna", ServerRole::Member).await;
    let c = s.create_channel(&channel(SecurityLevel::Open, Visibility::Public), &actor(&anna)).await.unwrap();
    let e = s.send(c.id, &message("first"), &actor(&anna)).await.unwrap();
    for body in ["second", "third"] { s.send(c.id, &SendEvent::Message { id: EventId::new(), content: Content::Edit { target: e.id, body: body.into() } }, &actor(&anna)).await.unwrap(); }
    s.delete_event(c.id, e.id, None, &actor(&anna)).await.unwrap();
    assert!(s.events(c.id, 0, None, 100).await.unwrap().iter().all(|e| e.payload.get("body").is_none()));
    db.close().await;
}
