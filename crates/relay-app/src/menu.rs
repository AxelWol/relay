//! The menu "•••" at each conversation in the list. Its place, its keys and the focus are in
//! `menu.js`, which both clients share.

use crate::{cards::CardOf, dom, face::Face, people::AddPeople, requests::block, settings::often, store::*, texts::{t, tn, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::{prefs::Change, view::ChannelView};
use relay_proto::{CategoryId, ChannelId, ChannelNotify, TeamInfo};
use serde_json::json;

/// The conversation, and the button that opened its menu: one conversation can stand in the list twice.
pub type Menu = Signal<Option<(ChannelId, String)>>;
#[derive(Clone, Copy, PartialEq)]
enum What { Info, Add, Category }
#[derive(Clone, Copy, PartialEq)]
enum Page { Main, Category, Notify }

#[component]
pub fn MenuButton(channel: ChannelId, name: String, mut menu: Menu) -> Element {
    let id = use_id();
    let mine = menu.read().as_ref().is_some_and(|m| m.1 == *id.read());
    let label = tv("menu.title", &[("name", &name)]);
    rsx! {
        button { id: "{id}", class: "plain toggle", "data-of": "{channel}", aria_haspopup: "menu", aria_expanded: "{mine}", aria_label: "{label}", title: "{label}",
            onclick: move |_| menu.set((!mine).then(|| (channel, val(id)))), "•••" }
    }
}

/// The open menu, and what it leads to. That stays when the menu closes or the entry moves away.
#[component]
pub fn ListMenu(mut menu: Menu, teams: Vec<TeamInfo>) -> Element {
    let mut dialog = use_signal(|| None::<(What, ChannelId)>);
    let task = use_task();
    let find = |id: ChannelId| SNAPSHOT.read().as_ref().and_then(|s| s.channels.iter().find(|c| c.id == id).cloned());
    let close = use_later(move |()| { dialog.set(None); dom::relay_menu_back(); });
    // Asked from here: the question outlives the menu.
    let leave = move |ch: ChannelId| {
        ask(t("details.leave_ask"), t("details.leave"), move |()| task.run(async move {
            let c = client()?;
            c.remove_member(ch, &c.me().await).await?;
            if *CURRENT.peek() == Some(ch) { open(None).await } else { refresh().await }
            dom::relay_menu_back();
            Ok(())
        }));
        menu.set(None);
    };
    let opened = menu().and_then(|(id, button)| Some((find(id)?, button)));
    let shown = dialog().and_then(|(what, id)| Some((what, find(id)?)));
    rsx! {
        Problem { text: (task.error)() }
        // A list of one: another button makes another menu.
        for (c, button) in opened {
            OpenMenu { key: "{button}", onleave: { let (id, mut leave) = (c.id, leave); move |()| leave(id) }, ondialog: { let id = c.id; move |what| { menu.set(None); dialog.set(Some((what, id))); } }, onclose: move |()| menu.set(None), c, button, task }
        }
        match shown {
            Some((What::Info, c)) => rsx! { Info { c, teams, onclose: close } },
            Some((What::Add, c)) => rsx! { AddPeople { c, onclose: close } },
            Some((What::Category, c)) => rsx! { NewCategory { channel: c.id, onclose: close } },
            None => rsx! {},
        }
    }
}

#[component]
fn Entry(onclick: EventHandler<()>, #[props(default)] checked: Option<bool>, #[props(default)] more: bool, #[props(default)] back: bool, children: Element) -> Element {
    rsx! {
        button { r#type: "button", tabindex: "-1", role: if checked.is_some() { "menuitemradio" } else { "menuitem" }, aria_checked: checked.map(|c| c.to_string()),
            aria_haspopup: if more { "menu" }, "data-back": if back { "true" }, onclick: move |_| onclick.call(()),
            if back { span { "aria-hidden": "true", "‹" } }
            if let Some(c) = checked { span { class: "tick", "aria-hidden": "true", if c { "✓" } } }
            span { class: "grow", {children} }
            if more { span { "aria-hidden": "true", "›" } }
        }
    }
}

#[component]
fn OpenMenu(c: ChannelView, button: String, task: Task, onclose: EventHandler<()>, ondialog: EventHandler<What>, onleave: EventHandler<()>) -> Element {
    let id = use_id();
    let mut page = use_signal(|| Page::Main);
    let mut before = use_signal(|| Page::Main);
    use_effect(move || {
        let now = page();
        if now != *before.peek() { before.set(now); dom::relay_menu_page(&id.peek()); }
    });
    use_drop(dom::relay_menu_closed);
    let Some(prefs) = SNAPSHOT.read().as_ref().map(|s| s.prefs.clone()) else { return rsx! {} };
    let ch = c.id;
    let star = prefs.favourites.contains(&ch);
    let now = prefs.categories.iter().find(|x| x.channels.contains(&ch)).cloned();
    let reading = CURRENT() == Some(ch);
    let run = move |f: std::pin::Pin<Box<dyn Future<Output = relay_client::Result<()>>>>| {
        // First the work: closing takes this part of the screen away.
        task.after(async move { let r = f.await; dom::relay_menu_back(); r });
        onclose.call(());
    };
    let sort = move |category: Option<CategoryId>| run(Box::pin(prefer(Change::Sort { channel: ch, category })));
    let notify = c.notify;
    let set_notify = move |v: String| run(Box::pin(async move {
        api("PUT", &format!("/v1/channels/{ch}/notify"), json!(ChannelNotify { app: v.parse().ok(), ..notify })).await?;
        refresh().await;
        Ok(())
    }));
    let app = notify.app.map(|n| n.to_string()).unwrap_or_default();
    let own = me();
    let others: Vec<_> = c.info.members.iter().filter(|m| c.info.kind == relay_proto::ChannelKind::Direct && !c.blocked && !m.bot && own.as_ref() != Some(&m.user)).cloned().collect();
    let one = if others.len() == 1 { others.into_iter().next() } else { None };
    let back = rsx! { Entry { back: true, onclick: move |()| page.set(Page::Main), {t("common.back")} } };
    rsx! {
        div { id: "{id}", class: "menu", popover: "manual", role: "menu", aria_label: tv("menu.title", &[("name", &c.title)]),
            onmounted: move |_| dom::relay_menu_open(&id.peek(), &button), oncancel: move |_| onclose.call(()),
            match page() {
                Page::Category => rsx! {
                    {back}
                    for x in prefs.categories { Entry { key: "{x.id}", checked: now.as_ref().is_some_and(|n| n.id == x.id), onclick: move |()| sort(Some(x.id)), "{x.name}" } }
                    Entry { onclick: move |()| ondialog.call(What::Category), {t("place.new")} " …" }
                    if now.is_some() { Entry { onclick: move |()| sort(None), {t("menu.take_out")} } }
                },
                Page::Notify => rsx! {
                    {back}
                    for (v, label) in [(String::new(), t("notify.default"))].into_iter().chain(often()) { Entry { key: "{v}", checked: v == app, onclick: move |()| set_notify(v.clone()), "{label}" } }
                },
                Page::Main => rsx! {
                    Entry { onclick: move |()| ondialog.call(What::Info), {t("menu.info")} }
                    if c.unread > 0 && !reading { Entry { onclick: move |()| run(Box::pin(async move { client()?.mark_read(ch).await?; refresh().await; Ok(()) })), {t("menu.read")} } }
                    Entry { onclick: move |()| run(Box::pin(prefer(Change::Favourite { channel: ch, on: !star }))), {t(if star { "menu.unfavourite" } else { "menu.favourite" })} }
                    Entry { more: true, onclick: move |()| page.set(Page::Category), {t("place.category")} if let Some(n) = &now { span { class: "quiet", ": {n.name}" } } }
                    Entry { more: true, onclick: move |()| page.set(Page::Notify), {t("set.notices")} }
                    if c.can.add && !c.info.archived { Entry { onclick: move |()| ondialog.call(What::Add), {t("add.title")} " …" } }
                    Entry { onclick: move |()| run(Box::pin(prefer(Change::Archive { channel: ch, on: true }))), {t("archive.put")} }
                    if let Some(m) = one { Entry { onclick: move |()| { block(m.user.to_string(), &m.display_name, task, dom::relay_menu_back); onclose.call(()) }, {t("block.do")} " …" } }
                    if !c.is_chat() { Entry { onclick: move |()| onleave.call(()), {t("details.leave")} " …" } }
                },
            }
        }
    }
}

/// What matters about a conversation, without opening it.
#[component]
fn Info(c: ChannelView, teams: Vec<TeamInfo>, onclose: Later) -> Element {
    let level = word(c.info.level);
    let team = teams.into_iter().find(|x| Some(x.id) == c.info.team);
    let category = SNAPSHOT.read().as_ref().and_then(|s| s.prefs.categories.iter().find(|x| x.channels.contains(&c.id)).map(|x| x.name.clone()));
    let some: Vec<_> = c.info.members.iter().take(8).cloned().collect();
    let rest = (c.info.member_count as usize).saturating_sub(some.len());
    let own = me();
    let others: Vec<_> = c.info.members.iter().filter(|m| c.info.kind == relay_proto::ChannelKind::Direct && own.as_ref() != Some(&m.user)).cloned().collect();
    let one = if others.len() == 1 { others.into_iter().next() } else { None };
    let keep = c.info.retention_days.map_or_else(|| t("details.forever"), |d| tv("details.days", &[("n", &d)]));
    rsx! {
        Dialog { title: c.title.clone(), onclose,
            if !c.info.topic.is_empty() { p { "{c.info.topic}" } }
            dl { class: "box facts",
                div { dt { {t("channel.level")} } dd { LevelText { level } } }
                if let Some(x) = team { div { dt { {t("channel.team")} } dd { "{x.name}" } } }
                if let Some(x) = category { div { dt { {t("place.category")} } dd { "{x}" } } }
                div { dt { {t("details.keep")} } dd { "{keep}" } }
            }
            if !c.other_servers.is_empty() { p { class: "hint", {tv("details.servers", &[("servers", &c.other_servers.join(", "))])} } }
            h3 { {t("details.people")} " ({c.info.member_count})" }
            ul { class: "plain-list",
                for m in some { li { key: "{m.user}", class: "row", Face { user: m.user.to_string(), name: m.display_name.clone(), avatar: m.avatar.clone(), size: "small" } span { class: "grow", "{m.display_name}" } } }
            }
            if let Some(m) = one { CardOf { user: m.user, name: m.display_name } }
            if rest > 0 { p { class: "quiet", "+ " {tn("details.group_people", rest, &[])} } }
        }
    }
}

#[component]
fn NewCategory(channel: ChannelId, onclose: Later) -> Element {
    let name = use_signal(String::new);
    let task = use_task();
    rsx! {
        Dialog { title: t("place.new"), onclose,
            Form { task, submit: t("place.create"),
                onsubmit: move |()| task.run(async move {
                    let id = CategoryId::new();
                    prefer(Change::Category { id, name: val(name).trim().to_owned() }).await?;
                    prefer(Change::Sort { channel, category: Some(id) }).await?;
                    onclose.call(());
                    Ok(())
                }),
                Field { label: t("place.new_name"), value: name, required: true, focus: true }
            }
        }
    }
}
