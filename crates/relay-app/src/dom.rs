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
        pub fn relay_to(id: &str);
        pub fn relay_end(id: &str);
        pub fn relay_keep(id: &str);
        pub fn relay_look(lang: &str, theme: &str);
        pub fn relay_title(text: &str);
        pub fn relay_copy(text: &str);
        pub fn relay_print();
        pub fn relay_keys();
    }
    #[wasm_bindgen(module = "/src/dom.js")]
    extern "C" {
        pub fn relay_get(key: &str) -> Option<String>;
        pub fn relay_set(key: &str, value: &str);
        pub fn relay_languages() -> String;
        pub fn relay_agent() -> String;
        pub fn relay_origin() -> String;
        pub fn relay_reload();
        pub fn relay_invite() -> String;
        pub fn relay_url(bytes: &[u8], mime: &str) -> String;
        pub fn relay_free(url: &str);
        pub fn relay_save_file(bytes: &[u8], name: &str);
        pub async fn relay_lock(steal: bool, lost: &Closure<dyn FnMut()>) -> JsValue;
    }
}
#[cfg(target_arch = "wasm32")]
pub use js::*;

#[cfg(not(target_arch = "wasm32"))]
macro_rules! page {
    ($($name:ident($($arg:ident),*);)*) => {$(
        pub fn $name($($arg: &str),*) {
            let args: Vec<serde_json::Value> = vec![$($arg.into()),*];
            // `<` cannot end a script here, but there is no reason to find out.
            let args = serde_json::Value::from(args).to_string().replace('<', "\\u003c");
            dioxus::document::eval(&format!("{}(...{args})", stringify!($name)));
        }
    )*};
}
#[cfg(not(target_arch = "wasm32"))]
page! {
    relay_show(id);
    relay_closed();
    relay_focus(id);
    relay_to(id);
    relay_end(id);
    relay_keep(id);
    relay_look(lang, theme);
    relay_title(text);
    relay_copy(text);
    relay_print();
    relay_keys();
}
/// The same functions as an ordinary script for the window of the installed apps.
#[cfg(all(not(target_arch = "wasm32"), any(feature = "desktop", feature = "mobile", test)))]
pub fn script() -> String {
    include_str!("dom.js").replace("export function", "function")
}
