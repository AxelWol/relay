//! Calls into the web page, see `dom.js`. Values that come from people are always passed as
//! values or as JSON, never pasted into code.

#[cfg(target_arch = "wasm32")]
mod js {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(module = "/src/dom.js")]
    extern "C" {
        pub fn relay_show(id: &str);
        pub fn relay_closed();
        pub fn relay_focus(id: &str);
        pub fn relay_fill(id: &str, old: &str, value: &str);
        pub fn relay_to(id: &str);
        pub fn relay_head(id: &str);
        pub fn relay_lost();
        pub fn relay_end(id: &str);
        pub fn relay_begin(id: &str, mark: &str);
        pub fn relay_keep(id: &str);
        pub fn relay_look(lang: &str, theme: &str);
        pub fn relay_brand(light: &str, dark: &str, icon: &str);
        pub fn relay_title(text: &str);
        pub fn relay_copy(text: &str);
        pub fn relay_print();
        pub fn relay_keys();
        pub fn relay_watch();
        pub fn relay_use();
        pub fn relay_cover(on: &str);
    }
    #[wasm_bindgen(module = "/src/dom.js")]
    extern "C" {
        pub fn relay_get(key: &str) -> Option<String>;
        pub fn relay_set(key: &str, value: &str);
        pub fn relay_languages() -> String;
        pub fn relay_agent() -> String;
        pub fn relay_origin() -> String;
        pub fn relay_reload();
        pub fn relay_notice_state() -> String;
        pub async fn relay_notice_ask() -> JsValue;
        pub fn relay_notice(title: &str, body: &str, channel: &str);
        pub fn relay_can_remember() -> bool;
        pub async fn relay_remember(id: &str, password: &str);
        pub fn relay_invite() -> String;
        pub fn relay_url(bytes: &[u8], mime: &str) -> String;
        pub fn relay_free(url: &str);
        pub fn relay_save_file(bytes: &[u8], name: &str);
        pub async fn relay_shrink(data: &str, what: &str) -> JsValue;
        pub async fn relay_lock(steal: bool, lost: &Closure<dyn FnMut()>) -> JsValue;
    }
}
#[cfg(target_arch = "wasm32")]
mod media {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(module = "/src/media.js")]
    extern "C" {
        pub fn relay_wifi() -> bool;
        pub fn relay_viewer_open(id: &str);
        pub fn relay_viewer_do(id: &str, what: &str);
        pub fn relay_viewer_go(id: &str, index: &str);
        pub fn relay_viewer_closed(id: &str);
        #[wasm_bindgen(catch)]
        pub async fn relay_pdf_open(bytes: js_sys::Uint8Array) -> Result<JsValue, JsValue>;
        #[wasm_bindgen(catch)]
        pub async fn relay_pdf_page(id: f64, page: u32, width: u32) -> Result<JsValue, JsValue>;
        #[wasm_bindgen(catch)]
        pub async fn relay_pdf_text(id: f64, page: u32) -> Result<JsValue, JsValue>;
        pub fn relay_pdf_close(id: f64);
    }
}
#[cfg(target_arch = "wasm32")]
mod write {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(module = "/src/write.js")]
    extern "C" {
        pub fn relay_write(id: &str, what: &str, text: &str);
        pub fn relay_complete(id: &str, value: &str);
        pub fn relay_write_keys();
    }
}
#[cfg(target_arch = "wasm32")]
mod menu {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(module = "/src/menu.js")]
    extern "C" {
        pub fn relay_menu_open(id: &str, button: &str);
        pub fn relay_menu_page(id: &str);
        pub fn relay_menu_closed();
        pub fn relay_menu_back();
    }
}
#[cfg(target_arch = "wasm32")]
pub use {js::*, media::*, menu::*, write::*};

/// The text of a call. What comes from people stays JSON.
#[cfg(not(target_arch = "wasm32"))]
fn call(name: &str, args: &[&str]) -> String {
    // `<` cannot end a script here, but there is no reason to find out.
    format!("{name}(...{})", serde_json::Value::from(args).to_string().replace('<', "\\u003c"))
}
/// Tells the window to call one of the functions it already has. Not with `document::eval`: that makes
/// programs out of text inside the page, which its policy forbids (see `page` in main.rs).
#[cfg(not(target_arch = "wasm32"))]
fn run(code: &str) {
    // The part of the screen that wants this may be gone already, the window is not.
    #[cfg(any(feature = "desktop", feature = "mobile"))]
    dioxus::core::Runtime::current().in_scope(dioxus::core::ScopeId::ROOT, || {
        #[cfg(feature = "desktop")]
        let window = dioxus::desktop::window();
        #[cfg(not(feature = "desktop"))]
        let window = dioxus::mobile::window();
        let _ = window.webview.evaluate_script(code);
    });
    #[cfg(not(any(feature = "desktop", feature = "mobile")))]
    let _ = code;
}
#[cfg(not(target_arch = "wasm32"))]
static ASKED: std::sync::Mutex<(u64, std::collections::BTreeMap<u64, tokio::sync::oneshot::Sender<String>>)> = std::sync::Mutex::new((0, std::collections::BTreeMap::new()));
/// Calls a function and waits for what it returns. That comes back through a hidden field.
#[cfg(not(target_arch = "wasm32"))]
async fn ask(name: &str, args: &[&str]) -> Option<String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let n = { let mut a = ASKED.lock().unwrap(); a.0 += 1; let n = a.0; a.1.insert(n, tx); n };
    run(&format!("relay_answer({n}, () => {})", call(name, args)));
    let answer = tokio::time::timeout(std::time::Duration::from_secs(60), rx).await;
    ASKED.lock().unwrap().1.remove(&n);
    answer.ok()?.ok()
}
/// What `relay_answer` in dom.js sends: the number of the question and the answer.
#[cfg(not(target_arch = "wasm32"))]
pub fn answered(s: &str) {
    let Some((n, answer)) = s.split_once(' ') else { return };
    let Some(tx) = n.parse().ok().and_then(|n: u64| ASKED.lock().unwrap().1.remove(&n)) else { return };
    let _ = tx.send(answer.to_owned());
}
#[cfg(target_arch = "wasm32")]
pub fn answered(_: &str) {}
#[cfg(not(target_arch = "wasm32"))]
macro_rules! page {
    ($($name:ident($($arg:ident),*);)*) => {$(
        pub fn $name($($arg: &str),*) {
            run(&call(stringify!($name), &[$($arg),*]));
        }
    )*};
}
#[cfg(not(target_arch = "wasm32"))]
page! {
    relay_show(id);
    relay_closed();
    relay_focus(id);
    relay_fill(id, old, value);
    relay_to(id);
    relay_head(id);
    relay_lost();
    relay_end(id);
    relay_begin(id, mark);
    relay_keep(id);
    relay_look(lang, theme);
    relay_brand(light, dark, icon);
    relay_title(text);
    relay_copy(text);
    relay_print();
    relay_keys();
    relay_watch();
    relay_use();
    relay_cover(on);
    relay_viewer_open(id);
    relay_viewer_do(id, what);
    relay_viewer_go(id, index);
    relay_viewer_closed(id);
    relay_write(id, what, text);
    relay_complete(id, value);
    relay_write_keys();
    relay_menu_open(id, button);
    relay_menu_page(id);
    relay_menu_closed();
    relay_menu_back();
}
/// Whether loading costs nothing, as far as the page knows.
#[cfg(all(not(target_arch = "wasm32"), not(feature = "desktop")))]
pub async fn relay_wifi() -> bool {
    ask("relay_wifi", &[]).await.as_deref() == Some("true")
}
#[cfg(not(target_arch = "wasm32"))]
pub async fn relay_shrink(data: &str, what: &str) -> Option<String> {
    ask("relay_shrink", &[data, what]).await
}
/// The same functions as an ordinary script for the window of the installed apps.
#[cfg(all(not(target_arch = "wasm32"), any(feature = "desktop", feature = "mobile", test)))]
pub fn script() -> String {
    // Each file keeps its own names to itself, as it would as a module.
    [include_str!("dom.js"), include_str!("media.js"), include_str!("menu.js"), include_str!("write.js")].map(|s| {
        let names: Vec<_> = s.lines().filter_map(|l| l.strip_prefix("export ")?.trim_start_matches("async ").strip_prefix("function ")?.split('(').next()).collect();
        format!("(() => {{\n{}\nObject.assign(globalThis, {{ {} }});\n}})();\n", s.replace("\nexport ", "\n"), names.join(", "))
    }).concat()
}
