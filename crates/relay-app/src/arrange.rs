//! How somebody arranges their own list: favourites, categories and the archive.

use crate::{platform, store::*, texts::{t, tn, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::{prefs::Change, view::ChannelView};
use relay_proto::{CategoryId, ChannelKind, UpdateChannel};

fn may_delete(c: &ChannelView) -> bool { c.info.kind == ChannelKind::Direct || c.can.settings }
fn put_away(c: &ChannelView) -> bool { SNAPSHOT.read().as_ref().is_some_and(|s| s.prefs.archived.contains(&c.id)) }
fn put(c: &ChannelView, task: Task) {
    let channel = c.id;
    task.run(prefer(Change::Archive { channel, on: true }));
}
fn restore(c: &ChannelView, task: Task) {
    let (channel, mine, closed) = (c.id, put_away(c), c.info.archived && c.can.settings);
    task.run(async move {
        if mine { prefer(Change::Archive { channel, on: false }).await?; }
        if closed { client()?.update_channel(channel, &UpdateChannel { archived: Some(false), ..Default::default() }).await?; }
        refresh().await;
        Ok(())
    });
}
fn remove(c: &ChannelView, task: Task) {
    let (id, direct, closed) = (c.id, c.info.kind == ChannelKind::Direct, c.info.archived);
    ask(tv(if direct { "archive.delete_chat" } else { "archive.delete_channel" }, &[("name", &c.title)]), t("archive.delete"), move |()| task.run(async move {
        let c = client()?;
        // Closed first, so that nobody writes into something that is about to go.
        if !direct && !closed { c.update_channel(id, &UpdateChannel { archived: Some(true), ..Default::default() }).await?; }
        c.delete_channel(id).await?;
        refresh().await;
        Ok(())
    }));
}

/// Everything a person can do with a conversation in their own list.
#[component]
pub fn Place(c: ChannelView) -> Element {
    let ch = c.id;
    let mut fresh = use_signal(|| false);
    let mut name = use_signal(String::new);
    let mut backup = use_signal(|| false);
    let task = use_task();
    let archive = use_task();
    let Some(prefs) = SNAPSHOT.read().as_ref().map(|s| s.prefs.clone()) else { return rsx! {} };
    let now = if fresh() { "new".to_owned() } else { prefs.category_of(ch).map(|c| c.to_string()).unwrap_or_default() };
    let options: Vec<_> = [(String::new(), t("place.none"))].into_iter().chain(prefs.categories.iter().map(|x| (x.id.to_string(), x.name.clone()))).chain([("new".to_owned(), format!("{} …", t("place.new")))]).collect();
    let mine = put_away(&c);
    rsx! {
        section {
            h3 { {t("place.title")} }
            p { class: "hint", {t("place.text")} }
            Check { label: t("place.favourite"), checked: prefs.favourites.contains(&ch), onchange: move |on| task.after(prefer(Change::Favourite { channel: ch, on })) }
            Select { label: t("place.category"), value: now, options, onchange: move |v: String| {
                fresh.set(v == "new");
                if v != "new" { task.after(prefer(Change::Sort { channel: ch, category: v.parse().ok() })) }
            } }
            if fresh() {
                Form { task, submit: t("place.create"),
                    onsubmit: move |()| task.run(async move {
                        let id = CategoryId::new();
                        prefer(Change::Category { id, name: val(name).trim().to_owned() }).await?;
                        prefer(Change::Sort { channel: ch, category: Some(id) }).await?;
                        fresh.set(false);
                        name.set(String::new());
                        Ok(())
                    }),
                    Field { label: t("place.new_name"), value: name, required: true, focus: true }
                }
            } else { Problem { text: (task.error)() } }
            div { class: "buttons",
                if !c.archived { button { aria_describedby: "put{ch}", onclick: { let c = c.clone(); move |_| put(&c, archive) }, {t("archive.put")} } }
                if c.archived && (mine || c.can.settings) { button { onclick: { let c = c.clone(); move |_| restore(&c, archive) }, {t("archive.back")} } }
                button { onclick: move |_| backup.set(true), {t("backup.title")} " …" }
                if may_delete(&c) && (c.archived || c.info.kind == ChannelKind::Direct) { button { class: "danger", onclick: { let c = c.clone(); move |_| remove(&c, archive) }, {t("archive.delete")} } }
            }
            if !c.archived { p { class: "hint", id: "put{ch}", {t("archive.put_text")} } }
            Problem { text: (archive.error)() }
            if backup() { BackupDialog { c, onclose: move |()| backup.set(false) } }
        }
    }
}

#[component]
fn BackupDialog(c: ChannelView, onclose: EventHandler<()>) -> Element {
    let ch = c.id;
    let mut files = use_signal(|| true);
    let mut done = use_signal(String::new);
    let task = use_task();
    rsx! {
        Dialog { title: t("backup.title"), onclose,
            p { strong { "{c.title}" } }
            p { {t("backup.text")} }
            p { class: "warning", {t("backup.warning")} }
            Form { task, submit: t("backup.save"), working: t("backup.working"),
                onsubmit: move |()| task.run(async move {
                    done.set(String::new());
                    let b = client()?.backup(ch, val(files)).await?;
                    let mut text = tn("backup.done", b.messages, &[("files", &b.files)]);
                    if b.missing > 0 { text += &format!(" {}", tv("backup.missing", &[("n", &b.missing)])); }
                    match platform::save(&b.name, b.data).await? {
                        platform::Saved::At(p) => text += &format!(" {}", tv("file.saved", &[("path", &p)])),
                        platform::Saved::Done => {}
                        platform::Saved::Cancelled => return Ok(()),
                    }
                    done.set(text);
                    Ok(())
                }),
                Check { label: t("backup.files"), checked: files(), onchange: move |v| files.set(v) }
            }
            p { role: "status", "{done}" }
        }
    }
}

#[component]
fn Away(c: ChannelView, onopen: EventHandler<()>) -> Element {
    let task = use_task();
    let mut backup = use_signal(|| false);
    let name = c.title.clone();
    let vars: [(&str, &dyn std::fmt::Display); 1] = [("name", &name)];
    rsx! {
        li {
            div { class: "row",
                if c.info.kind == ChannelKind::Channel { LevelIcon { level: word(c.info.level) } }
                span { class: "grow",
                    button { class: "link", aria_label: tv("archive.open", &vars), onclick: move |_| onopen.call(()), "{name}" } br {}
                    span { class: "quiet small", if c.info.archived { {t("archive.closed")} } else { {t("archive.mine")} } }
                }
            }
            div { class: "buttons",
                if put_away(&c) || c.can.settings { button { aria_label: tv("archive.back_name", &vars), onclick: { let c = c.clone(); move |_| restore(&c, task) }, {t("archive.back")} } }
                button { aria_label: tv("backup.name", &vars), onclick: move |_| backup.set(true), {t("backup.title")} " …" }
                if may_delete(&c) { button { class: "danger", aria_label: tv("archive.delete_name", &vars), onclick: { let c = c.clone(); move |_| remove(&c, task) }, {t("archive.delete")} } }
            }
            Problem { text: (task.error)() }
            if backup() { BackupDialog { c, onclose: move |()| backup.set(false) } }
        }
    }
}
#[component]
pub fn ArchiveDialog(onclose: EventHandler<()>) -> Element {
    let q = use_signal(String::new);
    let all: Vec<_> = SNAPSHOT.read().iter().flat_map(|s| &s.channels).filter(|c| c.archived).cloned().collect();
    let some = !all.is_empty();
    let word = q.read().trim().to_lowercase();
    let list: Vec<_> = all.into_iter().filter(|c| c.title.to_lowercase().contains(&word)).collect();
    let none = if !some { t("archive.none") } else if list.is_empty() { t("common.none") } else { String::new() };
    rsx! {
        Dialog { title: t("archive.title"), onclose,
            p { {t("archive.text")} }
            if some { Field { label: t("archive.find"), value: q, focus: true } }
            p { role: "status", class: "hint", "{none}" }
            ul { class: "plain-list",
                for c in list { Away { key: "{c.id}", onopen: { let id = c.id; move |()| { onclose.call(()); go(open(Some(id))) } }, c } }
            }
        }
    }
}

#[component]
pub fn ArrangeDialog(onclose: EventHandler<()>) -> Element {
    let mut name = use_signal(String::new);
    let mut edit = use_signal(|| None::<CategoryId>);
    let mut text = use_signal(String::new);
    let task = use_task();
    let change = use_task();
    let Some(prefs) = SNAPSHOT.read().as_ref().map(|s| s.prefs.clone()) else { return rsx! {} };
    let count = prefs.newest.unwrap_or(5).to_string();
    let options: Vec<_> = [("0".to_owned(), t("place.newest_none"))].into_iter().chain([5, 10].map(|n| (n.to_string(), tv("place.newest_n", &[("n", &n)])))).collect();
    let last = prefs.categories.len();
    rsx! {
        Dialog { title: t("side.arrange"), onclose,
            p { class: "hint", {t("place.text")} }
            Select { label: t("place.newest"), value: count, options, onchange: move |v: String| if let Ok(count) = v.parse() { change.after(prefer(Change::Newest { count })) } }
            h3 { {t("place.category")} }
            if last == 0 { p { {t("place.empty")} } }
            ul { class: "plain-list",
                for (i, c) in prefs.categories.into_iter().enumerate() {
                    li { key: "{c.id}",
                        if edit() == Some(c.id) {
                            Form { task: change, submit: t("common.save"), onsubmit: move |()| change.run(async move { prefer(Change::Category { id: c.id, name: val(text).trim().to_owned() }).await?; edit.set(None); Ok(()) }),
                                Field { label: t("place.new_name"), value: text, required: true, focus: true }
                            }
                            button { onclick: move |_| edit.set(None), {t("common.cancel")} }
                        } else {
                            div { class: "row",
                                span { class: "grow", "{c.name} " span { class: "quiet small", {tn("place.count", c.channels.len(), &[])} } }
                                if i > 0 { button { class: "plain", aria_label: tv("place.up", &[("name", &c.name)]), title: tv("place.up", &[("name", &c.name)]), onclick: move |_| change.run(prefer(Change::MoveCategory { id: c.id, to: i - 1 })), "▲" } }
                                if i + 1 < last { button { class: "plain", aria_label: tv("place.down", &[("name", &c.name)]), title: tv("place.down", &[("name", &c.name)]), onclick: move |_| change.run(prefer(Change::MoveCategory { id: c.id, to: i + 1 })), "▼" } }
                                button { class: "plain", aria_label: tv("place.rename", &[("name", &c.name)]), onclick: { let n = c.name.clone(); move |_| { text.set(n.clone()); edit.set(Some(c.id)) } }, {t("place.rename_short")} }
                                button { class: "plain", aria_label: tv("place.remove", &[("name", &c.name)]), onclick: { let n = c.name.clone(); move |_| ask(tv("place.remove_ask", &[("name", &n)]), t("common.remove"), move |()| change.run(prefer(Change::RemoveCategory { id: c.id }))) }, {t("common.remove")} }
                            }
                        }
                    }
                }
            }
            if edit.read().is_none() { Problem { text: (change.error)() } }
            h3 { {t("place.new")} }
            Form { task, submit: t("place.create"),
                onsubmit: move |()| task.run(async move { prefer(Change::Category { id: CategoryId::new(), name: val(name).trim().to_owned() }).await?; name.set(String::new()); Ok(()) }),
                Field { label: t("place.new_name"), value: name, required: true }
            }
        }
    }
}
