//! Finding people, starting conversations, comparing safety numbers.

use crate::{cards::CardOf, face::Face, platform, requests::{ReportPerson, block, is_blocked, unblock}, store::*, texts::{t, tn, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::{Result, view::{ChannelView, MessageState, PersonView}};
use relay_proto::*;

#[derive(Clone, PartialEq)]
pub struct Someone { pub user: UserAddr, pub name: String }

#[component]
pub fn PersonPicker(label: String, #[props(default)] hint: Option<String>, exclude: Vec<UserAddr>, onpick: EventHandler<Someone>, #[props(default = true)] focus: bool) -> Element {
    let mut q = use_signal(String::new);
    // Ask once the person stops typing: a newer text cancels the question for the older one.
    let found = use_resource(move || async move {
        let text = q().trim().trim_start_matches('@').to_owned();
        if text.is_empty() { return vec![] }
        platform::sleep(200).await;
        match client() { Ok(c) => c.find_people(&text).await.unwrap_or_default(), Err(_) => vec![] }
    });
    let list: Vec<UserInfo> = found.read().iter().flatten().filter(|u| !exclude.contains(&u.user)).take(8).cloned().collect();
    let own = SNAPSHOT.read().as_ref().map(|s| s.server.server.clone()).unwrap_or_default();
    let typed = q.read().contains(':').then(|| address(&q.read(), &own)).flatten().filter(|a| !list.iter().any(|u| u.user == *a));
    let mut pick = move |s: Someone| { q.set(String::new()); onpick.call(s) };
    let none = !q.read().trim().is_empty() && found.read().is_some() && list.is_empty() && typed.is_none();
    rsx! {
        div {
            Field { label, hint, value: q, focus }
            p { role: "status", class: "hint", if none { {t("common.none")} } }
            ul { class: "plain-list",
                for u in list {
                    li { key: "{u.user}",
                        button { r#type: "button", class: "row", onclick: { let u = u.clone(); move |_| pick(Someone { user: u.user.clone(), name: u.display_name.clone() }) },
                            Face { user: u.user.to_string(), name: u.display_name.clone(), avatar: u.avatar.clone(), size: "small" }
                            strong { "{u.display_name}" } " " span { class: "quiet", {short(&u.user)} }
                            if u.role == ServerRole::Bot { span { class: "tag", {t("role.bot")} } }
                        }
                    }
                }
                if let Some(a) = typed { li { button { r#type: "button", class: "row", onclick: move |_| pick(Someone { name: a.to_string(), user: a.clone() }), "{a}" } } }
            }
        }
    }
}

/// `ready` runs before the conversation opens: a dialog has to close first, or it keeps the focus.
/// `intro`: for people who do not know this person yet.
pub async fn write_to(members: Vec<UserAddr>, intro: String, ready: Later) -> Result<()> {
    let own = SNAPSHOT.peek().as_ref().map(|s| s.server.server.clone()).unwrap_or_default();
    let id = client()?.create_channel(CreateChannel {
        kind: ChannelKind::Direct, team: None, name: String::new(), topic: String::new(), visibility: Visibility::Private, level: SecurityLevel::Protected,
        federated: members.iter().any(|u| u.server() != own), members, newcomers: false, intro: intro.trim().to_owned(), keys_stay: false,
    }).await?;
    ready.call(());
    open(Some(id)).await;
    Ok(())
}

/// Whether both are in something together. Everybody else may get a request first.
fn met(u: &UserAddr) -> bool {
    SNAPSHOT.read().as_ref().is_some_and(|s| s.channels.iter().any(|c| c.info.visibility != Visibility::Public && c.info.members.iter().any(|m| m.user == *u)))
}
#[component]
fn Intro(value: Signal<String>) -> Element {
    rsx! { LongField { label: t("new.intro"), hint: t("new.intro_hint"), value, max: relay_proto::MAX_INTRO as i64 } }
}
/// Starts a conversation with one person, and lets somebody unknown introduce themselves.
#[component]
fn Write(user: UserAddr, onclose: Later) -> Element {
    let mut open = use_signal(|| false);
    let intro = use_signal(String::new);
    let task = use_task();
    let known = met(&user);
    let who = use_signal(|| user);
    let go = move || task.run(async move { write_to(vec![val(who)], val(intro), onclose).await });
    rsx! {
        if open() { Form { task, submit: t("new.start"), onsubmit: move |()| go(), Intro { value: intro } } } else {
            div { class: "buttons", button { class: "primary", aria_disabled: "{task.busy}", onclick: move |_| if known { go() } else { open.set(true) }, {t("person.write")} } }
            Problem { text: (task.error)() }
        }
    }
}

#[component]
fn Chosen(mut list: Signal<Vec<Someone>>) -> Element {
    if list.read().is_empty() { return rsx! {} }
    rsx! {
        h3 { {t("new.chosen")} }
        ul { class: "plain-list chosen",
            for c in list() {
                li { key: "{c.user}", "{c.name} "
                    IconButton { icon: "close", label: format!("{}: {}", t("common.remove"), c.name), onclick: move |()| list.write().retain(|x| x.user != c.user) }
                }
            }
        }
    }
}

/// More people for a channel or a private conversation.
#[component]
pub fn AddPeople(c: ChannelView, onclose: Later) -> Element {
    let ch = c.id;
    let mut chosen = use_signal(Vec::<Someone>::new);
    let mut here = use_signal(|| false);
    let task = use_task();
    let direct = c.info.kind == ChannelKind::Direct;
    let have: Vec<_> = c.info.members.iter().map(|m| m.user.clone()).collect();
    let own = SNAPSHOT.read().as_ref().map(|s| s.server.server.clone()).unwrap_or_default();
    let count = chosen.read().len();
    let fits = have.len() + count <= relay_proto::policy::MAX_DIRECT_MEMBERS && (c.info.federated || chosen.read().iter().all(|u| u.user.server() == own));
    let fresh = direct && (!here() || !fits);
    let exclude: Vec<_> = have.iter().cloned().chain(chosen.read().iter().map(|c| c.user.clone())).collect();
    let later = c.info.level == SecurityLevel::Confidential;
    let ways = vec![
        Item { value: false, label: rsx! { {t("add.new")} }, text: Some(t("add.new_text")) },
        Item { value: true, label: rsx! { {t("add.here")} }, text: Some(t(if later { "add.after" } else { "add.here_text" })) },
    ];
    rsx! {
        Dialog { title: t("add.title"), onclose,
            PersonPicker { label: t("add.who"), hint: (direct || c.info.federated).then(|| t("new.hint")), exclude, onpick: move |s| chosen.write().push(s) }
            Chosen { list: chosen }
            if direct && fits { Choice { label: t("add.how"), value: here(), onchange: move |v| here.set(v), options: ways } }
            if direct && !fits { p { {t("add.not_here")} } }
            if !direct { p { class: "hint", {t(if later { "add.after" } else { "add.before" })} } }
            Problem { text: (task.error)() }
            p { role: "status", class: "hint", if (task.busy)() { {t("common.working")} } }
            div { class: "buttons",
                button { class: "primary", disabled: count == 0, aria_disabled: "{task.busy}",
                    onclick: move |_| {
                        let own = me();
                        let people: Vec<_> = val(chosen).into_iter().map(|c| c.user).collect();
                        let all: Vec<_> = have.iter().filter(|u| own.as_ref() != Some(u)).cloned().chain(people.iter().cloned()).collect();
                        task.run(async move {
                            if fresh { return write_to(all, String::new(), onclose).await }
                            client()?.add_members(ch, &people, Role::Member).await?;
                            refresh().await;
                            onclose.call(());
                            Ok(())
                        });
                    },
                    if fresh { {t("new.start")} } else { {tn("add.submit", count, &[])} }
                }
            }
        }
    }
}

#[component]
pub fn NewMessage(onclose: Later) -> Element {
    let intro = use_signal(String::new);
    let mut chosen = use_signal(Vec::<Someone>::new);
    let task = use_task();
    let exclude: Vec<_> = me().into_iter().chain(chosen.read().iter().map(|c| c.user.clone())).collect();
    rsx! {
        Dialog { title: t("new.title"), onclose,
            PersonPicker { label: t("new.who"), hint: t("new.hint"), exclude, onpick: move |s| chosen.write().push(s) }
            Chosen { list: chosen }
            if chosen.read().iter().any(|c| !met(&c.user)) { Intro { value: intro } }
            Problem { text: (task.error)() }
            p { role: "status", class: "hint", if (task.busy)() { {t("common.working")} } }
            div { class: "buttons",
                button { class: "primary", disabled: chosen.read().is_empty(), aria_disabled: "{task.busy}",
                    onclick: move |_| task.run(async move { write_to(val(chosen).into_iter().map(|c| c.user).collect(), val(intro), onclose).await }),
                    {t("new.start")}
                }
            }
        }
    }
}

#[component]
pub fn PersonDialog(who: Someone, onclose: Later) -> Element {
    let mut p = use_signal(|| None::<PersonView>);
    let mut changed = use_signal(|| false);
    let task = use_task();
    let user = use_signal(|| who.user.clone());
    // The bot has no account and no keys.
    let bot = who.user.name() == WELCOME_BOT && SNAPSHOT.peek().as_ref().is_some_and(|s| s.server.server == who.user.server());
    use_hook(move || if !bot { task.run(async move {
        let v = client()?.person(&val(user)).await?;
        changed.set(TIMELINE.peek().as_ref().is_some_and(|t| t.messages.iter().any(|m| m.sender == *user.peek() && m.state == MessageState::IdentityChanged)) || SNAPSHOT.peek().as_ref().is_some_and(|s| s.channels.iter().any(|c| c.changed.contains(&*user.peek()))));
        p.set(Some(v));
        Ok(())
    }) });
    #[derive(Clone, Copy)]
    enum Do { Accept, Verify(bool) }
    let change = move |what: Do| task.run(async move {
        let (c, u) = (client()?, val(user));
        match what { Do::Accept => c.accept_new_identity(&u).await?, Do::Verify(yes) => c.mark_verified(&u, yes).await? }
        refresh().await;
        p.set(Some(c.person(&u).await?));
        changed.set(false);
        Ok(())
    });
    let name = who.name.clone();
    let mut report = use_signal(|| false);
    let off = is_blocked(&who.user);
    let other = !bot && me().as_ref() != Some(&who.user);
    let server = who.user.server().to_owned();
    let stranger = SNAPSHOT.read().as_ref().is_some_and(|s| s.server.server != server);
    // What to lift: the block of the person, or the one of the whole server.
    let whole = SNAPSHOT.read().as_ref().is_some_and(|s| !s.blocked.contains(&who.user.to_string()));
    let avatar = SNAPSHOT.read().iter().flat_map(|s| &s.channels).flat_map(|c| &c.info.members).find(|m| m.user == who.user).and_then(|m| m.avatar.clone())
        .or_else(|| SNAPSHOT.read().as_ref().filter(|s| s.me.user == who.user).and_then(|s| s.me.avatar.clone()));
    rsx! {
        Dialog { title: name.clone(), onclose,
            div { class: "with-face",
                Face { user: who.user.to_string(), name: name.clone(), avatar, size: "large" }
                div { class: "grow",
                    p { class: "quiet mono", "{who.user}" }
                    if bot { p { {tv("person.bot", &[("name", &name)])} } }
                    if other && !off { Write { user: who.user.clone(), onclose } }
                }
            }
            if !bot { CardOf { user: who.user.clone(), name: name.clone() } }
            Problem { text: (task.error)() }
            if changed() {
                div { class: "warning",
                    p { {tv("person.changed", &[("name", &name)])} }
                    button { class: "danger", onclick: move |_| change(Do::Accept), {t("person.accept")} }
                }
            }
            if let Some(v) = p() {
                if let (Some(n), false) = (&v.safety_number, changed()) {
                    Group { top: true, title: t(if v.verified { "person.verified" } else { "person.unverified" }), div {
                        p { {tv("person.how", &[("name", &name)])} }
                        p { class: "code", role: "group", aria_label: t("person.number"), "{n}" }
                        if v.verified { button { onclick: move |_| change(Do::Verify(false)), {t("person.undo")} } }
                        else { button { onclick: move |_| change(Do::Verify(true)), {t("person.same")} } }
                    } }
                }
                if !v.known { p { {tv("person.no_key", &[("name", &name)])} } }
            }
            if other {
                Group { top: true,
                    Line { text: if off { tv("block.now", &[("name", &name)]) } else { t("priv.blocked_text") }, open: stranger && !off,
                        action: rsx! {
                            button { aria_disabled: "{task.busy}", onclick: { let (u, s, n) = (who.user.to_string(), server.clone(), name.clone()); move |_| if off { let w = if whole { s.clone() } else { u.clone() }; task.run(async move { unblock(&w).await }) } else { block(u.clone(), &n, task, || {}) } }, {t(if off { "block.undo" } else { "block.do" })} }
                            button { onclick: move |_| report.set(true), {t("msg.report")} }
                        },
                        button { class: "link", onclick: { let s = server.clone(); move |_| block(s.clone(), &s, task, || {}) }, {tv("block.server", &[("server", &server)])} }
                    }
                }
            }
            if report() { ReportPerson { user: who.user.clone(), name: name.clone(), channel: CURRENT(), onclose: move |()| report.set(false) } }
        }
    }
}
