//! Where the platforms differ: storage, settings, files, the address of the server.

use relay_client::{Result, Storage};
use std::sync::Arc;

pub const WEB: bool = cfg!(target_arch = "wasm32");
pub const PHONE: bool = cfg!(any(target_os = "android", target_os = "ios"));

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
    pub fn device_name() -> String { super::browser_name(&relay_agent()) }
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
    pub async fn save(name: &str, bytes: Vec<u8>) -> Result<Option<String>> { relay_save_file(&bytes, name); Ok(None) }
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
        // Tests and parallel installations get their own entry.
        let name = std::env::var("RELAY_DATA").unwrap_or_else(|_| "state".into());
        let e = keyring::Entry::new("Relay", &name).map_err(bad)?;
        match e.get_password() {
            Ok(s) => client::parse_storage_key(&s).ok_or_else(|| bad("the key in the keychain is damaged")),
            Err(keyring::Error::NoEntry) => {
                let (k, text) = client::new_storage_key();
                e.set_password(&text).map_err(bad)?;
                Ok(k)
            }
            Err(e) => Err(bad(e)),
        }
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
        let path = folder().ok_or_else(|| bad("no folder for data"))?.join("state");
        Ok(Arc::new(FileStorage { path, key }))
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
                // Language and colours only: starting with the defaults next time is no harm.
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
    pub fn device_name() -> String {
        let os = match std::env::consts::OS { "windows" => "Windows", "macos" => "macOS", "linux" => "Linux", "android" => "Android", "ios" => "iOS", o => o };
        format!("Relay ({os})")
    }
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
    /// Returns where the file went, if the person did not choose that.
    pub async fn save(name: &str, bytes: Vec<u8>) -> Result<Option<String>> {
        let name = super::file_name(name);
        #[cfg(feature = "desktop")]
        {
            if let Some(f) = rfd::AsyncFileDialog::new().set_file_name(&name).save_file().await {
                f.write(&bytes).await.map_err(bad)?;
            }
            Ok(None)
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
            Ok(Some(path.display().to_string()))
        }
    }
    pub async fn sleep(ms: u32) { tokio::time::sleep(std::time::Duration::from_millis(ms.into())).await; }
    /// One running app per data folder: two would overwrite each other's encryption state.
    pub async fn lock(_: bool, _: impl FnMut() + 'static) -> bool {
        static LOCK: Mutex<Option<std::fs::File>> = Mutex::new(None);
        let Some(d) = folder() else { return true };
        let open = std::fs::create_dir_all(&d).and_then(|()| std::fs::File::options().create(true).write(true).truncate(false).open(d.join("lock")));
        let Ok(f) = open else { return true };
        // Some network folders cannot lock at all. That is no sign of a second app.
        let ok = !matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock));
        if ok { *LOCK.lock().unwrap_or_else(|e| e.into_inner()) = Some(f); }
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

/// A name people recognise in the list of their devices.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn browser_name(ua: &str) -> String {
    let first = |v: &[(&str, &'static str)]| v.iter().find(|(k, _)| ua.contains(k)).map(|(_, n)| *n);
    let b = first(&[("Edg/", "Edge"), ("Firefox/", "Firefox"), ("Chrome/", "Chrome"), ("Safari/", "Safari")]).unwrap_or("Browser");
    match first(&[("Android", "Android"), ("iPhone", "iOS"), ("iPad", "iOS"), ("Windows", "Windows"), ("Mac OS", "macOS"), ("Linux", "Linux")]) {
        Some(s) => format!("{b} ({s})"),
        None => b.into(),
    }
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
    fn browsers() {
        assert_eq!(browser_name("Mozilla/5.0 (Windows NT 10.0) Chrome/140 Safari/537 Edg/140"), "Edge (Windows)");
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
}
