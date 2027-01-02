//! Backups: complete, tamper-evident, and restorable into an empty database.

use relay_proto::*;
use relay_store::{backup::*, sqlx, testing::*, *};
use std::path::PathBuf;

fn key() -> relay_crypto::Key {
    relay_crypto::Key::from_slice(&TEST_KEY).unwrap()
}
fn folder() -> PathBuf {
    let d = std::env::temp_dir().join(format!("relay-backup-{}", DeviceId::new()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// All rows of all tables, in a fixed order.
async fn everything(s: &Store) -> Vec<(String, Vec<String>)> {
    let mut v = vec![];
    for t in TABLES {
        v.push(((*t).to_owned(), sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT x::text FROM \"{t}\" x ORDER BY 1"))).fetch_all(&s.pool).await.unwrap()));
    }
    v
}

#[tokio::test]
async fn everything_comes_back() {
    let (db, dir) = (TestDb::new("a.test").await, folder());
    let s = &db.store;
    let mut tables: Vec<String> = sqlx::query_scalar("SELECT table_name::text FROM information_schema.tables WHERE table_schema = 'public' AND table_type = 'BASE TABLE' AND table_name <> '_sqlx_migrations'").fetch_all(&s.pool).await.unwrap();
    let mut known: Vec<&str> = TABLES.to_vec();
    tables.sort();
    known.sort();
    assert_eq!(tables, known, "a new table has to be added to the backup");

    let (anna, ben) = (db.user("anna", ServerRole::Admin).await, db.user("ben", ServerRole::Member).await);
    let g = s.create_group("Büro \\N \"x\"\tTab", "Zeile 1\nZeile 2").await.unwrap();
    s.act_on_accounts(&Whom::All(Filter::default()), &AccountAction::Join { group: g.id }, &anna.info.user).await.unwrap();
    let ch = s.create_channel(&channel(SecurityLevel::Open, Visibility::Public), &actor(&anna)).await.unwrap().id;
    s.link_channel(ch, g.id, Some(Role::Member), &actor(&anna)).await.unwrap();
    s.send(ch, &message("Grüße \\. \u{1F44B}\n\\N"), &actor(&ben)).await.unwrap();
    s.audit("test", "x", "y", serde_json::json!({ "a": "\\" })).await.unwrap();
    // One attachment of exactly one chunk, one empty, one of several chunks, one that is lost.
    let mut files = vec![];
    for n in [1024 * 1024, 0, 2_500_001] {
        let (id, data) = (BlobId::new(), relay_crypto::random(n));
        s.add_blob(id, ch, &ben.info.user, n as i64).await.unwrap();
        let p = blob_path(&dir, id);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, &*data).unwrap();
        files.push((p, data.to_vec()));
    }
    s.add_blob(BlobId::new(), ch, &ben.info.user, 5).await.unwrap();
    let mut out = vec![];
    let made = s.backup(&key(), &dir, &mut out).await.unwrap();
    assert_eq!((made.files, made.missing_files, made.bytes), (3, 1, out.len() as u64));
    assert!(!out.windows(4).any(|w| w == b"anna"), "nobody can read it without the key");
    let checked = verify(&key(), &out[..]).await.unwrap();
    assert_eq!((checked.rows, checked.files, checked.bytes), (made.rows, 3, made.bytes));
    let before = everything(s).await;

    // Any change is noticed: a flipped bit anywhere, a missing end, swapped parts, another key.
    for at in [9, 30, out.len() / 2, out.len() - 1] {
        let mut bad = out.clone();
        bad[at] ^= 1;
        assert!(verify(&key(), &bad[..]).await.is_err(), "byte {at}");
    }
    let part = 1024 * 1024 + 16;
    let swapped = [&out[..24], &out[24 + part..24 + 2 * part], &out[24..24 + part], &out[24 + 2 * part..]].concat();
    for bad in [&out[..24 + part], &out[..24], &out[..5], &swapped[..], &[&out[..], b"x"].concat()] {
        assert!(verify(&key(), bad).await.is_err());
    }
    assert!(verify(&relay_crypto::Key::generate(), &out[..]).await.is_err());

    // What arrived after the backup goes away; everything else is exactly as it was.
    s.send(ch, &message("danach"), &actor(&ben)).await.unwrap();
    let into = |replace, server: &'static str, data: Vec<u8>| { let (url, dir) = (db.url.clone(), dir.clone()); async move { restore(&url, &key(), server, &dir, replace, &data[..]).await } };
    assert!(matches!(into(true, "a.test", out.clone()).await, Err(StoreError::Conflict(_))), "not while the server runs");
    s.pool.close().await;
    assert!(matches!(into(false, "a.test", out.clone()).await, Err(StoreError::Conflict(_))), "no overwriting by accident");
    assert!(into(true, "b.test", out.clone()).await.is_err(), "accounts belong to the name of the server");
    std::fs::remove_file(&files[2].0).unwrap();
    into(true, "a.test", out.clone()).await.unwrap();
    let s = Store::connect(&db.url, &key(), "a.test").await.unwrap();
    assert!(s.restored.is_some());
    let after: Vec<_> = everything(&s).await.into_iter().map(|(t, r)| (t, r.into_iter().filter(|x| !x.starts_with("(restored,")).collect::<Vec<_>>())).collect();
    assert_eq!(before, after);
    assert!(s.verify_audit(None).await.unwrap().is_ok());
    for (p, data) in &files {
        assert!(&std::fs::read(p).unwrap() == data);
    }
    // It still works: new entries fit in, passwords and groups are intact.
    s.send(ch, &message("weiter"), &actor(&ben)).await.unwrap();
    s.set_deactivated("ben", true).await.unwrap();

    // A backup that breaks off in the middle changes no attachment and leaves no half database.
    s.pool.close().await;
    assert!(into(true, "a.test", out[..24 + 2 * part].to_vec()).await.is_err());
    for (p, data) in &files {
        assert!(&std::fs::read(p).unwrap() == data);
    }
    assert!(into(false, "a.test", out.clone()).await.is_ok(), "trying again needs no force");
    let _ = std::fs::remove_dir_all(dir);
    db.close().await;
}

#[tokio::test]
async fn foreign_databases_stay_untouched() {
    let (db, dir) = (TestDb::new("a.test").await, folder());
    let mut out = vec![];
    db.store.backup(&key(), &dir, &mut out).await.unwrap();
    sqlx::raw_sql("CREATE TABLE invoices (id int)").execute(&db.store.pool).await.unwrap();
    db.store.pool.close().await;
    let e = restore(&db.url, &key(), "a.test", &dir, true, &out[..]).await.unwrap_err();
    assert!(e.to_string().contains("invoices"));
    let _ = std::fs::remove_dir_all(dir);
    db.close().await;
}
