//! Where the platforms differ: storage, settings, files, the address of the server.

use relay_client::{Result, Storage};
use relay_proto::ChannelId;
use std::sync::Arc;

pub const WEB: bool = cfg!(target_arch = "wasm32");
pub const PHONE: bool = cfg!(any(target_os = "android", target_os = "ios"));
/// Whether the app can keep others from taking pictures of it.
pub const SHOTS: bool = cfg!(any(target_os = "android", all(feature = "desktop", any(windows, target_os = "macos"))));

/// `shots`: no screenshots. `cover`: nothing to see in the list of open apps, where the system makes its own picture.
pub fn protect(shots: bool, cover: bool) {
    #[cfg(target_os = "android")]
    dioxus::mobile::wry::prelude::dispatch(move |env, activity, _| relay_android::protect(env, activity, shots, cover));
    #[cfg(all(feature = "desktop", any(windows, target_os = "macos")))]
    dioxus::desktop::window().set_content_protection(shots);
    let _ = (shots, cover);
}

static WIFI: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(cfg!(feature = "desktop"));
/// Whether loading costs nothing. Until it is known, it does.
pub fn wifi() -> bool { WIFI.load(std::sync::atomic::Ordering::Relaxed) }
pub async fn learn_wifi() {
    #[cfg(target_arch = "wasm32")]
    WIFI.store(crate::dom::relay_wifi(), std::sync::atomic::Ordering::Relaxed);
    #[cfg(all(not(target_arch = "wasm32"), not(feature = "desktop")))]
    WIFI.store(crate::dom::relay_wifi().await, std::sync::atomic::Ordering::Relaxed);
}

/// The look to use for what the person chose: `auto`, `light` or `dark`.
pub fn look(chosen: String) -> String {
    #[cfg(target_os = "android")]
    {
        // Elsewhere the page follows the system by itself.
        let dark = chosen == "dark" || chosen == "auto" && relay_android::dark();
        dioxus::mobile::wry::prelude::dispatch(move |env, activity, _| relay_android::bars(env, activity, dark));
        return if dark { "dark" } else { "light" }.into();
    }
    #[cfg(not(target_os = "android"))]
    chosen
}

/// A small version of a picture: a square `face`, or a `logo` with its own shape. `None` if it is
/// no picture.
pub async fn shrink(data: &[u8], what: &str) -> Option<Vec<u8>> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    if data.len() > 30_000_000 { return None }
    let small = crate::dom::relay_shrink(&STANDARD.encode(data), what).await;
    #[cfg(target_arch = "wasm32")]
    let small = small.as_string();
    STANDARD.decode(small?).ok().filter(|b| !b.is_empty())
}

/// What became of a file for the person.
#[derive(Clone, Debug, PartialEq)]
pub enum Saved {
    Done,
    /// In a place the person did not choose.
    #[cfg_attr(any(target_arch = "wasm32", feature = "desktop"), allow(dead_code))]
    At(String),
    #[cfg_attr(any(target_arch = "wasm32", not(feature = "desktop")), allow(dead_code))]
    Cancelled,
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::*;
    use crate::dom::*;
    use wasm_bindgen::prelude::Closure;

    pub async fn storage() -> Result<Arc<dyn Storage>> { Ok(Arc::new(relay_client::web::WebStorage)) }
    pub fn setting(key: &str) -> Option<String> { relay_get(key) }
    pub fn set_setting(key: &str, value: &str) { relay_set(key, value); }
    pub fn language() -> String { relay_languages().split(',').next().unwrap_or("en").to_owned() }
    pub fn invite() -> String { relay_invite() }
    pub fn server() -> Option<String> { Some(relay_origin()) }
    pub fn device_name() -> String { crate::texts::t(super::kind_of(&relay_agent())) }
    pub fn media(bytes: &[u8], mime: &str) -> String { relay_url(bytes, mime) }
    pub fn free(url: &str) { relay_free(url); }
    /// A PDF that a worker without any keys has opened.
    #[derive(Clone, PartialEq)]
    pub struct Pdf { id: f64, pub ratios: Vec<f32> }
    pub async fn pdf_open(bytes: Vec<u8>) -> Option<Pdf> {
        let all = js_sys::Float64Array::from(relay_pdf_open(bytes.as_slice().into()).await.ok()?).to_vec();
        let (id, ratios) = all.split_first()?;
        Some(Pdf { id: *id, ratios: ratios.iter().map(|r| *r as f32).collect() })
    }
    pub async fn pdf_page(p: &Pdf, page: usize, width: u32) -> Option<String> { relay_pdf_page(p.id, page as u32, width).await.ok()?.as_string() }
    pub async fn pdf_text(p: &Pdf, page: usize) -> Option<String> { relay_pdf_text(p.id, page as u32).await.ok()?.as_string() }
    pub fn pdf_close(p: &Pdf) { relay_pdf_close(p.id); }
    pub async fn save(name: &str, bytes: Vec<u8>) -> Result<Saved> { relay_save_file(&bytes, name); Ok(Saved::Done) }
    pub fn may_notify() -> bool { relay_notice_state() == "granted" }
    /// `default` (not asked yet), `granted`, `denied`, or empty where there are no notices.
    pub fn notice_state() -> String { relay_notice_state() }
    pub async fn ask_notices() { relay_notice_ask().await; }
    pub fn notice(title: &str, body: &str, channel: ChannelId) { relay_notice(title, body, &channel.to_string()); }
    /// Here the page itself reports the click.
    pub async fn notice_clicked() -> ChannelId { std::future::pending().await }
    pub fn can_remember_password() -> bool { relay_can_remember() }
    /// The browser fills the field itself.
    pub async fn password(_: &str, _: &str) -> Option<String> { None }
    pub async fn remember_password(_: &str, user: &str, password: Option<&str>) { if let Some(p) = password { relay_remember(user, p).await; } }
    pub async fn sleep(ms: u32) {
        let p = js_sys::Promise::new(&mut |ok, _| {
            use wasm_bindgen::JsCast;
            if let Ok(f) = js_sys::Reflect::get(&js_sys::global(), &"setTimeout".into()).map(js_sys::Function::from) {
                let _ = f.call2(&js_sys::global().unchecked_into(), &ok, &ms.into());
            }
        });
        let _ = wasm_bindgen_futures::JsFuture::from(p).await;
    }
    pub async fn lock(steal: bool, lost: impl FnMut() + 'static) -> bool {
        let lost = Closure::new(lost);
        let ok = relay_lock(steal, &lost).await.is_truthy();
        lost.forget();
        ok
    }
    pub fn restart() { relay_reload(); }
    /// Pages of a browser have no folder.
    pub fn place() -> String { String::new() }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::*;
    use base64::Engine;
    use relay_client::{Error, client, storage::FileStorage};
    use std::{collections::BTreeMap, path::PathBuf, sync::Mutex};

    fn bad(e: impl std::fmt::Display) -> Error { Error::Storage(e.to_string()) }

    /// A folder only this user (on phones: only this app) can read.
    pub fn folder() -> Option<PathBuf> {
        #[cfg(target_os = "android")]
        return relay_android::files_dir().ok();
        #[cfg(not(target_os = "android"))]
        Some(std::env::var_os("RELAY_DATA").map(PathBuf::from).or_else(dirs::data_local_dir)?.join("Relay"))
    }
    /// The key of the state file lives in the keychain of the operating system, so a copied file or
    /// backup is useless without the unlocked computer.
    #[cfg(not(target_os = "android"))]
    fn key() -> Result<relay_crypto::Key> {
        let names = own_place().unwrap_or_else(|| vec!["state".into()]);
        #[cfg(target_os = "linux")]
        first_keyring()?;
        let mut found = Vec::new();
        for n in &names {
            match keyring::Entry::new("Relay", n).map_err(bad)?.get_password() {
                Ok(s) => found.extend(client::parse_storage_key(&s)),
                Err(keyring::Error::NoEntry) => {}
                Err(e) => return Err(bad(e)),
            }
        }
        let sealed = match std::fs::read(state_file()?) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(bad(e)),
        };
        if let Some(k) = fitting(found, sealed.as_deref()) { return Ok(k) }
        // A new key could not open what is there.
        if sealed.is_some() { return Err(Error::Invalid("wrong_key", "no key in the keychain opens the data of this folder")) }
        let (k, text) = client::new_storage_key();
        keyring::Entry::new("Relay", &names[0]).and_then(|e| e.set_password(&text)).map_err(bad)?;
        Ok(k)
    }
    /// The one that opens the data, or any if there is no data yet.
    #[cfg(not(target_os = "android"))]
    pub(super) fn fitting(keys: Vec<relay_crypto::Key>, sealed: Option<&[u8]>) -> Option<relay_crypto::Key> {
        keys.into_iter().find(|k| sealed.is_none_or(|b| FileStorage::fits(k, b)))
    }
    /// Tests and parallel installations have a folder and keychain entries of their own. These are the
    /// names the entries may have: first the one for new entries.
    #[cfg(not(target_os = "android"))]
    fn own_place() -> Option<Vec<String>> {
        let given = std::env::var("RELAY_DATA").ok()?;
        let _ = std::fs::create_dir_all(&given);
        let real = std::fs::canonicalize(&given).map_or_else(|_| given.clone(), |p| p.to_string_lossy().trim_start_matches(r"\\?\").to_owned());
        Some(spellings(given, real))
    }
    /// One folder can be written in several ways (`C:\x`, `c:/x`, `.\x`), but it has only one real path.
    /// Older versions took what was written.
    #[cfg(not(target_os = "android"))]
    pub(super) fn spellings(given: String, real: String) -> Vec<String> {
        let mut all = vec![real.clone()];
        for n in [given, real.replace('\\', "/")] { if !all.contains(&n) { all.push(n) } }
        all
    }
    fn state_file() -> Result<PathBuf> { Ok(folder().ok_or_else(|| bad("no folder for data"))?.join("state")) }
    /// Where the data is, for people.
    pub fn place() -> String { folder().map(|f| f.display().to_string()).unwrap_or_default() }
    /// Some systems have a keyring program but no keyring yet, for example Ubuntu in WSL or after an
    /// automatic sign-in. `keyring` fails then, even when it only reads. The system asks for a password for the new one.
    #[cfg(target_os = "linux")]
    fn first_keyring() -> Result<()> {
        use dbus_secret_service::{EncryptionType, Error, SecretService};
        let s = SecretService::connect(EncryptionType::Dh).map_err(bad)?;
        if let Err(Error::NoResult) = s.get_default_collection() {
            s.create_collection("Default keyring", "default").map_err(bad)?;
        }
        Ok(())
    }
    /// Android: wrapped by a key that never leaves the Android Keystore.
    #[cfg(target_os = "android")]
    fn key() -> Result<relay_crypto::Key> {
        let file = folder().ok_or_else(|| bad("no folder"))?;
        std::fs::create_dir_all(&file).map_err(bad)?;
        let file = file.join("key");
        if let Ok(sealed) = std::fs::read(&file) {
            let text = relay_android::open(&sealed).map_err(bad)?;
            return String::from_utf8(text).ok().and_then(|s| client::parse_storage_key(&s)).ok_or_else(|| bad("the key is damaged"));
        }
        let (k, text) = client::new_storage_key();
        std::fs::write(&file, relay_android::seal(text.as_bytes()).map_err(bad)?).map_err(bad)?;
        Ok(k)
    }
    pub async fn storage() -> Result<Arc<dyn Storage>> {
        let key = tokio::task::spawn_blocking(key).await.map_err(bad)??;
        Ok(Arc::new(FileStorage { path: state_file()?, key }))
    }

    pub fn can_remember_password() -> bool { true }
    /// The password, if the person wanted this device to keep it.
    pub async fn password(server: &str, user: &str) -> Option<String> {
        let (server, user) = (server.to_owned(), user.to_owned());
        tokio::task::spawn_blocking(move || kept(&server, &user)).await.ok()?
    }
    /// Keeps it in the keychain of the operating system, or forgets it.
    pub async fn remember_password(server: &str, user: &str, password: Option<&str>) {
        let (server, user, password) = (server.to_owned(), user.to_owned(), password.map(str::to_owned));
        // Without it, the person types the password next time.
        let _ = tokio::task::spawn_blocking(move || keep(&server, &user, password.as_deref())).await;
    }
    #[cfg(not(target_os = "android"))]
    fn entries(server: &str, user: &str) -> Result<Vec<keyring::Entry>> {
        let places = own_place().map_or_else(|| vec![String::new()], |p| p.iter().map(|n| format!(" in {n}")).collect());
        places.iter().map(|p| keyring::Entry::new("Relay", &format!("password of {user} at {server}{p}")).map_err(bad)).collect()
    }
    #[cfg(not(target_os = "android"))]
    fn kept(server: &str, user: &str) -> Option<String> { entries(server, user).ok()?.iter().find_map(|e| e.get_password().ok()) }
    #[cfg(not(target_os = "android"))]
    fn keep(server: &str, user: &str, password: Option<&str>) -> Result<()> {
        let all = entries(server, user)?;
        // Forgetting means everywhere.
        for e in all.iter().skip(usize::from(password.is_some())) { let _ = e.delete_credential(); }
        if let Some(p) = password { all[0].set_password(p).map_err(bad)?; }
        Ok(())
    }
    #[cfg(target_os = "android")]
    fn kept(server: &str, user: &str) -> Option<String> {
        let text = relay_android::open(&std::fs::read(folder()?.join("password")).ok()?).ok()?;
        let [s, u, p]: [String; 3] = serde_json::from_slice(&text).ok()?;
        (s == server && u == user).then_some(p)
    }
    #[cfg(target_os = "android")]
    fn keep(server: &str, user: &str, password: Option<&str>) -> Result<()> {
        let file = folder().ok_or_else(|| bad("no folder"))?.join("password");
        let Some(p) = password else { return std::fs::remove_file(file).map_err(bad) };
        let text = serde_json::to_vec(&[server, user, p]).map_err(bad)?;
        std::fs::write(file, relay_android::seal(&text).map_err(bad)?).map_err(bad)
    }

    /// The conversation of the notice somebody clicked on.
    static CLICKED: Mutex<Option<ChannelId>> = Mutex::new(None);
    static CLICK: tokio::sync::Notify = tokio::sync::Notify::const_new();
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    fn clicked(c: ChannelId) {
        *CLICKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(c);
        CLICK.notify_one();
    }
    pub async fn notice_clicked() -> ChannelId {
        loop {
            CLICK.notified().await;
            if let Some(c) = CLICKED.lock().unwrap_or_else(|e| e.into_inner()).take() { return c }
        }
    }
    pub fn may_notify() -> bool { cfg!(feature = "desktop") }
    pub fn notice_state() -> String { if may_notify() { "granted".into() } else { String::new() } }
    pub async fn ask_notices() {}
    #[cfg(feature = "desktop")]
    pub fn notice(title: &str, body: &str, channel: ChannelId) {
        let (title, body) = (title.to_owned(), body.to_owned());
        // Showing waits for other programs, on Linux even until the notice is gone.
        std::thread::spawn(move || if let Err(e) = show(&title, &body, channel) { eprintln!("no notice: {e}") });
    }
    #[cfg(not(feature = "desktop"))]
    pub fn notice(_: &str, _: &str, _: ChannelId) {}
    #[cfg(all(feature = "desktop", windows))]
    fn show(title: &str, body: &str, channel: ChannelId) -> std::result::Result<(), String> {
        const APP: &str = "org.relaychat.app";
        // Windows shows notices only of programs it knows by name.
        windows_registry::CURRENT_USER.create(format!("Software\\Classes\\AppUserModelId\\{APP}")).and_then(|k| k.set_string("DisplayName", "Relay")).map_err(|e| e.to_string())?;
        tauri_winrt_notification::Toast::new(APP).title(title).text1(body).on_activated(move |_| { clicked(channel); Ok(()) }).show().map_err(|e| e.to_string())
    }
    #[cfg(all(feature = "desktop", not(windows)))]
    fn show(title: &str, body: &str, channel: ChannelId) -> std::result::Result<(), String> {
        let mut n = notify_rust::Notification::new();
        n.appname("Relay").summary(title).body(body);
        #[cfg(target_os = "macos")]
        {
            // Can be set only once; later calls change nothing.
            let _ = notify_rust::set_application("org.relaychat.app");
            let _ = channel;
            n.show().map(drop).map_err(|e| e.to_string())
        }
        #[cfg(not(target_os = "macos"))]
        {
            n.icon("relay").action("default", "Relay");
            n.show().map_err(|e| e.to_string())?.wait_for_action(|a| if a == "default" { clicked(channel) });
            Ok(())
        }
    }

    static SETTINGS: Mutex<Option<BTreeMap<String, String>>> = Mutex::new(None);
    fn settings<T>(f: impl FnOnce(&mut BTreeMap<String, String>) -> T) -> T {
        let mut s = SETTINGS.lock().unwrap_or_else(|e| e.into_inner());
        f(s.get_or_insert_with(|| {
            folder().and_then(|d| std::fs::read(d.join("settings.json")).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
        }))
    }
    pub fn setting(key: &str) -> Option<String> { settings(|s| s.get(key).cloned()) }
    pub fn set_setting(key: &str, value: &str) {
        settings(|s| {
            s.insert(key.into(), value.into());
            if let (Some(d), Ok(b)) = (folder(), serde_json::to_vec(s)) {
                // Nothing secret and nothing important: starting with the defaults next time is no harm.
                let _ = std::fs::create_dir_all(&d).and_then(|()| std::fs::write(d.join("settings.json"), b));
            }
        });
    }
    pub fn language() -> String {
        #[cfg(target_os = "android")]
        return relay_android::language().unwrap_or_default();
        #[cfg(not(target_os = "android"))]
        super::system_language()
    }
    pub fn invite() -> String { String::new() }
    pub fn server() -> Option<String> { None }
    pub fn device_name() -> String { crate::texts::t(if PHONE { "device.phone" } else { "device.computer" }) }
    pub fn media(bytes: &[u8], mime: &str) -> String {
        format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
    }
    pub fn free(_: &str) {}
    #[derive(Clone)]
    pub struct Pdf { file: Arc<relay_pdf::Document>, pub ratios: Vec<f32> }
    impl PartialEq for Pdf { fn eq(&self, o: &Self) -> bool { Arc::ptr_eq(&self.file, &o.file) } }
    /// On a thread of its own: neither a crash nor a file that never ends stops the app.
    async fn aside<T: Send + 'static>(f: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
        tokio::time::timeout(std::time::Duration::from_secs(30), tokio::task::spawn_blocking(f)).await.ok()?.ok()?
    }
    pub async fn pdf_open(bytes: Vec<u8>) -> Option<Pdf> {
        aside(|| {
            let file = relay_pdf::Document::open(bytes)?;
            Some(Pdf { ratios: (0..file.pages()).map(|i| file.ratio(i)).collect(), file: Arc::new(file) })
        }).await
    }
    pub async fn pdf_page(p: &Pdf, page: usize, width: u32) -> Option<String> {
        let f = p.file.clone();
        aside(move || f.png(page, width)).await.map(|b| media(&b, "image/png"))
    }
    pub async fn pdf_text(p: &Pdf, page: usize) -> Option<String> {
        let f = p.file.clone();
        aside(move || Some(f.text(page))).await
    }
    pub fn pdf_close(_: &Pdf) {}
    pub async fn save(name: &str, bytes: Vec<u8>) -> Result<Saved> {
        let name = super::file_name(name);
        #[cfg(feature = "desktop")]
        {
            let Some(f) = rfd::AsyncFileDialog::new().set_file_name(&name).save_file().await else { return Ok(Saved::Cancelled) };
            f.write(&bytes).await.map_err(bad)?;
            Ok(Saved::Done)
        }
        #[cfg(not(feature = "desktop"))]
        {
            #[cfg(target_os = "android")]
            let dir = Some(PathBuf::from("/storage/emulated/0/Download/Relay"));
            #[cfg(not(target_os = "android"))]
            let dir = dirs::document_dir();
            let dir = dir.ok_or_else(|| bad("no folder for files"))?;
            tokio::fs::create_dir_all(&dir).await.map_err(bad)?;
            let mut path = dir.join(&name);
            // Never write over something that is already there.
            for i in 2.. {
                if !path.exists() { break }
                path = dir.join(format!("{i} {name}"));
            }
            tokio::fs::write(&path, bytes).await.map_err(bad)?;
            Ok(Saved::At(path.display().to_string()))
        }
    }
    pub async fn sleep(ms: u32) { tokio::time::sleep(std::time::Duration::from_millis(ms.into())).await; }
    /// One running app per data folder: two would overwrite each other's encryption state.
    pub async fn lock(_: bool, _: impl FnMut() + 'static) -> bool {
        static LOCK: Mutex<Option<std::fs::File>> = Mutex::new(None);
        let mut held = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // After a failed start the app tries again, and must not take itself for a second one.
        if held.is_some() { return true }
        let Some(d) = folder() else { return true };
        let open = std::fs::create_dir_all(&d).and_then(|()| std::fs::File::options().create(true).write(true).truncate(false).open(d.join("lock")));
        let Ok(f) = open else { return true };
        // Some network folders cannot lock at all. That is no sign of a second app.
        let ok = !matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock));
        if ok { *held = Some(f); }
        ok
    }
    pub fn restart() {}
}
pub use imp::*;

/// The type of a chosen file. Outside browsers Dioxus takes nearly everything for a web page, so
/// there the ending of the name decides.
pub fn mime(f: &dioxus::html::FileData) -> String {
    let given = f.content_type().filter(|t| !t.is_empty());
    let t = if WEB { given } else { mime_of(&f.name()).map(Into::into) };
    t.unwrap_or_else(|| "application/octet-stream".into())
}
fn mime_of(name: &str) -> Option<&'static str> {
    Some(match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "png" => "image/png", "jpg" | "jpeg" => "image/jpeg", "gif" => "image/gif", "webp" => "image/webp", "avif" => "image/avif",
        "mp4" | "m4v" => "video/mp4", "webm" => "video/webm", "mp3" => "audio/mpeg", "m4a" => "audio/mp4", "ogg" | "oga" | "opus" => "audio/ogg", "wav" => "audio/wav",
        "pdf" => "application/pdf", "txt" => "text/plain", "csv" => "text/csv", "zip" => "application/zip",
        _ => return None,
    })
}

/// The server sees the name of a device, so it does not tell which browser and system somebody
/// uses. Whoever has several devices of a kind gives them names of their own.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn kind_of(ua: &str) -> &'static str {
    let has = |w: &str| ua.contains(w);
    if has("iPad") || has("Tablet") || has("Android") && !has("Mobile") { "device.tablet" } else if has("Mobile") || has("iPhone") || has("Android") { "device.phone" } else { "device.computer" }
}
/// A name somebody else chose must not lead out of the folder or hide its real ending.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn file_name(n: &str) -> String {
    let s: String = n.chars().filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).take(150).collect();
    let s = s.trim_matches(['.', ' ']);
    if s.is_empty() { "file".into() } else { s.into() }
}
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn system_language() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty())).or_else(sys_locale::get_locale).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_names_stay_in_their_folder() {
        assert_eq!(file_name("../../etc/passwd"), "etcpasswd");
        assert_eq!(file_name("C:\\x\\y.txt"), "Cxy.txt");
        assert_eq!(file_name("bild\u{202e}gpj.exe"), "bildgpj.exe");
        assert_eq!(file_name(" .. "), "file");
    }
    #[test]
    fn types_of_files() {
        assert_eq!(mime_of("Bild.PNG"), Some("image/png"));
        assert_eq!(mime_of("seite.html"), None);
        assert_eq!(mime_of("png"), None);
    }
    #[test]
    fn kinds_of_devices() {
        for (agent, kind) in [("Windows NT 10.0) Chrome/140 Safari/537 Edg/140", "computer"), ("iPhone) Version/26 Safari/605", "phone"), ("Linux; Android 16; Pixel 7) Chrome/140 Mobile", "phone"), ("Linux; Android 16; SM-X) Chrome/140", "tablet"), ("iPad) Version/26", "tablet")] {
            assert_eq!(kind_of(agent), format!("device.{kind}"));
        }
    }
    #[tokio::test]
    async fn state_survives_only_with_the_key() {
        use relay_client::{client, storage::FileStorage};
        let dir = std::env::temp_dir().join(format!("relay-app-{}", uuid::Uuid::now_v7()));
        let (key, text) = client::new_storage_key();
        let s = FileStorage { path: dir.join("state"), key };
        s.save(b"geheim").await.unwrap();
        assert!(!std::fs::read(dir.join("state")).unwrap().windows(6).any(|w| w == b"geheim"));
        let again = FileStorage { path: dir.join("state"), key: client::parse_storage_key(&text).unwrap() };
        assert_eq!(again.load().await.unwrap().unwrap(), b"geheim");
        assert!(FileStorage { path: dir.join("state"), key: client::new_storage_key().0 }.load().await.is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// However the folder is written, the key that belongs to the data is found.
    #[cfg(not(target_os = "android"))]
    #[test]
    fn one_folder_one_key() {
        use imp::{fitting, spellings};
        let s = |a: &str, b: &str| spellings(a.into(), b.into());
        assert_eq!(s("C:/a/b", r"C:\a\b"), [r"C:\a\b", "C:/a/b"]);
        assert_eq!(s(r"C:\a\b", r"C:\a\b"), [r"C:\a\b", "C:/a/b"]);
        assert_eq!(s("c:/A/b", r"C:\a\b"), [r"C:\a\b", "c:/A/b", "C:/a/b"]);
        assert_eq!(s("/home/u/x", "/home/u/x"), ["/home/u/x"]);
        let keys = || [1, 2, 3].map(|n| relay_crypto::Key::from_slice(&[n; 32]).unwrap()).into_iter().collect::<Vec<_>>();
        let sealed = |n: u8| relay_crypto::primitives::seal(&relay_crypto::Key::from_slice(&[n; 32]).unwrap(), &[b"client state"], b"geheim");
        let found = |b: Option<&[u8]>| fitting(keys(), b).map(|k| k.as_bytes()[0]);
        assert_eq!((found(Some(&sealed(2))), found(Some(&sealed(9))), found(None)), (Some(2), None, Some(1)));
    }
}
