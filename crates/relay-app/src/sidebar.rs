//! List of conversations, new channels, teams, search.

use crate::{ui::Group as Boxed, admin::Admin, arrange::{ArchiveDialog, ArrangeDialog}, face::{Face, Logo}, lists::*, menu::{ListMenu, Menu, MenuButton}, platform, people::*, requests::{Notes, RequestsDialog}, settings::Settings, store::*, texts::{date_time, t, tn, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::{prefs::Change, view::{ChannelView, SearchResult}};
use relay_proto::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq)]
enum Open { Me, Requests, Archive, Arrange, Message, Channel, Discover, Teams, Search, Settings, Security, Admin }

/// Above 99 the number would only get wider.
fn capped(n: usize) -> String { if n > 99 { "99+".into() } else { n.to_string() } }

/// The number of unread messages. Screen readers hear all of it.
#[component]
fn Unread(n: usize, mentions: usize) -> Element {
    if n == 0 { return rsx! {} }
    rsx! {
        span { class: if mentions > 0 { "badge strong" } else { "badge" },
            span { "aria-hidden": "true", if mentions > 0 { "@" } "{capped(n)}" }
            span { class: "sr", ", " {tn("side.unread", n, &[])} if mentions > 0 { ", " {t("side.mentioned")} } }
        }
    }
}

/// A folded group still shows the open conversation, and at its heading how much is unread in all of them.
#[component]
fn Group(name: String, list: Vec<ChannelView>, twins: HashSet<String>, folded: bool, onfold: EventHandler<()>, menu: Menu) -> Element {
    let current = CURRENT();
    let (unread, mentions) = if folded { (list.iter().map(|c| c.unread).sum(), list.iter().map(|c| c.mentions).sum()) } else { (0, 0) };
    let shown: Vec<_> = list.into_iter().filter(|c| !folded || Some(c.id) == current).collect();
    rsx! {
        section { aria_label: "{name}",
            h2 {
                button { class: if unread > 0 { "fold news" } else { "fold" }, aria_expanded: "{!folded}", onclick: move |_| onfold.call(()),
                    Icon { name: fold(!folded), size: "18" }
                    span { class: "grow", "{name}" }
                    Unread { n: unread, mentions }
                }
            }
            if !shown.is_empty() { ul { for c in shown { Entry { key: "{c.id}", current: Some(c.id) == current, twin: twins.contains(&c.title), menu, c } } } }
        }
    }
}

#[component]
fn Entry(c: ChannelView, current: bool, twin: bool, menu: Menu) -> Element {
    let level = word(c.info.level);
    let channel = c.info.kind == ChannelKind::Channel;
    // One person: their picture. Several: letters of the names.
    let own = me();
    let others: Vec<_> = c.info.members.iter().filter(|m| own.as_ref() != Some(&m.user)).collect();
    let (user, avatar) = match others.as_slice() { [m] => (m.user.to_string(), m.avatar.clone()), _ => (c.id.to_string(), None) };
    rsx! {
        li { class: "item",
            button { class: if c.unread > 0 { "entry news" } else { "entry" }, aria_current: if current { "page" }, onclick: move |_| go(open(Some(c.id))),
                if channel { LevelIcon { level: level.clone() } } else { Face { user, name: c.title.clone(), avatar, size: "small" } }
                span { class: "grow", "{c.title}"
                    if twin { span { class: "quiet small", " " {tv("side.on_server", &[("server", &c.info.hub)])} } }
                    if channel { span { class: "sr", ", " {t(&format!("level.{level}"))} } }
                    if !c.typing.is_empty() { span { class: "quiet small", " …" } }
                }
                Unread { n: c.unread, mentions: c.mentions }
            }
            MenuButton { channel: c.id, name: c.title.clone(), menu }
        }
    }
}

#[component]
pub fn Sidebar() -> Element {
    let mut dialog = use_signal(|| None::<Open>);
    let menu: Menu = use_signal(|| None);
    let mut again = use_signal(|| 0);
    // What was just clicked, until it is stored: the list must not wait for the server.
    let mut clicked = use_signal(HashMap::<String, bool>::new);
    let bot = use_task();
    let cards = use_task();
    let teams = use_resource(move || async move { again(); get::<Vec<TeamInfo>>("/v1/teams").await.unwrap_or_default() });
    let close = use_later(move |()| { dialog.set(None); again += 1; });
    let reload = use_later(move |()| again += 1);
    let list = teams.read().clone().unwrap_or_default();
    let Some(s) = SNAPSHOT() else { return rsx! {} };
    let all: Vec<_> = s.channels.iter().filter(|c| !c.archived).cloned().collect();
    let find = |ids: &[ChannelId]| -> Vec<ChannelView> { ids.iter().filter_map(|id| all.iter().find(|c| c.id == *id)).cloned().collect() };
    let by_name = |mut l: Vec<ChannelView>| { l.sort_by_key(|c| c.title.to_lowercase()); l };
    let p = &s.prefs;
    let sorted: HashSet<_> = p.favourites.iter().chain(p.categories.iter().flat_map(|c| &c.channels)).copied().collect();
    let (direct, channels): (Vec<_>, Vec<_>) = all.iter().filter(|c| !sorted.contains(&c.id)).cloned().partition(ChannelView::is_chat);
    let mut groups: Vec<(String, String, Vec<ChannelView>)> = vec![("newest".into(), t("side.newest"), find(&s.newest)), ("favourites".into(), t("side.favourites"), by_name(find(&p.favourites)))];
    groups.extend(p.categories.iter().map(|x| (x.id.to_string(), x.name.clone(), by_name(find(&x.channels)))));
    // Two servers may each have a channel called "News".
    let mut names: HashMap<&str, HashSet<&str>> = HashMap::new();
    for c in all.iter().filter(|c| c.info.kind == ChannelKind::Channel) { names.entry(&c.title).or_default().insert(&c.info.hub); }
    let twins: HashSet<String> = names.iter().filter(|(_, hubs)| hubs.len() > 1).map(|(n, _)| (*n).to_owned()).collect();
    groups.extend(list.iter().map(|x| (x.id.to_string(), x.name.clone(), channels.iter().filter(|c| c.info.team == Some(x.id)).cloned().collect())));
    groups.push(("channels".into(), t("side.channels"), channels.into_iter().filter(|c| !list.iter().any(|x| Some(x.id) == c.info.team)).collect()));
    groups.push(("direct".into(), t("side.direct"), direct));
    groups.retain(|g| !g.2.is_empty());
    let is_folded = |id: &str| clicked.read().get(id).copied().unwrap_or_else(|| p.folded.iter().any(|x| x == id));
    let groups: Vec<_> = groups.into_iter().map(|(id, name, list)| (is_folded(&id), id, name, list)).collect();
    let mut fold = move |group: String, on: bool| {
        clicked.write().insert(group.clone(), on);
        go(async move {
            // If the server refuses, this device keeps the step and sends it again later.
            let _ = prefer(Change::Fold { group: group.clone(), on }).await;
            if clicked.try_peek().is_ok_and(|c| c.get(&group) == Some(&on)) { clicked.write().remove(&group); }
        });
    };
    let admin = s.me.role == ServerRole::Admin;
    let newcomer = s.me.role == ServerRole::Newcomer;
    let may = matches!(s.me.role, ServerRole::Member | ServerRole::Admin);
    let recoverable = ME.read().as_ref().is_some_and(|m| m["org_recovery"] == true);
    rsx! {
        nav { class: "side", aria_label: t("side.label"),
            header {
                Logo { server: s.server.clone(), size: "28" }
                span { class: "grow", strong { "{s.server.display_name}" } }
                button { class: "plain", "aria-keyshortcuts": "Control+K", onclick: move |_| dialog.set(Some(Open::Search)), {t("side.search")} }
            }
            if may { button { class: "primary new", onclick: move |_| dialog.set(Some(Open::Message)), {t("side.new_message")} } }
            div { class: "lists",
                ListMenu { menu, teams: list.clone() }
                Notes { onsecurity: move |()| dialog.set(Some(Open::Security)) }
                if !s.requests.is_empty() { button { class: "entry news requests", aria_haspopup: "dialog", onclick: move |_| dialog.set(Some(Open::Requests)), Icon { name: "add", size: "22" } span { class: "grow", {t("req.title")} } span { class: "badge", "{s.requests.len()}" } } }
                if newcomer { p { class: "hint", {t("side.newcomer")} } }
                else if s.channels.is_empty() { p { {t("side.empty")} } }
                for (folded, id, name, list) in groups {
                    Group { key: "{id}", name, list, twins: twins.clone(), folded, onfold: move |()| fold(id.clone(), !folded), menu }
                }
                {
                    rsx! { ul { class: "more",
                        if !s.channels.is_empty() { li { button { class: "link", onclick: move |_| dialog.set(Some(Open::Arrange)), {t("side.arrange")} } } }
                        if s.channels.iter().any(|c| c.archived) { li { button { class: "link", onclick: move |_| dialog.set(Some(Open::Archive)), {t("side.archive")} } } }
                        if may && (admin || !s.server.channels_by_admins) { li { button { class: "link", onclick: move |_| dialog.set(Some(Open::Channel)), {t("side.new_channel")} } } }
                        if may || newcomer { li { button { class: "link", onclick: move |_| dialog.set(Some(Open::Discover)), {t("side.discover")} } } }
                        if may && s.server.cards && !s.channels.iter().any(|c| c.community) { li { button { class: "link", onclick: move |_| cards.run(async { let id = client()?.community().await?; open(Some(id)).await; Ok(()) }), {t("card.community")} } Problem { text: (cards.error)() } } }
                        if may { li { button { class: "link", onclick: move |_| dialog.set(Some(Open::Teams)), {t("side.teams")} } } }
                        if s.server.welcome_bot && !s.channels.iter().any(|c| c.bot) { li { button { class: "link", onclick: move |_| bot.run(ask_bot(false)), {t("help.ask_bot")} } Problem { text: (bot.error)() } } }
                        if admin { li { button { class: "link", onclick: move |_| dialog.set(Some(Open::Admin)), {t("side.admin")} } } }
                    } }
                }
            }
            footer {
                button { class: "face-button", aria_label: "{s.me.display_name}", title: "{s.me.display_name}", onclick: move |_| dialog.set(Some(Open::Me)), Face { user: s.me.user.to_string(), name: s.me.display_name.clone(), avatar: s.me.avatar.clone() } }
                span { class: "grow", "{s.me.display_name}" br {} span { class: "quiet small", {short(&s.me.user)} } }
                button { class: "plain", onclick: move |_| dialog.set(Some(Open::Settings)), {t("side.settings")} }
                if recoverable { button { class: "link small full", onclick: move |_| dialog.set(Some(Open::Security)), {t("side.recoverable")} } }
            }
            match dialog() {
                Some(Open::Me) => rsx! { PersonDialog { who: Someone { user: s.me.user.clone(), name: s.me.display_name.clone() }, onclose: close } },
                Some(Open::Requests) => rsx! { RequestsDialog { onclose: close } },
                Some(Open::Archive) => rsx! { ArchiveDialog { onclose: close } },
                Some(Open::Arrange) => rsx! { ArrangeDialog { onclose: close } },
                Some(Open::Message) => rsx! { NewMessage { onclose: close } },
                Some(Open::Channel) => rsx! { NewChannel { teams: list, onclose: close } },
                Some(Open::Discover) => rsx! { Discover { onclose: close } },
                Some(Open::Teams) => rsx! { Teams { teams: list, reload, onclose: close } },
                Some(Open::Search) => rsx! { Search { onclose: close } },
                Some(Open::Admin) => rsx! { Admin { onclose: close } },
                Some(Open::Settings) => rsx! { Settings { onclose: close } },
                Some(Open::Security) => rsx! { Settings { at: "security", onclose: close } },
                None => rsx! {},
            }
        }
    }
}

#[component]
fn NewChannel(teams: Vec<TeamInfo>, onclose: Later) -> Element {
    let name = use_signal(String::new);
    let topic = use_signal(String::new);
    let mut team = use_signal(String::new);
    let mut level = use_signal(|| SecurityLevel::Protected);
    let mut vis = use_signal(|| Visibility::Private);
    let mut fed = use_signal(|| false);
    let mut fresh = use_signal(|| false);
    let mut stay = use_signal(|| false);
    let task = use_task();
    let in_team = !team.read().is_empty();
    let visibility = if level() != SecurityLevel::Open || (vis() == Visibility::Team && !in_team) { Visibility::Private } else { vis() };
    let can_fed = level() != SecurityLevel::Confidential && visibility != Visibility::Team;
    let go = move |()| task.run(async move {
        let r = CreateChannel {
            kind: ChannelKind::Channel, team: team.peek().parse().ok(), name: val(name), topic: val(topic), visibility, level: *level.peek(),
            federated: *fed.peek() && can_fed, members: vec![], intro: String::new(), newcomers: *fresh.peek() && visibility == Visibility::Public, keys_stay: *stay.peek() && *level.peek() == SecurityLevel::Confidential,
        };
        let id = client()?.create_channel(r).await?;
        onclose.call(());
        open(Some(id)).await;
        Ok(())
    });
    let levels = [SecurityLevel::Protected, SecurityLevel::Confidential, SecurityLevel::Open].map(|l| {
        let w = word(l);
        Item { value: l, text: Some(t(&format!("level.{w}_text"))), label: rsx! { LevelText { level: w } } }
    });
    let mut who = vec![Item { value: Visibility::Private, label: rsx! { {t("channel.private")} }, text: None }];
    if in_team { who.push(Item { value: Visibility::Team, label: rsx! { {t("channel.team_vis")} }, text: None }) }
    who.push(Item { value: Visibility::Public, label: rsx! { {t("channel.public")} }, text: None });
    rsx! {
        Dialog { title: t("channel.title"), onclose,
            Form { look: "stick", task, onsubmit: go, submit: t("channel.create"),
                Field { label: t("channel.name"), value: name, required: true, focus: true }
                Field { label: t("channel.topic"), value: topic, optional: true }
                if !teams.is_empty() {
                    Select { label: t("channel.team"), value: team(), onchange: move |v| team.set(v), options: [(String::new(), t("channel.no_team"))].into_iter().chain(teams.iter().map(|x| (x.id.to_string(), x.name.clone()))).collect::<Vec<_>>() }
                }
                Boxed {
                    div {
                        Choice { label: t("channel.level"), value: level(), onchange: move |v| level.set(v), options: levels.to_vec() }
                        p { class: "hint", {t("channel.level_fixed")} }
                    }
                }
                if level() == SecurityLevel::Confidential { Boxed { Check { label: t("channel.keys_stay"), hint: t("channel.keys_stay_hint"), checked: stay(), onchange: move |v| stay.set(v) } } }
                else { Boxed {
                if level() == SecurityLevel::Open { div { Choice { label: t("channel.who"), value: visibility, onchange: move |v| vis.set(v), options: who } } }
                if can_fed { Check { label: t("channel.federated"), hint: t("channel.federated_hint"), checked: fed(), onchange: move |v| fed.set(v) } }
                // Last: what appears only now must not push another box away from under the pointer.
                if visibility == Visibility::Public { Check { label: t("channel.newcomers"), hint: t("channel.newcomers_hint"), checked: fresh(), onchange: move |v| fresh.set(v) } }
                } }
            }
        }
    }
}

#[component]
fn Discover(onclose: Later) -> Element {
    let q = use_signal(String::new);
    let task = use_task();
    let list = use_resource(move || async move {
        let q = q();
        platform::sleep(200).await;
        get::<Vec<ChannelInfo>>(&format!("/v1/channels/discover?q={}", relay_client::http::escape(&q))).await
    });
    // Other servers may take longer; what is here appears at once.
    let away = use_resource(move || async move {
        let q = q();
        platform::sleep(400).await;
        get::<FoundElsewhere>(&format!("/v1/channels/discover/elsewhere?q={}", relay_client::http::escape(&q))).await.unwrap_or_default()
    });
    let join = move |id: ChannelId, hub: String| task.run(async move {
        client()?.join(id, &hub).await?;
        refresh().await;
        onclose.call(());
        open(Some(id)).await;
        Ok(())
    });
    let found = list.read();
    let error = match &*found { Some(Err(e)) => Some(crate::texts::error(e)), _ => (task.error)() };
    let mut found: Vec<ChannelInfo> = match &*found { Some(Ok(v)) => v.clone(), _ => vec![] };
    let others = away.read().clone();
    let silent = others.as_ref().map(|a| a.silent.join(", ")).unwrap_or_default();
    let ready = others.is_some() && matches!(&*list.read(), Some(Ok(_)));
    for c in others.unwrap_or_default().channels { if !found.iter().any(|x| x.id == c.id) { found.push(c) } }
    let none = ready && found.is_empty();
    let own = SNAPSHOT.read().as_ref().map(|s| s.server.server.clone()).unwrap_or_default();
    let about = |c: &ChannelInfo| [tn("discover.people", c.member_count as usize, &[]), c.topic.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
    let mine: Vec<ChannelId> = SNAPSHOT.read().iter().flat_map(|s| s.channels.iter().map(|c| c.info.id)).collect();
    rsx! {
        Dialog { title: t("discover.title"), onclose,
            Field { label: t("discover.label"), value: q, focus: true }
            Problem { text: error }
            p { role: "status", class: "hint", if none { {t("discover.none")} } if (task.busy)() { {t("common.working")} } }
            ul { class: "box",
                for c in found {
                    li { key: "{c.id}", class: "row",
                        LevelIcon { level: word(c.level) }
                        span { class: "grow", strong { "{c.name}" } if c.hub != own { " " span { class: "tag", {tv("side.on_server", &[("server", &c.hub)])} } } br {} span { class: "quiet", {about(&c)} } }
                        if mine.contains(&c.id) {
                            button { aria_label: tv("discover.open", &[("name", &c.name)]), onclick: move |_| { onclose.call(()); go(open(Some(c.id))) }, {t("discover.open_short")} }
                        } else {
                            button { class: "primary", aria_label: tv("discover.join", &[("name", &c.name)]), onclick: { let hub = c.hub.clone(); move |_| join(c.id, hub.clone()) }, {t("discover.join_short")} }
                        }
                    }
                }
            }
            if !silent.is_empty() { p { class: "hint", {tv("discover.silent", &[("servers", &silent)])} } }
        }
    }
}

#[component]
fn Teams(teams: Vec<TeamInfo>, reload: Later, onclose: EventHandler<()>) -> Element {
    let mut name = use_signal(String::new);
    let mut shown = use_signal(|| None::<TeamId>);
    let mut adding = use_signal(|| false);
    let task = use_task();
    let server_admin = SNAPSHOT.read().as_ref().is_some_and(|s| s.me.role == ServerRole::Admin);
    let may = server_admin || SNAPSHOT.read().as_ref().is_some_and(|s| !s.server.teams_by_admins);
    rsx! {
        Dialog { title: t("teams.title"), onclose,
            if teams.is_empty() { p { {t("teams.none")} } }
            ul { class: "box",
                for x in teams {
                    li { key: "{x.id}",
                        button { class: "row", aria_expanded: "{shown() == Some(x.id)}", onclick: move |_| { let v = if *shown.peek() == Some(x.id) { None } else { Some(x.id) }; shown.set(v) },
                            strong { class: "grow", "{x.name}" } Icon { name: fold(shown() == Some(x.id)) }
                        }
                        if shown() == Some(x.id) { div { class: "inside", TeamMembers { id: x.id, name: x.name.clone(), admin: server_admin || x.my_role == Some(Role::Admin), leave: x.my_role.is_some(), reload } } }
                    }
                }
            }
            if may {
                div { class: "toolbar",
                    Adder { label: t("teams.new"), open: adding,
                        Form { look: "inline", task, submit: t("teams.create"),
                            onsubmit: move |()| task.run(async move { api("POST", "/v1/teams", json!({ "name": val(name) })).await?; name.set(String::new()); adding.set(false); reload.call(()); Ok(()) }),
                            Field { label: t("teams.name"), value: name, required: true, focus: true }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn TeamMembers(id: TeamId, name: String, admin: bool, leave: bool, reload: Later) -> Element {
    let q = use_signal(String::new);
    let list = use_pages::<Member>(move || Some(query(&format!("/v1/teams/{id}/members"), &[("q", &q())])));
    let task = use_task();
    let change = move |user: UserAddr, role: Value| task.after(async move {
        let leaving = role.is_null() && me().as_ref() == Some(&user);
        api("PUT", &format!("/v1/teams/{id}/members"), json!({ "username": user.name(), "role": role })).await?;
        // Who left may no longer look at the members.
        if !leaving { list.reload().await; }
        reload.call(());
        Ok(())
    });
    let onchange = use_later(move |()| go(list.reload()));
    let own = me();
    let total = (list.total)();
    rsx! {
        if total > 20 || !q.read().is_empty() { Field { label: t("details.find"), value: q } }
        Problem { text: (task.error)().or_else(|| (list.error)()) }
        ul { class: "plain-list", aria_label: tv("teams.members", &[("name", &name)]),
            for m in list.items.read().iter() {
                li { key: "{m.user}", class: "row",
                    span { class: "grow", "{m.display_name} " span { class: "quiet", {short(&m.user)} } }
                    if admin {
                        Select { hide_label: true, label: tv("details.role", &[("name", &m.display_name)]), value: word(m.role), options: roles(&["reader", "member", "admin"]), onchange: { let u = m.user.clone(); move |r: String| change(u.clone(), json!(r)) } }
                    } else { {t(&format!("role.{}", word(m.role)))} }
                    if admin && own.as_ref() != Some(&m.user) {
                        IconButton { icon: "close", label: tv("details.remove", &[("name", &m.display_name)]),
                            onclick: { let u = m.user.clone(); let q = tv("details.remove", &[("name", &m.display_name)]); move |()| { let u = u.clone(); ask(format!("{q}?"), t("common.remove"), move |()| change(u.clone(), Value::Null)) } },
                        }
                    }
                }
            }
        }
        More { shown: list.items.read().len(), total, loaded: (list.loaded)(), onmore: move |()| list.more() }
        if admin { PersonPicker { label: t("teams.add"), exclude: list.items.read().iter().map(|m| m.user.clone()).collect::<Vec<_>>(), focus: false, onpick: move |s: Someone| change(s.user, json!("member")) } }
        GroupAccess { kind: "teams", id: id.to_string(), admin, onchange }
        if let (true, Some(own)) = (leave, own) { button { onclick: move |_| { let own = own.clone(); ask(t("teams.leave"), t("teams.leave"), move |()| change(own.clone(), Value::Null)) }, {t("teams.leave")} } }
    }
}

#[component]
fn Search(onclose: EventHandler<()>) -> Element {
    let q = use_signal(String::new);
    let mut archive = use_signal(|| false);
    let mut list = use_signal(|| None::<Vec<SearchResult>>);
    let task = use_task();
    rsx! {
        Dialog { title: t("search.title"), onclose, look: "wide",
            Form { task, submit: t("search.title"), onsubmit: move |()| task.run(async move { list.set(Some(client()?.search(&val(q), val(archive)).await?)); Ok(()) }),
                Field { label: t("search.label"), hint: t("search.hint"), value: q, required: true, focus: true }
                Check { label: t("search.archive"), checked: archive(), onchange: move |v| archive.set(v) }
            }
            p { role: "status", if let Some(l) = list.read().as_ref() { {tn("search.count", l.len(), &[])} } }
            ul { class: "box",
                for r in list().unwrap_or_default() {
                    li { key: "{r.id}",
                        button { class: "row result", onclick: move |_| { onclose.call(()); go(open_at(r.channel, r.id)); },
                            span { class: "quiet", "{r.channel_title}" if r.archived { " (" {t("search.in_archive")} ")" } ", " {date_time(r.at)} }
                            span { strong { "{r.sender_name}" } " " {r.body.chars().take(200).collect::<String>()} }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_numbers_stay_short() {
        assert_eq!([1, 99, 100, 1234].map(capped), ["1", "99", "99+", "99+"]);
    }
}
