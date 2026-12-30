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
    s.commit(dm, &PostCommit { base_epoch: None, payload: CommitPayload { epoch: 0, commit: B64(vec![]), welcome: None, welcome_for: vec![] }, group_info: B64(vec![6]), link: None, members: vec![] }, &actor(&anna)).await.unwrap();
    s.send(dm, &SendEvent::Encrypted { id: EventId::new(), payload: EncryptedPayload { epoch: 0, ciphertext: B64(vec![1]) }, blobs: vec![] }, &actor(&anna)).await.unwrap();
    old().await;
    assert_eq!(s.due_notices().await.unwrap()[0].items, vec![(None, 1)]);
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

    let (_, code) = s.password_code("BEN").await.unwrap().unwrap();
    let reg = registration("a.test", "ben", None);
    let mut credentials = reg.credentials;
    for c in &mut credentials {
        c.auth_key = B64(vec![40; 32]);
    }
    let mut r = ResetRequest { username: "ben".into(), code: "00000-00000".into(), totp: None, credentials, identity_key: reg.identity_key, sealed_identity: B64(vec![4]), org_recovery: None, device: reg.device, cookie: false };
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
    let (_, code) = s.password_code("ben").await.unwrap().unwrap();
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
