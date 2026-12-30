//! List of conversations, new channels, teams, search.

use crate::{admin::Admin, lists::*, platform, people::*, settings::Settings, store::*, texts::{date_time, t, tn, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::view::{ChannelView, SearchResult};
use relay_proto::*;
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq)]
enum Open { Message, Channel, Discover, Teams, Search, Settings, Admin }

#[component]
fn Entry(c: ChannelView, current: bool) -> Element {
    let level = word(c.info.level);
    let channel = c.info.kind == ChannelKind::Channel;
    rsx! {
        li {
            button { class: "entry", aria_current: if current { "page" }, onclick: move |_| go(open(Some(c.id))),
                if channel { LevelIcon { level: level.clone() } }
                span { class: "grow", "{c.title}"
                    if channel { span { class: "sr", ", " {t(&format!("level.{level}"))} } }
                    if !c.typing.is_empty() { span { class: "quiet small", " …" } }
                }
                if c.unread > 0 {
                    span { class: if c.mentions > 0 { "badge strong" } else { "badge" },
                        span { "aria-hidden": "true", if c.mentions > 0 { "@" } "{c.unread}" }
                        span { class: "sr", ", " {tn("side.unread", c.unread, &[])} if c.mentions > 0 { ", " {t("side.mentioned")} } }
                    }
                }
            }
        }
    }
}

#[component]
pub fn Sidebar() -> Element {
    let mut dialog = use_signal(|| None::<Open>);
    let mut again = use_signal(|| 0);
    let teams = use_resource(move || async move { again(); get::<Vec<TeamInfo>>("/v1/teams").await.unwrap_or_default() });
    let close = use_later(move |()| { dialog.set(None); again += 1; });
    let reload = use_later(move |()| again += 1);
    let list = teams.read().clone().unwrap_or_default();
    let Some(s) = SNAPSHOT() else { return rsx! {} };
    let current = CURRENT();
    let (direct, channels): (Vec<_>, Vec<_>) = s.channels.iter().cloned().partition(|c| c.info.kind == ChannelKind::Direct);
    let mut groups: Vec<(String, Vec<ChannelView>)> = list.iter().map(|x| (x.name.clone(), channels.iter().filter(|c| c.info.team == Some(x.id)).cloned().collect())).collect();
    groups.push((t("side.channels"), channels.into_iter().filter(|c| !list.iter().any(|x| Some(x.id) == c.info.team)).collect()));
    groups.push((t("side.direct"), direct));
    groups.retain(|g| !g.1.is_empty());
    let admin = s.me.role == ServerRole::Admin;
    let newcomer = s.me.role == ServerRole::Newcomer;
    let may = matches!(s.me.role, ServerRole::Member | ServerRole::Admin);
    let recoverable = ME.read().as_ref().is_some_and(|m| m["org_recovery"] == true);
    rsx! {
        nav { class: "side", aria_label: t("side.label"),
            header {
                img { src: crate::ICON, alt: "", width: "28", height: "28" }
                span { class: "grow", strong { "{s.server.display_name}" } }
                button { class: "plain", "aria-keyshortcuts": "Control+K", onclick: move |_| dialog.set(Some(Open::Search)), {t("side.search")} }
            }
            if may { button { class: "primary new", onclick: move |_| dialog.set(Some(Open::Message)), {t("side.new_message")} } }
            div { class: "lists",
                if newcomer { p { class: "hint", {t("side.newcomer")} } }
                else if s.channels.is_empty() { p { {t("side.empty")} } }
                for (name, list) in groups {
                    section { key: "{name}",
                        h2 { "{name}" }
                        ul { for c in list { Entry { key: "{c.id}", current: Some(c.id) == current, c } } }
                    }
                }
                if may || newcomer {
                    ul { class: "more",
                        if may && (admin || !s.server.channels_by_admins) { li { button { class: "link", onclick: move |_| dialog.set(Some(Open::Channel)), {t("side.new_channel")} } } }
                        li { button { class: "link", onclick: move |_| dialog.set(Some(Open::Discover)), {t("side.discover")} } }
                        if may { li { button { class: "link", onclick: move |_| dialog.set(Some(Open::Teams)), {t("side.teams")} } } }
                        if admin { li { button { class: "link", onclick: move |_| dialog.set(Some(Open::Admin)), {t("side.admin")} } } }
                    }
                }
            }
            footer {
                span { class: "grow", "{s.me.display_name}" br {} span { class: "quiet small", {short(&s.me.user)} } }
                button { class: "plain", onclick: move |_| dialog.set(Some(Open::Settings)), {t("side.settings")} }
                if recoverable { button { class: "link small full", onclick: move |_| dialog.set(Some(Open::Settings)), {t("side.recoverable")} } }
            }
            match dialog() {
                Some(Open::Message) => rsx! { NewMessage { onclose: close } },
                Some(Open::Channel) => rsx! { NewChannel { teams: list, onclose: close } },
                Some(Open::Discover) => rsx! { Discover { onclose: close } },
                Some(Open::Teams) => rsx! { Teams { teams: list, reload, onclose: close } },
                Some(Open::Search) => rsx! { Search { onclose: close } },
                Some(Open::Admin) => rsx! { Admin { onclose: close } },
                Some(Open::Settings) => rsx! { Settings { onclose: close } },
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
    let task = use_task();
    let in_team = !team.read().is_empty();
    let visibility = if level() != SecurityLevel::Open || (vis() == Visibility::Team && !in_team) { Visibility::Private } else { vis() };
    let can_fed = level() != SecurityLevel::Confidential && visibility != Visibility::Team;
    let go = move |()| task.run(async move {
        let r = CreateChannel {
            kind: ChannelKind::Channel, team: team.peek().parse().ok(), name: val(name), topic: val(topic), visibility, level: *level.peek(),
            federated: *fed.peek() && can_fed, members: vec![], newcomers: *fresh.peek() && visibility == Visibility::Public,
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
            Form { task, onsubmit: go, submit: t("channel.create"),
                Field { label: t("channel.name"), value: name, required: true, focus: true }
                Field { label: t("channel.topic"), value: topic, optional: true }
                if !teams.is_empty() {
                    Select { label: t("channel.team"), value: team(), onchange: move |v| team.set(v), options: [(String::new(), t("channel.no_team"))].into_iter().chain(teams.iter().map(|x| (x.id.to_string(), x.name.clone()))).collect::<Vec<_>>() }
                }
                Choice { label: t("channel.level"), value: level(), onchange: move |v| level.set(v), options: levels.to_vec() }
                p { class: "hint", {t("channel.level_fixed")} }
                if level() == SecurityLevel::Open { Choice { label: t("channel.who"), value: visibility, onchange: move |v| vis.set(v), options: who } }
                if visibility == Visibility::Public { Check { label: t("channel.newcomers"), hint: t("channel.newcomers_hint"), checked: fresh(), onchange: move |v| fresh.set(v) } }
                if can_fed { Check { label: t("channel.federated"), hint: t("channel.federated_hint"), checked: fed(), onchange: move |v| fed.set(v) } }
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
    let join = move |id: ChannelId| task.run(async move {
        let c = client()?;
        c.add_member(id, &c.me().await, Role::Member).await?;
        c.poll(0).await?;
        onclose.call(());
        open(Some(id)).await;
        Ok(())
    });
    let found = list.read();
    let error = match &*found { Some(Err(e)) => Some(crate::texts::error(e)), _ => (task.error)() };
    let found: Vec<ChannelInfo> = match &*found { Some(Ok(v)) => v.clone(), _ => vec![] };
    let none = matches!(&*list.read(), Some(Ok(v)) if v.is_empty());
    let mine: Vec<ChannelId> = SNAPSHOT.read().iter().flat_map(|s| s.channels.iter().map(|c| c.info.id)).collect();
    rsx! {
        Dialog { title: t("discover.title"), onclose,
            Field { label: t("discover.label"), value: q, focus: true }
            Problem { text: error }
            p { role: "status", class: "hint", if none { {t("discover.none")} } }
            ul { class: "plain-list",
                for c in found {
                    li { key: "{c.id}", class: "row",
                        LevelIcon { level: word(c.level) }
                        span { class: "grow", strong { "{c.name}" } br {} span { class: "quiet", "{c.topic}" } }
                        if mine.contains(&c.id) {
                            button { onclick: move |_| { onclose.call(()); go(open(Some(c.id))) }, {tv("discover.open", &[("name", &c.name)])} }
                        } else {
                            button { onclick: move |_| join(c.id), {tv("discover.join", &[("name", &c.name)])} }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Teams(teams: Vec<TeamInfo>, reload: Later, onclose: EventHandler<()>) -> Element {
    let mut name = use_signal(String::new);
    let mut shown = use_signal(|| None::<TeamId>);
    let task = use_task();
    let server_admin = SNAPSHOT.read().as_ref().is_some_and(|s| s.me.role == ServerRole::Admin);
    let may = server_admin || SNAPSHOT.read().as_ref().is_some_and(|s| !s.server.teams_by_admins);
    rsx! {
        Dialog { title: t("teams.title"), onclose,
            if teams.is_empty() { p { {t("teams.none")} } }
            for x in teams {
                section { key: "{x.id}",
                    h3 { button { class: "link", aria_expanded: "{shown() == Some(x.id)}", onclick: move |_| { let v = if *shown.peek() == Some(x.id) { None } else { Some(x.id) }; shown.set(v) }, "{x.name}" } }
                    if shown() == Some(x.id) { TeamMembers { id: x.id, name: x.name.clone(), admin: server_admin || x.my_role == Some(Role::Admin), leave: x.my_role.is_some(), reload } }
                }
            }
            if may {
            h3 { {t("teams.create")} }
            Form { task, submit: t("teams.create"),
                onsubmit: move |()| task.run(async move { api("POST", "/v1/teams", json!({ "name": val(name) })).await?; name.set(String::new()); reload.call(()); Ok(()) }),
                Field { label: t("teams.name"), value: name, required: true }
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
                        button { class: "plain",
                            onclick: { let u = m.user.clone(); let q = tv("details.remove", &[("name", &m.display_name)]); move |_| { let u = u.clone(); ask(format!("{q}?"), t("common.remove"), move |()| change(u.clone(), Value::Null)) } },
                            {tv("details.remove", &[("name", &m.display_name)])}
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
    let mut list = use_signal(|| None::<Vec<SearchResult>>);
    let task = use_task();
    rsx! {
        Dialog { title: t("search.title"), onclose, wide: true,
            Form { task, submit: t("search.title"), onsubmit: move |()| task.run(async move { list.set(Some(client()?.search(&val(q)).await?)); Ok(()) }),
                Field { label: t("search.label"), hint: t("search.hint"), value: q, required: true, focus: true }
            }
            p { role: "status", if let Some(l) = list.read().as_ref() { {tn("search.count", l.len(), &[])} } }
            ul { class: "plain-list",
                for r in list().unwrap_or_default() {
                    li { key: "{r.id}",
                        button { class: "row result", onclick: move |_| { onclose.call(()); go(open_at(r.channel, r.id)); },
                            span { class: "quiet", "{r.channel_title}, " {date_time(r.at)} }
                            span { strong { "{r.sender_name}" } " " {r.body.chars().take(200).collect::<String>()} }
                        }
                    }
                }
            }
        }
    }
}
