//! What a conversation is, who is in it, how long it is kept.

use crate::{dom, people::*, platform, store::*, texts::{t, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::view::ChannelView;
use relay_proto::*;
use serde_json::json;

#[component]
pub fn Details(c: ChannelView, onclose: EventHandler<()>, onperson: EventHandler<Someone>) -> Element {
    let task = use_task();
    let ch = c.id;
    let level = word(c.info.level);
    let channel = c.info.kind == ChannelKind::Channel;
    let own = me();
    let set_role = move |u: UserAddr, r: String| task.run(async move {
        let r: Role = serde_json::from_value(json!(r)).map_err(|_| relay_client::Error::Invalid("unknown", "role"))?;
        client()?.set_role(ch, &u, r).await?;
        refresh().await;
        Ok(())
    });
    let remove = move |u: UserAddr| task.run(async move { client()?.remove_member(ch, &u).await?; refresh().await; Ok(()) });
    let leave = move |()| task.run(async move { let c = client()?; c.remove_member(ch, &c.me().await).await?; open(None).await; Ok(()) });
    rsx! {
        aside { class: "details", aria_label: t("details.title"), onkeydown: move |e| if e.key() == Key::Escape { onclose.call(()) },
            header {
                h2 { id: "details-title", tabindex: "-1", class: "grow", onmounted: move |_| dom::relay_focus("details-title"), {t("details.title")} }
                button { class: "plain", onclick: move |_| onclose.call(()), {t("common.close")} }
            }
            p { LevelText { level: level.clone() } }
            p { {t(&format!("level.{level}_text"))} }
            if !c.other_servers.is_empty() { p { {tv("details.servers", &[("servers", &c.other_servers.join(", "))])} } }
            h3 { {t("details.people")} " ({c.info.members.len()})" }
            Problem { text: (task.error)() }
            ul { class: "plain-list",
                for m in c.info.members.clone() {
                    li { key: "{m.user}", class: "row",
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
                            button { class: "plain", aria_label: tv("details.remove", &[("name", &m.display_name)]),
                                onclick: { let m = m.clone(); move |_| { let u = m.user.clone(); ask(tv("details.remove_ask", &[("name", &m.display_name)]), t("common.remove"), move |()| remove(u.clone())) } },
                                {t("common.remove")}
                            }
                        }
                    }
                }
            }
            if c.can.add {
                PersonPicker { label: t("details.add"), hint: c.info.federated.then(|| t("new.hint")), exclude: c.info.members.iter().map(|m| m.user.clone()).collect::<Vec<_>>(), focus: false,
                    onpick: move |s: Someone| task.run(async move { client()?.add_member(ch, &s.user, Role::Member).await?; refresh().await; Ok(()) }) }
            }
            p { role: "status", class: "hint", if (task.busy)() { {t("common.working")} } }
            if c.can.settings { Edit { c: c.clone() } }
            if c.can.settings && c.info.level == SecurityLevel::Open { Webhook { ch } }
            if channel { button { onclick: move |_| ask(t("details.leave_ask"), t("details.leave"), leave), {t("details.leave")} } }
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
    let task = use_task();
    let mut days = vec![30, 90, 365, 3650];
    if let Some(d) = c.info.retention_days && !days.contains(&d) { days.push(d) }
    let options: Vec<_> = [(String::new(), t("details.forever"))].into_iter().chain(days.iter().map(|d| (d.to_string(), tv("details.days", &[("n", d)])))).collect();
    let archived = c.info.archived;
    rsx! {
        details {
            summary { {t("details.edit")} }
            Form { task, submit: t("common.save"),
                onsubmit: move |()| task.run(async move {
                    saved.set(false);
                    let u = UpdateChannel { name: Some(val(name)), topic: Some(val(topic)), archived: None, retention_days: Some(keep.peek().parse().ok()) };
                    client()?.update_channel(ch, &u).await?;
                    refresh().await;
                    saved.set(true);
                    Ok(())
                }),
                Field { label: t("channel.name"), value: name, required: true }
                Field { label: t("channel.topic"), value: topic, optional: true }
                Select { label: t("details.keep"), value: keep(), onchange: move |v| keep.set(v), options }
                p { role: "status", if saved() { {t("common.saved")} } }
            }
            button { onclick: move |_| task.run(async move { client()?.update_channel(ch, &UpdateChannel { name: None, topic: None, retention_days: None, archived: Some(!archived) }).await?; refresh().await; Ok(()) }),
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
    let mut hooks = use_resource(move || async move { get::<Vec<Hook>>(&format!("/v1/channels/{ch}/webhooks")).await.unwrap_or_default() });
    rsx! {
        details {
            summary { {t("details.webhook")} }
            p { {t("details.webhook_text")} }
            if hooks().is_some_and(|h| !h.is_empty()) {
            ul { class: "plain-list", aria_label: t("details.webhooks"),
                for h in hooks().unwrap_or_default() {
                    li { key: "{h.id}", class: "row",
                        span { class: "grow", "{h.name}" }
                        button { class: "plain", aria_label: tv("details.remove", &[("name", &h.name)]),
                            onclick: move |_| { let id = h.id.clone(); ask(tv("details.webhook_ask", &[("name", &h.name)]), t("common.remove"), move |()| { let id = id.clone(); task.run(async move { api("DELETE", &format!("/v1/channels/{ch}/webhooks/{id}"), json!({})).await?; hooks.restart(); Ok(()) }) }) },
                            {t("common.remove")}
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
                            let base = platform::server().or_else(|| platform::setting("server")).unwrap_or_default();
                            path.set(r["path"].as_str().map(|p| format!("{base}{p}")));
                            hooks.restart();
                            Ok(())
                        }),
                        Field { label: t("details.webhook_name"), value: name, required: true }
                    }
                },
            }
        }
    }
}
