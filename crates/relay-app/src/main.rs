#![cfg_attr(all(feature = "desktop", not(debug_assertions)), windows_subsystem = "windows")]
//! Relay for the browser (WebAssembly), Windows, macOS, Linux, Android, iPhone and iPad.
//!
//! The look, the texts and everything about encryption are shared with the React client.

mod admin;
mod arrange;
mod auth;
mod cards;
mod confirm;
mod conversation;
mod details;
mod dom;
mod face;
mod lists;
mod lock;
mod media;
mod menu;
mod people;
mod platform;
mod privacy;
mod requests;
mod secret;
mod settings;
mod sidebar;
mod store;
mod texts;
mod ui;
mod write;

use dioxus::prelude::*;
use store::*;
use texts::t;

const CSS: Asset = asset!("/assets/relay.css");
const FONTS: Asset = asset!("/assets/fonts");
pub const ICON: Asset = asset!("/assets/icon.svg");

fn main() {
    #[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
    {
        use dioxus::desktop::{Config, WindowBuilder};
        let mut c = Config::new()
            .with_window(WindowBuilder::new().with_title("Relay").with_inner_size(dioxus::desktop::LogicalSize::new(1180.0, 780.0)))
            .with_menu(None)
            .with_disable_context_menu(!cfg!(debug_assertions))
            .with_root_name("root")
            .with_custom_index(page())
            .with_navigation_handler(stays);
        if let Some(d) = platform::folder() { c = c.with_data_directory(d.join("window")); }
        LaunchBuilder::desktop().with_cfg(c).launch(App);
    }
    #[cfg(all(feature = "mobile", not(feature = "desktop"), not(target_arch = "wasm32")))]
    LaunchBuilder::mobile().with_cfg(dioxus::mobile::Config::new().with_root_name("root").with_custom_index(page()).with_navigation_handler(stays)).launch(App);
    #[cfg(all(feature = "web", target_arch = "wasm32"))]
    {
        console_error_panic_hook::set_once();
        LaunchBuilder::web().with_cfg(dioxus::web::Config::new().rootname("root")).launch(App);
    }
    #[cfg(not(any(all(feature = "web", target_arch = "wasm32"), all(not(target_arch = "wasm32"), any(feature = "desktop", feature = "mobile")))))]
    panic!("choose a platform: --features web, desktop or mobile");
}
/// Links open in the browser. Nothing else ever replaces the page of the app.
#[cfg(all(not(target_arch = "wasm32"), any(feature = "desktop", feature = "mobile")))]
fn stays(to: &str) -> bool { to == "about:blank" }

/// The page of the window: the functions of `dom.js`, and a policy that lets it load things only from
/// inside the app. Unlike the page Dioxus brings along, this one can be zoomed.
///
/// Dioxus puts its own program before `</body>`, and it is different at every start, so it cannot be
/// named in the policy. Instead a second policy follows as soon as everything has started: from then on
/// no further program starts in this window, wherever it may come from. Policies only ever add up, so
/// nothing in the page can take it back. What the app itself calls is not subject to it.
#[cfg(all(not(target_arch = "wasm32"), any(feature = "desktop", feature = "mobile")))]
fn page() -> String {
    format!(
        r#"<!doctype html><html lang="{}"><head><meta charset="utf-8"><title>Relay</title><meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; script-src-attr 'none'; style-src 'self' 'unsafe-inline' {own}; font-src 'self' {own}; img-src 'self' data: blob: {own}; media-src data: blob:; connect-src 'self' {own} ws://127.0.0.1:* ws://localhost:*; form-action 'none'; base-uri 'self'">
<link rel="stylesheet" href="{FONTS}/font.css"><link rel="stylesheet" href="{CSS}">
<script>{}</script></head><body><div id="root"></div></body><script type="module">document.head.append(Object.assign(document.createElement('meta'), {{ httpEquiv: 'Content-Security-Policy', content: "script-src 'none'" }}));</script></html>"#,
        platform::language().get(..2).unwrap_or("en"),
        dom::script(),
        // Where the files of the app are, by system.
        own = "dioxus: http://dioxus.index.html",
    )
}

#[component]
fn App() -> Element {
    use_hook(|| boot(false));
    // The page exists only now: before that there is nothing to set the language on.
    use_effect(|| { auth::apply_look(); dom::relay_keys(); dom::relay_write_keys(); dom::relay_watch(); dom::relay_use(); lock::apply(); go(platform::learn_wifi()); });
    use_hook(lock::start);
    use_hook(|| {
        #[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
        let window = dioxus::desktop::window();
        go(async move {
            loop {
                let c = platform::notice_clicked().await;
                #[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
                { window.set_minimized(false); window.set_focus(); }
                open(Some(c)).await;
            }
        });
    });
    use_effect(|| {
        let n: usize = SNAPSHOT.read().iter().flat_map(|s| &s.channels).map(|c| c.unread).sum();
        let name = SNAPSHOT.read().as_ref().map_or("Relay".to_owned(), |s| s.server.title().to_owned());
        let title = if n > 0 { format!("({n}) {name}") } else { name };
        dom::relay_title(&title);
        #[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
        dioxus::desktop::window().set_title(&title);
    });
    let phase = PHASE();
    let locked = phase == Phase::In && lock::locked();
    let offline = phase == Phase::In && !ONLINE();
    rsx! {
        // The installed apps have them in their page.
        if platform::WEB {
            document::Stylesheet { href: "{FONTS}/font.css" }
            document::Stylesheet { href: CSS }
        }
        match (phase, CODE()) {
            (Phase::In, _) if locked => rsx! { lock::LockScreen {} },
            (Phase::In, Some(code)) => rsx! { auth::FirstCode { code } },
            (Phase::In, None) => rsx! {
                a { class: "skip", href: "#main", onclick: move |e| { e.prevent_default(); dom::relay_focus("main") }, {t("app.skip")} }
                if offline { p { class: "offline", {t("app.offline")} } }
                div { class: if CURRENT().is_some() { "app has-chat" } else { "app" }, sidebar::Sidebar {} conversation::Conversation {} }
            },
            (Phase::Out, _) => rsx! { auth::Auth {} },
            (Phase::Loading, _) => rsx! { auth::Page { title: "Relay", p { role: "status", {t("app.loading")} } } },
            (Phase::Elsewhere, _) => rsx! {
                auth::Page { title: t(if platform::WEB { "app.elsewhere" } else { "app.running" }),
                    p { {t(if platform::WEB { "app.elsewhere_text" } else { "app.running_text" })} }
                    if platform::WEB { button { class: "primary", onclick: move |_| boot(true), {t("app.use_here")} } }
                    else { button { class: "primary", onclick: move |_| boot(false), {t("app.reload")} } }
                }
            },
            (Phase::WrongKey, _) => rsx! {
                auth::Page { title: t("app.broken"),
                    p { {t("app.wrong_key")} }
                    p { class: "code", "{platform::place()}" }
                    p { {t("app.wrong_key_help")} }
                    button { class: "primary", onclick: move |_| boot(false), {t("app.reload")} }
                }
            },
            (Phase::Broken, _) => rsx! {
                auth::Page { title: t("app.broken"),
                    p { {t(if platform::WEB { "error.storage" } else { "error.storage_app" })} }
                    button { class: "primary", onclick: move |_| if platform::WEB { platform::restart() } else { boot(false) }, {t("app.reload")} }
                }
            },
        }
        // What the page tells the app, see `tell` in dom.js.
        input { r#type: "hidden", id: "window-state", oninput: move |e| window_state(e.value()) }
        input { r#type: "hidden", id: "notice-open", oninput: move |e| if let Ok(c) = e.value().parse() { go(open(Some(c))) } }
        input { r#type: "hidden", id: "window-answer", oninput: move |e| dom::answered(&e.value()) }
        input { r#type: "hidden", id: "window-use", oninput: move |_| lock::used() }
        ui::AskDialog {}
        confirm::Proof {}
        div { id: "live", class: "sr", aria_live: "polite", for (i, x) in LIVE() { p { key: "{i}", "{x}" } } }
        div { class: "sr", role: "status", if offline { {t("app.offline")} } }
    }
}
