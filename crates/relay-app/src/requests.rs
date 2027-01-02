//! People this person does not know yet: requests, notes about them, blocking and reporting.

use crate::{face::Face, store::*, texts::{date_time, t, tn, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::{people::{Hint, RequestView}, scam::Warning, view::{MessageState, MessageView}};
use relay_proto::*;

pub fn hint_text(h: &Hint) -> String {
    match h {
        Hint::FirstContact => t("hint.first_contact"),
        Hint::Young { days } if *days < 1 => t("hint.new"),
        Hint::Young { days } => tn("hint.young", usize::try_from(*days).unwrap_or(0), &[]),
        Hint::Elsewhere { server } => tv("hint.elsewhere", &[("server", server)]),
        Hint::SameName { name, user } => tv("hint.same_name", &[("name", name), ("user", &short(user))]),
    }
}
/// Whether this person, or everybody of their server, is blocked.
pub fn is_blocked(u: &UserAddr) -> bool { SNAPSHOT.read().as_ref().is_some_and(|s| s.blocked.iter().any(|b| *b == u.to_string() || b == u.server())) }
/// Asks, and then blocks a person or a whole server. `done` runs when it is done.
pub fn block(who: String, name: &str, task: Task, done: impl FnMut() + Clone + 'static) {
    let text = if who.starts_with('@') { tv("block.ask", &[("name", &name)]) } else { tv("block.server_ask", &[("server", &who)]) };
    ask(text, t("block.do"), move |()| {
        let (who, mut done) = (who.clone(), done.clone());
        task.run(async move { client()?.block(&who, true).await?; refresh().await; done(); Ok(()) });
    });
}
pub async fn unblock(who: &str) -> relay_client::Result<()> { client()?.block(who, false).await?; refresh().await; Ok(()) }

#[component]
pub fn RequestsDialog(onclose: Later) -> Element {
    let note = use_signal(String::new);
    let mut tips = use_signal(|| false);
    // Belongs here: reporting usually blocks as well, and then the entry of the person is gone.
    let mut report = use_signal(|| None::<(UserAddr, String)>);
    let list = SNAPSHOT.read().as_ref().map(|s| s.requests.clone()).unwrap_or_default();
    rsx! {
        Dialog { title: t("req.title"), onclose,
            p { {t(if list.is_empty() { "req.none" } else { "req.text" })} }
            p { role: "status", "{note}" }
            ul { class: "plain-list requests", for r in list { Request { key: "{r.request.channel}", r, onclose, note, report } } }
            if let Some((user, name)) = report() { ReportPerson { user, name, onclose: move |()| report.set(None) } }
            button { class: "link", onclick: move |_| tips.set(true), {t("scam.title")} }
            if tips() { Scams { onclose: move |()| tips.set(false) } }
        }
    }
}
#[component]
fn Request(r: RequestView, onclose: Later, mut note: Signal<String>, mut report: Signal<Option<(UserAddr, String)>>) -> Element {
    let task = use_task();
    let q = r.request;
    let (ch, user, name) = (q.channel, q.by.user.clone(), q.by.display_name.clone());
    let of = |action: &str| tv("req.of", &[("action", &t(action)), ("name", &name)]);
    let busy = (task.busy)();
    rsx! {
        li { class: "box", div {
            div { class: "with-face",
                Face { user: user.to_string(), name: name.clone() }
                p { class: "grow", strong { "{name}" } " "
                    {if q.kind == ChannelKind::Direct { t("req.write") } else { tv("req.add", &[("channel", &q.name)]) }} br {}
                    span { class: "quiet small mono", "{user}" }
                }
            }
            ul { class: "hints", for (i, h) in r.hints.iter().enumerate() { li { key: "{i}", class: if matches!(h, Hint::SameName { .. }) { "warning" }, {hint_text(h)} } } }
            if !r.common.is_empty() { p { class: "quiet small", {tv("req.common", &[("channels", &r.common.join(", "))])} } }
            // Only text: addresses in it do not become links.
            if !q.intro.is_empty() { blockquote { class: "intro", "{q.intro}" } }
            div { class: "buttons",
                button { class: "primary", aria_label: of("req.accept"), aria_disabled: "{busy}",
                    onclick: move |_| task.run(async move {
                        let here = client()?.accept_request(ch).await?;
                        refresh().await;
                        if !here { note.set(t("req.waiting")); return Ok(()) }
                        onclose.call(());
                        open(Some(ch)).await;
                        Ok(())
                    }), {t("req.accept")} }
                button { aria_label: of("req.decline"), aria_disabled: "{busy}", onclick: move |_| task.run(async move { client()?.decline_request(ch).await?; refresh().await; Ok(()) }), {t("req.decline")} }
                button { class: "plain", aria_label: of("block.do"), aria_disabled: "{busy}", onclick: { let (u, n) = (user.to_string(), name.clone()); move |_| block(u.clone(), &n, task, || {}) }, {t("block.do")} }
                button { class: "plain", aria_label: of("msg.report"), aria_disabled: "{busy}", onclick: { let who = (user.clone(), name.clone()); move |_| report.set(Some(who.clone())) }, {t("msg.report")} }
            }
            p { role: "status", class: "hint", if busy { {t("common.working")} } }
            Problem { text: (task.error)() }
        } }
    }
}

const MOST: usize = 20;
/// `channel`: where to choose from what they wrote. The administrators see only what was chosen.
#[component]
pub fn ReportPerson(user: UserAddr, name: String, #[props(default)] channel: Option<ChannelId>, onclose: EventHandler<()>) -> Element {
    let reason = use_signal(String::new);
    let mut chosen = use_signal(Vec::<EventId>::new);
    let blocked = is_blocked(&user);
    let mut too = use_signal(|| !blocked);
    let mut done = use_signal(|| false);
    let task = use_task();
    let who = use_signal(|| user.clone());
    let wrote: Vec<MessageView> = if channel.is_none() { vec![] } else {
        let all: Vec<_> = TIMELINE.read().iter().flat_map(|t| &t.messages).filter(|m| m.sender == user && m.state == MessageState::Ok && m.system.is_none()).cloned().collect();
        all[all.len().saturating_sub(MOST)..].to_vec()
    };
    let text = |m: &MessageView| if m.body.is_empty() { m.attachments.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ") } else { m.body.chars().take(200).collect() };
    rsx! {
        Dialog { title: tv("report.title", &[("name", &name)]), onclose,
            if done() { p { role: "status", {t("msg.reported")} } Problem { text: (task.error)() } } else {
                Form { look: "stick", task, submit: t("msg.report"),
                    onsubmit: move |()| task.run(async move {
                        let (c, u, list) = (client()?, val(who), val(chosen));
                        c.report_person(&u, channel.filter(|_| !list.is_empty()), &list, &val(reason)).await?;
                        done.set(true);
                        if val(too) { c.block(&u.to_string(), true).await?; refresh().await; }
                        Ok(())
                    }),
                    Field { label: t("msg.report_reason"), value: reason, required: true, focus: true }
                    if !wrote.is_empty() {
                        fieldset { class: "choice",
                            legend { {t("report.messages")} }
                            p { class: "hint", {t("report.messages_hint")} }
                            for m in wrote { Check { key: "{m.id}", label: text(&m), hint: date_time(m.at), checked: chosen.read().contains(&m.id), onchange: move |on| { chosen.write().retain(|x| *x != m.id); if on { chosen.write().push(m.id) } } } }
                        }
                    }
                    if !blocked { Check { label: tv("report.block", &[("name", &name)]), checked: too(), onchange: move |v| too.set(v) } }
                }
            }
        }
    }
}

/// How to recognise people who want to cheat.
#[component]
pub fn Scams(onclose: EventHandler<()>) -> Element {
    rsx! {
        Dialog { title: t("scam.title"), onclose,
            p { {t("scam.intro")} }
            ul { for n in 1..=5 { li { key: "{n}", {t(&format!("scam.{n}"))} } } }
            h3 { {t("scam.help")} }
            p { {t("scam.help_text")} }
        }
    }
}
/// Under a message of somebody new that looks like a typical trick. Found on this device.
#[component]
pub fn Warnings(list: Vec<Warning>) -> Element {
    let mut tips = use_signal(|| false);
    if list.is_empty() { return rsx! {} }
    rsx! {
        div { class: "warning",
            for w in list { p { key: "{word(w)}", {t(&format!("warn.{}", word(w)))} } }
            button { class: "link", onclick: move |_| tips.set(true), {t("scam.title")} }
            if tips() { Scams { onclose: move |()| tips.set(false) } }
        }
    }
}

/// What somebody changed about the account on another device, until the person has seen it.
#[component]
pub fn Notes(onsecurity: EventHandler<()>) -> Element {
    let task = use_task();
    let mut alarm = use_signal(|| false);
    let list = SNAPSHOT.read().as_ref().map(|s| s.notes.clone()).unwrap_or_default();
    if list.is_empty() && !alarm() { return rsx! {} }
    let seen = move |id| task.run(async move { client()?.note_seen(id).await?; refresh().await; Ok(()) });
    rsx! {
        section { class: "notes", aria_label: t("note.title"),
            for n in list {
                div { key: "{n.id}", class: "warning",
                    p { strong { {tv(&format!("note.{}", word(n.kind)), &[("detail", &n.detail)])} } br {} span { class: "quiet small", {date_time(n.at)} } }
                    div { class: "buttons",
                        button { onclick: move |_| seen(n.id), {t("note.mine")} }
                        button { onclick: move |_| { alarm.set(true); seen(n.id) }, {t("note.other")} }
                    }
                }
            }
            if alarm() { div { class: "warning", role: "alert", p { {t("note.help")} } button { class: "danger", onclick: move |_| { alarm.set(false); onsecurity.call(()) }, {t("set.security")} } } }
            Problem { text: (task.error)() }
        }
    }
}
