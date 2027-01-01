//! `docs/api-vectors.json` lets others check their own implementation of the formulas in
//! `docs/api.md`. This test makes sure that Relay still agrees with the file.
//!
//! `RELAY_WRITE_VECTORS=1 cargo test -p relay-crypto --test api_vectors` writes it again. Do that
//! only together with a new protocol version: the values are a promise to other clients.

use relay_crypto::{Key, attachment, recovery::seal_for_org, group::Device, identity::{Account, safety_number, verify_certificate}, keyfile, message::*, primitives::{encode, hkdf, open, seal}, suite::Suite, vault::*};
use relay_proto::*;
use serde_json::{Value, json};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/api-vectors.json");
const PASSWORD: &str = "Grüne Gurken 42";
const KEY: [u8; 32] = [7; 32];

fn key(n: u8) -> Key {
    Key::from_slice(&[n; 32]).unwrap()
}
fn user(name: &str) -> UserAddr {
    format!("@{name}:chat.example.org").parse().unwrap()
}
fn b(x: &[u8]) -> Value {
    json!(B64(x.to_vec()))
}
fn get<T: serde::de::DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"))
}
fn bytes(v: &Value) -> Vec<u8> {
    get::<B64>(v).0
}

fn write() -> Value {
    let anna = user("anna");
    let kdf = KdfParams::default();
    let account_key = key(7);
    let code = RecoveryCode::generate();
    let credential = |kind, secret: Secret| serde_json::to_value(new_credential(&anna, &account_key, kind, "", secret, None).unwrap()).unwrap();
    let mut okm = [0; 32];
    hkdf(b"salt", b"secret", b"info", &mut okm);
    let (channel, event) = (ChannelId::new(), EventId::new());
    let files: Vec<Value> = [0usize, 5, attachment::CHUNK, attachment::CHUNK + 3].into_iter().map(|n| {
        use sha2::Digest;
        let sealed = attachment::seal_file(&key(9), &vec![b'x'; n]);
        json!({ "plaintext": format!("{n} times the letter x"), "size": n, "key": b(&[9; 32]), "sealed_size": sealed.len(), "sealed_sha256": b(&sha2::Sha256::digest(&sealed)) })
    }).collect();
    let suites: Vec<Value> = [CryptoProfile::HybridPq, CryptoProfile::BsiC1].into_iter().map(|p| {
        let suite = Suite(p);
        let account = Account { key: account_key.clone(), ..Account::create(anna.clone(), suite).unwrap() };
        let ben = Account::create(user("ben"), suite).unwrap();
        let device = Device::create(&account, DeviceId::new()).unwrap();
        let content = Content::Text { body: "Hello Ben".into(), reply_to: None, mentions: vec![ben.user.clone()], attachments: vec![] };
        let m = seal_content(&device, &key(3), channel, 3, event, &content).unwrap();
        let organisation = suite.hpke_keypair(&[8; 64]).unwrap();
        let public = B64(organisation.public.clone());
        json!({
            "crypto_profile": p,
            "org_recovery": { "private_key": b(&organisation.private), "public_key": public, "sealed": seal_for_org(suite, &public, &anna, &account_key).unwrap() },
            "identity_private": b(&account.identity.private), "identity_key": b(&account.identity.public), "sealed_identity": account.sealed_identity(),
            "certificate": device.certificate,
            "message": { "channel": channel, "event": event, "epoch": m.epoch, "epoch_key": b(&[3; 32]), "ciphertext": m.ciphertext, "content": content },
            "safety_number": { "a": [anna, b(&account.identity.public)], "b": [ben.user, b(&ben.identity.public)], "digits": safety_number((&anna, &account.identity.public), (&ben.user, &ben.identity.public)) },
        })
    }).collect();
    json!({
        "about": "Test vectors for docs/api.md. Binary data is base64 without padding.",
        "protocol": relay_proto::PROTOCOL_VERSION,
        "user": anna,
        "encode": { "fields": ["ab", "", "c"], "result": b(&encode(&[b"ab", b"", b"c"])) },
        "hkdf": { "salt": "salt", "secret": "secret", "info": "info", "result": b(&okm) },
        "derive": { "key": b(&KEY), "purpose": "relay file v1", "result": b(account_key.derive("relay file v1").as_bytes()) },
        "seal": { "key": b(&KEY), "context": ["first", "second"], "plaintext": "Hello", "sealed": b(&seal(&account_key, &[b"first", b"second"], b"Hello")) },
        "account_key": b(&KEY),
        "password": { "secret": PASSWORD, "credential": credential(CredentialKind::Password, Secret::Password(PASSWORD)), "kdf": kdf },
        "recovery_code": { "code": code.to_string(), "secret": b(match code.secret() { Secret::HighEntropy(s) => s, Secret::Password(_) => unreachable!() }), "credential": credential(CredentialKind::RecoveryCode, code.secret()) },
        "passkey": { "secret": b(&[5; 32]), "credential": credential(CredentialKind::Passkey, Secret::HighEntropy(&[5; 32])) },
        "key_file": { "secret": b(&[6; 32]), "file": serde_json::from_str::<Value>(&keyfile::write(&anna, &key(6), "2027-01-01", None).unwrap()).unwrap(), "passphrase": PASSWORD, "protected_file": serde_json::from_str::<Value>(&keyfile::write(&anna, &key(6), "2027-01-01", Some(PASSWORD)).unwrap()).unwrap() },
        "vault": { "epoch_key": b(&[3; 32]), "entry": seal_epoch_key(&account_key, channel, 3, &key(3)) },
        "link": { "channel": channel, "epoch": 3, "epoch_key": b(&[3; 32]), "previous": b(&[2; 32]), "sealed": seal_link(channel, 3, &key(3), &key(2)) },
        "preferences": { "version": 1, "plaintext": "{}", "sealed": b(&seal(&account_key, &[b"preferences", anna.to_string().as_bytes(), &1i64.to_be_bytes()], b"{}")) },
        "files": files,
        "suites": suites,
    })
}

#[test]
fn the_published_test_vectors_still_fit() {
    if std::env::var_os("RELAY_WRITE_VECTORS").is_some() {
        std::fs::write(FILE, serde_json::to_string_pretty(&write()).unwrap() + "\n").unwrap();
    }
    let v: Value = serde_json::from_str(&std::fs::read_to_string(FILE).unwrap()).unwrap();
    assert_eq!(v["protocol"], relay_proto::PROTOCOL_VERSION, "a new protocol needs new test vectors");
    let anna: UserAddr = get(&v["user"]);
    let account_key = Key::from_slice(&bytes(&v["account_key"])).unwrap();

    let f: Vec<String> = get(&v["encode"]["fields"]);
    assert_eq!(encode(&f.iter().map(|f| f.as_bytes()).collect::<Vec<_>>()), bytes(&v["encode"]["result"]));
    let mut okm = [0; 32];
    hkdf(b"salt", b"secret", b"info", &mut okm);
    assert_eq!(okm.to_vec(), bytes(&v["hkdf"]["result"]));
    assert_eq!(account_key.derive("relay file v1").as_bytes().to_vec(), bytes(&v["derive"]["result"]));
    assert_eq!(&open(&account_key, &[b"first", b"second"], &bytes(&v["seal"]["sealed"])).unwrap()[..], b"Hello");

    let code = RecoveryCode::parse(v["recovery_code"]["code"].as_str().unwrap()).unwrap();
    let passkey = bytes(&v["passkey"]["secret"]);
    for (c, secret) in [("password", Secret::Password(PASSWORD)), ("recovery_code", code.secret()), ("passkey", Secret::HighEntropy(&passkey))] {
        let c: CredentialSetup = get(&v[c]["credential"]);
        let u = unlock(&anna, secret, &c.salt.0, &c.kdf).unwrap();
        assert_eq!(u.auth, c.auth_key);
        assert_eq!(u.open_account_key(&anna, &c.sealed_account_key).unwrap(), account_key);
    }
    for (file, passphrase) in [("file", None), ("protected_file", Some(PASSWORD))] {
        assert_eq!(keyfile::read(&v["key_file"][file].to_string(), passphrase).unwrap().secret.as_bytes().to_vec(), bytes(&v["key_file"]["secret"]));
    }
    assert_eq!(open_epoch_key(&account_key, &get(&v["vault"]["entry"])).unwrap(), key(3));
    assert_eq!(open_link(get(&v["link"]["channel"]), &key(3), &get(&v["link"])).unwrap(), key(2));
    assert_eq!(&open(&account_key, &[b"preferences", anna.to_string().as_bytes(), &1i64.to_be_bytes()], &bytes(&v["preferences"]["sealed"])).unwrap()[..], b"{}");
    for f in v["files"].as_array().unwrap() {
        use sha2::Digest;
        let plain = vec![b'x'; get(&f["size"])];
        assert_eq!(sha2::Sha256::digest(attachment::seal_file(&key(9), &plain)).to_vec(), bytes(&f["sealed_sha256"]));
    }
    for s in v["suites"].as_array().unwrap() {
        let suite = Suite(get(&s["crypto_profile"]));
        let account = Account::restore(anna.clone(), suite, account_key.clone(), &get(&s["identity_key"]), &get(&s["sealed_identity"])).unwrap();
        assert_eq!(account.identity.private.to_vec(), bytes(&s["identity_private"]));
        let certificate: DeviceCertificate = get(&s["certificate"]);
        verify_certificate(suite, &certificate).unwrap();
        let m = &s["message"];
        let (content, by) = open_content(suite, &key(3), get(&m["channel"]), get(&m["event"]), &EncryptedPayload { epoch: get(&m["epoch"]), ciphertext: get(&m["ciphertext"]) }).unwrap();
        assert_eq!((serde_json::to_value(content).unwrap(), by), (m["content"].clone(), certificate));
        let o = &s["org_recovery"];
        let info = encode(&[b"relay org recovery v1", anna.to_string().as_bytes()]);
        assert_eq!(suite.hpke_open(&bytes(&o["private_key"]), &info, &bytes(&o["sealed"])).unwrap().to_vec(), bytes(&v["account_key"]));
        let n = &s["safety_number"];
        let (a, b): ((UserAddr, B64), (UserAddr, B64)) = (get(&n["a"]), get(&n["b"]));
        assert_eq!(safety_number((&a.0, &a.1.0), (&b.0, &b.1.0)), n["digits"].as_str().unwrap());
    }
}
