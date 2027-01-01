//! Helps for writing: the buttons below the message field, emojis and the help page. What they do
//! to the text is in `write.js`, which both clients share.

use crate::{dom, store::*, texts::{LANG, Lang, t, tn}, ui::*};
use dioxus::prelude::*;
use serde::Deserialize;
use std::sync::OnceLock;

/// The emoji, its name in the language of the person, and more words to search for.
#[derive(Clone, PartialEq)]
pub struct Emoji(pub &'static str, String, String);
impl Emoji {
    pub fn name(&self) -> &str { &self.1 }
}
struct Group { name: String, list: Vec<Emoji> }
fn load(l: Lang) -> Vec<Group> {
    #[derive(Deserialize)]
    struct Names { groups: Vec<String>, names: Vec<(String, String)> }
    let all: Vec<Vec<&'static str>> = serde_json::from_str(include_str!("../../../locales/emoji.json")).expect("emojis are checked by a test");
    let own: Names = serde_json::from_str(l.emojis()).expect("emojis are checked by a test");
    let mut names = own.names.into_iter();
    all.into_iter().zip(own.groups).map(|(g, name)| Group { name, list: g.into_iter().zip(names.by_ref()).map(|(e, (n, w))| Emoji(e, n, w)).collect() }).collect()
}
fn all(l: Lang) -> &'static [Group] {
    static ALL: [OnceLock<Vec<Group>>; Lang::ALL.len()] = [const { OnceLock::new() }; Lang::ALL.len()];
    ALL[l as usize].get_or_init(|| load(l))
}

/// The best ones first: the word in the name, then in the other words, then somewhere inside.
pub fn search(text: &str) -> Vec<&'static Emoji> { search_in(LANG(), text) }
fn search_in(l: Lang, text: &str) -> Vec<&'static Emoji> {
    let words: Vec<String> = text.to_lowercase().split_whitespace().map(Into::into).collect();
    if words.is_empty() { return vec![] }
    let rank = |e: &Emoji| {
        let name = format!(" {} ", e.1.to_lowercase());
        let more = format!(" {} ", e.2);
        words.iter().map(|w| {
            let (whole, start) = (format!(" {w} "), format!(" {w}"));
            [name.contains(&whole), more.contains(&whole), name.contains(&start), more.contains(&start), name.contains(w)].iter().position(|x| *x)
        }).try_fold(0, |a, r| r.map(|r| a.max(r)))
    };
    let mut found: Vec<_> = all(l).iter().flat_map(|g| &g.list).filter_map(|e| Some((rank(e)?, e))).collect();
    found.sort_by_key(|x| x.0);
    found.into_iter().map(|x| x.1).collect()
}

#[component]
pub fn EmojiPicker(onpick: EventHandler<String>, onclose: EventHandler<()>) -> Element {
    let text = use_signal(String::new);
    let mut at = use_signal(|| 0);
    let word = text().trim().to_owned();
    let found = use_memo(move || search(&text.read()));
    let groups = all(LANG());
    let group = &groups[at()];
    let list: Vec<&'static Emoji> = if word.is_empty() { group.list.iter().collect() } else { found() };
    let label = if word.is_empty() { group.name.clone() } else { t("emoji.title") };
    rsx! {
        Dialog { title: t("emoji.title"), onclose,
            form { onsubmit: move |e| { e.prevent_default(); let first = found.peek().first().map(|e| e.0.to_owned()); if let Some(x) = first { onpick.call(x) } },
                Field { label: t("emoji.search"), value: text, focus: true }
            }
            p { role: "status", class: "hint", if !word.is_empty() { {tn("emoji.found", list.len(), &[])} } }
            if word.is_empty() {
                nav { class: "areas", aria_label: t("emoji.title"),
                    for (i, g) in groups.iter().enumerate() {
                        button { key: "{g.name}", r#type: "button", title: "{g.name}", aria_label: "{g.name}", aria_current: if i == at() { "true" }, onclick: move |_| at.set(i), {g.list.first().map(|e| e.0)} }
                    }
                }
            }
            div { class: "emojis", role: "group", aria_label: "{label}", "data-arrows": "",
                for (i, e) in list.into_iter().enumerate() {
                    button { key: "{e.0}", r#type: "button", tabindex: if i == 0 { "0" } else { "-1" }, title: e.name(), aria_label: e.name(), onclick: move |_| onpick.call(e.0.to_owned()), "{e.0}" }
                }
            }
        }
    }
}

#[component]
fn Icon(d: &'static str) -> Element {
    rsx! { svg { view_box: "0 0 20 20", width: "20", height: "20", path { d } } }
}
#[component]
pub fn Toolbar(field: &'static str, onemoji: EventHandler<()>, onhelp: EventHandler<()>) -> Element {
    let buttons = [
        ("bold", rsx! { "B" }), ("italic", rsx! { span { class: "bend", "I" } }), ("heading", rsx! { "H" }), ("subheading", rsx! { span { class: "low", "H" } }),
        ("bullets", rsx! { Icon { d: "M8 5h9M8 10h9M8 15h9M3 5h.01M3 10h.01M3 15h.01" } }),
        ("numbers", rsx! { Icon { d: "M9 5h8M9 10h8M9 15h8M3 3.5 4.5 3v4M3 12.5c1-1.5 3-.5 2 1L3 16h2.5" } }),
        ("mention", rsx! { "@" }),
    ];
    rsx! {
        div { class: "format", role: "toolbar", aria_label: t("write.format"), aria_controls: field, "data-arrows": "",
            for (i, (what, sign)) in buttons.into_iter().enumerate() {
                button { key: "{what}", r#type: "button", tabindex: if i == 0 { "0" } else { "-1" }, class: if what == "mention" { "apart" }, title: t(&format!("write.{what}")), aria_label: t(&format!("write.{what}")),
                    aria_keyshortcuts: match what { "bold" => Some("Control+B"), "italic" => Some("Control+I"), _ => None },
                    onclick: move |_| dom::relay_write(field, what, ""),
                    span { "aria-hidden": "true", {sign} }
                }
            }
            button { r#type: "button", tabindex: "-1", title: t("write.emoji"), aria_label: t("write.emoji"), onclick: move |_| onemoji.call(()),
                span { "aria-hidden": "true", Icon { d: "M10 2.5a7.5 7.5 0 1 0 0 15 7.5 7.5 0 0 0 0-15ZM7.5 8h.01M12.5 8h.01M6.5 12c1.5 2.5 5.5 2.5 7 0" } }
            }
            button { r#type: "button", tabindex: "-1", title: t("write.help"), aria_label: t("write.help"), onclick: move |_| onhelp.call(()), span { "aria-hidden": "true", "?" } }
        }
    }
}

#[derive(Clone, PartialEq, Deserialize)]
pub struct Command { pub name: String, pub help: String }

#[component]
fn Facts(rows: Vec<(String, Element)>) -> Element {
    rsx! { dl { class: "facts", for (k, v) in rows { div { key: "{k}", dt { code { "{k}" } } dd { {v} } } } } }
}
#[component]
pub fn Help(postcard: bool, bot: bool, commands: Vec<Command>, onclose: EventHandler<()>) -> Element {
    let x = t("help.sample");
    let offered = !bot && SNAPSHOT.read().as_ref().is_some_and(|s| s.server.welcome_bot);
    let task = use_task();
    let text = |key: &str| { let s = t(key); rsx! { "{s}" } };
    let formats = vec![
        (format!("**{x}**"), rsx! { strong { {t("write.bold")} } }), (format!("*{x}*"), rsx! { em { {t("write.italic")} } }), (format!("# {x}"), text("write.heading")), (format!("## {x}"), text("write.subheading")),
        (format!("- {x}"), text("write.bullets")), (format!("1. {x}"), text("write.numbers")), (format!("`{x}`"), rsx! { code { {t("help.code")} } }), (format!("```{x}```"), text("help.block")),
    ];
    let none = commands.is_empty();
    let all: Vec<_> = [("/help".to_owned(), text("help.help"))].into_iter().chain(commands.into_iter().map(|c| (format!("/{}", c.name), rsx! { "{c.help}" }))).collect();
    rsx! {
        Dialog { title: t("write.help"), onclose, look: "wide",
            section {
                h3 { {t("help.format")} }
                p { class: "hint", {t("help.format_text")} }
                Facts { rows: formats }
            }
            section {
                h3 { {t("help.insert")} }
                Facts { rows: vec![(format!("@{}", t("help.name")), text("help.mention")), (format!(":{}", t("help.word")), text("help.emoji"))] }
                p { class: "hint", {t("help.tab")} }
            }
            section {
                h3 { {t("help.commands")} }
                p { class: "hint", {t("help.commands_text")} }
                Facts { rows: all }
                if !postcard { p { class: "hint", {t("help.encrypted")} } } else if none { p { class: "hint", {t("help.none")} } }
            }
            section {
                h3 { {t("help.bots")} }
                p { {t("help.bots_text")} }
                if offered { div { class: "buttons", button { onclick: move |_| task.run(async move { ask_bot(false).await?; onclose.call(()); Ok(()) }), {t("help.ask_bot")} } } }
                Problem { text: (task.error)() }
            }
            section {
                h3 { {t("help.keys")} }
                Facts { rows: vec![("Enter".into(), text("help.send")), ("Shift+Enter".into(), text("help.line")), ("Ctrl+B, ⌘+B".into(), text("write.bold")), ("Ctrl+I, ⌘+I".into(), text("write.italic"))] }
                p { class: "hint", {t("help.phone")} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn emojis_are_found_by_name() {
        let first = |l, w| search_in(l, w).into_iter().take(12).map(|e| e.0).collect::<Vec<_>>();
        assert!(first(Lang::De, "herz").contains(&"❤️"));
        assert!(first(Lang::De, "Daumen hoch")[0].starts_with('👍'));
        assert!(first(Lang::En, "thumbs up")[0].starts_with('👍'));
        assert!(first(Lang::En, "nothing like this").is_empty());
        assert!(first(Lang::Pl, "serce").contains(&"❤️"));
        for l in Lang::ALL {
            // One name for each emoji: with one too few, the last ones would be missing.
            assert_eq!((all(l).len(), all(l).iter().map(|g| g.list.len()).sum::<usize>()), (9, 1790), "{l:?}");
            assert_eq!(all(l)[8].list.last().unwrap().0, "🏴󠁧󠁢󠁷󠁬󠁳󠁿");
        }
    }
}
