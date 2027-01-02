use crate::{Error, Result, http::{Http, escape}, prefs::{self, Change}, state::{Pin, State}, storage::Storage, view::*};
use chrono::{DateTime, Utc};
use relay_crypto::{Key, group::Device, identity::{Account, verify_certificate}, keyfile, recovery, suite::Suite, vault::{self, RecoveryCode}};
use relay_proto::*;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::{BTreeSet, HashMap, HashSet}, sync::{Arc, Mutex as Now, atomic::{AtomicBool, Ordering}}};
use tokio::sync::Mutex;
use zeroize::Zeroizing;

/// Shorter passwords fall to somebody who steals the server, whatever the server does.
pub const MIN_PASSWORD: usize = 12;
const KEY_PACKAGES: usize = 50;

pub struct Client {
    pub(crate) http: Http,
    storage: Arc<dyn Storage>,
    pub(crate) st: Mutex<State>,
    /// What the server said last, and how often in a row something could not be fetched since.
    cursor: Now<(String, u32)>,
    /// When there were enough keys on the server for being added to conversations.
    keys_checked: Now<DateTime<Utc>>,
    /// Somebody looks at the app. Otherwise it does not hear who is typing.
    open: AtomicBool,
    /// When this device last looked at channels that do not wake it up.
    looked: Now<DateTime<Utc>>,
    /// Another client has taken the place of this one, and what is stored here belongs to it.
    moved: AtomicBool,
}

pub enum Secret {
    Password(String),
    RecoveryCode(String),
    /// Output of the WebAuthn PRF extension.
    Passkey(Vec<u8>),
    /// From a key file; see [`read_key_file`].
    KeyFile(Key),
}
impl Secret {
    pub fn kind(&self) -> CredentialKind {
        match self {
            Self::Password(_) => CredentialKind::Password,
            Self::RecoveryCode(_) => CredentialKind::RecoveryCode,
            Self::Passkey(_) => CredentialKind::Passkey,
            Self::KeyFile(_) => CredentialKind::KeyFile,
        }
    }
    fn with<T>(&self, f: impl FnOnce(vault::Secret) -> relay_crypto::Result<T>) -> Result<T> {
        Ok(match self {
            Self::Password(p) => f(vault::Secret::Password(p))?,
            Self::RecoveryCode(c) => f(RecoveryCode::parse(c)?.secret())?,
            Self::Passkey(b) => f(vault::Secret::HighEntropy(b))?,
            Self::KeyFile(k) => f(vault::Secret::HighEntropy(k.as_bytes()))?,
        })
    }
}

pub struct Register {
    pub username: String,
    pub display_name: String,
    pub password: String,
    pub invite: Option<String>,
    /// Such as `de`. The server uses it for everything it writes to this person.
    pub language: Option<String>,
    pub device_name: String,
    /// The person agreed that their organisation may recover the account.
    pub allow_org_recovery: bool,
    /// Keep the session in a cookie that scripts cannot read. For browsers.
    pub cookie: bool,
}
pub struct Registered {
    pub client: Client,
    /// Shown once, for safekeeping on paper.
    pub recovery_code: String,
}
pub struct Login {
    pub username: String,
    pub secret: Secret,
    pub totp: Option<String>,
    pub device_name: String,
    pub cookie: bool,
}

/// For people who lost every way to sign in, but still read their e-mail.
pub struct Reset {
    pub username: String,
    pub code: String,
    pub totp: Option<String>,
    pub password: String,
    pub device_name: String,
    pub allow_org_recovery: bool,
    pub cookie: bool,
}
/// For people who lost a device to somebody who can use it.
pub struct NewStart {
    /// The recovery code or a key file: whoever has the device may know the password.
    pub proof: Secret,
    pub totp: Option<String>,
    pub password: String,
    pub device_name: String,
    pub allow_org_recovery: bool,
    pub cookie: bool,
}
/// Keys from before a new start, still locked with the secrets of that time.
#[derive(Debug, Clone, PartialEq, serde::Serialize, Deserialize)]
pub struct EarlierKeys {
    pub id: String,
    pub at: DateTime<Utc>,
    pub methods: Vec<PreloginCredential>,
}
#[derive(Deserialize)]
struct RetiredKeys {
    sealed_account_key: B64,
    identity_key: B64,
    sealed_identity: B64,
    vault: Vec<VaultEntry>,
}

/// Reads a key file. Its owner's address comes along, so that nobody has to type it.
pub fn read_key_file(text: &str, passphrase: Option<&str>) -> Result<(UserAddr, Secret)> {
    let bad = |_| Error::Invalid("key_file", "this is not a key file of Relay, or it is damaged");
    if passphrase.is_none_or(str::is_empty) && keyfile::needs_passphrase(text).map_err(bad)? {
        return Err(Error::Invalid("key_file_passphrase", "this key file is protected with a passphrase"));
    }
    match keyfile::read(text, passphrase) {
        Ok(o) => Ok((o.user, Secret::KeyFile(o.secret))),
        Err(e @ relay_crypto::CryptoError::Decrypt) => Err(e.into()),
        Err(e) => Err(bad(e)),
    }
}

/// Asks for a code by e-mail. The answer is the same whether the account exists or not.
pub async fn request_password_code(base: &str, username: &str) -> Result<()> {
    Http::new(base, None)?.call(Method::POST, "/v1/password-code", &json!({ "username": username.trim().to_ascii_lowercase() })).await
}

/// A new account key with everything that belongs to it.
struct Fresh {
    account: Account,
    device: Device,
    credentials: Vec<CredentialSetup>,
    org_recovery: Option<B64>,
    code: RecoveryCode,
}
impl Fresh {
    fn new(server: &ServerInfo, username: &str, password: &str, allow_org_recovery: bool) -> Result<Self> {
        check_password(password, username)?;
        let user = UserAddr::new(username.trim(), &server.server)
            .map_err(|_| Error::Invalid("username", "the user name has 2 to 32 characters: small letters, digits, dot, dash and underscore"))?;
        let account = Account::create(user.clone(), Suite(server.crypto_profile))?;
        let device = Device::create(&account, DeviceId::new())?;
        let code = RecoveryCode::generate();
        let credentials = vec![
            vault::new_credential(&user, &account.key, CredentialKind::Password, "", vault::Secret::Password(password), None)?,
            vault::new_credential(&user, &account.key, CredentialKind::RecoveryCode, "", code.secret(), None)?,
        ];
        let org_recovery = match (&server.org_recovery, allow_org_recovery) {
            (Some(o), true) => Some(recovery::seal_for_org(account.suite, &o.public_key, &user, &account.key)?),
            _ => None,
        };
        Ok(Self { account, device, credentials, org_recovery, code })
    }
    fn setup(&self, name: String) -> DeviceSetup {
        DeviceSetup { id: self.device.id(), name, certificate: self.device.certificate.clone() }
    }
    fn keys(&self, name: String) -> FreshKeys {
        FreshKeys { credentials: self.credentials.clone(), identity_key: self.account.identity.public.clone().into(), sealed_identity: self.account.sealed_identity(), org_recovery: self.org_recovery.clone(), device: self.setup(name) }
    }
}

pub async fn server_info(base: &str) -> Result<ServerInfo> {
    let i: ServerInfo = Http::new(base, None)?.get("/.well-known/relay").await?;
    if i.protocol != PROTOCOL_VERSION {
        return Err(Error::Invalid("update_needed", "this app and the server have different versions; please update"));
    }
    Ok(i)
}
/// The logo that belongs to a [`ServerInfo`], with its type.
pub async fn logo(base: &str, hash: &str) -> Result<(&'static str, Vec<u8>)> {
    let b = Http::new(base, None)?.bytes(&format!("/v1/logo/{}", escape(hash)), 128 * 1024).await?;
    Ok((kind(&b), b))
}
fn kind(picture: &[u8]) -> &'static str {
    match picture { [0x89, ..] => "image/png", [0xff, ..] => "image/jpeg", _ => "image/webp" }
}
/// Ways to sign in for an account. Passkeys carry the credential id as label.
pub async fn sign_in_methods(base: &str, username: &str) -> Result<Vec<PreloginCredential>> {
    Ok(Http::new(base, None)?.call::<_, PreloginResponse>(Method::POST, "/v1/prelogin", &json!({ "username": username.trim().to_ascii_lowercase() })).await?.credentials)
}

fn check_password(p: &str, username: &str) -> Result<()> {
    if p.chars().count() < MIN_PASSWORD {
        return Err(Error::Invalid("password_short", "the password needs at least 12 characters; four or more random words work well"));
    }
    let distinct = p.chars().collect::<std::collections::HashSet<_>>().len();
    if distinct < 5 || p.to_lowercase().contains(&username.to_lowercase()) {
        return Err(Error::Invalid("password_weak", "the password is too easy to guess"));
    }
    Ok(())
}

impl Client {
    pub async fn register(base: &str, storage: Arc<dyn Storage>, r: Register) -> Result<Registered> {
        let server = server_info(base).await?;
        let f = Fresh::new(&server, &r.username, &r.password, r.allow_org_recovery)?;
        let q = RegisterRequest {
            username: f.account.user.name().into(), display_name: r.display_name, invite: r.invite, language: r.language, credentials: f.credentials.clone(), identity_key: f.account.identity.public.clone().into(),
            sealed_identity: f.account.sealed_identity(), org_recovery: f.org_recovery.clone(), cookie: r.cookie, device: f.setup(r.device_name),
        };
        Self::enter(base, storage, server, f, "/v1/register", &q).await
    }
    async fn enter(base: &str, storage: Arc<dyn Storage>, server: ServerInfo, f: Fresh, path: &str, q: &impl serde::Serialize) -> Result<Registered> {
        let http = Http::new(base, None)?;
        let a: SessionResponse = http.call(Method::POST, path, q).await?;
        let client = Self::start(http, storage, State::new(base.into(), a.token.clone(), server, a.user, f.account, f.device)).await?;
        Ok(Registered { client, recovery_code: f.code.to_string() })
    }

    /// Starts again with new keys, after proving with a code from an e-mail who this is. Encrypted
    /// conversations open again once their members agree; earlier messages in them need one of the
    /// old secrets, see [`Self::open_earlier_keys`].
    pub async fn reset_account(base: &str, storage: Arc<dyn Storage>, r: Reset) -> Result<Registered> {
        let server = server_info(base).await?;
        let f = Fresh::new(&server, &r.username, &r.password, r.allow_org_recovery)?;
        let q = ResetRequest { username: f.account.user.name().into(), code: r.code, totp: r.totp, keys: f.keys(r.device_name), cookie: r.cookie };
        Self::enter(base, storage, server, f, "/v1/reset", &q).await
    }

    /// A device was stolen, and whoever has it knows the account key. This replaces the key and
    /// everything made with it, signs all devices out, and takes along what this device knows:
    /// messages, people, settings. Others have to confirm the new keys before they write again.
    /// Continue with the client that comes back; this one is signed out.
    pub async fn new_identity(&self, r: NewStart) -> Result<Registered> {
        let st = &mut *self.st.lock().await;
        // Whatever other devices archived comes along, too.
        self.fetch_vault(st).await?;
        let f = Fresh::new(&st.server, st.me().name(), &r.password, r.allow_org_recovery)?;
        let (kind, auth_key) = self.unlock(st, &r.proof).await?;
        let q = NewIdentity { kind, auth_key, totp: r.totp, keys: f.keys(r.device_name), cookie: r.cookie };
        let a: SessionResponse = self.http.call(Method::POST, "/v1/me/new-identity", &q).await?;
        let mut new = State::new(st.base.clone(), a.token, st.server.clone(), a.user, f.account, f.device);
        new.take_over(st);
        // From here on, the old client must not touch what the new one stores.
        self.moved.store(true, Ordering::Relaxed);
        let client = Self::with(Http { token: new.token.clone(), ..Http::new(&st.base, None)? }, self.storage.clone(), new);
        client.save(&mut *client.st.lock().await).await?;
        // The account has its new keys. Whatever does not work now must not hide the new recovery code.
        if client.prepare().await.is_ok() { let _ = client.poll(0).await; }
        // The old keys are no longer needed once the new archive has everything. Until then they stay
        // on the server, locked with the old password.
        if client.st.lock().await.to_vault.is_empty() {
            for k in client.earlier_keys().await.unwrap_or_default() {
                let _ = client.http.call::<_, ()>(Method::DELETE, &format!("/v1/me/retired/{}", escape(&k.id)), &Value::Null).await;
            }
        }
        Ok(Registered { client, recovery_code: f.code.to_string() })
    }

    pub async fn login(base: &str, storage: Arc<dyn Storage>, l: Login) -> Result<Self> {
        let server = server_info(base).await?;
        let user = UserAddr::new(l.username.trim(), &server.server).map_err(|_| Error::Invalid("username", "this is not a user name"))?;
        let http = Http::new(base, None)?;
        let kind = l.secret.kind();
        let mut tried = Err(Error::Invalid("no_such_method", "this account has no such way to sign in"));
        for m in sign_in_methods(base, user.name()).await?.into_iter().filter(|m| m.kind == kind) {
            let u = l.secret.with(|s| vault::unlock(&user, s, &m.salt.0, &m.kdf))?;
            let q = LoginRequest { username: user.name().into(), kind, auth_key: u.auth.clone(), totp: l.totp.clone(), device_name: l.device_name.clone(), cookie: l.cookie };
            tried = http.call::<_, SessionResponse>(Method::POST, "/v1/login", &q).await.map(|a| (a, u));
            match &tried {
                // Several passkeys: try the next one.
                Err(e) if e.is(ErrorCode::Unauthorized) => continue,
                _ => break,
            }
        }
        let (a, u) = tried?;
        let key = u.open_account_key(&user, &a.sealed_account_key)?;
        let account = Account::restore(user, Suite(server.crypto_profile), key, &a.identity_key, &a.sealed_identity)?;
        let device = Device::create(&account, DeviceId::new())?;
        let http = Http { token: a.token.clone(), ..http };
        http.call::<_, ()>(Method::POST, "/v1/devices", &DeviceSetup { id: device.id(), name: l.device_name, certificate: device.certificate.clone() }).await?;
        Self::start(http, storage, State::new(base.into(), a.token, server, a.user, account, device)).await
    }

    /// Continues where the last start of the app ended. `None` if nobody is signed in.
    pub async fn resume(storage: Arc<dyn Storage>) -> Result<Option<Self>> {
        let Some(b) = storage.load().await.map_err(Error::Storage)? else { return Ok(None) };
        let b = Zeroizing::new(b);
        let mut st = State::import(&b)?;
        let http = Http::new(&st.base, st.token.clone())?;
        // Without a connection, the app still starts and retries later.
        match http.get::<Value>("/v1/me").await {
            Ok(v) => if let Ok(u) = serde_json::from_value(v["user"].clone()) { st.user = u },
            Err(e) if e.is(ErrorCode::Unauthorized) => {
                storage.clear().await.map_err(Error::Storage)?;
                return Ok(None);
            }
            Err(Error::Offline(_)) => {}
            Err(e) => return Err(e),
        }
        let c = Self::with(http, storage, st);
        let _ = c.prepare().await;
        Ok(Some(c))
    }

    fn with(http: Http, storage: Arc<dyn Storage>, st: State) -> Self {
        Self { http, storage, st: Mutex::new(st), cursor: Now::default(), keys_checked: Now::default(), open: AtomicBool::new(true), looked: Now::default(), moved: AtomicBool::new(false) }
    }
    /// Say `false` while the app is in the background.
    pub fn set_open(&self, yes: bool) {
        self.open.store(yes, Ordering::Relaxed);
    }
    async fn start(http: Http, storage: Arc<dyn Storage>, st: State) -> Result<Self> {
        let http = Http { token: st.token.clone(), ..http };
        let c = Self::with(http, storage, st);
        c.prepare().await?;
        c.poll(0).await?;
        Ok(c)
    }
    /// Refills the keys that let others add this device, and fetches the key archive.
    async fn prepare(&self) -> Result<()> {
        let st = &mut *self.st.lock().await;
        self.top_up(st).await?;
        self.fetch_vault(st).await?;
        self.know_devices(st).await?;
        self.save(st).await
    }
    pub(crate) async fn know_devices(&self, st: &mut State) -> Result<()> {
        st.my_devices = self.http.get::<Vec<DeviceInfo>>("/v1/devices").await?.into_iter().map(|d| d.id).collect();
        Ok(())
    }
    pub(crate) async fn top_up(&self, st: &mut State) -> Result<()> {
        let n = self.http.get::<Value>("/v1/keys/count").await?["count"].as_u64().unwrap_or(0) as usize;
        if n < KEY_PACKAGES / 2 { self.fresh_keys(st, KEY_PACKAGES - n, false).await?; }
        *self.keys_checked.lock().unwrap_or_else(|e| e.into_inner()) = Utc::now();
        Ok(())
    }
    async fn fresh_keys(&self, st: &mut State, n: usize, replace: bool) -> Result<()> {
        let packages = (0..n).map(|_| st.device.key_package(false)).collect::<relay_crypto::Result<Vec<_>>>()?;
        let last = st.device.key_package(true)?;
        // Save first: a key whose secret half is lost would lock this device out.
        self.save(st).await?;
        self.http.call::<_, Value>(Method::POST, "/v1/keys", &KeyPackageUpload { packages, last_resort: Some(last), replace }).await.map(|_| ())
    }
    pub(crate) async fn fetch_vault(&self, st: &mut State) -> Result<()> {
        let mut doubts: HashMap<ChannelId, BTreeSet<u64>> = HashMap::new();
        for e in self.http.get::<Vec<VaultEntry>>("/v1/vault").await? {
            let needed = st.key(e.channel, e.epoch).is_none() || doubts.entry(e.channel).or_insert_with(|| st.doubts(e.channel)).contains(&e.epoch);
            if needed && let Ok(k) = vault::open_epoch_key(&st.account.key, &e) { st.recall(e.channel, e.epoch, k); }
        }
        Ok(())
    }
    /// Writes the state to this device and new keys to the archive.
    pub(crate) async fn save(&self, st: &mut State) -> Result<()> {
        if self.moved.load(Ordering::Relaxed) { return Ok(()); }
        let b = Zeroizing::new(st.export()?);
        self.storage.save(&b).await.map_err(Error::Storage)?;
        // The server takes a thousand at a time.
        while !st.to_vault.is_empty() {
            let n = st.to_vault.len().min(500);
            if self.http.call::<_, ()>(Method::PUT, "/v1/vault", &&st.to_vault[..n]).await.is_err() { break }
            st.to_vault.drain(..n);
        }
        Ok(())
    }

    /// Waits up to `wait` seconds for news and takes them in. Returns whether anything changed.
    /// Call this in a loop.
    pub async fn poll(&self, wait: u64) -> Result<bool> {
        // Keys are used up and expire, also while an app or a bot runs for months.
        if Utc::now() - *self.keys_checked.lock().unwrap_or_else(|e| e.into_inner()) > chrono::Duration::days(1) {
            // Only this waits for another try; messages arrive without it.
            if let Err(e @ Error::Offline(_)) = self.top_up(&mut *self.st.lock().await).await {
                return Err(e);
            }
        }
        let (mut since, failed) = self.cursor.lock().unwrap_or_else(|e| e.into_inner()).clone();
        // Try again soon, but with growing pauses. News end the pause.
        let wait = if failed == 0 { wait } else { wait.min(1 << failed.min(5)) };
        let (known, noisy): (HashSet<_>, _) = { let st = &mut *self.st.lock().await; (st.chans.keys().copied().collect(), st.noisy()) };
        let (mut wait, mut slow) = (wait, String::new());
        if !noisy.is_empty() {
            // What happens there is fetched once a minute. Everything else arrives as always.
            slow = format!("&slow={}", noisy.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(","));
            let left = 60 - (Utc::now() - *self.looked.lock().unwrap_or_else(|e| e.into_inner())).num_seconds().clamp(0, 60);
            if left == 0 { (since, wait) = (String::new(), 0) } else { wait = wait.min(left as u64) }
        }
        let open = self.open.load(Ordering::Relaxed);
        let r: SyncResponse = match self.http.get(&format!("/v1/sync?since={since}&wait={wait}&open={open}{slow}")).await {
            // Signed out. If this device did that itself, it waits until the new client is ready.
            Err(e) if e.is(ErrorCode::Unauthorized) => {
                let _st = self.st.lock().await;
                return Err(if self.moved.load(Ordering::Relaxed) { Error::Invalid("moved", "this device goes on with new keys") } else { e });
            }
            r => r?,
        };
        if r.cursor == since && failed == 0 {
            return Ok(false);
        }
        *self.looked.lock().unwrap_or_else(|e| e.into_inner()) = Utc::now();
        // Others have used up keys. Not more often than once a minute, whatever the server says.
        if r.needs_keys && Utc::now() - *self.keys_checked.lock().unwrap_or_else(|e| e.into_inner()) > chrono::Duration::minutes(1)
            && let Err(e @ Error::Offline(_)) = self.top_up(&mut *self.st.lock().await).await { return Err(e); }
        let st = &mut *self.st.lock().await;
        (st.privacy, st.requests, st.blocked, st.notes) = (r.privacy, r.requests, r.blocked, r.notes);
        // A new sign-in has nothing from before.
        if st.restored.as_ref().is_some_and(|x| *x != r.restored) {
            st.go_back(&r.channels)?;
            self.fetch_vault(st).await?;
            self.fresh_keys(st, KEY_PACKAGES, true).await?;
        }
        st.restored = Some(r.restored.clone());
        let ids: Vec<_> = r.channels.iter().map(|c| c.id).collect();
        // Channels this person left disappear, together with their keys for writing. One that came
        // while the server was answering may be too new for this answer.
        let gone: Vec<_> = st.chans.keys().filter(|c| known.contains(c) && !ids.contains(c)).copied().collect();
        for c in gone {
            st.chans.remove(&c);
            st.device.forget(c)?;
        }
        st.typing = r.typing;
        st.user = r.me;
        // The profile decides how keys work; it never changes.
        if r.server.crypto_profile == st.server.crypto_profile && r.server.server == st.server.server {
            st.server = r.server;
        }
        st.notify = r.notify;
        // Other problems with settings must not keep messages from arriving; the next change tries again.
        if let Err(e @ Error::Offline(_)) = self.sync_prefs(st, r.preferences).await {
            return Err(e);
        }
        let mut ok = true;
        for c in &r.channels {
            // A problem in one channel must not stop the others.
            if let Err(e) = self.refresh(st, c).await {
                ok = false;
                if matches!(e, Error::Offline(_)) {
                    self.save(st).await?;
                    return Err(e);
                }
            }
        }
        if let Err(e @ Error::Offline(_)) = self.send_promises(st).await { self.save(st).await?; return Err(e); }
        self.save(st).await?;
        *self.cursor.lock().unwrap_or_else(|e| e.into_inner()) = (r.cursor, if ok { 0 } else { failed + 1 });
        Ok(true)
    }

    pub async fn snapshot(&self) -> Snapshot {
        let st = self.st.lock().await;
        let mut channels: Vec<ChannelView> = st.chans.iter().filter_map(|(id, c)| channel(&st, *id, c)).collect();
        channels.sort_by_key(|c| (c.is_chat(), c.title.to_lowercase()));
        let newest = prefs::newest(&channels, &st.prefs.now);
        Snapshot {
            me: st.user.clone(), server: st.server.clone(), channels, notify: st.notify, newest, prefs: st.prefs.now.clone(), privacy: st.privacy, blocked: st.blocked.clone(), requests: st.request_views(),
            notes: st.notes.iter().filter(|n| n.device != Some(st.device.id())).cloned().collect(),
        }
    }

    /// What to tell the owner of this device now, according to their choices. Each message is
    /// reported once. `reading` is the conversation they are looking at.
    pub async fn notices(&self, reading: Option<ChannelId>) -> Vec<Notice> {
        let st = &mut *self.st.lock().await;
        let now = Utc::now();
        let (first, mut done, mut out) = (!st.notified.started, st.notified.channels.clone(), vec![]);
        done.retain(|id, _| st.chans.contains_key(id));
        for (id, ch) in &st.chans {
            let Some(newest) = ch.items.keys().next_back().copied() else { continue };
            let (seq, at) = done.get(id).copied().unwrap_or((if first { newest } else { 0 }, DateTime::UNIX_EPOCH));
            // What was put away stays quiet unless somebody writes to this person.
            let away = st.prefs.now.archived.contains(id) && channel(st, *id, ch).is_some_and(|c| c.archived);
            let pause = if away { None } else { ch.notify.app.unwrap_or(st.notify.app).pause() };
            // Later choices apply to later messages.
            let (Some(pause), false) = (pause, reading == Some(*id)) else {
                done.insert(*id, (newest, at));
                continue;
            };
            let count = news(st, ch).iter().filter(|m| m.seq > seq).count();
            if count == 0 {
                done.insert(*id, (seq, at));
            } else if now - at >= pause && let Some(i) = &ch.info {
                done.insert(*id, (newest, now));
                out.push(Notice { channel: *id, title: title(i, st.me()), count });
            }
        }
        (st.notified.started, st.notified.channels) = (true, done);
        if first || !out.is_empty() {
            // After a crash, a notice comes twice at worst.
            let _ = self.save(st).await;
        }
        out
    }
    /// Address of the server, for example `https://chat.example.org`.
    pub fn address(&self) -> &str {
        &self.http.base
    }
    pub async fn me(&self) -> UserAddr {
        self.st.lock().await.me().clone()
    }

    /// Direct access to parts of the API that need no encryption: teams, people, discovery.
    pub async fn api(&self, method: &str, path: &str, body: &Value) -> Result<Value> {
        let m: Method = method.parse().map_err(|_| Error::Invalid("method", "unknown method"))?;
        if m == Method::GET { self.http.get(path).await } else { self.http.call(m, path, body).await }
    }

    // ---- Account ----

    async fn confirm(&self, st: &State, s: &Secret) -> Result<Value> {
        let (kind, auth_key) = self.unlock(st, s).await?;
        Ok(json!({ "kind": kind, "auth_key": auth_key }))
    }
    /// What proves to the server that somebody knows a secret of this account.
    async fn unlock(&self, st: &State, s: &Secret) -> Result<(CredentialKind, B64)> {
        let m = sign_in_methods(&st.base, st.me().name()).await?.into_iter().find(|m| m.kind == s.kind()).ok_or(Error::Invalid("no_such_method", "this account has no such way to sign in"))?;
        Ok((m.kind, s.with(|x| vault::unlock(st.me(), x, &m.salt.0, &m.kdf))?.auth))
    }
    async fn set_credential(&self, st: &State, current: &Secret, c: CredentialSetup) -> Result<()> {
        let confirm = self.confirm(st, current).await?;
        self.http.call(Method::POST, "/v1/me/credentials", &json!({ "confirm": confirm, "credential": c })).await
    }
    pub async fn change_password(&self, current: &Secret, new: &str) -> Result<()> {
        let st = self.st.lock().await;
        check_password(new, st.me().name())?;
        let c = vault::new_credential(st.me(), &st.account.key, CredentialKind::Password, "", vault::Secret::Password(new), None)?;
        self.set_credential(&st, current, c).await
    }
    pub async fn new_recovery_code(&self, current: &Secret) -> Result<String> {
        let st = self.st.lock().await;
        let code = RecoveryCode::generate();
        let c = vault::new_credential(st.me(), &st.account.key, CredentialKind::RecoveryCode, "", code.secret(), None)?;
        self.set_credential(&st, current, c).await?;
        Ok(code.to_string())
    }
    /// Changes a forgotten password on a device that is still signed in. Nothing is lost.
    pub async fn change_password_by_mail(&self, code: &str, new: &str) -> Result<()> {
        let st = self.st.lock().await;
        check_password(new, st.me().name())?;
        let c = vault::new_credential(st.me(), &st.account.key, CredentialKind::Password, "", vault::Secret::Password(new), None)?;
        self.http.call(Method::POST, "/v1/me/credentials", &json!({ "confirm": { "email_code": code }, "credential": c })).await
    }
    /// Sends a code to a new e-mail address of this account.
    pub async fn set_mail_address(&self, current: &Secret, address: &str, language: &str) -> Result<()> {
        let confirm = self.confirm(&*self.st.lock().await, current).await?;
        self.http.call(Method::POST, "/v1/me/mail", &json!({ "confirm": confirm, "address": address, "language": language })).await
    }
    /// Makes a key file. An older one stops working.
    pub async fn new_key_file(&self, current: &Secret, passphrase: Option<&str>) -> Result<String> {
        let st = self.st.lock().await;
        let k = Key::generate();
        let text = keyfile::write(st.me(), &k, &Utc::now().format("%Y-%m-%d").to_string(), passphrase)?;
        let c = vault::new_credential(st.me(), &st.account.key, CredentialKind::KeyFile, "", vault::Secret::HighEntropy(k.as_bytes()), None)?;
        self.set_credential(&st, current, c).await?;
        Ok(text)
    }
    /// Proves to the server who is here, if it asks with `confirm_needed`. Counts for some minutes.
    pub async fn confirm_again(&self, current: &Secret) -> Result<()> {
        let c = self.proof(current).await?;
        self.http.call(Method::POST, "/v1/me/confirm", &c).await
    }
    /// Proof of who is asking, for administrative actions that need it.
    pub async fn proof(&self, current: &Secret) -> Result<Value> {
        self.confirm(&*self.st.lock().await, current).await
    }

    pub async fn earlier_keys(&self) -> Result<Vec<EarlierKeys>> {
        self.http.get("/v1/me/retired").await
    }
    /// Opens messages from before a new start with a secret from that time.
    pub async fn open_earlier_keys(&self, k: &EarlierKeys, secret: &Secret) -> Result<()> {
        let st = &mut *self.st.lock().await;
        let me = st.me().clone();
        let mut tried = Err(Error::Invalid("no_such_method", "this account has no such way to sign in"));
        for m in k.methods.iter().filter(|m| m.kind == secret.kind()) {
            let u = secret.with(|s| vault::unlock(&me, s, &m.salt.0, &m.kdf))?;
            tried = self.http.call::<_, RetiredKeys>(Method::POST, &format!("/v1/me/retired/{}", escape(&k.id)), &json!({ "kind": m.kind, "auth_key": u.auth })).await.map(|r| (r, u));
            if tried.is_ok() {
                break;
            }
        }
        let (r, u) = tried?;
        let key = u.open_account_key(&me, &r.sealed_account_key)?;
        // Only somebody with the old account key could have made this, so it is really the old identity.
        let old = Account::restore(me.clone(), st.account.suite, key, &r.identity_key, &r.sealed_identity)?;
        for e in &r.vault {
            if let Ok(k) = vault::open_epoch_key(&old.key, e) {
                st.learn(e.channel, e.epoch, k, false);
            }
        }
        if let Some(p) = st.pins.get_mut(&me) && !p.replaced(&r.identity_key) {
            p.old.push(r.identity_key);
            p.since = p.since.max(Some(k.at));
        }
        for c in st.chans.keys().copied().collect::<Vec<_>>() {
            st.unroll(c);
            st.retry_locked(c);
        }
        self.save(st).await
    }

    /// `salt` is the value the passkey was asked to transform into `prf`.
    pub async fn add_passkey(&self, current: &Secret, credential_id: &str, salt: [u8; 32], prf: &[u8]) -> Result<()> {
        let st = self.st.lock().await;
        let c = vault::new_credential(st.me(), &st.account.key, CredentialKind::Passkey, credential_id, vault::Secret::HighEntropy(prf), Some(salt))?;
        self.set_credential(&st, current, c).await
    }
    pub async fn disable_totp(&self, current: &Secret) -> Result<()> {
        let st = self.st.lock().await;
        let c = self.confirm(&st, current).await?;
        self.http.call(Method::DELETE, "/v1/me/totp", &c).await
    }
    /// Lets the organisation recover this account. Only ever called after the person agreed.
    /// Agrees that the organisation may recover the account, or takes that back.
    pub async fn allow_org_recovery(&self, yes: bool) -> Result<()> {
        let st = self.st.lock().await;
        let sealed = if yes {
            let o = server_info(&st.base).await?.org_recovery.ok_or(Error::Invalid("no_org_recovery", "this server does not offer it"))?;
            Some(recovery::seal_for_org(st.account.suite, &o.public_key, st.me(), &st.account.key)?)
        } else {
            None
        };
        self.http.call(Method::PUT, "/v1/me/org-recovery", &json!({ "sealed": sealed })).await
    }
    pub async fn logout(&self) -> Result<()> {
        if self.moved.load(Ordering::Relaxed) { return Ok(()); }
        let r = self.http.call::<_, ()>(Method::POST, "/v1/logout", &Value::Null).await;
        // Forget the keys even without a connection.
        self.storage.clear().await.map_err(Error::Storage)?;
        r
    }
    pub async fn erase_account(&self, current: &Secret) -> Result<()> {
        let c = self.confirm(&*self.st.lock().await, current).await?;
        self.http.call::<_, ()>(Method::POST, "/v1/me/erase", &json!({ "confirm": c })).await?;
        self.storage.clear().await.map_err(Error::Storage)
    }
    pub async fn devices(&self) -> Result<Vec<DeviceInfo>> {
        self.http.get("/v1/devices").await
    }
    pub async fn rename_device(&self, d: DeviceId, name: &str) -> Result<()> {
        self.http.call(Method::PATCH, &format!("/v1/devices/{d}"), &json!({ "name": name })).await
    }
    /// Signs out a lost device and renews the keys of all channels, so that it can read nothing new.
    pub async fn remove_device(&self, d: DeviceId) -> Result<()> {
        self.http.call::<_, ()>(Method::DELETE, &format!("/v1/devices/{d}"), &Value::Null).await?;
        let st = &mut *self.st.lock().await;
        st.my_devices.retain(|x| *x != d);
        let all: Vec<_> = st.chans.keys().copied().collect();
        for c in all {
            self.tidy(st, c).await?;
        }
        self.save(st).await
    }

    // ---- People ----

    /// Gets keys for adding somebody and compares them with what is known about the person. Without
    /// a channel, the server hands them out only for people one has something to do with.
    pub(crate) async fn claim(&self, st: &mut State, u: &UserAddr, channel: Option<ChannelId>) -> Result<ClaimedKeys> {
        let mut k: ClaimedKeys = self.http.call(Method::POST, "/v1/keys/claim", &json!({ "user": u, "channel": channel })).await?;
        // One broken device must not keep the person out. It can join on its own later.
        k.devices.retain(|d| st.device.can_add(&d.key_package));
        if &k.user != u || (!k.devices.is_empty() && !st.pin(u, &k.identity_key)) {
            return Err(Error::IdentityChanged(u.to_string()));
        }
        Ok(k)
    }
    pub async fn person(&self, u: &UserAddr) -> Result<PersonView> {
        let st = &mut *self.st.lock().await;
        if st.pins.get(u).is_none_or(Pin::is_short) {
            // Prefer the key used in a common channel over what the server says.
            let seen = st.chans.keys().filter_map(|c| st.device.members(*c).ok()).flatten().find(|c| &c.user == u && verify_certificate(st.account.suite, c).is_ok());
            match seen {
                Some(c) => { st.pin(u, &c.identity_key); }
                None => { let _ = self.claim(st, u, None).await; }
            }
            self.save(st).await?;
        }
        Ok(person(st, u))
    }
    /// Both people compared the safety number and it was the same.
    pub async fn mark_verified(&self, u: &UserAddr, yes: bool) -> Result<()> {
        let st = &mut *self.st.lock().await;
        let Some(p) = st.pins.get(u) else { return Ok(()) };
        // On all devices, not only on this one.
        let c = Change::Verified { user: u.clone(), key: p.key.clone(), on: yes };
        self.change_prefs_in(st, c).await
    }
    /// Accepts the new key of somebody who had to set up their account again.
    pub async fn accept_new_identity(&self, u: &UserAddr) -> Result<()> {
        let st = &mut *self.st.lock().await;
        // In which channel does not matter, but the server wants to know that there is one.
        let common = st.chans.iter().find(|(_, c)| c.info.as_ref().is_some_and(|i| i.level.is_e2ee() && i.role_of(u).is_some())).map(|(id, _)| *id);
        self.accept(st, u, common).await?;
        let r = self.let_back(st, u).await;
        self.save(st).await?;
        r
    }
    pub(crate) async fn accept(&self, st: &mut State, u: &UserAddr, channel: Option<ChannelId>) -> Result<ClaimedKeys> {
        if u == st.me() {
            return Err(Error::Invalid("own_identity", "your own key never changes"));
        }
        let old = st.pins.remove(u);
        let mut r = self.claim(st, u, channel).await;
        // The clock of this device may be behind the server's.
        let news = st.chans.values().flat_map(|c| c.items.values()).filter(|i| i.event.kind == EventKind::Membership && i.event.payload.get("user").and_then(|x| x.as_str()) == Some(&u.to_string())).map(|i| i.event.at).max();
        let since = Some(Utc::now()).max(news);
        match (st.pins.get_mut(u), old) {
            (None, Some(o)) => { st.pins.insert(u.clone(), o); }
            (Some(p), Some(o)) if o.is(&p.key) => *p = Pin { since, key: p.key.clone(), ..o },
            // Whoever stole a device has the key from before. It must not count again.
            (Some(p), Some(o)) if o.replaced(&p.key) => {
                *p = o;
                r = Err(Error::Invalid("returned_key", "this key was replaced before and does not count any more"));
            }
            (Some(p), o) => {
                // Settings of all devices of this person follow, see `promise`.
                p.old = o.into_iter().flat_map(|o| [o.old, vec![o.key]].concat()).collect();
                p.since = since;
            }
            (None, None) => {}
        }
        for c in st.chans.keys().copied().collect::<Vec<_>>() {
            st.retry_locked(c);
        }
        r
    }
    /// Somebody with new keys was recognised once. That counts everywhere: their old devices leave all
    /// common conversations, and the new ones take their place.
    pub(crate) async fn let_back(&self, st: &mut State, u: &UserAddr) -> Result<()> {
        let common: Vec<_> = st.chans.iter().filter(|(_, c)| c.info.as_ref().is_some_and(|i| i.level.is_e2ee() && i.role_of(u).is_some())).map(|(id, _)| *id).collect();
        for c in common {
            // What fails now is done with the next news of the conversation.
            if let Err(e @ Error::Offline(_)) = self.tidy(st, c).await { return Err(e); }
        }
        Ok(())
    }
    /// The picture next to a name, with its type.
    pub async fn picture(&self, u: &UserAddr, a: &Avatar) -> Result<(&'static str, Vec<u8>)> {
        match a {
            Avatar::Drawn(seed) => Ok(("image/svg+xml", crate::avatar::draw(seed).into_bytes())),
            Avatar::Image(hash) => {
                let b = self.http.bytes(&format!("/v1/avatars/{}/{hash}", escape(&u.to_string())), 128 * 1024).await?;
                Ok((kind(&b), b))
            }
        }
    }
    /// The logo of the organisation, see [`ServerInfo::logo`].
    pub async fn logo(&self, hash: &str) -> Result<(&'static str, Vec<u8>)> { logo(&self.http.base, hash).await }
    pub async fn set_avatar(&self, a: SetAvatar) -> Result<()> {
        self.http.call::<_, ()>(Method::PUT, "/v1/me/avatar", &a).await?;
        // The own picture changes at once, in the channels with the next news.
        let v: Value = self.http.get("/v1/me").await?;
        if let Ok(u) = serde_json::from_value(v["user"].clone()) { self.st.lock().await.user = u; }
        Ok(())
    }
    pub async fn find_people(&self, q: &str) -> Result<Vec<UserInfo>> {
        self.http.get(&format!("/v1/users?q={}", escape(q))).await
    }
}

/// Key for encrypting a file on this device, in the form keychains store it.
pub fn new_storage_key() -> (Key, String) {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let k = Key::generate();
    let s = STANDARD.encode(k.as_bytes());
    (k, s)
}
pub fn parse_storage_key(s: &str) -> Option<Key> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    Key::from_slice(&STANDARD.decode(s.trim()).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn password_rules() {
        assert!(check_password("korrekt pferd batterie", "anna").is_ok());
        assert!(check_password("kurz", "anna").is_err());
        assert!(check_password("aaaaaaaaaaaaaaaa", "anna").is_err());
        assert!(check_password("anna1234567890", "anna").is_err());
    }
}
