//! What a conversation is, who is in it, how long it is kept.

use crate::{arrange::Place, cards::FaceButton, dom, face::Face, lists::*, people::*, settings::often, store::*, texts::{t, tv, when}, ui::*};
use dioxus::prelude::*;
use relay_client::view::{ChannelView, Comparison};
use relay_proto::*;
use serde_json::json;

#[component]
pub fn Details(c: ChannelView, onclose: EventHandler<()>, onperson: EventHandler<Someone>) -> Element {
    let task = use_task();
    let ch = c.id;
    let level = word(c.info.level);
    let channel = !c.is_chat();
    let own = me();
    let q = use_signal(String::new);
    let mut many = use_signal(|| 50_usize);
    let mut adding = use_signal(|| false);
    let added = use_later(move |()| adding.set(false));
    // Of large channels, this device knows only a part of the people.
    let large = c.info.is_partial();
    let paged = use_pages::<Member>(use_reactive!(|(large,)| large.then(|| query(&format!("/v1/channels/{ch}/members"), &[("q", &q())]))));
    use_effect(move || { q(); many.set(50); });
    let reload = move || async move { refresh().await; if large { paged.reload().await; } };
    let onchange = use_later(move |()| go(reload()));
    let set_role = move |u: UserAddr, r: String| task.after(async move {
        let r: Role = serde_json::from_value(json!(r)).map_err(|_| relay_client::Error::Invalid("unknown", "role"))?;
        client()?.set_role(ch, &u, r).await?;
        reload().await;
        Ok(())
    });
    let remove = move |u: UserAddr| task.run(async move { client()?.remove_member(ch, &u).await?; reload().await; Ok(()) });
    let leave = move |()| task.run(async move { let c = client()?; c.remove_member(ch, &c.me().await).await?; open(None).await; Ok(()) });
    let word_ = q.read().trim().to_lowercase();
    let (people, total) = if large { (paged.items.read().clone(), (paged.total)()) } else {
        let known: Vec<_> = c.info.members.iter().filter(|m| word_.is_empty() || m.display_name.to_lowercase().contains(&word_) || m.user.to_string().contains(&word_)).cloned().collect();
        let n = known.len();
        (known.into_iter().take(many()).collect(), n)
    };
    let shown = people.len();
    let exclude: Vec<_> = people.iter().map(|m| m.user.clone()).collect();
    let groups = channel && SNAPSHOT.read().as_ref().is_some_and(|s| s.server.server == c.info.hub && matches!(s.me.role, ServerRole::Member | ServerRole::Admin));
    rsx! {
        aside { class: "details", aria_label: t("details.title"), onkeydown: move |e| if e.key() == Key::Escape { onclose.call(()) },
            header {
                h2 { id: "details-title", tabindex: "-1", class: "grow", onmounted: move |_| dom::relay_focus("details-title"), {t("details.title")} }
                CloseButton { onclick: move |()| onclose.call(()) }
            }
            p { LevelText { level: level.clone() } }
            p { {t(&format!("level.{level}_text"))} }
            if c.info.keys_stay { p { {t("details.keys_stay")} } }
            if !c.other_servers.is_empty() { p { {tv("details.servers", &[("servers", &c.other_servers.join(", "))])} } }
            h3 { {t("details.people")} " ({c.info.member_count})" }
            if c.info.member_count > 20 { Field { label: t("details.find"), value: q } }
            Problem { text: (task.error)().or_else(|| (paged.error)()) }
            ul { class: "plain-list",
                for m in people {
                    li { key: "{m.user}", class: "row",
                        FaceButton { onclick: { let m = m.clone(); move |()| onperson.call(Someone { user: m.user.clone(), name: m.display_name.clone() }) }, Face { user: m.user.to_string(), name: m.display_name.clone(), avatar: m.avatar.clone() } }
                        button { class: "link grow", onclick: { let m = m.clone(); move |_| onperson.call(Someone { user: m.user.clone(), name: m.display_name.clone() }) },
                            "{m.display_name}" if own.as_ref() == Some(&m.user) { " (" {t("common.you")} ")" } br {} span { class: "quiet small", {short(&m.user)} }
                        }
                        if m.bot { span { class: "tag", {t("role.bot")} } }
                        if m.guest { span { class: "tag", {t("role.guest")} } }
                        if channel {
                            if c.can.settings && own.as_ref() != Some(&m.user) {
                                Select { hide_label: true, label: tv("details.role", &[("name", &m.display_name)]), value: word(m.role), options: roles(&["reader", "member", "admin"]), onchange: { let u = m.user.clone(); move |r| set_role(u.clone(), r) } }
                            } else { span { class: "small", {t(&format!("role.{}", word(m.role)))} } }
                        }
                        if c.can.remove && own.as_ref() != Some(&m.user) {
                            IconButton { icon: "close", label: tv("details.remove", &[("name", &m.display_name)]),
                                onclick: { let m = m.clone(); move |()| { let u = m.user.clone(); ask(tv("details.remove_ask", &[("name", &m.display_name)]), t("common.remove"), move |()| remove(u.clone())) } },
                            }
                        }
                    }
                }
            }
            if !c.info.invited.is_empty() {
                ul { class: "plain-list",
                    for i in c.info.invited.clone() {
                        li { key: "{i.user}", class: "row",
                            span { class: "grow", "{i.display_name}" br {} span { class: "quiet small", {short(&i.user)} } } span { class: "tag", {t("req.asked")} }
                            if c.can.remove { IconButton { icon: "close", label: tv("details.remove", &[("name", &i.display_name)]), onclick: { let u = i.user.clone(); move |()| remove(u.clone()) } } }
                        }
                    }
                }
            }
            if c.info.member_count > 20 { More { shown, total, loaded: !large || (paged.loaded)(), onmore: move |()| if large { paged.more() } else { many += 50 } } }
            if c.can.add && !channel { button { onclick: move |_| adding.set(true), {t("add.title")} " …" } }
            if adding() { AddPeople { c: c.clone(), onclose: added } }
            if c.can.add && channel {
                PersonPicker { label: t("details.add"), hint: c.info.federated.then(|| t("new.hint")), exclude, focus: false,
                    onpick: move |s: Someone| task.run(async move { client()?.add_member(ch, &s.user, Role::Member).await?; reload().await; Ok(()) }) }
            }
            p { role: "status", class: "hint", if (task.busy)() { {t("common.working")} } }
            if groups { GroupAccess { kind: "channels", id: ch.to_string(), admin: c.can.settings, onchange } }
            Place { c: c.clone() }
            div { class: "box more-box",
                Notices { c: c.clone() }
                if c.info.level != SecurityLevel::Open { Compare { key: "{ch}", ch } }
                if c.can.settings { Edit { c: c.clone() } }
                if c.can.settings && c.info.level == SecurityLevel::Open { Webhook { ch } }
            }
            if channel { button { onclick: move |_| ask(t("details.leave_ask"), t("details.leave"), leave), {t("details.leave")} } }
        }
    }
}

/// A number that is the same for everybody who sees the same conversation.
#[component]
fn Compare(ch: ChannelId) -> Element {
    let mut open = use_signal(|| false);
    let mut now = use_signal(|| None::<Comparison>);
    // Follows the conversation while it is open.
    use_effect(move || {
        let _ = TIMELINE.read();
        if open() { spawn(async move { if let Ok(c) = client() { now.set(c.comparison(ch).await); } }); }
    });
    rsx! {
        details { ontoggle: move |_| open.toggle(),
            summary { {t("details.compare")} }
            p { {t("details.compare_text")} }
            if let Some(n) = now() {
                p { class: "code", role: "group", aria_label: t("details.compare_number"), "{n.number}" }
                p { class: "hint", {tv("details.compare_at", &[("time", &when(n.at))])} }
            }
        }
    }
}

#[component]
fn Notices(c: ChannelView) -> Element {
    let ch = c.id;
    let mut chosen = use_signal(|| None::<ChannelNotify>);
    let now = chosen().unwrap_or(c.notify);
    let task = use_task();
    let mut change = move |n: ChannelNotify| {
        chosen.set(Some(n));
        task.after(async move {
            let n = chosen.try_peek().ok().and_then(|c| *c).unwrap_or(n);
            let r = api("PUT", &format!("/v1/channels/{ch}/notify"), json!(n)).await;
            if r.is_err() && let Ok(mut c) = chosen.try_write() { *c = None; }
            r.map(drop)
        });
    };
    let options: Vec<_> = [(String::new(), t("notify.default"))].into_iter().chain(often()).collect();
    let mail = SNAPSHOT.read().as_ref().is_some_and(|s| s.server.email_notices);
    let shown = |n: Option<Notify>| n.map(|n| n.to_string()).unwrap_or_default();
    rsx! {
        details {
            summary { {t("details.notify")} }
            Select { label: t("set.notice_app"), value: shown(now.app), options: options.clone(), onchange: move |v: String| change(ChannelNotify { app: v.parse().ok(), ..now }) }
            if mail { Select { label: t("set.notice_mail"), value: shown(now.mail), options, onchange: move |v: String| change(ChannelNotify { mail: v.parse().ok(), ..now }) } }
            Problem { text: (task.error)() }
        }
    }
}

#[component]
fn Edit(c: ChannelView) -> Element {
    let ch = c.id;
    let name = use_signal(|| c.info.name.clone());
    let topic = use_signal(|| c.info.topic.clone());
    let mut keep = use_signal(|| c.info.retention_days.map(|d| d.to_string()).unwrap_or_default());
    let mut saved = use_signal(|| false);
    let mut fresh = use_signal(|| c.info.newcomers);
    let mut fed = use_signal(|| c.info.federated);
    let can_fed = c.info.level != SecurityLevel::Confidential && c.info.visibility != Visibility::Team;
    let public = c.info.visibility == Visibility::Public && c.info.level == SecurityLevel::Open;
    let task = use_task();
    let mut days = vec![30, 90, 365, 3650];
    if let Some(d) = c.info.retention_days && !days.contains(&d) { days.push(d) }
    let options: Vec<_> = [(String::new(), t("details.forever"))].into_iter().chain(days.iter().map(|d| (d.to_string(), tv("details.days", &[("n", d)])))).collect();
    let archived = c.info.archived;
    rsx! {
        details {
            summary { {t("details.edit")} }
            Form { task, submit: t("common.save"), saved: saved(),
                onsubmit: move |()| task.run(async move {
                    saved.set(false);
                    let u = UpdateChannel { name: Some(val(name)), topic: Some(val(topic)), archived: None, federated: can_fed.then(|| val(fed)), newcomers: public.then(|| val(fresh)), retention_days: Some(keep.peek().parse().ok()) };
                    client()?.update_channel(ch, &u).await?;
                    refresh().await;
                    saved.set(true);
                    Ok(())
                }),
                Field { label: t("channel.name"), value: name, required: true }
                Field { label: t("channel.topic"), value: topic, optional: true }
                Select { label: t("details.keep"), value: keep(), onchange: move |v| keep.set(v), options }
                if public { Check { label: t("channel.newcomers"), hint: t("channel.newcomers_hint"), checked: fresh(), onchange: move |v| fresh.set(v) } }
                if can_fed { Check { label: t("channel.federated"), hint: t("channel.federated_hint"), checked: fed(), onchange: move |v| fed.set(v) } }
            }
            button { onclick: move |_| task.run(async move { client()?.update_channel(ch, &UpdateChannel { archived: Some(!archived), ..Default::default() }).await?; refresh().await; Ok(()) }),
                if archived { {t("details.unarchive")} } else { {t("details.archive")} }
            }
        }
    }
}

#[derive(Clone, PartialEq, serde::Deserialize)]
struct Hook { id: String, name: String }

#[component]
fn Webhook(ch: ChannelId) -> Element {
    let name = use_signal(String::new);
    let mut path = use_signal(|| None::<String>);
    let task = use_task();
    // Unlike `restart`, counting also works when the list is no longer on the screen.
    let mut again = use_signal(|| 0);
    let hooks = use_resource(move || async move { again(); get::<Vec<Hook>>(&format!("/v1/channels/{ch}/webhooks")).await.unwrap_or_default() });
    rsx! {
        details {
            summary { {t("details.webhook")} }
            p { {t("details.webhook_text")} }
            if hooks().is_some_and(|h| !h.is_empty()) {
            ul { class: "plain-list", aria_label: t("details.webhooks"),
                for h in hooks().unwrap_or_default() {
                    li { key: "{h.id}", class: "row",
                        span { class: "grow", "{h.name}" }
                        IconButton { icon: "close", label: tv("details.remove", &[("name", &h.name)]),
                            onclick: move |()| { let id = h.id.clone(); ask(tv("details.webhook_ask", &[("name", &h.name)]), t("common.remove"), move |()| { let id = id.clone(); task.run(async move { api("DELETE", &format!("/v1/channels/{ch}/webhooks/{id}"), json!({})).await?; again += 1; Ok(()) }) }) },
                        }
                    }
                }
            }
            }
            match path() {
                Some(p) => rsx! { p { {t("details.webhook_done")} } p { class: "code", "{p}" } CopyButton { text: p } },
                None => rsx! {
                    Form { task, submit: t("details.webhook"),
                        onsubmit: move |()| task.run(async move {
                            let r = api("POST", &format!("/v1/channels/{ch}/webhooks"), json!({ "name": val(name) })).await?;
                            let base = base();
                            path.set(r["path"].as_str().map(|p| format!("{base}{p}")));
                            again += 1;
                            Ok(())
                        }),
                        Field { label: t("details.webhook_name"), value: name, required: true }
                    }
                },
            }
        }
    }
}
