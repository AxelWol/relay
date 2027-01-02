use relay_proto::*;
use relay_store::{testing::*, *};
use serde_json::json;

fn login(name: &str, key: u8, totp: Option<String>) -> LoginRequest {
    LoginRequest { username: name.into(), kind: CredentialKind::Password, auth_key: B64(vec![key; 32]), totp, device_name: "x".into(), cookie: false }
}
fn sealed(epoch: u64) -> SendEvent {
    SendEvent::Encrypted { id: EventId::new(), payload: EncryptedPayload { epoch, ciphertext: B64(vec![1, 2, 3]) }, blobs: vec![] }
}
fn commit(base: Option<u64>, members: Vec<MemberChange>) -> PostCommit {
    PostCommit { renew: false, base_epoch: base, payload: CommitPayload { epoch: base.map_or(0, |b| b + 1), commit: B64(vec![5]), welcome: None, welcome_for: vec![] }, group_info: B64(vec![6]), link: None, members }
}
fn add(u: &User, role: Role) -> MemberChange {
    MemberChange { user: u.info.user.clone(), role: Some(role) }
}
fn remove(u: &User) -> MemberChange {
    MemberChange { user: u.info.user.clone(), role: None }
}

#[tokio::test]
async fn accounts_sign_in_and_lockout() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    assert!(matches!(s.register(&registration("a.test", "eve", None), Registration::Invite).await, Err(StoreError::Forbidden(_))), "no invitation, no account");
    let anna = db.user("anna", ServerRole::Member).await;
    let (inv, _) = s.create_invite("test", ServerRole::Member, None, None, 1, 1).await.unwrap();
    assert!(matches!(s.register(&registration("a.test", "anna", Some(inv.clone())), Registration::Invite).await, Err(StoreError::Conflict(_))));
    // The failed attempt did not use up the invitation; a successful one does.
    s.register(&registration("a.test", "ben", Some(inv.clone())), Registration::Invite).await.unwrap();
    assert!(s.register(&registration("a.test", "carl", Some(inv)), Registration::Invite).await.is_err());

    // Whether an account exists stays secret.
    let (real, fake) = (s.prelogin("anna").await.unwrap(), s.prelogin("nobody").await.unwrap());
    assert_eq!(real.credentials.iter().map(|c| c.kind).collect::<Vec<_>>(), fake.credentials.iter().map(|c| c.kind).collect::<Vec<_>>());
    assert_eq!(fake.credentials, s.prelogin("nobody").await.unwrap().credentials);
    assert!(matches!(s.login(&login("nobody", 1, None), "net").await.unwrap(), LoginOutcome::Denied { .. }));

    match s.login(&login("anna", 1, None), "net").await.unwrap() {
        LoginOutcome::Ok { sealed_account_key, .. } => assert_eq!(sealed_account_key, B64(vec![1; 96])),
        o => panic!("{o:?}"),
    }
    let secret = relay_crypto::totp::new_secret();
    let now = chrono::Utc::now().timestamp() as u64;
    assert!(s.enable_totp(anna.id, &secret, "000000x").await.is_err());
    s.enable_totp(anna.id, &secret, &relay_crypto::totp::code_at(&secret, now - 30)).await.unwrap();
    assert!(matches!(s.login(&login("anna", 1, None), "net").await.unwrap(), LoginOutcome::TotpNeeded));
    let code = relay_crypto::totp::code_at(&secret, chrono::Utc::now().timestamp() as u64);
    assert!(matches!(s.login(&login("anna", 1, Some(code.clone())), "net").await.unwrap(), LoginOutcome::Ok { .. }));
    assert!(matches!(s.login(&login("anna", 1, Some(code)), "net").await.unwrap(), LoginOutcome::Denied { .. }), "a code works only once");

    for _ in 0..5 {
        s.login(&login("ben", 9, None), "net").await.unwrap();
    }
    assert!(matches!(s.login(&login("ben", 1, None), "net").await.unwrap(), LoginOutcome::Locked), "guessing pauses the account");
    assert!(matches!(s.login(&login("ben", 1, None), "elsewhere").await.unwrap(), LoginOutcome::Ok { .. }), "but not for its owner in another network");
    for _ in 0..5 {
        s.login(&login("nobody", 9, None), "net").await.unwrap();
    }
    assert!(matches!(s.login(&login("nobody", 1, None), "net").await.unwrap(), LoginOutcome::Locked), "unknown names pause in the same way");

    let token = s.create_session(anna.id, None, "Laptop").await.unwrap();
    assert_eq!(s.session(&token).await.unwrap().user.info.user, anna.info.user);
    s.set_deactivated("anna", true).await.unwrap();
    assert!(matches!(s.session(&token).await, Err(StoreError::NotFound)));
    // The dump alone reveals neither tokens nor sign-in proofs.
    let dump: String = sqlx::query_scalar("SELECT coalesce(string_agg(encode(auth_mac,'hex') || encode(sealed_key,'hex'), ''), '') FROM credentials").fetch_one(&s.pool).await.unwrap();
    assert!(!dump.contains(&"01".repeat(32)));
    db.close().await;
}

#[tokio::test]
async fn channel_permissions() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    let (anna, ben, guest, root) = (db.user("anna", ServerRole::Member).await, db.user("ben", ServerRole::Member).await, db.user("gast", ServerRole::Guest).await, db.user("root", ServerRole::Admin).await);
    let private = s.create_channel(&channel(SecurityLevel::Open, Visibility::Private), &actor(&anna)).await.unwrap();
    // Not even an administrator of the server can look into it, or learn that it exists.
    for u in [&ben, &root] {
        assert!(matches!(s.channel_for(private.id, &actor(u)).await, Err(StoreError::NotFound)));
        assert!(matches!(s.send(private.id, &message("hi"), &actor(u)).await, Err(StoreError::NotFound)));
        assert!(matches!(s.change_member(private.id, &add(u, Role::Member), &actor(u)).await, Err(StoreError::NotFound)));
    }
    s.change_member(private.id, &add(&ben, Role::Member), &actor(&anna)).await.unwrap();
    let e = s.send(private.id, &message("Grüße aus Köln"), &actor(&ben)).await.unwrap();
    // Members cannot promote themselves or remove others.
    assert!(s.change_member(private.id, &add(&ben, Role::Admin), &actor(&ben)).await.is_err());
    assert!(s.change_member(private.id, &remove(&anna), &actor(&ben)).await.is_err());
    assert!(matches!(s.change_member(private.id, &remove(&anna), &actor(&anna)).await, Err(StoreError::Conflict(_))), "somebody has to stay in charge");
    // Search respects membership.
    assert_eq!(s.search(&anna.info.user, "köln", None, 10).await.unwrap().len(), 1);
    assert!(s.search(&root.info.user, "köln", None, 10).await.unwrap().is_empty());
    // Only the author edits.
    let edit = SendEvent::Message { id: EventId::new(), content: Content::Edit { target: e.id, body: "Grüße aus Hamburg".into() } };
    assert!(s.send(private.id, &edit, &actor(&anna)).await.is_err());
    s.send(private.id, &edit, &actor(&ben)).await.unwrap();
    assert!(s.search(&anna.info.user, "köln", None, 10).await.unwrap().is_empty() && s.search(&anna.info.user, "hamburg", None, 10).await.unwrap().len() == 1);
    // Repeating a request does not repeat the message.
    let m = message("once");
    assert_eq!(s.send(private.id, &m, &actor(&ben)).await.unwrap().seq, s.send(private.id, &m, &actor(&ben)).await.unwrap().seq);

    let public = s.create_channel(&channel(SecurityLevel::Open, Visibility::Public), &actor(&anna)).await.unwrap();
    // Finding shows what somebody can join and what they are in, but no other private channel.
    let named = |name: &str, topic: &str| CreateChannel { name: name.into(), topic: topic.into(), ..channel(SecurityLevel::Open, Visibility::Public) };
    let plan = s.create_channel(&named("plan_2027", "Beete und 100 % Teich"), &actor(&anna)).await.unwrap();
    let found = async |u: &User, q: &str| s.discover(&actor(u), q).await.unwrap().into_iter().map(|c| c.id).collect::<Vec<_>>();
    let all = found(&ben, "").await;
    assert!(all.len() == 3 && [private.id, public.id, plan.id].iter().all(|c| all.contains(c)));
    assert_eq!(found(&root, "").await.len(), 2);
    for q in ["PLAN_2", " teich ", "100 %", "n_2"] {
        assert_eq!(found(&ben, q).await, [plan.id], "{q}");
    }
    assert!(found(&ben, "plan%2027").await.is_empty() && found(&ben, "\\").await.is_empty());
    assert!(found(&guest, "").await.is_empty());
    assert!(s.change_member(public.id, &add(&guest, Role::Member), &actor(&guest)).await.is_err());
    s.change_member(public.id, &add(&ben, Role::Member), &actor(&ben)).await.unwrap();
    assert!(s.create_channel(&channel(SecurityLevel::Open, Visibility::Private), &actor(&guest)).await.is_err());

    // Leaving a team ends access to its channels.
    let team = s.create_team(&CreateTeam { name: "Vertrieb".into(), description: String::new() }, Some(&anna)).await.unwrap();
    s.set_team_member(team.id, "ben", Some(Role::Member)).await.unwrap();
    let tc = s.create_channel(&CreateChannel { team: Some(team.id), visibility: Visibility::Team, ..channel(SecurityLevel::Open, Visibility::Team) }, &actor(&anna)).await.unwrap();
    s.change_member(tc.id, &add(&ben, Role::Member), &actor(&ben)).await.unwrap();
    s.set_team_member(team.id, "ben", None).await.unwrap();
    assert!(matches!(s.channel_for(tc.id, &actor(&ben)).await, Err(StoreError::NotFound)));
    db.close().await;
}

#[tokio::test]
async fn encrypted_channels() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    let (anna, ben, carl, bot) = (db.user("anna", ServerRole::Member).await, db.user("ben", ServerRole::Member).await, db.user("carl", ServerRole::Member).await, db.user("helfer", ServerRole::Bot).await);
    let ch = s.create_channel(&channel(SecurityLevel::Confidential, Visibility::Private), &actor(&anna)).await.unwrap();
    assert!(s.send(ch.id, &message("oops"), &actor(&anna)).await.is_err(), "no readable text");
    // The database refuses it, too.
    let direct = sqlx::query("INSERT INTO events (channel_id,seq,id,kind,sender,at,payload) VALUES ($1,1,gen_random_uuid(),'message','x',now(),'{}')").bind(ch.id.0).execute(&s.pool).await;
    assert!(direct.unwrap_err().to_string().contains("encrypted channel"));
    assert!(matches!(s.send(ch.id, &sealed(0), &actor(&anna)).await, Err(StoreError::StaleEpoch(None))));

    s.commit(ch.id, &commit(None, vec![]), &actor(&anna)).await.unwrap();
    assert!(s.commit(ch.id, &commit(Some(0), vec![add(&bot, Role::Member)]), &actor(&anna)).await.is_err(), "no bots in confidential channels");
    assert_eq!(s.commit(ch.id, &commit(Some(0), vec![add(&ben, Role::Member)]), &actor(&anna)).await.unwrap(), 1);
    assert!(s.commit(ch.id, &commit(Some(1), vec![add(&carl, Role::Member)]), &actor(&ben)).await.is_err(), "only administrators add people here");
    assert!(matches!(s.send(ch.id, &sealed(0), &actor(&ben)).await, Err(StoreError::StaleEpoch(Some(1)))));
    s.send(ch.id, &sealed(1), &actor(&ben)).await.unwrap();

    // Two simultaneous changes: exactly one wins, whatever the timing.
    let results = futures(10, |_| { let (s, a) = (s.clone(), actor(&ben)); async move { s.commit(ch.id, &commit(Some(1), vec![]), &a).await } }).await;
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert!(results.iter().filter(|r| r.is_err()).all(|r| matches!(r, Err(StoreError::StaleEpoch(Some(2))))));

    // Positions have no gaps under load.
    let sent = futures(50, |_| { let (s, a) = (s.clone(), actor(&ben)); async move { s.send(ch.id, &sealed(2), &a).await } }).await;
    assert!(sent.iter().all(|r| r.is_ok()));
    let seqs: Vec<i64> = s.events(ch.id, 0, None, 500).await.unwrap().iter().map(|e| e.seq).collect();
    assert_eq!(seqs, (1..=seqs.len() as i64).collect::<Vec<_>>());

    s.commit(ch.id, &commit(Some(2), vec![remove(&ben)]), &actor(&anna)).await.unwrap();
    assert!(matches!(s.channel_for(ch.id, &actor(&ben)).await, Err(StoreError::NotFound)));

    let dm = CreateChannel { kind: ChannelKind::Direct, name: String::new(), members: vec![ben.info.user.clone()], ..channel(SecurityLevel::Protected, Visibility::Private) };
    let dm = s.create_channel(&dm, &actor(&anna)).await.unwrap();
    assert_eq!(dm.members.len(), 2);
    assert!(s.change_member(dm.id, &add(&carl, Role::Member), &actor(&carl)).await.is_err(), "only those who are in it can let somebody in");
    assert_eq!(s.change_member(dm.id, &add(&carl, Role::Member), &actor(&anna)).await.unwrap().members.len(), 3);
    db.close().await;
}

async fn futures<T: Send + 'static, F: Future<Output = T> + Send + 'static>(n: usize, f: impl Fn(usize) -> F) -> Vec<T> {
    let tasks: Vec<_> = (0..n).map(|i| tokio::spawn(f(i))).collect();
    let mut v = vec![];
    for t in tasks {
        v.push(t.await.unwrap());
    }
    v
}

#[tokio::test]
async fn deletion_erasure_and_retention() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    let (anna, ben) = (db.user("anna", ServerRole::Member).await, db.user("ben", ServerRole::Member).await);
    let ch = s.create_channel(&channel(SecurityLevel::Open, Visibility::Private), &actor(&anna)).await.unwrap();
    s.change_member(ch.id, &add(&ben, Role::Member), &actor(&anna)).await.unwrap();
    let blob = BlobId::new();
    s.add_blob(blob, ch.id, &ben.info.user, 10).await.unwrap();
    let att = Attachment { blob, server: "a.test".into(), name: "plan.pdf".into(), mime: "application/pdf".into(), size: 10, sha256: None, key: None, alt: None };
    let m = SendEvent::Message { id: EventId::new(), content: Content::Text { body: "geheimwort".into(), reply_to: None, mentions: vec![], attachments: vec![att] } };
    s.send(ch.id, &m, &actor(&ben)).await.unwrap();
    let mine = s.send(ch.id, &message("von anna"), &actor(&anna)).await.unwrap();
    assert!(s.delete_event(ch.id, mine.id, None, &actor(&ben)).await.is_err());
    s.delete_event(ch.id, m.id(), None, &actor(&anna)).await.unwrap();
    let all = serde_json::to_string(&s.events(ch.id, 0, None, 100).await.unwrap()).unwrap();
    assert!(!all.contains("geheimwort") && !all.contains("plan.pdf"), "deleted content is really gone");
    assert_eq!(s.blob_trash().await.unwrap(), vec![blob], "the file is queued for deletion");
    assert!(matches!(s.blob(blob).await, Err(StoreError::NotFound)));

    // Data export, then erasure.
    s.send(ch.id, &message("bens zweite nachricht"), &actor(&ben)).await.unwrap();
    let export = s.export_user(&ben).await.unwrap();
    assert_eq!(export["messages"].as_array().unwrap().len(), 1);
    s.erase_user("ben", true).await.unwrap();
    let mut left = vec![];
    for (t, c) in sqlx::query_as::<_, (String, String)>("SELECT table_name::text, column_name::text FROM information_schema.columns WHERE table_schema = 'public' AND data_type IN ('text','jsonb')").fetch_all(&s.pool).await.unwrap() {
        let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM \"{t}\" WHERE \"{c}\"::text ~ '(@ben:|^ben$|zweite nachricht)'"))).fetch_one(&s.pool).await.unwrap();
        if n > 0 { left.push(format!("{t}.{c}")); }
    }
    assert!(left.is_empty(), "traces of an erased account in {left:?}");
    assert!(matches!(s.user("ben").await, Err(StoreError::NotFound)));

    // Kept forever by default; with a limit, only what is older goes.
    sqlx::query("UPDATE events SET at = now() - interval '40 days' WHERE id = $1").bind(mine.id.0).execute(&s.pool).await.unwrap();
    assert_eq!(s.cleanup(365).await.unwrap().expired_messages, 0);
    s.update_channel(ch.id, &UpdateChannel { retention_days: Some(Some(30)), ..Default::default() }, &actor(&anna)).await.unwrap();
    s.send(ch.id, &message("neu"), &actor(&anna)).await.unwrap();
    assert_eq!(s.cleanup(365).await.unwrap().expired_messages, 1);
    assert_eq!(s.cleanup(365).await.unwrap().expired_messages, 0);
    db.close().await;
}

#[tokio::test]
async fn keys_are_single_use_and_vault_is_stable() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    let anna = db.user("anna", ServerRole::Member).await;
    let device = DeviceId(sqlx::query_scalar("SELECT id FROM devices").fetch_one(&s.pool).await.unwrap());
    s.add_key_packages(device, &KeyPackageUpload { packages: vec![B64(vec![1]), B64(vec![2])], last_resort: Some(B64(vec![9])), replace: false }).await.unwrap();
    let mut got = vec![];
    for r in futures(4, |_| { let s = s.clone(); async move { s.claim_keys("anna", true).await } }).await {
        got.push(r.unwrap().devices[0].key_package.0[0]);
    }
    got.sort();
    assert_eq!(got, vec![1, 2, 9, 9]);
    let c = ChannelId::new();
    let entry = |b| VaultEntry { channel: c, epoch: 3, sealed: B64(vec![b]) };
    s.put_vault(anna.id, &[entry(1)]).await.unwrap();
    s.put_vault(anna.id, &[entry(2)]).await.unwrap();
    assert_eq!(s.vault(anna.id).await.unwrap(), vec![entry(1)]);
    db.close().await;
}

#[tokio::test]
async fn old_keys_are_renewed_and_never_handed_out() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    db.user("anna", ServerRole::Member).await;
    let device = DeviceId(sqlx::query_scalar("SELECT id FROM devices").fetch_one(&s.pool).await.unwrap());
    let upload = || KeyPackageUpload { packages: (1..=40).map(|i| B64(vec![i])).collect(), last_resort: Some(B64(vec![99])), replace: false };
    let age = async |days: i32, what: &str| { sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE key_packages SET created_at = now() - make_interval(days => $1) WHERE {what}"))).bind(days).execute(&s.pool).await.unwrap(); };
    assert_eq!(s.add_key_packages(device, &upload()).await.unwrap(), 40);
    // A quiet device: nobody used its keys.
    age(61, "true").await;
    assert_eq!(s.key_package_count(device).await.unwrap(), 0, "time for new ones");
    assert_eq!(s.claim_keys("anna", true).await.unwrap().devices[0].key_package.0, [1], "but still good");
    age(84, "NOT last_resort").await;
    assert_eq!(s.claim_keys("anna", true).await.unwrap().devices[0].key_package.0, [99]);
    age(84, "true").await;
    assert!(s.claim_keys("anna", true).await.unwrap().devices.is_empty());
    assert_eq!(s.add_key_packages(device, &upload()).await.unwrap(), 40);
    // The reusable one counts as well.
    age(61, "last_resort").await;
    assert_eq!(s.key_package_count(device).await.unwrap(), 0);
    db.close().await;
}

#[tokio::test]
async fn a_device_goes_with_its_session() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    let (anna, ben) = (db.user("anna", ServerRole::Member).await, db.user("ben", ServerRole::Member).await);
    s.cleanup(365).await.unwrap();
    let devices = async || sqlx::query_scalar::<_, i64>("SELECT count(*) FROM devices").fetch_one(&s.pool).await.unwrap();
    assert_eq!(devices().await, 2, "new ones may still be signing in");
    sqlx::query("UPDATE devices SET created_at = now() - interval '2 days'").execute(&s.pool).await.unwrap();
    sqlx::query("INSERT INTO sessions (token_hash,user_id,device_id,label,expires_at) SELECT decode('01','hex'), user_id, id, '', now() + interval '1 day' FROM devices WHERE user_id = $1").bind(anna.id).execute(&s.pool).await.unwrap();
    sqlx::query("INSERT INTO sessions (token_hash,user_id,device_id,label,expires_at) SELECT decode('02','hex'), user_id, id, '', now() - interval '1 day' FROM devices WHERE user_id = $1").bind(ben.id).execute(&s.pool).await.unwrap();
    s.cleanup(365).await.unwrap();
    let left: uuid::Uuid = sqlx::query_scalar("SELECT user_id FROM devices").fetch_one(&s.pool).await.unwrap();
    assert_eq!((devices().await, left), (1, anna.id));
    db.close().await;
}

#[tokio::test]
async fn audit_log_shows_tampering() {
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    for i in 0..5 {
        s.audit("cli", "user.block", &format!("u{i}"), json!({"b": 1, "a": [i]})).await.unwrap();
    }
    assert_eq!(s.verify_audit(None).await.unwrap(), Ok(5));
    let head = s.audit_head().await.unwrap().unwrap();
    assert_eq!((head.id, &head.to_string().parse::<AuditHead>().unwrap()), (5, &head));
    assert!(sqlx::query("DELETE FROM audit").execute(&s.pool).await.is_err());
    assert!(sqlx::query("UPDATE audit SET actor = 'x'").execute(&s.pool).await.is_err());
    // Even somebody who switches the protection off leaves a trace.
    sqlx::raw_sql("ALTER TABLE audit DISABLE TRIGGER ALL; CREATE TABLE kept AS SELECT * FROM audit; UPDATE audit SET target = 'nobody' WHERE id = 3").execute(&s.pool).await.unwrap();
    assert_eq!(s.verify_audit(None).await.unwrap(), Err(3));
    let again = "DELETE FROM audit; INSERT INTO audit SELECT * FROM kept; ";
    let after = async |sql: &str| {
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("{again}{sql}"))).execute(&s.pool).await.unwrap();
        (s.verify_audit(None).await.unwrap(), s.verify_audit(Some(&head)).await.unwrap(), s.audit_has(&head).await.unwrap())
    };
    assert_eq!(after("SELECT 1").await, (Ok(5), Ok(5), true));
    // The links alone do not show that the end is missing. What was written down elsewhere does.
    assert_eq!(after("DELETE FROM audit WHERE id > 3").await, (Ok(3), Err(5), false));
    assert_eq!(after("DELETE FROM audit").await, (Ok(0), Err(5), false));
    assert_eq!(after("DELETE FROM audit WHERE id < 3").await.0, Err(3), "only the server removes old ones");
    // Without the key of the server, nobody can write entries, and there is no way back to those without a key.
    let hash = "sha256(hash || convert_to('[6,0,\"x\",\"y\",\"z\",{}]', 'UTF8'))";
    let add = format!("INSERT INTO audit SELECT 6, 'epoch', 'x', 'y', 'z', '{{}}', {hash}, K FROM audit WHERE id = 5");
    for k in ["true", "false"] { assert_eq!(after(&add.replace('K', k)).await.0, Err(6)); }

    // Entries from before the key count as they are, until the first one with a key vouches for them.
    sqlx::raw_sql("DELETE FROM audit; DELETE FROM kept").execute(&s.pool).await.unwrap();
    sqlx::raw_sql("INSERT INTO audit VALUES (1, 'epoch', 'x', 'y', 'z', '{}', sha256(convert_to('[1,0,\"x\",\"y\",\"z\",{}]', 'UTF8')), false)").execute(&s.pool).await.unwrap();
    assert_eq!(s.verify_audit(None).await.unwrap(), Ok(1));
    s.audit("cli", "a", "", json!({})).await.unwrap();
    assert_eq!(s.verify_audit(None).await.unwrap(), Ok(2));
    sqlx::raw_sql("INSERT INTO kept SELECT * FROM audit; UPDATE audit SET actor = 'q' WHERE id = 1").execute(&s.pool).await.unwrap();
    assert_eq!(s.verify_audit(None).await.unwrap(), Err(1));
    // What is too old goes away, and numbers go on.
    sqlx::raw_sql("DELETE FROM audit; INSERT INTO audit SELECT * FROM kept").execute(&s.pool).await.unwrap();
    assert_eq!(s.cleanup(365).await.unwrap().audit_entries, 1);
    assert_eq!(s.cleanup(0).await.unwrap().audit_entries, 0, "the last one stays");
    s.audit("cli", "b", "", json!({})).await.unwrap();
    assert_eq!(s.verify_audit(s.audit_head().await.unwrap().as_ref()).await.unwrap(), Ok(2));
    db.close().await;
}

/// Requests of other servers count once, also after a restart.
#[tokio::test]
async fn nobody_can_repeat_a_request_of_another_server() {
    let db = TestDb::new("a.test").await;
    assert!(db.store.first_time("b.test", "x").await.unwrap());
    let other = Store::connect(&db.url, &relay_crypto::Key::from_slice(&TEST_KEY).unwrap(), "a.test").await.unwrap();
    assert!(!other.first_time("b.test", "x").await.unwrap() && other.first_time("c.test", "x").await.unwrap());
    sqlx::query("UPDATE peer_requests SET at = now() - interval '1 hour'").execute(&other.pool).await.unwrap();
    other.cleanup(365).await.unwrap();
    assert!(other.first_time("b.test", "x").await.unwrap(), "only the time protects against very old ones");
    drop(other);
    db.close().await;
}

/// A new picture right after a new name: when the name has been delivered, the picture must not
/// count as delivered too.
#[tokio::test]
async fn no_change_of_a_profile_gets_lost() {
    let (a, b) = (TestDb::new("a.test").await, TestDb::new("b.test").await);
    let (anna, ben) = (a.user("anna", ServerRole::Member).await, b.user("ben", ServerRole::Member).await);
    a.store.add_peer("b.test", "https://b.test", &[2; 49]).await.unwrap();
    b.store.add_peer("a.test", "https://a.test", &[2; 49]).await.unwrap();
    let ch = a.store.create_channel(&CreateChannel { federated: true, ..channel(SecurityLevel::Open, Visibility::Private) }, &actor(&anna)).await.unwrap();
    a.store.change_member(ch.id, &add(&ben, Role::Member), &actor(&anna)).await.unwrap();
    for p in a.store.pushes("b.test").await.unwrap() {
        b.store.mirror("a.test", &p).await.unwrap();
    }
    b.store.set_display_name(&ben, "Ben B.").await.unwrap();
    let told = b.store.profile_news("a.test").await.unwrap().remove(0);

    // Holds up the change of the picture at its last step.
    let mut hold = b.store.pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM channels FOR UPDATE").fetch_all(&mut *hold).await.unwrap();
    let pause = || tokio::time::sleep(std::time::Duration::from_millis(300));
    let face = SetAvatar::Drawn { seed: "k7".into() };
    let (picture, done, ()) = tokio::join!(
        b.store.set_avatar(&ben, &face),
        async { pause().await; b.store.profile_told("a.test", &told, true).await },
        async { pause().await; pause().await; hold.commit().await.unwrap() },
    );
    picture.unwrap();
    done.unwrap();
    let news = b.store.profile_news("a.test").await.unwrap();
    assert_eq!(news.len(), 1, "the picture still has to be delivered");
    assert_eq!(news[0].info.avatar, Some(Avatar::Drawn("k7".into())));
    b.store.profile_told("a.test", &news[0], true).await.unwrap();
    assert!(b.store.profile_news("a.test").await.unwrap().is_empty());
    a.close().await;
    b.close().await;
}

#[tokio::test]
async fn mirrored_channels() {
    let (a, b) = (TestDb::new("a.test").await, TestDb::new("b.test").await);
    let (anna, ben) = (a.user("anna", ServerRole::Member).await, b.user("ben", ServerRole::Member).await);
    let shared = CreateChannel { federated: true, ..channel(SecurityLevel::Open, Visibility::Private) };
    let ch = a.store.create_channel(&shared, &actor(&anna)).await.unwrap();
    assert!(a.store.change_member(ch.id, &add(&ben, Role::Member), &actor(&anna)).await.is_err(), "unknown servers are refused");
    a.store.add_peer("b.test", "https://b.test", &[2; 49]).await.unwrap();
    b.store.add_peer("a.test", "https://a.test", &[2; 49]).await.unwrap();
    a.store.send(ch.id, &message("vorher"), &actor(&anna)).await.unwrap();
    a.store.change_member(ch.id, &add(&ben, Role::Member), &actor(&anna)).await.unwrap();

    let sync = async || {
        for p in a.store.pushes("b.test").await.unwrap() {
            let r = b.store.mirror("a.test", &p).await.unwrap().0;
            a.store.pushed("b.test", &p, r.have_seq).await.unwrap();
        }
    };
    sync().await;
    assert_eq!(b.store.my_channels(&ben.info.user).await.unwrap()[0].id, ch.id);
    assert_eq!(b.store.search(&ben.info.user, "vorher", None, 5).await.unwrap().len(), 1);
    assert!(a.store.pushes("b.test").await.unwrap().is_empty(), "nothing is sent twice");
    // A message is no reason to load settings and members again; new settings are.
    let version = async || b.store.states(&ben.info.user).await.unwrap()[0].version;
    let before = version().await;
    a.store.send(ch.id, &message("nachher"), &actor(&anna)).await.unwrap();
    sync().await;
    assert_eq!(b.store.search(&ben.info.user, "nachher", None, 5).await.unwrap().len(), 1);
    assert_eq!(version().await, before);
    a.store.update_channel(ch.id, &UpdateChannel { topic: Some("Neues".into()), ..Default::default() }, &actor(&anna)).await.unwrap();
    sync().await;
    assert!(version().await > before);
    assert_eq!(b.store.my_channels(&ben.info.user).await.unwrap()[0].topic, "Neues");
    // Writing goes through the hub.
    assert!(b.store.send(ch.id, &message("x"), &actor(&ben)).await.is_err());

    // A server can neither take over somebody else's channel nor lower its protection.
    let push = |c: ChannelInfo| Push { channel: c, version: 99, events: vec![] };
    let info = a.store.channel(ch.id).await.unwrap();
    assert!(b.store.mirror("evil.test", &push(info.clone())).await.is_err());
    assert!(b.store.mirror("evil.test", &push(ChannelInfo { hub: "evil.test".into(), ..info.clone() })).await.is_err());
    assert!(b.store.mirror("a.test", &push(ChannelInfo { level: SecurityLevel::Protected, ..info })).await.is_err());

    // Deleting reaches the copy.
    let e = a.store.send(ch.id, &message("löschmich"), &actor(&anna)).await.unwrap();
    sync().await;
    a.store.delete_event(ch.id, e.id, None, &actor(&anna)).await.unwrap();
    sync().await;
    assert!(!serde_json::to_string(&b.store.events(ch.id, 0, None, 100).await.unwrap()).unwrap().contains("löschmich"));

    a.store.change_member(ch.id, &remove(&ben), &actor(&anna)).await.unwrap();
    sync().await;
    assert!(b.store.my_channels(&ben.info.user).await.unwrap().is_empty());
    a.store.send(ch.id, &message("danach"), &actor(&anna)).await.unwrap();
    assert!(a.store.pushes("b.test").await.unwrap().is_empty(), "former members' servers get nothing more");
    a.close().await;
    b.close().await;
}

/// Whatever erases an encrypted message leaves its digest, so that others can go on comparing.
#[tokio::test]
async fn erased_messages_leave_their_digest() {
    use sha2::{Digest, Sha256};
    let db = TestDb::new("a.test").await;
    let s = &db.store;
    let (anna, ben) = (db.user("anna", ServerRole::Member).await, db.user("ben", ServerRole::Member).await);
    let ch = s.create_channel(&channel(SecurityLevel::Protected, Visibility::Private), &actor(&anna)).await.unwrap();
    sqlx::query("INSERT INTO channel_members (channel_id,member,server,display_name,role,own_role) VALUES ($1,$2,'a.test','Ben','member','member')").bind(ch.id.0).bind(ben.info.user.to_string()).execute(&s.pool).await.unwrap();
    let mut ids = vec![];
    for (n, who) in [(1, &anna), (2, &anna), (3, &ben), (4, &anna)] {
        let id = EventId::new();
        sqlx::query("WITH c AS (UPDATE channels SET last_seq = last_seq + 1 WHERE id = $1 RETURNING last_seq) INSERT INTO events (channel_id,seq,id,kind,sender,at,payload) SELECT $1, last_seq, $2, 'encrypted', $3, now() - make_interval(days => $4), $5 FROM c")
            .bind(ch.id.0).bind(id.0).bind(who.info.user.to_string()).bind(if n == 2 { 40 } else { 0 }).bind(serde_json::json!({ "epoch": 7, "ciphertext": B64(vec![n as u8; 50]) })).execute(&s.pool).await.unwrap();
        ids.push(id);
    }
    // By somebody, by expiry, and with the account.
    let proof = EncryptedPayload { epoch: 7, ciphertext: B64(vec![9; 40]) };
    s.delete_event(ch.id, ids[0], Some(&proof), &actor(&anna)).await.unwrap();
    sqlx::query("UPDATE channels SET retention_days = 30 WHERE id = $1").bind(ch.id.0).execute(&s.pool).await.unwrap();
    s.cleanup(365).await.unwrap();
    s.erase_user("ben", true).await.unwrap();
    let all = s.events(ch.id, 0, None, 100).await.unwrap();
    for (n, id) in ids.iter().enumerate() {
        let e = all.iter().find(|e| e.id == *id).unwrap();
        if n == 3 { assert_eq!(e.kind, EventKind::Encrypted); continue }
        let digest: [u8; 32] = Sha256::new().chain_update(7u64.to_be_bytes()).chain_update(vec![n as u8 + 1; 50]).finalize().into();
        assert_eq!((e.kind, &e.payload), (EventKind::Deleted, &serde_json::json!({ "target": id, "digest": B64(digest.to_vec()) })), "{n}");
    }
    let marker = all.iter().find(|e| e.payload["target"] == ids[0].to_string() && e.id != ids[0]).unwrap();
    assert_eq!(serde_json::from_value::<EncryptedPayload>(marker.payload["proof"].clone()).unwrap(), proof);
    db.close().await;
}
