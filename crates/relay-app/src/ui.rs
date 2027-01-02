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
    // What the box says that makes a secret readable.
    #[props(default)] reveal: Option<String>,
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
            if secret { Check { label: reveal.clone().unwrap_or_else(|| t("auth.show_password")), checked: show(), onchange: move |v| show.set(v) } }
        }
    }
}
/// For a text of several lines.
#[component]
pub fn LongField(label: String, #[props(default)] hint: Option<String>, value: Signal<String>, max: i64, #[props(default = true)] optional: bool) -> Element {
    let id = use_id();
    let mut text = use_typed(id, value);
    rsx! {
        div { class: "field",
            label { r#for: "{id}", "{label}" if optional { span { class: "quiet", " (", {t("common.optional")}, ")" } } }
            if let Some(h) = &hint { p { class: "hint", id: "{id}h", "{h}" } }
            textarea { id: "{id}", rows: 5, maxlength: max, initial_value: "{text.first}", oninput: move |e| text.typed(e.value(), false), aria_describedby: hint.as_ref().map(|_| format!("{id}h")) }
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
pub fn Select(label: String, value: String, options: Vec<(String, String)>, onchange: EventHandler<String>, #[props(default)] hide_label: bool, #[props(default)] focus: bool) -> Element {
    let id = use_id();
    rsx! {
        div { class: "field",
            label { r#for: "{id}", class: if hide_label { "sr" }, "{label}" }
            select { id: "{id}", value: "{value}", onchange: move |e| onchange.call(e.value()), onmounted: move |_| if focus { dom::relay_focus(&id.peek()) },
                for (v, l) in options { option { key: "{v}", value: "{v}", selected: v == value, "{l}" } }
            }
        }
    }
}
pub fn roles(all: &[&str]) -> Vec<(String, String)> { all.iter().map(|r| ((*r).to_owned(), t(&format!("role.{r}")))).collect() }

/// Decoration: what it means is said by the text or the label beside it. Both clients use the same file.
#[component]
pub fn Icon(name: &'static str, #[props(default = "20")] size: &'static str) -> Element {
    rsx! { svg { class: "icon", view_box: "0 0 24 24", width: size, height: size, "aria-hidden": "true", path { d: icon(name) } } }
}
fn icon(name: &str) -> &'static str {
    static ICONS: std::sync::LazyLock<std::collections::HashMap<&str, &str>> = std::sync::LazyLock::new(|| serde_json::from_str(include_str!("../../../design/icons.json")).expect("icons are checked by a test"));
    ICONS.get(name).copied().unwrap_or_default()
}

/// The chevron of something that folds. The same way round as in the list of conversations.
pub fn fold(open: bool) -> &'static str { if open { "open" } else { "closed" } }

/// Things that belong together, in one frame under one heading. `top`: in a dialog without areas.
#[component]
pub fn Group(#[props(default)] title: String, #[props(default)] text: String, #[props(default)] top: bool, children: Element) -> Element {
    rsx! {
        section { class: "group",
            if !title.is_empty() { if top { h3 { "{title}" } } else { h4 { "{title}" } } }
            if !text.is_empty() { p { class: "hint", "{text}" } }
            div { class: "box", {children} }
        }
    }
}
/// One line of a group: what it is, how it stands, and at the right what can be done about it. What that opens is below.
#[component]
pub fn Line(
    #[props(default)] title: String, #[props(default)] tag: String, #[props(default)] mono: String, #[props(default)] text: String, #[props(default)] note: String,
    #[props(default = VNode::empty())] action: Element, #[props(default)] open: bool, #[props(default = VNode::empty())] children: Element,
) -> Element {
    rsx! {
        div { class: "line",
            div { class: "grow",
                if !title.is_empty() { strong { "{title}" } }
                if !tag.is_empty() { " " span { class: "tag", "{tag}" } }
                if !mono.is_empty() { p { class: "quiet small mono", "{mono}" } }
                if !text.is_empty() { p { class: if !title.is_empty() { "quiet small" }, "{text}" } }
                p { role: "status", class: "done", "{note}" }
            }
            {action}
            if open { div { class: "opened", {children} } }
        }
    }
}
/// A button for something new, and below it the form, as long as it is needed.
#[component]
pub fn Adder(label: String, open: Signal<bool>, children: Element) -> Element {
    let mut open = open;
    let id = use_id();
    let mut pressed = use_signal(|| true);
    let mut done = use_signal(|| false);
    // The form disappears once it is done: go on at its button, and say that it worked.
    use_effect(move || {
        if open() { pressed.set(false); done.set(false) } else if !*pressed.peek() { dom::relay_focus(&id.peek()); done.set(true) }
    });
    rsx! {
        button { id: "{id}", class: "with-icon", aria_expanded: "{open}", onclick: move |_| { pressed.set(true); open.toggle() }, Icon { name: "plus" } "{label}" }
        p { role: "status", class: "sr", if done() { {t("common.saved")} } }
        if open() { div { class: "adding", {children} } }
    }
}

/// `look`: with "stick", the button of a long form stays in sight; with "inline", one field and its button are side by side.
#[component]
pub fn Form(
    task: Task, onsubmit: EventHandler<()>, submit: String, children: Element, #[props(default)] danger: bool, #[props(default)] working: Option<String>, #[props(default)] saved: bool,
    #[props(default)] look: &'static str, #[props(default = VNode::empty())] extra: Element,
) -> Element {
    let busy = (task.busy)();
    rsx! {
        form { class: if !look.is_empty() { look }, onsubmit: move |e| { e.prevent_default(); if !*task.busy.peek() { onsubmit.call(()) } },
            {children}
            div { class: "end",
                Problem { text: (task.error)() }
                p { role: "status", class: "hint", if busy { {working.unwrap_or_else(|| t("common.working"))} } else if saved { {t("common.saved")} } }
                div { class: "buttons", button { class: if danger { "danger" } else { "primary" }, aria_disabled: "{busy}", "{submit}" } {extra} }
            }
        }
    }
}

/// The dialog of the browser keeps the focus inside, closes with Escape and gives the focus back.
#[component]
pub fn Dialog(title: String, onclose: EventHandler<()>, children: Element, #[props(default)] look: &'static str, #[props(default = VNode::empty())] lead: Element, #[props(default)] onescape: Option<EventHandler<()>>) -> Element {
    let id = use_id();
    use_drop(dom::relay_closed);
    rsx! {
        dialog { id: "{id}", class: if !look.is_empty() { look }, aria_labelledby: "{id}t",
            onmounted: move |_| dom::relay_show(&id.peek()),
            oncancel: move |e| { e.prevent_default(); onescape.unwrap_or(onclose).call(()) },
            header {
                {lead}
                h2 { id: "{id}t", class: "grow", "{title}" }
                CloseButton { onclick: move |()| onclose.call(()) }
            }
            {children}
        }
    }
}
#[component]
pub fn CloseButton(onclick: EventHandler<()>) -> Element {
    rsx! { button { class: "icon-button", r#type: "button", "data-do": "close", aria_label: t("common.close"), title: t("common.close"), onclick: move |_| onclick.call(()), Icon { name: "close", size: "22" } } }
}

/// One area of `Panes`. Its icon has the same name. `apart`: begins a new group in the list.
#[derive(Clone, PartialEq)]
pub struct Area { pub id: &'static str, pub label: String, pub apart: bool }
/// A dialog with several areas: their names at the left, the chosen one beside them. On phones the
/// names are behind a button at the top, and cover the area while somebody chooses.
#[component]
pub fn Panes(title: String, areas: Vec<Area>, area: Signal<&'static str>, onclose: EventHandler<()>, children: Element) -> Element {
    let mut area = area;
    let mut menu = use_signal(|| false);
    let id = use_id();
    let head = format!("{id}h");
    let shown = areas.iter().find(|a| a.id == area()).map(|a| a.label.clone()).unwrap_or_default();
    let choose = { let head = head.clone(); move |a: &'static str| {
        // The pressed button disappears with the list: go on at the heading of what was chosen.
        if *menu.peek() { dom::relay_head(&head); }
        menu.set(false);
        if *area.peek() != a { area.set(a); }
    } };
    let look = if menu() { "panes unfolded" } else { "panes" };
    rsx! {
        Dialog { title, onclose, look, onescape: move |()| if *menu.peek() { menu.set(false) } else { onclose.call(()) },
            lead: rsx! { button { r#type: "button", class: "icon-button burger", aria_expanded: "{menu}", aria_controls: "{id}", aria_label: t("admin.areas"), title: t("admin.areas"), onclick: move |_| menu.toggle(), Icon { name: "menu", size: "22" } } },
            nav { id: "{id}", aria_label: t("admin.areas"),
                ul {
                    for a in areas {
                        li { key: "{a.id}", class: if a.apart { "apart" },
                            button { r#type: "button", aria_current: if a.id == area() { "page" }, onclick: { let mut choose = choose.clone(); move |_| choose(a.id) }, Icon { name: a.id } "{a.label}" }
                        }
                    }
                }
            }
            // A new area is a new element, so it begins at its top.
            for a in [area()] {
                div { key: "{a}", class: "pane", h3 { id: "{head}", tabindex: "-1", "{shown}" } {children.clone()} }
            }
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

/// Only a picture to see: the label says what it does.
#[component]
pub fn IconButton(icon: &'static str, label: String, #[props(default)] pressed: Option<bool>, #[props(default)] risky: bool, onclick: EventHandler<()>) -> Element {
    rsx! {
        button { r#type: "button", class: if risky { "icon-button final" } else { "icon-button" }, aria_label: "{label}", title: "{label}", aria_pressed: pressed.map(|p| p.to_string()), onclick: move |_| onclick.call(()),
            Icon { name: icon, size: "22" }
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

#[cfg(test)]
mod tests {
    /// A wrong name would only show as an empty place.
    #[test]
    fn every_icon_exists() {
        let code = [include_str!("admin.rs"), include_str!("arrange.rs"), include_str!("conversation.rs"), include_str!("details.rs"), include_str!("lists.rs"), include_str!("people.rs"), include_str!("privacy.rs"), include_str!("requests.rs"), include_str!("settings.rs"), include_str!("sidebar.rs"), include_str!("ui.rs")].concat();
        let used: Vec<&str> = ["icon: \"", "Icon { name: \""].iter().flat_map(|mark| code.split(mark).skip(1)).filter_map(|rest| rest.split('"').next()).filter(|n| n.chars().all(|c| c.is_ascii_lowercase())).collect();
        assert!(used.len() > 20, "{used:?}");
        let areas = ["profile", "look", "notices", "privacy", "reports", "security", "devices", "data", "overview", "accounts", "groups", "teams", "channels", "settings", "log", "open", "closed"];
        for name in used.into_iter().chain(areas) { assert!(!super::icon(name).is_empty(), "{name}"); }
    }
}
