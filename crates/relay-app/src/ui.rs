//! Small building blocks: fields, dialogs, tasks.

use crate::{dom, platform, store, texts::t};
use dioxus::prelude::*;
use relay_client::Result;
use std::future::Future;

pub fn use_id() -> Signal<String> { use_signal(|| format!("r{}", store::number())) }

/// What the part around it wants to hear when work is done. The work may end after its own part has
/// closed, and an ordinary `EventHandler` closes with it. So this is the type for everything that is
/// called after an `await`.
pub struct Later<T: 'static = ()>(EventHandler<T>);
impl<T> Later<T> { pub fn call(self, x: T) { self.0.call(x) } }
impl<T> Clone for Later<T> { fn clone(&self) -> Self { *self } }
impl<T> Copy for Later<T> {}
impl<T> PartialEq for Later<T> { fn eq(&self, o: &Self) -> bool { self.0 == o.0 } }
impl<T> From<Later<T>> for EventHandler<T> { fn from(l: Later<T>) -> Self { l.0 } }
pub fn use_later<T>(f: impl FnMut(T) + 'static) -> Later<T> { Later(use_callback(f)) }

/// Runs one action at a time and shows what went wrong.
#[derive(Clone, Copy, PartialEq)]
pub struct Task { pub busy: Signal<bool>, pub error: Signal<Option<String>> }
pub fn use_task() -> Task { Task { busy: use_signal(|| false), error: use_signal(|| None) } }
impl Task {
    /// Like `run`, but waits for its turn instead of ignoring a second action. For choices that are
    /// saved at once, where the screen already shows the second one.
    pub fn after(self, f: impl Future<Output = Result<()>> + 'static) {
        store::go(async move {
            while self.busy.try_peek().is_ok_and(|b| *b) { platform::sleep(20).await; }
            self.run(f);
        });
    }
    pub fn run(self, f: impl Future<Output = Result<()>> + 'static) {
        let Self { mut busy, mut error } = self;
        if busy.try_peek().is_ok_and(|b| *b) { return }
        busy.set(true);
        error.set(None);
        store::go(async move {
            // Show "working" before heavy key derivation starts.
            platform::sleep(30).await;
            let r = f.await;
            // The action may have closed the dialog that it was started from.
            if let Ok(mut b) = busy.try_write() { *b = false; }
            if let (Err(e), Ok(mut x)) = (r, error.try_write()) { *x = Some(crate::texts::error(&e)); }
        });
    }
}

#[component]
pub fn Problem(text: Option<String>) -> Element {
    rsx! { div { role: "alert", if let Some(x) = text { p { class: "problem", "{x}" } } } }
}

/// The text of a field. The page keeps it, and gets a new one only when the app itself changes it.
/// Sending back what was just typed would overwrite the letters that came in the meantime, because
/// in the installed apps the way there and back takes a moment.
#[derive(Clone, PartialEq)]
pub struct Typed { pub first: String, seen: Signal<String>, value: Signal<String> }
pub fn use_typed(id: Signal<String>, value: Signal<String>) -> Typed {
    let first = use_hook(|| val(value));
    let mut seen = use_signal(|| first.clone());
    use_effect(move || {
        let (new, old) = (value(), val(seen));
        if new != old {
            dom::relay_fill(&id.peek(), &old, &new);
            seen.set(new);
        }
    });
    Typed { first, seen, value }
}
impl Typed {
    pub fn typed(&mut self, text: String, lower: bool) {
        self.value.set(if lower { text.to_lowercase() } else { text.clone() });
        self.seen.set(text);
    }
}

#[component]
pub fn Field(
    label: String, mut value: Signal<String>, #[props(default)] hint: Option<String>, #[props(default = "text")] kind: &'static str, #[props(default)] required: bool,
    #[props(default)] optional: bool, #[props(default)] focus: bool, #[props(default)] mono: bool, #[props(default = "off")] autocomplete: &'static str,
    #[props(default)] name: Option<&'static str>, #[props(default)] pattern: Option<&'static str>, #[props(default)] inputmode: Option<&'static str>, #[props(default)] minlength: Option<i64>, #[props(default)] min: Option<i64>, #[props(default)] max: Option<i64>, #[props(default)] lower: bool,
) -> Element {
    let id = use_id();
    let mut show = use_signal(|| false);
    let secret = kind == "password";
    let mut text = use_typed(id, value);
    rsx! {
        div { class: "field",
            label { r#for: "{id}", "{label}", if optional { span { class: "quiet", " (", {t("common.optional")}, ")" } } }
            if let Some(h) = &hint { p { class: "hint", id: "{id}h", "{h}" } }
            input {
                id: "{id}", name, class: if mono { "mono" }, r#type: if secret && show() { "text" } else { kind }, initial_value: "{text.first}",
                oninput: move |e| text.typed(e.value(), lower),
                aria_describedby: hint.as_ref().map(|_| format!("{id}h")), autocomplete, required, inputmode, minlength, min, max, pattern, autocapitalize: "none", spellcheck: "false",
                "data-focus": if focus { "" },
                onmounted: move |_| if focus { dom::relay_focus(&id.peek()) },
            }
            if secret { Check { label: t("auth.show_password"), checked: show(), onchange: move |v| show.set(v) } }
        }
    }
}
#[component]
pub fn FileField(label: String, hint: String, accept: &'static str, onchange: EventHandler<Option<dioxus::html::FileData>>) -> Element {
    let id = use_id();
    rsx! {
        div { class: "field",
            label { r#for: "{id}", "{label}" }
            p { class: "hint", id: "{id}h", "{hint}" }
            input { id: "{id}", r#type: "file", accept, required: true, onchange: move |e: FormEvent| onchange.call(e.files().into_iter().next()), aria_describedby: "{id}h" }
        }
    }
}
#[component]
pub fn Check(label: String, #[props(default)] hint: Option<String>, checked: bool, onchange: EventHandler<bool>) -> Element {
    let id = use_id();
    rsx! {
        div { class: "check",
            input { id: "{id}", r#type: "checkbox", checked, onchange: move |e| onchange.call(e.checked()), aria_describedby: hint.as_ref().map(|_| format!("{id}h")) }
            label { r#for: "{id}", "{label}" }
            if let Some(h) = &hint { p { class: "hint", id: "{id}h", "{h}" } }
        }
    }
}
#[derive(Clone, PartialEq)]
pub struct Item<T> { pub value: T, pub label: Element, pub text: Option<String> }
#[component]
pub fn Choice<T: Clone + Copy + PartialEq + 'static>(label: String, value: T, options: Vec<Item<T>>, onchange: EventHandler<T>) -> Element {
    let id = use_id();
    rsx! {
        fieldset { class: "choice",
            legend { "{label}" }
            for (i, o) in options.into_iter().enumerate() {
                div { class: "check", key: "{i}",
                    input { id: "{id}{i}", r#type: "radio", name: "{id}", checked: value == o.value, onchange: move |_| onchange.call(o.value), aria_describedby: o.text.as_ref().map(|_| format!("{id}{i}h")) }
                    label { r#for: "{id}{i}", {o.label} }
                    if let Some(h) = &o.text { p { class: "hint", id: "{id}{i}h", "{h}" } }
                }
            }
        }
    }
}
#[component]
pub fn Select(label: String, value: String, options: Vec<(String, String)>, onchange: EventHandler<String>, #[props(default)] hide_label: bool) -> Element {
    let id = use_id();
    rsx! {
        div { class: "field",
            label { r#for: "{id}", class: if hide_label { "sr" }, "{label}" }
            select { id: "{id}", value: "{value}", onchange: move |e| onchange.call(e.value()),
                for (v, l) in options { option { key: "{v}", value: "{v}", selected: v == value, "{l}" } }
            }
        }
    }
}
pub fn roles(all: &[&str]) -> Vec<(String, String)> { all.iter().map(|r| ((*r).to_owned(), t(&format!("role.{r}")))).collect() }

#[component]
pub fn Form(task: Task, onsubmit: EventHandler<()>, submit: String, children: Element, #[props(default)] danger: bool, #[props(default)] working: Option<String>) -> Element {
    let busy = (task.busy)();
    rsx! {
        form { onsubmit: move |e| { e.prevent_default(); if !*task.busy.peek() { onsubmit.call(()) } },
            {children}
            Problem { text: (task.error)() }
            p { role: "status", class: "hint", if busy { {working.unwrap_or_else(|| t("common.working"))} } }
            div { class: "buttons", button { class: if danger { "danger" } else { "primary" }, aria_disabled: "{busy}", "{submit}" } }
        }
    }
}

/// The dialog of the browser keeps the focus inside, closes with Escape and gives the focus back.
#[component]
pub fn Dialog(title: String, onclose: EventHandler<()>, children: Element, #[props(default)] wide: bool) -> Element {
    let id = use_id();
    use_drop(dom::relay_closed);
    rsx! {
        dialog { id: "{id}", class: if wide { "wide" }, aria_labelledby: "{id}t",
            onmounted: move |_| dom::relay_show(&id.peek()),
            oncancel: move |e| { e.prevent_default(); onclose.call(()) },
            header {
                h2 { id: "{id}t", "{title}" }
                button { class: "plain", r#type: "button", onclick: move |_| onclose.call(()), {t("common.close")} }
            }
            {children}
        }
    }
}

/// Asks before something that cannot be undone.
#[derive(Clone)]
struct Question { text: String, action: String, yes: Callback<()>, hold: store::Hold }
static QUESTION: GlobalSignal<Option<Question>> = Signal::global(|| None);
pub fn ask(text: String, action: String, yes: impl FnMut(()) + 'static) {
    *QUESTION.write() = Some(Question { text, action, yes: Callback::new(yes), hold: store::Hold::now() });
}
#[component]
pub fn AskDialog() -> Element {
    let Some(q) = QUESTION() else { return rsx! {} };
    let close = move |()| *QUESTION.write() = None;
    rsx! {
        Dialog { title: q.action.clone(), onclose: close,
            p { "{q.text}" }
            div { class: "buttons",
                button { class: "danger", onclick: move |_| { q.hold.during(|| q.yes.call(())); close(()); }, "{q.action}" }
                button { onclick: move |_| close(()), {t("common.cancel")} }
            }
        }
    }
}

#[component]
pub fn CopyButton(text: String) -> Element {
    let mut done = use_signal(|| false);
    rsx! {
        button { r#type: "button",
            onclick: move |_| {
                dom::relay_copy(&text);
                done.set(true);
                store::announce(t("common.copied"));
                store::go(async move { platform::sleep(3000).await; if let Ok(mut d) = done.try_write() { *d = false; } });
            },
            if done() { {t("common.copied")} } else { {t("common.copy")} }
        }
    }
}

/// A star or a person with a plus. The label says what it does.
#[component]
pub fn IconButton(icon: &'static str, label: String, #[props(default)] pressed: Option<bool>, onclick: EventHandler<()>) -> Element {
    let d = if icon == "star" { "m12 3.5 2.6 5.4 5.9.8-4.3 4.1 1 5.9L12 16.9l-5.2 2.8 1-5.9-4.3-4.1 5.9-.8z" } else { "M9.5 11.5a3.7 3.7 0 1 0 0-7.4 3.7 3.7 0 0 0 0 7.4ZM2.5 20c.4-3.6 3.2-5.6 7-5.6 2 0 3.7.5 5 1.5M18.5 14v7M15 17.5h7" };
    rsx! {
        button { r#type: "button", class: "icon-button", aria_label: "{label}", title: "{label}", aria_pressed: pressed.map(|p| p.to_string()), onclick: move |_| onclick.call(()),
            svg { view_box: "0 0 24 24", width: "22", height: "22", "aria-hidden": "true", path { d } }
        }
    }
}

/// Postcard, letter, sealed letter: the shape differs, not only the colour.
#[component]
pub fn LevelIcon(level: String) -> Element {
    rsx! {
        svg { class: "level {level}", view_box: "0 0 28 20", width: "28", height: "20", "aria-hidden": "true",
            rect { x: "1.5", y: "1.5", width: "25", height: "17", rx: "1.5" }
            if level == "open" { path { d: "M14 5v10M17 8h6M17 11h6M17 14h4" } } else { path { d: "m2 3 12 9L26 3" } }
            if level == "confidential" { circle { cx: "14", cy: "12", r: "4.2" } }
        }
    }
}
#[component]
pub fn LevelText(level: String) -> Element {
    rsx! { LevelIcon { level: "{level}" } " " strong { {t(&format!("level.{level}"))} } " – " {t(&format!("level.{level}_short"))} }
}
/// The name of a value as it is written in the protocol, for example `protected`.
pub fn word(v: impl serde::Serialize) -> String { serde_json::to_value(v).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default() }
/// The present value, without keeping it borrowed. Needed wherever an action then waits for the
/// server: typing in the meantime would otherwise collide with the borrow.
pub fn val<T: Clone + 'static>(s: Signal<T>) -> T { s.peek().clone() }
