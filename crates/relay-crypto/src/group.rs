//! Encryption groups (MLS, RFC 9420).
//!
//! MLS is used for what it is best at: agreeing on a key among exactly the current members, and
//! locking out whoever left. The policy on top is enforced here, on the clients:
//!
//! * every leaf must carry a device certificate signed by the account's identity key;
//! * joining without being added is only possible for further devices of somebody who already is in
//!   the group, so the server cannot slip in a listener;
//! * whoever joins learns which member vouches for the group, and compares that with what they know.
//!
//! The server checks changes with the public part of MLS only, see [`check_change`].

use crate::{CryptoError, Key, Result, identity::{Account, verify_certificate}, suite::{SigningKey, Suite}};
use openmls::{messages::group_info::VerifiableGroupInfo, prelude::{tls_codec::{Deserialize as _, Serialize as _}, *}};
use openmls_basic_credential::SignatureKeyPair;
use openmls_rust_crypto::OpenMlsRustCrypto;
use openmls_traits::OpenMlsProvider;
use relay_proto::{B64, ChannelId, ClaimedKeys, DeviceCertificate, DeviceId, UserAddr};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use zeroize::Zeroizing;

const EPOCH_LABEL: &str = "relay epoch key v1";
/// Key packages stay valid this long; clients replace them well before. Twelve weeks is the longest
/// that MLS libraries usually accept, so that other clients do not refuse them.
const LIFETIME_SECS: u64 = 60 * 60 * 24 * 7 * 12;

fn err(e: impl std::fmt::Display) -> CryptoError {
    CryptoError::Group(e.to_string())
}

/// One device's encryption state. Everything needed to continue later is in [`Device::export`].
pub struct Device {
    pub certificate: DeviceCertificate,
    pub suite: Suite,
    key: SigningKey,
    signer: SignatureKeyPair,
    provider: OpenMlsRustCrypto,
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    certificate: DeviceCertificate,
    signer: B64,
    profile: relay_proto::CryptoProfile,
    values: Vec<(B64, B64)>,
}

/// What has to be sent to the server to change the group.
#[derive(Debug, Clone)]
pub struct Change {
    /// Epoch that exists once the server accepts the change.
    pub epoch: u64,
    pub commit: B64,
    pub welcome: Option<B64>,
    pub welcome_for: Vec<DeviceId>,
    pub group_info: B64,
}

/// What a change by somebody else did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    pub epoch: u64,
    pub added: Vec<DeviceCertificate>,
    pub removed: Vec<DeviceCertificate>,
    /// Who made the change. `None` for a change that gave no new keys.
    pub by: Option<DeviceCertificate>,
    /// A member connected another of their own devices.
    pub joined_by_itself: bool,
    /// This device is no longer in the group.
    pub evicted: bool,
}

/// The encryption state as it was before something was tried, see [`Device::keep`].
pub struct Kept(HashMap<Vec<u8>, Vec<u8>>);

impl Device {
    pub fn create(account: &Account, id: DeviceId) -> Result<Self> {
        let suite = account.suite;
        let key = suite.generate_signing_key()?;
        let certificate = account.certify(id, &key.public)?;
        let d = Self { certificate, suite, signer: Self::pair(suite, &key), key, provider: Default::default() };
        d.signer.store(d.provider.storage()).map_err(err)?;
        Ok(d)
    }

    fn pair(suite: Suite, k: &SigningKey) -> SignatureKeyPair {
        SignatureKeyPair::from_raw(suite.signature_scheme(), k.private.to_vec(), k.public.clone())
    }

    pub fn id(&self) -> DeviceId {
        self.certificate.device
    }

    pub fn sign(&self, purpose: &str, fields: &[&[u8]]) -> Result<Vec<u8>> {
        self.suite.sign(purpose, fields, &self.key)
    }

    /// All secrets of this device in clear. Encrypt before storing.
    pub fn export(&self) -> Result<Zeroizing<Vec<u8>>> {
        let values = self.provider.storage().values.read().map_err(err)?;
        let s = Snapshot {
            certificate: self.certificate.clone(),
            signer: self.key.private.as_slice().into(),
            profile: self.suite.0,
            values: values.iter().map(|(k, v)| (k.clone().into(), v.clone().into())).collect(),
        };
        serde_json::to_vec(&s).map(Zeroizing::new).map_err(err)
    }

    pub fn import(bytes: &[u8]) -> Result<Self> {
        let s: Snapshot = serde_json::from_slice(bytes).map_err(|_| CryptoError::Malformed("device state"))?;
        let suite = Suite(s.profile);
        let provider = OpenMlsRustCrypto::default();
        *provider.storage().values.write().map_err(err)? = s.values.into_iter().map(|(k, v)| (k.0, v.0)).collect();
        let key = SigningKey { private: s.signer.0.into(), public: s.certificate.device_key.0.clone() };
        Ok(Self { certificate: s.certificate, suite, signer: Self::pair(suite, &key), key, provider })
    }

    /// Remembers the state of all groups, to return to it if something fails.
    pub fn keep(&self) -> Result<Kept> {
        Ok(Kept(self.provider.storage().values.read().map_err(err)?.clone()))
    }
    pub fn back(&self, k: Kept) -> Result<()> {
        *self.provider.storage().values.write().map_err(err)? = k.0;
        Ok(())
    }
    /// Either everything works, or the group stays as it was.
    fn or_back<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        let old = self.keep()?;
        let r = f();
        if r.is_err() { self.back(old)?; }
        r
    }

    fn credential(&self) -> Result<CredentialWithKey> {
        let id = serde_json::to_vec(&self.certificate).map_err(err)?;
        Ok(CredentialWithKey { credential: BasicCredential::new(id).into(), signature_key: self.signer.public().into() })
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::new(None, Some(&[self.suite.mls()]), Some(&[ExtensionType::LastResort]), None, Some(&[CredentialType::Basic]))
    }
    fn group_id(channel: ChannelId) -> GroupId {
        GroupId::from_slice(channel.0.as_bytes())
    }
    fn join_config() -> MlsGroupJoinConfig {
        MlsGroupJoinConfig::builder()
            .use_ratchet_tree_extension(true)
            .wire_format_policy(PURE_PLAINTEXT_WIRE_FORMAT_POLICY)
            .build()
    }
    fn load(&self, channel: ChannelId) -> Result<MlsGroup> {
        MlsGroup::load(self.provider.storage(), &Self::group_id(channel)).map_err(err)?
            .filter(|g| g.is_active())
            .ok_or(CryptoError::NoGroup)
    }

    /// Single-use keys for being added to channels, or one reusable fallback.
    pub fn key_package(&self, last_resort: bool) -> Result<B64> {
        self.key_package_for(last_resort, LIFETIME_SECS)
    }
    #[doc(hidden)]
    pub fn key_package_for(&self, last_resort: bool, seconds: u64) -> Result<B64> {
        let mut b = KeyPackage::builder()
            .leaf_node_capabilities(self.capabilities())
            .key_package_lifetime(Lifetime::new(seconds));
        if last_resort {
            b = b.mark_as_last_resort();
        }
        let kp = b.build(self.suite.mls(), &self.provider, &self.signer, self.credential()?).map_err(err)?;
        Ok(kp.key_package().tls_serialize_detached().map_err(err)?.into())
    }

    /// Whether a device can be added with this key package. Not if it expired, is damaged or was made
    /// for other algorithms. Who it belongs to is checked when it is used.
    pub fn can_add(&self, package: &B64) -> bool {
        self.read_package(package).is_ok()
    }
    fn read_package(&self, package: &B64) -> Result<KeyPackage> {
        let kp = KeyPackageIn::tls_deserialize_exact(&package.0)
            .map_err(|_| CryptoError::Malformed("key package"))?
            .validate(self.provider.crypto(), ProtocolVersion::Mls10)
            .map_err(err)?;
        if kp.ciphersuite() != self.suite.mls() {
            return Err(CryptoError::Malformed("key package for other algorithms"));
        }
        Ok(kp)
    }

    /// Checks key packages handed out by the server and returns them ready for use.
    fn check_packages(&self, keys: &[ClaimedKeys]) -> Result<Vec<(DeviceId, KeyPackage)>> {
        let mut out = vec![];
        for k in keys {
            for d in &k.devices {
                let kp = self.read_package(&d.key_package)?;
                let c = check_leaf(self.suite, kp.leaf_node().credential(), kp.leaf_node().signature_key().as_slice())?;
                if c.user != k.user || c.identity_key != k.identity_key || c.device != d.device {
                    return Err(CryptoError::UntrustedMember(k.user.to_string()));
                }
                out.push((d.device, kp));
            }
        }
        Ok(out)
    }

    /// Sets up encryption for a channel this device just created.
    pub fn create_group(&self, channel: ChannelId) -> Result<Change> {
        self.forget(channel)?;
        let g = MlsGroup::builder()
            .with_group_id(Self::group_id(channel))
            .ciphersuite(self.suite.mls())
            .with_capabilities(self.capabilities())
            .use_ratchet_tree_extension(true)
            .with_wire_format_policy(PURE_PLAINTEXT_WIRE_FORMAT_POLICY)
            .build(&self.provider, &self.signer, self.credential()?)
            .map_err(err)?;
        Ok(Change { epoch: g.epoch().as_u64(), commit: B64::default(), welcome: None, welcome_for: vec![], group_info: self.group_info(&g)? })
    }

    fn group_info(&self, g: &MlsGroup) -> Result<B64> {
        let m = g.export_group_info(self.provider.crypto(), &self.signer, true).map_err(err)?;
        Ok(m.tls_serialize_detached().map_err(err)?.into())
    }

    /// Starts the encryption of a channel anew if the old group cannot be used any more. Nobody is in
    /// the new one but this device and those in `add`. Its numbers go on after `past`, so that no
    /// device takes it for something old. Like [`Device::change`], it waits for [`Device::confirm`].
    pub fn renew_group(&self, channel: ChannelId, past: u64, add: &[ClaimedKeys]) -> Result<Change> {
        if past > 20_000 {
            return Err(CryptoError::Malformed("number of the group"));
        }
        self.or_back(|| {
            self.create_group(channel)?;
            for _ in 0..past {
                self.change(channel, &[], |_| false)?;
                self.confirm(channel)?;
            }
            // There is nobody yet who could follow this change, so nobody gets it.
            self.change(channel, add, |_| false).map(|c| Change { commit: B64::default(), ..c })
        })
    }

    /// Adds devices and removes others in one step. Call [`Device::confirm`] once the server
    /// accepted the change, or [`Device::abandon`] if it did not.
    pub fn change(&self, channel: ChannelId, add: &[ClaimedKeys], remove: impl Fn(&DeviceCertificate) -> bool) -> Result<Change> {
        let packages = self.check_packages(add)?;
        let mut g = self.load(channel)?;
        g.clear_pending_commit(self.provider.storage()).map_err(err)?;
        let present: Vec<DeviceId> = listed(&g)?.iter().map(|(_, c)| c.device).collect();
        let (ids, kps): (Vec<_>, Vec<_>) = packages.into_iter().filter(|(id, _)| !present.contains(id)).unzip();
        let own = g.own_leaf_index();
        let gone: Vec<LeafNodeIndex> = listed(&g)?.into_iter()
            .filter(|(i, c)| *i != own && remove(c)).map(|(i, _)| i).collect();
        let bundle = g.commit_builder()
            .force_self_update(true)
            .propose_adds(kps)
            .propose_removals(gone)
            .load_psks(self.provider.storage()).map_err(err)?
            .create_group_info(true)
            .use_ratchet_tree_extension(true)
            .build(self.provider.rand(), self.provider.crypto(), &self.signer, |_| true).map_err(err)?
            .stage_commit(&self.provider).map_err(err)?;
        let epoch = g.epoch().as_u64() + 1;
        self.bundle(bundle, epoch, ids)
    }

    fn bundle(&self, b: CommitMessageBundle, epoch: u64, welcome_for: Vec<DeviceId>) -> Result<Change> {
        let (commit, welcome, info) = b.into_messages();
        let ser = |m: MlsMessageOut| m.tls_serialize_detached().map(B64).map_err(err);
        Ok(Change {
            epoch,
            commit: ser(commit)?,
            welcome: welcome.map(ser).transpose()?,
            welcome_for,
            group_info: ser(info.ok_or(CryptoError::Malformed("group info"))?)?,
        })
    }

    pub fn confirm(&self, channel: ChannelId) -> Result<()> {
        self.load(channel)?.merge_pending_commit(&self.provider).map_err(err)
    }
    pub fn abandon(&self, channel: ChannelId) -> Result<()> {
        self.load(channel)?.clear_pending_commit(self.provider.storage()).map_err(err)
    }

    /// Joins with the welcome message somebody sent when adding this device. Returns who sent it:
    /// that device vouches for everybody in the group. A group from before stays if this fails.
    pub fn join(&self, channel: ChannelId, welcome: &B64) -> Result<DeviceCertificate> {
        let MlsMessageBodyIn::Welcome(w) = parse(&welcome.0)?.extract() else {
            return Err(CryptoError::Malformed("welcome"));
        };
        self.or_back(|| {
            self.forget(channel)?;
            // The keys somebody was added with may have expired long ago; that says nothing about
            // the member. Otherwise nobody could join a group older than these keys.
            let staged = StagedWelcome::build_from_welcome(&self.provider, &Self::join_config(), w).map_err(err)?
                .skip_lifetime_validation().build().map_err(err)?;
            if staged.group_context().group_id() != &Self::group_id(channel) {
                return Err(CryptoError::Malformed("welcome is for another channel"));
            }
            let by = staged.welcome_sender().map_err(err)?;
            let by = check_leaf(self.suite, by.credential(), by.signature_key().as_slice())?;
            let g = staged.into_group(&self.provider).map_err(err)?;
            members(self.suite, &g)?;
            Ok(by)
        })
    }

    /// Connects this device to a channel that the same person already takes part in with another
    /// device. Needs nobody else to be online. Also returns whose device described the group and so
    /// vouches for everybody in it. A group from before stays if this fails; if the server refuses
    /// the change, use [`Device::keep`] and [`Device::back`].
    pub fn join_by_itself(&self, channel: ChannelId, group_info: &B64) -> Result<(Change, DeviceCertificate)> {
        self.or_back(|| self.enter(channel, group_info))
    }
    /// Whether this device is in the group that somebody describes. The certificate appears in the
    /// public state exactly as we wrote it.
    pub fn is_in(&self, group_info: &B64) -> bool {
        serde_json::to_vec(&self.certificate).is_ok_and(|own| group_info.0.windows(own.len()).any(|w| w == own))
    }
    fn enter(&self, channel: ChannelId, group_info: &B64) -> Result<(Change, DeviceCertificate)> {
        let MlsMessageBodyIn::GroupInfo(info) = parse(&group_info.0)?.extract() else {
            return Err(CryptoError::Malformed("group info"));
        };
        if info.group_id() != &Self::group_id(channel) {
            return Err(CryptoError::Malformed("group info is for another channel"));
        }
        let signer = info.signer();
        self.forget(channel)?;
        let builder = MlsGroup::external_commit_builder()
            .with_config(Self::join_config())
            .skip_lifetime_validation()
            .build_group(&self.provider, info, self.credential()?)
            .map_err(err)?;
        let (g, bundle) = builder
            .leaf_node_parameters(LeafNodeParameters::builder().with_capabilities(self.capabilities()).build())
            .load_psks(self.provider.storage()).map_err(err)?
            .create_group_info(true)
            .use_ratchet_tree_extension(true)
            .build(self.provider.rand(), self.provider.crypto(), &self.signer, |_| true).map_err(err)?
            .finalize(&self.provider).map_err(err)?;
        let all = members(self.suite, &g)?;
        let mine = |c: &DeviceCertificate| c.user == self.certificate.user && c.identity_key == self.certificate.identity_key;
        // This device may be a member already and only have lost its state; MLS then replaces the
        // old entry.
        if !self.is_in(group_info) && !all.iter().any(|(_, c)| mine(c) && c.device != self.id()) {
            // The others would reject the commit anyway.
            return Err(CryptoError::NoGroup);
        }
        // Only our own old entry can have vanished. Then it was this device that described the group.
        let by = all.into_iter().find(|(i, _)| *i == signer).map_or_else(|| self.certificate.clone(), |(_, c)| c);
        let epoch = g.epoch().as_u64();
        Ok((self.bundle(bundle, epoch, vec![])?, by))
    }

    /// Applies a change made by somebody else, after checking it.
    pub fn apply(&self, channel: ChannelId, commit: &B64) -> Result<Applied> {
        let mut g = self.load(channel)?;
        let before = listed(&g)?;
        let msg = parse(&commit.0)?.try_into_protocol_message().map_err(err)?;
        // A device that was away for months still follows; whoever made the change checked the keys.
        let processed = g.process_message_with_lifetime_policy(&self.provider, msg, LeafNodeLifetimePolicy::Skip).map_err(err)?;
        let sender = processed.sender().clone();
        let ProcessedMessageContent::StagedCommitMessage(staged) = processed.into_content() else {
            return Err(CryptoError::Malformed("expected a commit"));
        };
        let mut out = look_into(self.suite, &before, &sender, &staged)?;
        out.evicted = staged.self_removed();
        g.merge_staged_commit(&self.provider, *staged).map_err(err)?;
        out.epoch = g.epoch().as_u64();
        Ok(out)
    }

    pub fn epoch(&self, channel: ChannelId) -> Option<u64> {
        self.load(channel).ok().map(|g| g.epoch().as_u64())
    }
    pub fn epoch_key(&self, channel: ChannelId) -> Result<Key> {
        let g = self.load(channel)?;
        let s = g.export_secret(self.provider.crypto(), EPOCH_LABEL, channel.0.as_bytes(), 32).map_err(err)?;
        Key::from_slice(s.as_slice())
    }
    /// Key of the epoch that a change by this device will create, before it is confirmed.
    pub fn next_epoch_key(&self, channel: ChannelId) -> Result<Key> {
        let g = self.load(channel)?;
        let c = g.pending_commit().ok_or(CryptoError::NoGroup)?;
        let s = c.export_secret(self.provider.crypto(), EPOCH_LABEL, channel.0.as_bytes(), 32).map_err(err)?;
        Key::from_slice(s.as_slice())
    }
    /// The devices in the group. Each was checked when it or this device came in.
    pub fn members(&self, channel: ChannelId) -> Result<Vec<DeviceCertificate>> {
        Ok(listed(&self.load(channel)?)?.into_iter().map(|(_, c)| c).collect())
    }
    /// People (not devices) in the group.
    pub fn people(&self, channel: ChannelId) -> Result<Vec<UserAddr>> {
        let mut v: Vec<_> = self.members(channel)?.into_iter().map(|c| c.user).collect();
        v.sort();
        v.dedup();
        Ok(v)
    }
    pub fn forget(&self, channel: ChannelId) -> Result<()> {
        if let Some(mut g) = MlsGroup::load(self.provider.storage(), &Self::group_id(channel)).map_err(err)? {
            g.delete(self.provider.storage()).map_err(err)?;
        }
        Ok(())
    }
}

/// What a change does, after checking that it follows the rules. `before`: who was in the group.
fn look_into(suite: Suite, before: &[(LeafNodeIndex, DeviceCertificate)], sender: &Sender, staged: &StagedCommit) -> Result<Applied> {
    let mut out = Applied::default();
    for a in staged.add_proposals() {
        let l = a.add_proposal().key_package().leaf_node();
        out.added.push(check_leaf(suite, l.credential(), l.signature_key().as_slice())?);
    }
    for r in staged.remove_proposals() {
        let i = r.remove_proposal().removed();
        out.removed.extend(before.iter().find(|(m, _)| *m == i).map(|(_, c)| c.clone()));
    }
    if let Sender::Member(i) = sender {
        out.by = before.iter().find(|(m, _)| m == i).map(|(_, c)| c.clone());
    }
    if let Some(leaf) = staged.update_path_leaf_node() {
        let c = check_leaf(suite, leaf.credential(), leaf.signature_key().as_slice())?;
        match sender {
            // A member may refresh keys, not become somebody else.
            Sender::Member(_) => if out.by.as_ref() != Some(&c) {
                return Err(CryptoError::UntrustedMember(c.user.to_string()));
            },
            _ => {
                if !before.iter().any(|(_, b)| b.user == c.user && b.identity_key == c.identity_key) {
                    return Err(CryptoError::UntrustedMember(c.user.to_string()));
                }
                out.joined_by_itself = true;
                out.by = Some(c.clone());
                out.added.push(c);
            }
        }
    }
    Ok(out)
}

// ---- What the server can check ----

/// The algorithms of a group, as far as Relay knows them.
fn suite_of(c: Ciphersuite) -> Result<Suite> {
    [relay_proto::CryptoProfile::HybridPq, relay_proto::CryptoProfile::BsiC1].map(Suite).into_iter().find(|s| s.mls() == c).ok_or(CryptoError::Malformed("group with other algorithms"))
}
fn read_info(channel: ChannelId, b: &B64) -> Result<VerifiableGroupInfo> {
    match parse(&b.0)?.extract() {
        MlsMessageBodyIn::GroupInfo(i) if i.group_id() == &Device::group_id(channel) => Ok(i),
        _ => Err(CryptoError::Malformed("group info")),
    }
}
fn public_group(p: &OpenMlsRustCrypto, info: VerifiableGroupInfo) -> Result<PublicGroup> {
    let tree = info.extensions().ratchet_tree().ok_or(CryptoError::Malformed("group info without its members"))?.ratchet_tree().clone();
    PublicGroup::from_external_with_lifetime_policy(p.crypto(), p.storage(), tree, info, ProposalStore::new(), LeafNodeLifetimePolicy::Skip).map(|(g, _)| g).map_err(err)
}

/// Checks the description of a new group without knowing any secret. Returns the device that made
/// it, and everybody in it.
pub fn check_group(channel: ChannelId, epoch: u64, group_info: &B64) -> Result<(DeviceCertificate, Vec<DeviceCertificate>)> {
    let p = OpenMlsRustCrypto::default();
    let info = read_info(channel, group_info)?;
    let (suite, signer) = (suite_of(info.ciphersuite())?, info.signer());
    let g = public_group(&p, info)?;
    if g.group_context().epoch().as_u64() != epoch {
        return Err(CryptoError::Malformed("number of the group"));
    }
    let all: Vec<_> = g.members().map(|m| Ok((m.index, check_leaf(suite, &m.credential, &m.signature_key)?))).collect::<Result<_>>()?;
    let by = all.iter().find(|(i, _)| *i == signer).map(|(_, c)| c.clone()).ok_or(CryptoError::Malformed("group info"))?;
    Ok((by, all.into_iter().map(|(_, c)| c).collect()))
}

/// Checks a change of a group without knowing any secret: whether every member can follow it, and
/// whether `new` describes exactly what comes out of it. Returns what it does, and everybody who is
/// in the group afterwards.
pub fn check_change(channel: ChannelId, old: &B64, commit: &B64, new: &B64) -> Result<(Applied, Vec<DeviceCertificate>)> {
    let p = OpenMlsRustCrypto::default();
    let info = read_info(channel, old)?;
    let suite = suite_of(info.ciphersuite())?;
    let mut g = public_group(&p, info)?;
    let list = |g: &PublicGroup| -> Result<Vec<(LeafNodeIndex, DeviceCertificate)>> {
        g.members().map(|m| Ok((m.index, read_leaf(&m.credential)?))).collect()
    };
    let before = list(&g)?;
    let msg = parse(&commit.0)?.try_into_protocol_message().map_err(err)?;
    let processed = g.process_message(p.crypto(), msg).map_err(err)?;
    let sender = processed.sender().clone();
    let ProcessedMessageContent::StagedCommitMessage(staged) = processed.into_content() else {
        return Err(CryptoError::Malformed("expected a commit"));
    };
    let mut out = look_into(suite, &before, &sender, &staged)?;
    g.merge_commit(p.storage(), *staged).map_err(err)?;
    out.epoch = g.group_context().epoch().as_u64();

    // Whoever joins on their own starts from this description. A wrong one would lock them out.
    let info = read_info(channel, new)?;
    let same = info.group_context() == g.group_context()
        && info.extensions().ratchet_tree().is_some_and(|t| *t.ratchet_tree() == RatchetTreeIn::from(g.export_ratchet_tree()))
        && info.extensions().external_pub().is_some();
    let after = list(&g)?;
    let by = after.iter().find(|(i, _)| *i == info.signer()).map(|(_, c)| c);
    if !same || by.is_none() || by != out.by.as_ref() {
        return Err(CryptoError::Malformed("group info does not fit the change"));
    }
    let key = OpenMlsSignaturePublicKey::from_signature_key(g.leaf(info.signer()).ok_or(CryptoError::Malformed("group info"))?.signature_key().clone(), suite.signature_scheme());
    info.verify(p.crypto(), &key).map_err(|_| CryptoError::Signature)?;
    Ok((out, after.into_iter().map(|(_, c)| c).collect()))
}

fn parse(b: &[u8]) -> Result<MlsMessageIn> {
    MlsMessageIn::tls_deserialize_exact(b).map_err(|_| CryptoError::Malformed("MLS message"))
}

fn read_leaf(credential: &Credential) -> Result<DeviceCertificate> {
    serde_json::from_slice(credential.serialized_content()).map_err(|_| CryptoError::Malformed("device certificate"))
}
fn check_leaf(suite: Suite, credential: &Credential, key: &[u8]) -> Result<DeviceCertificate> {
    let c = read_leaf(credential)?;
    if c.device_key.0 != key {
        return Err(CryptoError::UntrustedMember(c.user.to_string()));
    }
    verify_certificate(suite, &c)?;
    Ok(c)
}

/// Everybody in a group that was checked before.
fn listed(g: &MlsGroup) -> Result<Vec<(LeafNodeIndex, DeviceCertificate)>> {
    g.members().map(|m| Ok((m.index, read_leaf(&m.credential)?))).collect()
}
fn members(suite: Suite, g: &MlsGroup) -> Result<Vec<(LeafNodeIndex, DeviceCertificate)>> {
    g.members().map(|m| Ok((m.index, check_leaf(suite, &m.credential, &m.signature_key)?))).collect()
}
