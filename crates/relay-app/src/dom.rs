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

#[cfg(not(target_arch = "wasm32"))]
macro_rules! page {
    ($($name:ident($($arg:ident),*);)*) => {$(
        pub fn $name($($arg: &str),*) {
            let args: Vec<serde_json::Value> = vec![$($arg.into()),*];
            // `<` cannot end a script here, but there is no reason to find out.
            let args = serde_json::Value::from(args).to_string().replace('<', "\\u003c");
            // The part of the screen that wants this may be gone already, the window is not.
            dioxus::core::Runtime::current().in_scope(dioxus::core::ScopeId::ROOT, || dioxus::document::eval(&format!("{}(...{args})", stringify!($name))));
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
    let answer = dioxus::core::Runtime::current().in_scope(dioxus::core::ScopeId::ROOT, || dioxus::document::eval("return relay_wifi()"));
    answer.join::<bool>().await.unwrap_or(false)
}
#[cfg(not(target_arch = "wasm32"))]
pub async fn relay_shrink(data: &str, what: &str) -> Option<String> {
    let code = format!("return await relay_shrink({}, {})", serde_json::Value::from(data), serde_json::Value::from(what));
    let answer = dioxus::core::Runtime::current().in_scope(dioxus::core::ScopeId::ROOT, || dioxus::document::eval(&code));
    answer.join::<String>().await.ok()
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
