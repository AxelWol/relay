//! The app lock, hidden content and screenshots: settings of this device alone. They protect
//! against people who pick up the device, and are not sent anywhere.

use crate::{auth::Page, dom, platform, store::*, texts::{t, tn}, ui::*};
use chrono::Utc;
use dioxus::prelude::*;
use relay_client::{Result, lock as code};

static LOCKED: GlobalSignal<bool> = Signal::global(|| false);
/// When somebody last used the app, in milliseconds.
static USED: GlobalSignal<i64> = Signal::global(|| Utc::now().timestamp_millis());
const BREAKS: [i64; 4] = [1, 5, 15, 60];

fn read(key: &str) -> Option<String> { platform::setting(key).filter(|v| !v.is_empty()) }
fn number(key: &str) -> Option<i64> { read(key)?.parse().ok() }
fn after() -> i64 { number("lock_after").unwrap_or(5) }
fn tried(wrong: i64, until: i64) { for (k, v) in [("lock_wrong", wrong), ("lock_until", until)] { platform::set_setting(k, &if v == 0 { String::new() } else { v.to_string() }); } }
/// Also when somebody signs out: the lock belongs to the sign-in.
pub fn set(kept: Option<&str>) {
    if kept.is_none() && read("lock").is_none() { return }
    platform::set_setting("lock", kept.unwrap_or_default());
    tried(0, 0);
    if kept.is_none() { *LOCKED.write() = false; }
}
pub fn locked() -> bool { LOCKED() }
pub fn is_locked() -> bool { *LOCKED.peek() }

/// Once at the start.
pub fn start() {
    if read("lock").is_some() { *LOCKED.write() = true; }
    go(async { loop { platform::sleep(10_000).await; look(); } });
}
/// After a break, the code is needed again.
pub fn look() {
    if !*LOCKED.peek() && read("lock").is_some() && Utc::now().timestamp_millis() - *USED.peek() > after() * 60_000 { *LOCKED.write() = true; }
}
/// Somebody typed or tapped. Coming back is not use yet, so it checks first.
pub fn used() { look(); *USED.write() = Utc::now().timestamp_millis(); }
/// Tells the page and the window what to hide. Has to run in a part of the screen.
pub fn apply() {
    let (cover, shots) = (read("cover").is_some(), read("shots").is_some());
    dom::relay_cover(if cover { "1" } else { "" });
    platform::protect(shots, cover);
}

/// What is wrong with the code, or nothing. Counts the wrong ones, also over a new start.
fn enter(text: &str) -> Option<String> {
    let (wrong, until, now) = (number("lock_wrong").unwrap_or(0), number("lock_until").unwrap_or(0), Utc::now().timestamp_millis());
    let wait = |s: i64| tn("lock.wait", usize::try_from(s).unwrap_or(0), &[]);
    if until > now { return Some(wait((until - now + 999) / 1000)) }
    if code::check(&read("lock").unwrap_or_default(), text) { tried(0, 0); return None }
    let pause = i64::from(code::pause(u32::try_from(wrong + 1).unwrap_or(u32::MAX)));
    tried(wrong + 1, if pause > 0 { now + pause * 1000 } else { 0 });
    Some(if pause > 0 { wait(pause) } else { t("lock.wrong") })
}

#[component]
pub fn LockScreen() -> Element {
    let mut text = use_signal(String::new);
    let mut problem = use_signal(|| None::<String>);
    let task = use_task();
    rsx! {
        Page { title: t("lock.locked"),
            Form { task, submit: t("lock.open"),
                onsubmit: move |()| task.run(async move {
                    let p = enter(&val(text));
                    text.set(String::new());
                    if p.is_none() { *USED.write() = Utc::now().timestamp_millis(); *LOCKED.write() = false; } else { problem.set(p); }
                    Ok(())
                }),
                Field { label: t("lock.code"), reveal: t("lock.show"), kind: "password", value: text, required: true, focus: true }
                Problem { text: problem() }
            }
            p { class: "hint", {t("lock.forgot")} }
            button { onclick: move |_| ask(t("set.sign_out_ask"), t("set.sign_out"), move |()| go(async { if let Ok(c) = client() { sign_out(c).await } })), {t("set.sign_out")} }
        }
    }
}

/// Switches the lock on and off.
#[component]
pub fn LockSetting() -> Element {
    let mut on = use_signal(|| read("lock").is_some());
    let mut open = use_signal(|| false);
    let mut text = use_signal(String::new);
    let mut pause = use_signal(after);
    let mut problem = use_signal(|| None::<String>);
    let mut task = use_task();
    let save = move |()| task.run(async move {
        problem.set(None);
        if val(on) {
            let p = enter(&val(text));
            text.set(String::new());
            if p.is_some() { problem.set(p); return Ok(()) }
            set(None);
        } else { set(Some(&code::make(&val(text))?)); }
        text.set(String::new());
        on.toggle();
        open.set(false);
        Result::Ok(())
    });
    rsx! {
        Line { title: t("lock.title"), text: t(if on() { "lock.on" } else { "lock.off" }), open: open(),
            action: rsx! { button { aria_expanded: "{open}", onclick: move |_| { open.toggle(); text.set(String::new()); problem.set(None); task.error.set(None); }, {t(if on() { "lock.end" } else { "lock.set" })} } },
            Form { look: "inline", task, submit: t(if on() { "lock.end" } else { "common.save" }), onsubmit: save,
                Field { label: t("lock.code"), reveal: t("lock.show"), hint: (!on()).then(|| t("lock.code_hint")), kind: "password", autocomplete: "new-password", value: text, required: true, focus: true }
                Problem { text: problem() }
            }
        }
        if on() {
            Select { label: t("lock.after"), value: pause().to_string(), options: BREAKS.iter().map(|n| (n.to_string(), tn("lock.minutes", usize::try_from(*n).unwrap_or(0), &[]))).collect::<Vec<_>>(),
                onchange: move |v: String| { platform::set_setting("lock_after", &v); pause.set(after()); } }
        }
    }
}
/// Hiding the content, and screenshots where the system lets an app decide about them.
#[component]
pub fn Hiding() -> Element {
    let mut cover = use_signal(|| read("cover").is_some());
    let mut shots = use_signal(|| read("shots").is_some());
    let put = |key: &str, on: bool| { platform::set_setting(key, if on { "1" } else { "" }); apply(); };
    rsx! {
        Check { label: t("priv.cover"), hint: t("priv.cover_hint"), checked: cover(), onchange: move |v| { put("cover", v); cover.set(v) } }
        if platform::SHOTS { Check { label: t("priv.shots"), hint: t("priv.shots_hint"), checked: shots(), onchange: move |v| { put("shots", v); shots.set(v) } } }
    }
}
