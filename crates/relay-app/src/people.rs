//! Finding people, starting conversations, comparing safety numbers.

use crate::{platform, store::*, texts::{t, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::{Result, view::{MessageState, PersonView}};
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
pub async fn write_to(members: Vec<UserAddr>, ready: EventHandler<()>) -> Result<()> {
    let own = SNAPSHOT.peek().as_ref().map(|s| s.server.server.clone()).unwrap_or_default();
    let id = client()?.create_channel(CreateChannel {
        kind: ChannelKind::Direct, team: None, name: String::new(), topic: String::new(), visibility: Visibility::Private, level: SecurityLevel::Protected,
        federated: members.iter().any(|u| u.server() != own), members, newcomers: false,
    }).await?;
    ready.call(());
    open(Some(id)).await;
    Ok(())
}

#[component]
pub fn NewMessage(onclose: EventHandler<()>) -> Element {
    let mut chosen = use_signal(Vec::<Someone>::new);
    let task = use_task();
    let exclude: Vec<_> = me().into_iter().chain(chosen.read().iter().map(|c| c.user.clone())).collect();
    rsx! {
        Dialog { title: t("new.title"), onclose,
            PersonPicker { label: t("new.who"), hint: t("new.hint"), exclude, onpick: move |s| chosen.write().push(s) }
            if !chosen.read().is_empty() {
                h3 { {t("new.chosen")} }
                ul { class: "plain-list chosen",
                    for c in chosen() {
                        li { key: "{c.user}", "{c.name} "
                            button { class: "plain", aria_label: "{t(\"common.remove\")}: {c.name}", onclick: move |_| chosen.write().retain(|x| x.user != c.user), {t("common.remove")} }
                        }
                    }
                }
            }
            Problem { text: (task.error)() }
            p { role: "status", class: "hint", if (task.busy)() { {t("common.working")} } }
            div { class: "buttons",
                button { class: "primary", disabled: chosen.read().is_empty(), aria_disabled: "{task.busy}",
                    onclick: move |_| task.run(async move { write_to(val(chosen).into_iter().map(|c| c.user).collect(), onclose).await }),
                    {t("new.start")}
                }
            }
        }
    }
}

#[component]
pub fn PersonDialog(who: Someone, onclose: EventHandler<()>) -> Element {
    let mut p = use_signal(|| None::<PersonView>);
    let mut changed = use_signal(|| false);
    let task = use_task();
    let user = use_signal(|| who.user.clone());
    use_hook(move || task.run(async move {
        let v = client()?.person(&val(user)).await?;
        changed.set(TIMELINE.peek().as_ref().is_some_and(|t| t.messages.iter().any(|m| m.sender == *user.peek() && m.state == MessageState::IdentityChanged)));
        p.set(Some(v));
        Ok(())
    }));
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
    rsx! {
        Dialog { title: name.clone(), onclose,
            p { class: "quiet", "{who.user}" }
            Problem { text: (task.error)() }
            if changed() {
                div { class: "warning",
                    p { {tv("person.changed", &[("name", &name)])} }
                    button { class: "danger", onclick: move |_| change(Do::Accept), {t("person.accept")} }
                }
            }
            if let Some(v) = p() {
                if let (Some(n), false) = (&v.safety_number, changed()) {
                    section {
                        h3 { if v.verified { {t("person.verified")} } else { {t("person.unverified")} } }
                        p { {tv("person.how", &[("name", &name)])} }
                        p { class: "code", role: "group", aria_label: t("person.number"), "{n}" }
                        if v.verified { button { onclick: move |_| change(Do::Verify(false)), {t("person.undo")} } }
                        else { button { class: "primary", onclick: move |_| change(Do::Verify(true)), {t("person.same")} } }
                    }
                }
                if !v.known { p { {tv("person.no_key", &[("name", &name)])} } }
            }
            if me().as_ref() != Some(&who.user) {
                div { class: "buttons", button { onclick: move |_| task.run(async move { write_to(vec![val(user)], onclose).await }), {t("person.write")} } }
            }
        }
    }
}
