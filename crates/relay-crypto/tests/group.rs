//! Whole-group scenarios, run with every algorithm profile.

use relay_crypto::{
    CryptoError, Key,
    group::{Device, check_change, check_group},
    identity::Account,
    message::{open_content, open_deletion, open_link, seal_content, seal_deletion, seal_link},
    suite::Suite,
};
use relay_proto::*;

const PROFILES: [CryptoProfile; 2] = [CryptoProfile::HybridPq, CryptoProfile::BsiC1];

fn account(name: &str, p: CryptoProfile) -> Account {
    Account::create(format!("@{name}:a.org").parse().unwrap(), Suite(p)).unwrap()
}
fn device(a: &Account) -> Device {
    Device::create(a, DeviceId::new()).unwrap()
}
fn claim(a: &Account, devices: &[&Device]) -> ClaimedKeys {
    ClaimedKeys {
        user: a.user.clone(),
        identity_key: a.identity.public.clone().into(),
        devices: devices.iter().map(|d| ClaimedDevice { device: d.id(), key_package: d.key_package(false).unwrap() }).collect(),
    }
}
fn never(_: &DeviceCertificate) -> bool {
    false
}

#[test]
fn members_share_a_key_and_leavers_lose_it() {
    for p in PROFILES {
        let ch = ChannelId::new();
        let (anna, bob, carl) = (account("anna", p), account("bob", p), account("carl", p));
        let (a, b1, b2, c) = (device(&anna), device(&bob), device(&bob), device(&carl));
        a.create_group(ch).unwrap();
        let add = a.change(ch, &[claim(&bob, &[&b1, &b2]), claim(&carl, &[&c])], never).unwrap();
        a.confirm(ch).unwrap();
        assert_eq!(add.welcome_for.len(), 3);
        for d in [&b1, &b2, &c] {
            d.join(ch, add.welcome.as_ref().unwrap()).unwrap();
            assert_eq!(d.epoch_key(ch).unwrap(), a.epoch_key(ch).unwrap());
        }
        assert_eq!(a.people(ch).unwrap().len(), 3);

        let old = c.epoch_key(ch).unwrap();
        let rm = b1.change(ch, &[], |m| m.user == carl.user).unwrap();
        b1.confirm(ch).unwrap();
        let seen = a.apply(ch, &rm.commit).unwrap();
        assert_eq!(seen.removed.iter().map(|m| &m.user).collect::<Vec<_>>(), [&carl.user]);
        b2.apply(ch, &rm.commit).unwrap();
        assert!(c.apply(ch, &rm.commit).unwrap().evicted);
        assert_eq!(a.epoch_key(ch).unwrap(), b2.epoch_key(ch).unwrap());
        assert_ne!(a.epoch_key(ch).unwrap(), old, "the key must change when somebody leaves");
        assert!(matches!(c.epoch_key(ch), Err(CryptoError::NoGroup)));
    }
}

#[test]
fn second_device_joins_with_nobody_online() {
    for p in PROFILES {
        let ch = ChannelId::new();
        let (anna, bob) = (account("anna", p), account("bob", p));
        let (a, b) = (device(&anna), device(&bob));
        a.create_group(ch).unwrap();
        let add = a.change(ch, &[claim(&bob, &[&b])], never).unwrap();
        a.confirm(ch).unwrap();
        b.join(ch, add.welcome.as_ref().unwrap()).unwrap();

        let a2 = device(&anna);
        let j = a2.join_by_itself(ch, &add.group_info).unwrap().0;
        let r = b.apply(ch, &j.commit).unwrap();
        assert!(r.joined_by_itself);
        assert_eq!(r.added[0].user, anna.user);
        a.apply(ch, &j.commit).unwrap();
        assert_eq!(a.epoch_key(ch).unwrap(), a2.epoch_key(ch).unwrap());
        assert_eq!(b.epoch_key(ch).unwrap(), a2.epoch_key(ch).unwrap());
    }
}

/// Somebody with a single device must be able to repair it without help.
#[test]
fn a_device_that_lost_track_returns_on_its_own() {
    for p in PROFILES {
        let ch = ChannelId::new();
        let (anna, bob) = (account("anna", p), account("bob", p));
        let (a, b) = (device(&anna), device(&bob));
        a.create_group(ch).unwrap();
        let add = a.change(ch, &[claim(&bob, &[&b])], never).unwrap();
        a.confirm(ch).unwrap();
        // Bob never saw the welcome message.
        let j = b.join_by_itself(ch, &add.group_info).unwrap().0;
        a.apply(ch, &j.commit).unwrap();
        assert_eq!(a.epoch_key(ch).unwrap(), b.epoch_key(ch).unwrap());
        assert_eq!(a.members(ch).unwrap().len(), 2, "the old entry is replaced");
    }
}

/// The attack that matters most: a hostile server knows the public group state and tries to add a listener.
#[test]
fn a_stranger_cannot_join_even_with_help_from_the_server() {
    for p in PROFILES {
        let ch = ChannelId::new();
        let (anna, eve) = (account("anna", p), account("eve", p));
        let a = device(&anna);
        let made = a.create_group(ch).unwrap();
        let e = device(&eve);
        assert!(matches!(e.join_by_itself(ch, &made.group_info), Err(CryptoError::NoGroup)));

        // Same name, but an identity the server made up.
        let fake = device(&account("anna", p));
        assert!(fake.join_by_itself(ch, &made.group_info).is_err());
        assert_eq!(a.members(ch).unwrap().len(), 1);
    }
}

#[test]
fn key_packages_of_the_wrong_person_are_refused() {
    let p = CryptoProfile::HybridPq;
    let ch = ChannelId::new();
    let (anna, bob, eve) = (account("anna", p), account("bob", p), account("eve", p));
    let (a, e) = (device(&anna), device(&eve));
    a.create_group(ch).unwrap();
    let mut forged = claim(&eve, &[&e]);
    forged.user = bob.user.clone();
    assert!(matches!(a.change(ch, &[forged.clone()], never), Err(CryptoError::UntrustedMember(_))));
    forged.identity_key = bob.identity.public.clone().into();
    assert!(a.change(ch, &[forged], never).is_err());
}

#[test]
fn messages_are_bound_to_sender_place_and_epoch() {
    for p in PROFILES {
        let (ch, id, key) = (ChannelId::new(), EventId::new(), Key::generate());
        let anna = account("anna", p);
        let a = device(&anna);
        let s = Suite(p);
        let c = Content::text("Treffen um 9?");
        let sealed = seal_content(&a, &key, ch, 3, id, &c, None).unwrap();
        assert_eq!(sealed.ciphertext.0.len() % 1024, 80, "length is padded");
        let got = open_content(s, &key, ch, id, &sealed).unwrap();
        assert_eq!((got.content, got.log, got.by.user), (c.clone(), None, anna.user.clone()));
        let log = Log { n: 7, at: serde_json::from_str("\"2027-01-02T10:00:00Z\"").unwrap(), seen: Mark { from: 0, seq: 12, hash: vec![1; 32].into() } };
        let got = open_content(s, &key, ch, id, &seal_content(&a, &key, ch, 3, id, &c, Some(&log)).unwrap()).unwrap();
        assert_eq!((got.content, got.log), (c, Some(log)));
        // A deletion is no message, and counts only for the message it names.
        let gone = seal_deletion(&a, &key, ch, 3, &Deletion { target: id, digest: None }).unwrap();
        assert_eq!(open_deletion(s, &key, ch, id, &gone).unwrap().1.user, anna.user);
        assert!(open_content(s, &key, ch, id, &gone).is_err() && open_deletion(s, &key, ch, id, &sealed).is_err() && open_deletion(s, &key, ch, EventId::new(), &gone).is_err());
        assert!(open_content(s, &key, ChannelId::new(), id, &sealed).is_err());
        assert!(open_content(s, &key, ch, EventId::new(), &sealed).is_err());
        assert!(open_content(s, &key, ch, id, &EncryptedPayload { epoch: 4, ..sealed.clone() }).is_err());
        assert!(open_content(s, &Key::generate(), ch, id, &sealed).is_err());
        assert!(!String::from_utf8_lossy(&sealed.ciphertext.0).contains("Treffen"));
    }
}

#[test]
fn a_member_cannot_write_in_another_members_name() {
    let p = CryptoProfile::HybridPq;
    let (ch, id, key) = (ChannelId::new(), EventId::new(), Key::generate());
    let (anna, eve) = (account("anna", p), account("eve", p));
    let mut e = device(&eve);
    e.certificate = device(&anna).certificate; // Eve knows the key and Anna's public certificate.
    let sealed = seal_content(&e, &key, ch, 1, id, &Content::text("I quit"), None).unwrap();
    assert!(matches!(open_content(Suite(p), &key, ch, id, &sealed), Err(CryptoError::Signature)));
}

#[test]
fn links_open_earlier_history_step_by_step() {
    let ch = ChannelId::new();
    let k: Vec<Key> = (0..4).map(|_| Key::generate()).collect();
    let links: Vec<_> = (1..4).map(|e| EpochLinkPayload { epoch: e, sealed: seal_link(ch, e, &k[e as usize], &k[e as usize - 1]) }).collect();
    let mut cur = k[3].clone();
    for l in links.iter().rev() {
        cur = open_link(ch, &cur, l).unwrap();
    }
    assert_eq!(cur, k[0]);
    assert!(open_link(ch, &k[1], &links[2]).is_err());
}

#[test]
fn state_survives_a_restart_even_with_a_change_in_flight() {
    for p in PROFILES {
        let ch = ChannelId::new();
        let (anna, bob) = (account("anna", p), account("bob", p));
        let (a, b) = (device(&anna), device(&bob));
        a.create_group(ch).unwrap();
        let add = a.change(ch, &[claim(&bob, &[&b])], never).unwrap();
        let a = Device::import(&a.export().unwrap()).unwrap();
        a.confirm(ch).unwrap();
        let b = Device::import(&b.export().unwrap()).unwrap();
        b.join(ch, add.welcome.as_ref().unwrap()).unwrap();
        assert_eq!(a.epoch_key(ch).unwrap(), b.epoch_key(ch).unwrap());
        assert!(Device::import(b"{}").is_err());
    }
}

#[test]
fn a_rejected_change_leaves_no_trace() {
    let p = CryptoProfile::HybridPq;
    let ch = ChannelId::new();
    let (anna, bob) = (account("anna", p), account("bob", p));
    let (a, b) = (device(&anna), device(&bob));
    a.create_group(ch).unwrap();
    let before = a.epoch_key(ch).unwrap();
    a.change(ch, &[claim(&bob, &[&b])], never).unwrap();
    a.abandon(ch).unwrap();
    assert_eq!(a.epoch_key(ch).unwrap(), before);
    assert_eq!(a.members(ch).unwrap().len(), 1);
    a.change(ch, &[claim(&bob, &[&b])], never).unwrap();
    a.confirm(ch).unwrap();
}

#[test]
fn key_packages_suit_other_mls_libraries() {
    use openmls::prelude::{KeyPackageIn, ProtocolVersion, tls_codec::Deserialize};
    use openmls_traits::OpenMlsProvider;
    let provider = openmls_rust_crypto::OpenMlsRustCrypto::default();
    for p in PROFILES {
        let (a, b) = (device(&account("anna", p)), device(&account("bob", p)));
        for last in [false, true] {
            let kp = b.key_package(last).unwrap();
            assert!(a.can_add(&kp));
            let kp = KeyPackageIn::tls_deserialize_exact(&kp.0).unwrap().validate(provider.crypto(), ProtocolVersion::Mls10).unwrap();
            assert!(kp.life_time().has_acceptable_range(), "others may refuse a longer lifetime");
        }
        let mut damaged = b.key_package(false).unwrap();
        *damaged.0.last_mut().unwrap() ^= 1;
        assert!(!a.can_add(&damaged) && !a.can_add(&B64(vec![1, 2, 3])));
        let other = PROFILES.into_iter().find(|x| *x != p).unwrap();
        assert!(!a.can_add(&device(&account("carl", other)).key_package(false).unwrap()));
    }
}

#[test]
fn last_resort_package_can_be_used_twice() {
    let p = CryptoProfile::HybridPq;
    let (anna, bob) = (account("anna", p), account("bob", p));
    let (a, b) = (device(&anna), device(&bob));
    let kp = b.key_package(true).unwrap();
    let keys = ClaimedKeys { user: bob.user.clone(), identity_key: bob.identity.public.clone().into(), devices: vec![ClaimedDevice { device: b.id(), key_package: kp }] };
    for _ in 0..2 {
        let ch = ChannelId::new();
        a.create_group(ch).unwrap();
        let add = a.change(ch, std::slice::from_ref(&keys), never).unwrap();
        a.confirm(ch).unwrap();
        b.join(ch, add.welcome.as_ref().unwrap()).unwrap();
        assert_eq!(a.epoch_key(ch).unwrap(), b.epoch_key(ch).unwrap());
    }
}

/// Without this, nobody could join a channel once the keys that somebody in it was added with are
/// older than twelve weeks.
#[test]
fn keys_that_expired_in_the_meantime_keep_nobody_out() {
    for p in PROFILES {
        let ch = ChannelId::new();
        let (anna, bob, carl) = (account("anna", p), account("bob", p), account("carl", p));
        let (a, b, c) = (device(&anna), device(&bob), device(&carl));
        a.create_group(ch).unwrap();
        let short = ClaimedKeys { user: bob.user.clone(), identity_key: bob.identity.public.clone().into(), devices: vec![ClaimedDevice { device: b.id(), key_package: b.key_package_for(false, 2).unwrap() }] };
        let first = a.change(ch, &[short], never).unwrap();
        a.confirm(ch).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(3));
        b.join(ch, first.welcome.as_ref().unwrap()).unwrap();
        let add = a.change(ch, &[claim(&carl, &[&c])], never).unwrap();
        a.confirm(ch).unwrap();
        check_change(ch, &first.group_info, &add.commit, &add.group_info).unwrap();
        c.join(ch, add.welcome.as_ref().unwrap()).unwrap();
        device(&carl).join_by_itself(ch, &add.group_info).unwrap();
        b.apply(ch, &add.commit).unwrap();
    }
}

#[test]
fn a_failed_attempt_keeps_the_group_and_joining_tells_who_vouches() {
    for p in PROFILES {
        let ch = ChannelId::new();
        let (anna, bob) = (account("anna", p), account("bob", p));
        let (a, b, b2) = (device(&anna), device(&bob), device(&bob));
        a.create_group(ch).unwrap();
        let add = a.change(ch, &[claim(&bob, &[&b])], never).unwrap();
        a.confirm(ch).unwrap();
        assert_eq!(b.join(ch, add.welcome.as_ref().unwrap()).unwrap(), a.certificate);
        let key = b.epoch_key(ch).unwrap();
        let junk = B64(vec![0; 40]);
        assert!(b.join(ch, &junk).is_err() && b.join_by_itself(ch, &junk).is_err());
        // A group of strangers that this device is not part of.
        let x = device(&account("eve", p));
        let other = x.create_group(ch).unwrap();
        assert!(matches!(b.join_by_itself(ch, &other.group_info), Err(CryptoError::NoGroup)));
        assert_eq!(b.epoch_key(ch).unwrap(), key, "what worked before still works");

        let (_, by) = b2.join_by_itself(ch, &add.group_info).unwrap();
        assert_eq!(by, a.certificate);
        // Anna's device lost its state. It described the group itself.
        a.forget(ch).unwrap();
        assert_eq!(a.join_by_itself(ch, &add.group_info).unwrap().1, a.certificate);
    }
}

#[test]
fn a_new_group_goes_on_counting() {
    for p in PROFILES {
        let ch = ChannelId::new();
        let (anna, bob) = (account("anna", p), account("bob", p));
        let (a, b) = (device(&anna), device(&bob));
        a.create_group(ch).unwrap();
        let old = a.epoch_key(ch).unwrap();
        let t = std::time::Instant::now();
        let new = a.renew_group(ch, 300, &[claim(&bob, &[&b])]).unwrap();
        println!("{p:?}: 300 steps in {:?}", t.elapsed());
        a.confirm(ch).unwrap();
        assert_eq!((new.epoch, new.commit.0.len(), a.epoch(ch)), (301, 0, Some(301)));
        b.join(ch, new.welcome.as_ref().unwrap()).unwrap();
        assert_eq!(b.epoch_key(ch).unwrap(), a.epoch_key(ch).unwrap());
        assert_ne!(a.epoch_key(ch).unwrap(), old);
        let (by, all) = check_group(ch, 301, &new.group_info).unwrap();
        assert!(by == a.certificate && all.len() == 2);
        assert!(check_group(ch, 302, &new.group_info).is_err() && check_group(ChannelId::new(), 301, &new.group_info).is_err());
        assert!(a.renew_group(ch, u64::MAX, &[]).is_err());
        assert_eq!(a.epoch(ch), Some(301));
    }
}

/// The server knows no keys and still sees whether everybody can follow a change.
#[test]
fn the_server_recognises_changes_that_would_break_a_group() {
    for p in PROFILES {
        let ch = ChannelId::new();
        let (anna, bob, eve) = (account("anna", p), account("bob", p), account("eve", p));
        let (a, b, b2, e) = (device(&anna), device(&bob), device(&bob), device(&eve));
        let start = a.create_group(ch).unwrap();
        let (by, all) = check_group(ch, 0, &start.group_info).unwrap();
        assert!(by == a.certificate && all == [a.certificate.clone()]);

        let add = a.change(ch, &[claim(&bob, &[&b])], never).unwrap();
        a.confirm(ch).unwrap();
        b.join(ch, add.welcome.as_ref().unwrap()).unwrap();
        let (did, after) = check_change(ch, &start.group_info, &add.commit, &add.group_info).unwrap();
        assert_eq!((did.epoch, did.by.as_ref(), did.added.len(), did.joined_by_itself, after.len()), (1, Some(&a.certificate), 1, false, 2));

        // Another device of Bob on its own.
        let (alone, _) = b2.join_by_itself(ch, &add.group_info).unwrap();
        let (did, after) = check_change(ch, &add.group_info, &alone.commit, &alone.group_info).unwrap();
        assert!(did.joined_by_itself && did.by.as_ref() == Some(&b2.certificate) && after.len() == 3);

        // Removing somebody shows who did it and whom.
        a.apply(ch, &alone.commit).unwrap();
        let out = a.change(ch, &[], |c| c.device == b.id()).unwrap();
        let (did, _) = check_change(ch, &alone.group_info, &out.commit, &out.group_info).unwrap();
        assert!(did.removed == [b.certificate.clone()] && did.by.as_ref() == Some(&a.certificate));

        // What does not belong together.
        let junk = B64(vec![0; 40]);
        for (old, commit, new) in [
            (&add.group_info, &junk, &alone.group_info),
            (&add.group_info, &alone.commit, &junk),
            (&add.group_info, &alone.commit, &add.group_info),
            (&start.group_info, &alone.commit, &alone.group_info),
            (&add.group_info, &add.commit, &add.group_info),
            (&alone.group_info, &out.commit, &alone.group_info),
        ] {
            assert!(check_change(ch, old, commit, new).is_err());
        }
        assert!(check_change(ChannelId::new(), &start.group_info, &add.commit, &add.group_info).is_err());
        // Somebody from outside makes a group of the same channel.
        let foreign = e.create_group(ch).unwrap();
        assert!(check_change(ch, &start.group_info, &add.commit, &foreign.group_info).is_err());
        // One damaged bit anywhere in the description.
        for i in (0..add.group_info.0.len()).step_by(97) {
            let mut bad = add.group_info.clone();
            bad.0[i] ^= 1;
            assert!(check_change(ch, &start.group_info, &add.commit, &bad).is_err(), "bit at {i}");
        }
    }
}
