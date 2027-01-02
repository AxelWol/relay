//! The area "Data protection" of the settings: who can reach a person, what others and the server
//! learn, and what is stored.

use crate::{lock::{Hiding, LockSetting}, requests::unblock, store::*, texts::{size, t, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::prefs::Change;
use relay_proto::*;

fn reach(v: &str) -> Reach { match v { "everybody" => Reach::Everybody, "nobody" => Reach::Nobody, _ => Reach::Shared } }

#[component]
pub fn PrivacyArea(area: Signal<&'static str>) -> Element {
    let mut area = area;
    let mut facts = use_signal(|| None::<StorageFacts>);
    let mut card = use_signal(|| false);
    let task = use_task();
    let own = use_task();
    use_hook(move || go(async move {
        let Ok(c) = client() else { return };
        if let (Ok(f), Ok(mut x)) = (c.storage_facts().await, facts.try_write()) { *x = Some(f); }
        if let (Ok(m), Ok(mut x)) = (c.my_card().await, card.try_write()) { *x = m.is_some_and(|m| m.published); }
    }));
    // What somebody has just chosen is on the screen before the server has answered.
    let mut chosen = use_signal(PrivacyChange::default);
    let Some(s) = SNAPSHOT.read().clone() else { return rsx! {} };
    let (p, c) = (s.privacy, chosen());
    let change = move |c: PrivacyChange| {
        { let mut all = chosen.write(); let x = c; *all = PrivacyChange { write_first: x.write_first.or(all.write_first), add_me: x.add_me.or(all.add_me), found_elsewhere: x.found_elsewhere.or(all.found_elsewhere), profile: x.profile.or(all.profile), picture_elsewhere: x.picture_elsewhere.or(all.picture_elsewhere), typing: x.typing.or(all.typing), mail_names: x.mail_names.or(all.mail_names) }; }
        task.after(async move {
            let r = async { client()?.set_privacy(&c).await }.await;
            refresh().await;
            // A refused choice goes back to what applies.
            if r.is_err() && let Ok(mut x) = chosen.try_write() { *x = PrivacyChange::default(); }
            r
        });
    };
    let on = |x: Option<bool>, now: bool| x.unwrap_or(now);
    let elsewhere = facts.read().as_ref().is_some_and(|f| !f.connected.is_empty());
    let found = on(c.found_elsewhere, p.found_elsewhere);
    let everybody = ("everybody".to_owned(), t("priv.everybody"));
    let shared = ("shared".to_owned(), t("priv.shared"));
    let media = s.prefs.media.clone().unwrap_or_else(|| "contacts".into());
    rsx! {
        Group { title: t("priv.reach"), text: t("priv.reach_text"),
            Select { label: t("priv.write"), value: word(c.write_first.unwrap_or(p.write_first)), options: vec![everybody.clone(), shared.clone(), ("nobody".into(), t("priv.nobody"))],
                onchange: { let mut change = change; move |v: String| change(PrivacyChange { write_first: Some(reach(&v)), ..Default::default() }) } }
            Select { label: t("priv.add"), value: word(c.add_me.unwrap_or(p.add_me)), options: vec![everybody.clone(), shared, ("nobody".into(), t("priv.asked"))],
                onchange: { let mut change = change; move |v: String| change(PrivacyChange { add_me: Some(reach(&v)), ..Default::default() }) } }
            if elsewhere || found { Check { label: t("priv.found"), hint: t("priv.found_hint"), checked: found, onchange: { let mut change = change; move |v| change(PrivacyChange { found_elsewhere: Some(v), ..Default::default() }) } } }
            Blocked { list: s.blocked.clone(), server: s.server.server.clone() }
        }
        Problem { text: (task.error)() }
        Group { title: t("priv.seen"),
            Select { label: t("priv.profile"), value: word(c.profile.unwrap_or(p.profile)), options: vec![everybody, ("shared".into(), t("priv.profile_shared"))],
                onchange: { let mut change = change; move |v: String| change(PrivacyChange { profile: Some(if v == "everybody" { Audience::Everybody } else { Audience::Shared }), ..Default::default() }) } }
            if elsewhere { Check { label: t("priv.picture"), hint: t("priv.picture_hint"), checked: on(c.picture_elsewhere, p.picture_elsewhere), onchange: { let mut change = change; move |v| change(PrivacyChange { picture_elsewhere: Some(v), ..Default::default() }) } } }
            Check { label: t("priv.typing"), checked: on(c.typing, p.typing), onchange: { let mut change = change; move |v| change(PrivacyChange { typing: Some(v), ..Default::default() }) } }
            if s.server.cards { Line { title: t("set.card"), text: t(if card() { "priv.card_on" } else { "priv.card_off" }), action: rsx! { button { onclick: move |_| area.set("card"), {t("priv.card_open")} } } } }
        }
        Group { title: t("priv.files"),
            Check { label: t("priv.strip"), hint: t("priv.strip_hint"), checked: s.prefs.strip != Some(false), onchange: move |v| own.after(prefer(Change::Strip { on: v })) }
            div {
                Select { label: t("priv.media"), value: media, options: ["always", "wifi", "contacts", "tap"].map(|m| (m.to_owned(), t(&format!("priv.media_{m}")))).to_vec(), onchange: move |v: String| own.after(prefer(Change::Media { when: v })) }
                p { class: "hint", {t("priv.media_hint")} }
            }
        }
        Group { title: t("priv.server"),
            Check { label: t("priv.search"), hint: t("priv.search_hint"), checked: s.prefs.server_search != Some(false), onchange: move |v| own.after(prefer(Change::ServerSearch { on: v })) }
            if s.server.email_notices { Check { label: t("priv.mail_names"), hint: t("priv.mail_names_hint"), checked: on(c.mail_names, p.mail_names), onchange: { let mut change = change; move |v| change(PrivacyChange { mail_names: Some(v), ..Default::default() }) } } }
            ThisDevice {}
        }
        Problem { text: (own.error)() }
        Group { title: t("priv.local"), LockSetting {} Hiding {} }
        if let Some(f) = facts() { Stored { f, notice: s.server.privacy_url.clone() } }
        Group { title: t("priv.rights"), Line { text: t("priv.rights_text"), action: rsx! { button { onclick: move |_| area.set("data"), {t("set.data")} } } } }
    }
}

#[component]
fn Blocked(list: Vec<String>, server: String) -> Element {
    let mut open = use_signal(|| false);
    let mut adding = use_signal(|| false);
    let mut who = use_signal(String::new);
    let own = use_signal(|| server);
    let task = use_task();
    rsx! {
        Line { title: t("priv.blocked"), text: t("priv.blocked_text"), open: open(), action: rsx! { button { aria_expanded: "{open}", onclick: move |_| open.toggle(), {tv("priv.blocked_show", &[("n", &list.len())])} } },
            if list.is_empty() { p { class: "quiet", {t("priv.blocked_none")} } } else {
                ul { class: "plain-list",
                    for b in list { li { key: "{b}", class: "row", span { class: "grow mono", "{b}" }
                        IconButton { icon: "close", label: tv("req.of", &[("action", &t("block.undo")), ("name", &b)]), onclick: { let b = b.clone(); move |()| { let b = b.clone(); task.run(async move { unblock(&b).await }) } } } } }
                }
            }
            Adder { label: t("block.do"), open: adding,
                Form { look: "inline", task, submit: t("block.do"),
                    onsubmit: move |()| task.run(async move {
                        let text = who.peek().trim().to_lowercase();
                        // Names without a server belong to people from here.
                        let text = if text.starts_with('@') && !text.contains(':') { format!("{text}:{}", own.peek()) } else { text };
                        client()?.block(&text, true).await?;
                        refresh().await;
                        who.set(String::new());
                        adding.set(false);
                        Ok(())
                    }),
                    Field { label: t("priv.block_who"), hint: t("priv.block_who_hint"), value: who, mono: true, required: true, focus: true }
                }
            }
            Problem { text: (task.error)() }
        }
    }
}

/// The server and the person see the name of this device.
#[component]
fn ThisDevice() -> Element {
    let mut now = use_signal(|| None::<(DeviceId, String)>);
    let mut name = use_signal(String::new);
    let mut open = use_signal(|| false);
    let task = use_task();
    use_hook(move || go(async move {
        if let Ok(c) = client() && let Ok(l) = c.devices().await && let Ok(mut n) = now.try_write() { *n = l.into_iter().find(|d| d.current).map(|d| (d.id, d.name)); }
    }));
    let Some((id, called)) = now() else { return rsx! {} };
    rsx! {
        Line { title: t("priv.device"), text: tv("priv.device_text", &[("name", &called)]), open: open(),
            action: rsx! { button { aria_expanded: "{open}", onclick: move |_| { name.set(called.clone()); open.toggle() }, {t("priv.device_change")} } },
            Form { look: "inline", task, submit: t("common.save"),
                onsubmit: move |()| task.run(async move {
                    let new = name.peek().trim().to_owned();
                    client()?.rename_device(id, &new).await?;
                    now.set(Some((id, new)));
                    open.set(false);
                    Ok(())
                }),
                Field { label: t("priv.device"), value: name, required: true, focus: true }
            }
        }
    }
}

#[component]
fn Stored(f: StorageFacts, notice: Option<String>) -> Element {
    let bytes = |n: i64| size(n.try_into().unwrap_or(0));
    let rows = [
        ("letters", t("priv.s_letters_text")), ("cards", t("priv.s_cards_text")), ("who", t("priv.s_who_text")), ("profile", t("priv.s_profile_text")),
        ("devices", tv("priv.s_devices_text", &[("days", &f.session_days)])), ("log", tv("priv.s_log_text", &[("days", &f.audit_days)])), ("mail", t("priv.s_mail_text")),
        ("space", tv("priv.s_space_text", &[("used", &bytes(f.used_bytes)), ("max", &bytes(f.max_bytes))])),
        ("servers", if f.connected.is_empty() { t("priv.s_servers_none") } else { tv("priv.s_servers_text", &[("servers", &f.connected.join(", "))]) }),
    ];
    rsx! {
        Group { title: t("priv.stored"),
            dl { class: "stored", for (k, text) in rows { div { key: "{k}", dt { {t(&format!("priv.s_{k}"))} } dd { "{text}" } } } }
            if let Some(n) = notice { p { a { href: "{n}", target: "_blank", rel: "noopener noreferrer", {t("auth.privacy")} } } }
        }
    }
}
