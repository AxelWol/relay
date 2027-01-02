//! What administrators of the server do. Nothing here gives access to messages. All lists are
//! searched and paged by the server, so they also work with many thousand accounts.

use crate::{face::Logo, lists::*, people::*, platform, settings::Invite, sidebar::TeamMembers, store::*, texts::{LANG, date_time, size, t, tn, tv}, ui::*};
use chrono::{DateTime, Utc};
use dioxus::prelude::*;
use relay_client::Secret;
use relay_proto::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;

// People and what they share, then the server itself.
const AREAS: [&str; 8] = ["overview", "accounts", "groups", "teams", "channels", "reports", "settings", "log"];

#[component]
pub fn Admin(onclose: EventHandler<()>) -> Element {
    let mut area = use_signal(|| AREAS[0]);
    // Whoever comes from the number of waiting people sees only them at first.
    let mut waiting = use_signal(|| false);
    use_effect(move || if area() != "accounts" { waiting.set(false) });
    let areas = AREAS.map(|id| Area { id, label: t(&format!("admin.{id}")), apart: matches!(id, "accounts" | "settings") }).to_vec();
    rsx! {
        Panes { title: t("admin.title"), areas, area, onclose,
            match area() {
                "overview" => rsx! { OverviewArea { ongo: move |(a, new): (&'static str, bool)| { waiting.set(new); area.set(a) } } },
                "settings" => rsx! { SettingsArea { onclose } },
                "accounts" => rsx! { Accounts { waiting: *waiting.peek() } },
                "groups" => rsx! { Groups {} },
                "teams" => rsx! { TeamsArea {} },
                "channels" => rsx! { Channels {} },
                "reports" => rsx! { Reports {} },
                _ => rsx! { Log {} },
            }
        }
    }
}

#[derive(Clone, PartialEq, Deserialize)]
struct Overview { version: String, newcomers: i64, reports: i64, mail: Option<String>, last_backup: Option<Backup>, stats: Stats }
#[derive(Clone, PartialEq, Deserialize)]
struct Backup { at: DateTime<Utc>, bytes: u64 }
#[derive(Clone, PartialEq, Deserialize)]
struct Stats { users: i64, teams: i64, channels: i64, encrypted_channels: i64, files: i64, file_bytes: u64, peers: i64 }

/// A name and a value. Some names lead to the area with more about it.
#[component]
fn Fact(name: String, #[props(default)] onclick: Option<EventHandler<()>>, children: Element) -> Element {
    rsx! { div { dt { if let Some(go) = onclick { button { class: "link", onclick: move |_| go.call(()), "{name}" } } else { "{name}" } } dd { {children} } } }
}

#[component]
fn OverviewArea(ongo: EventHandler<(&'static str, bool)>) -> Element {
    let mut o = use_signal(|| None::<Overview>);
    let to = use_signal(String::new);
    let mut sent = use_signal(|| false);
    let load = use_task();
    let mail = use_task();
    use_hook(move || load.run(async move { o.set(Some(get("/v1/admin/overview").await?)); Ok(()) }));
    rsx! {
        p { {t("admin.no_content")} }
        Problem { text: (load.error)() }
        if let Some(o) = o() {
            section { class: "group",
                h4 { {t("admin.o_people")} }
                dl { class: "box facts",
                    Fact { name: t("admin.o_accounts"), onclick: move |()| ongo.call(("accounts", false)), "{o.stats.users}" }
                    Fact { name: t("admin.o_newcomers"), onclick: move |()| ongo.call(("accounts", true)), "{o.newcomers}" }
                    Fact { name: t("admin.teams"), onclick: move |()| ongo.call(("teams", false)), "{o.stats.teams}" }
                    Fact { name: t("admin.o_channels"), onclick: move |()| ongo.call(("channels", false)), {tv("admin.o_channels_value", &[("all", &o.stats.channels), ("encrypted", &o.stats.encrypted_channels)])} }
                    Fact { name: t("admin.reports"), onclick: move |()| ongo.call(("reports", false)), "{o.reports}" }
                    Fact { name: t("admin.o_files"), {tn("admin.o_files_value", usize::try_from(o.stats.files).unwrap_or(0), &[("size", &size(o.stats.file_bytes))])} }
                }
            }
            section { class: "group",
                h4 { {t("admin.o_running")} }
                dl { class: "box facts",
                    Fact { name: t("admin.o_backup"), if let Some(b) = &o.last_backup { {format!("{} ({})", date_time(b.at), size(b.bytes))} } else { strong { {t("admin.o_backup_none")} } } }
                    Fact { name: t("admin.o_mail"), {o.mail.clone().unwrap_or_else(|| t("admin.o_mail_off"))} }
                    Fact { name: t("admin.o_peers"), "{o.stats.peers}" }
                    Fact { name: t("admin.o_version"), "{o.version}" }
                }
            }
            if o.mail.is_some() {
                Group { title: t("admin.o_mail"),
                    Form { look: "inline", task: mail, submit: t("admin.mail_test"),
                        onsubmit: move |()| mail.run(async move { sent.set(false); api("POST", "/v1/admin/mail-test", json!({ "address": to.peek().trim(), "language": LANG.peek().code() })).await?; sent.set(true); Ok(()) }),
                        Field { label: t("admin.mail_test_to"), kind: "email", value: to, autocomplete: "email", required: true }
                    }
                    p { role: "status", class: "done", if sent() { {t("admin.mail_test_done")} } }
                }
            }
        }
    }
}

#[derive(Clone, PartialEq, Deserialize)]
struct Now { settings: ServerSettings, effective: ServerSettings }

#[component]
fn SettingsArea(onclose: EventHandler<()>) -> Element {
    let mut now = use_signal(|| None::<(Now, Vec<GroupInfo>)>);
    let task = use_task();
    use_hook(move || task.run(async move {
        let n: Now = get("/v1/admin/settings").await?;
        let wanted = &n.settings.default_groups;
        let mut groups = vec![];
        // Names for the few chosen groups.
        for from in (0..2000).step_by(200) {
            if wanted.is_empty() { break }
            let p: Page<GroupInfo> = get(&format!("/v1/groups?limit=200&offset={from}")).await?;
            groups.extend(p.items.into_iter().filter(|g| wanted.contains(&g.id)));
            if from + 200 >= p.total { break }
        }
        now.set(Some((n, groups)));
        Ok(())
    }));
    match now() {
        Some((n, groups)) => rsx! { SettingsForm { settings: n.settings, effective: n.effective, chosen: groups, onclose } },
        None => rsx! { Problem { text: (task.error)() } },
    }
}

/// Only what somebody changed becomes a setting of its own; the rest keeps following the server.
fn changed<T: PartialEq>(before: &T, after: T, own: Option<T>) -> Option<T> { if *before == after { own } else { Some(after) } }
/// The same for texts, where an empty field means "no own value".
fn text(before: &str, after: &str, own: Option<String>) -> Option<String> {
    let after = after.trim();
    if before == after { own } else { Some(after.to_owned()).filter(|a| !a.is_empty()) }
}

#[component]
fn SettingsForm(settings: ServerSettings, effective: ServerSettings, chosen: Vec<GroupInfo>, onclose: EventHandler<()>) -> Element {
    let shown = {
        let (s, e) = (settings.clone(), effective);
        let number = |v: Option<u32>| v.map(|v| v.to_string()).unwrap_or_default();
        Shown {
            name: s.display_name.or(e.display_name).unwrap_or_default(), imprint: s.imprint_url.or(e.imprint_url).unwrap_or_default(), privacy: s.privacy_url.or(e.privacy_url).unwrap_or_default(),
            joining: s.registration.or(e.registration).unwrap_or(Registration::Invite), teams: s.teams_by_admins.or(e.teams_by_admins).unwrap_or(false), channels: s.channels_by_admins.or(e.channels_by_admins).unwrap_or(false),
            notices: s.email_notices.or(e.email_notices).unwrap_or(false), reset: s.email_reset.or(e.email_reset).unwrap_or(false),
            cards: s.cards.or(e.cards).unwrap_or(true), bot: s.welcome_bot.or(e.welcome_bot).unwrap_or(false), hello: s.welcome_message.unwrap_or_default(),
            color: s.brand_color.unwrap_or_default(), days: number(s.newcomer_days), keep: number(s.retention_days), upload: number(s.max_upload_mb.or(e.max_upload_mb)), session: number(s.session_days.or(e.session_days)),
        }
    };
    let own = use_signal(|| settings);
    let first = use_signal(|| shown.clone());
    let name = use_signal(|| shown.name.clone());
    let imprint = use_signal(|| shown.imprint.clone());
    let privacy = use_signal(|| shown.privacy.clone());
    let mut color = use_signal(|| shown.color.clone());
    let days = use_signal(|| shown.days.clone());
    let keep = use_signal(|| shown.keep.clone());
    let upload = use_signal(|| shown.upload.clone());
    let session = use_signal(|| shown.session.clone());
    let mut joining = use_signal(|| shown.joining);
    let mut teams = use_signal(|| shown.teams);
    let mut channels = use_signal(|| shown.channels);
    let mut notices = use_signal(|| shown.notices);
    let mut reset = use_signal(|| shown.reset);
    let mut bot = use_signal(|| shown.bot);
    let mut cards = use_signal(|| shown.cards);
    let hello = use_signal(|| shown.hello.clone());
    let mut guard = use_signal(|| own.peek().privacy);
    let show = use_task();
    let mut groups = use_signal(|| chosen);
    let mut saved = use_signal(|| false);
    let task = use_task();
    let save = move |()| task.run(async move {
        saved.set(false);
        let (o, f) = (val(own), val(first));
        let number = |v: Signal<String>| v.peek().trim().parse::<u32>().ok();
        let s = ServerSettings {
            display_name: text(&f.name, &name.peek(), o.display_name), imprint_url: text(&f.imprint, &imprint.peek(), o.imprint_url), privacy_url: text(&f.privacy, &privacy.peek(), o.privacy_url),
            brand_color: Some(color.peek().trim().to_owned()).filter(|c| !c.is_empty()), registration: changed(&f.joining, val(joining), o.registration), newcomer_days: number(days), default_groups: groups.peek().iter().map(|g| g.id).collect(),
            teams_by_admins: changed(&f.teams, val(teams), o.teams_by_admins), channels_by_admins: changed(&f.channels, val(channels), o.channels_by_admins), retention_days: number(keep),
            max_upload_mb: if *upload.peek() == f.upload { o.max_upload_mb } else { number(upload) }, session_days: if *session.peek() == f.session { o.session_days } else { number(session) },
            email_notices: changed(&f.notices, val(notices), o.email_notices), email_reset: changed(&f.reset, val(reset), o.email_reset),
            cards: changed(&f.cards, val(cards), o.cards), welcome_bot: changed(&f.bot, val(bot), o.welcome_bot), welcome_message: Some(hello.peek().trim().to_owned()).filter(|h| !h.is_empty()), privacy: val(guard),
        };
        api("PUT", "/v1/admin/settings", json!(s)).await?;
        let (mut own, mut first) = (own, first);
        first.set(Shown {
            name: val(name), imprint: val(imprint), privacy: val(privacy), joining: val(joining), teams: val(teams), channels: val(channels), notices: val(notices), reset: val(reset), bot: val(bot), cards: val(cards), hello: val(hello),
            color: val(color), days: val(days), keep: val(keep), upload: val(upload), session: val(session),
        });
        own.set(s);
        saved.set(true);
        Ok(())
    });
    let ways = vec![
        Item { value: Registration::Invite, label: rsx! { {t("admin.s_invite")} }, text: None },
        Item { value: Registration::Newcomer, label: rsx! { {t("admin.s_newcomer")} }, text: Some(t("admin.s_newcomer_text")) },
        Item { value: Registration::Member, label: rsx! { {t("admin.s_member")} }, text: None },
    ];
    rsx! {
        Form { look: "stick", task, submit: t("common.save"), saved: saved(), onsubmit: save,
            Group { title: t("admin.s_general"),
                Field { label: t("admin.s_name"), value: name, required: true }
                Field { label: t("admin.s_imprint"), kind: "url", value: imprint, optional: true }
                Field { label: t("admin.s_privacy"), kind: "url", value: privacy, optional: true }
            }
            Group { title: t("admin.s_look"),
                div { class: "with-color",
                    Field { label: t("admin.s_color"), hint: t("admin.s_color_hint"), value: color, pattern: "#[0-9a-fA-F]{{6}}", optional: true }
                    input { class: "color", r#type: "color", aria_label: t("admin.s_color_pick"), value: if color.read().len() == 7 { color() } else { "#0b5c6b".into() }, oninput: move |e| color.set(e.value()) }
                }
                LogoField {}
            }
            Group { title: t("admin.s_joining"),
                Choice { label: t("admin.s_registration"), value: joining(), onchange: move |v| joining.set(v), options: ways }
                if joining() == Registration::Newcomer { Field { label: t("admin.s_newcomer_days"), hint: t("admin.s_newcomer_days_hint"), kind: "number", min: 1, max: 3650, value: days, optional: true } }
                div {
                    if !groups.read().is_empty() {
                        ul { class: "plain-list chosen", aria_label: t("admin.s_groups"),
                            for g in groups() { li { key: "{g.id}", "{g.name} " IconButton { icon: "close", label: tv("details.remove", &[("name", &g.name)]), onclick: move |()| groups.write().retain(|x| x.id != g.id) } } }
                        }
                    }
                    GroupPicker { label: t("admin.s_groups"), exclude: groups.read().iter().map(|g| g.id).collect::<Vec<_>>(), onpick: move |g| groups.write().push(g) }
                }
            }
            Group { title: t("admin.s_welcome"),
                Check { label: t("admin.s_welcome_bot"), hint: t("admin.s_welcome_bot_hint"), checked: bot(), onchange: move |v| bot.set(v) }
                if bot() { LongField { label: t("admin.s_welcome_message"), hint: t("admin.s_welcome_message_hint"), value: hello, max: 4000 } }
                // Only what is stored can be shown.
                if bot() && first.read().bot && first.read().hello == hello() {
                    div { class: "buttons", button { r#type: "button", onclick: move |_| show.run(async move { ask_bot(true).await?; onclose.call(()); Ok(()) }), {t("admin.s_welcome_try")} } }
                }
                Problem { text: (show.error)() }
            }
            Group { title: t("card.community"), Check { label: t("admin.s_cards"), hint: t("admin.s_cards_hint"), checked: cards(), onchange: move |v| cards.set(v) } }
            Group { title: t("admin.s_rights"),
                Check { label: t("admin.s_teams"), checked: teams(), onchange: move |v| teams.set(v) }
                Check { label: t("admin.s_channels"), hint: t("admin.s_channels_hint"), checked: channels(), onchange: move |v| channels.set(v) }
                Field { label: t("admin.s_retention"), hint: t("admin.s_retention_hint"), kind: "number", min: 1, max: 36500, value: keep, optional: true }
            }
            // What is not stricter than usual is not stored at all.
            Group { title: t("admin.s_people"), text: t("admin.s_people_text"),
                Select { label: t("admin.s_write"), value: if guard.read().write_first == Some(Reach::Nobody) { "nobody" } else { "" }, options: vec![(String::new(), t("admin.s_write_shared")), ("nobody".into(), t("priv.nobody"))], onchange: move |v: String| guard.write().write_first = (v == "nobody").then_some(Reach::Nobody) }
                Check { label: t("admin.s_picture"), checked: guard.read().picture_elsewhere != Some(false), onchange: move |v: bool| guard.write().picture_elsewhere = (!v).then_some(false) }
                Check { label: t("admin.s_typing"), checked: guard.read().typing != Some(false), onchange: move |v: bool| guard.write().typing = (!v).then_some(false) }
            }
            Group { title: t("admin.o_mail"),
                Check { label: t("admin.s_email_notices"), checked: notices(), onchange: move |v| notices.set(v) }
                Check { label: t("admin.s_email_reset"), checked: reset(), onchange: move |v| reset.set(v) }
            }
            Group { title: t("admin.s_limits"),
                Field { label: t("admin.s_upload"), kind: "number", min: 1, max: 10000, value: upload, required: true }
                Field { label: t("admin.s_session"), kind: "number", min: 1, max: 365, value: session, required: true }
            }
        }
    }
}
/// Saved at once, like a profile picture.
#[component]
fn LogoField() -> Element {
    let mut done = use_signal(|| false);
    let task = use_task();
    let Some(server) = SNAPSHOT.read().as_ref().map(|s| s.server.clone()) else { return rsx! {} };
    let save = move |file: Option<dioxus::html::FileData>| task.run(async move {
        done.set(false);
        let data = match file {
            Some(f) => {
                let no = || relay_client::Error::Invalid("picture", "this picture cannot be used");
                let data = f.read_bytes().await.map_err(|_| no())?;
                Some(B64(platform::shrink(&data, "logo").await.ok_or_else(no)?))
            }
            None => None,
        };
        api("PUT", "/v1/admin/logo", json!({ "data": data })).await?;
        done.set(true);
        Ok(())
    });
    rsx! {
        div { class: "field",
            p { class: "hint", {t("admin.s_logo_hint")} }
            div { class: "with-face",
                if server.logo.is_some() { Logo { server: server.clone(), size: "28" } }
                div { class: "buttons",
                    label { class: "button", {t("admin.s_logo_upload")} input { class: "sr", r#type: "file", accept: "image/*", onchange: move |e: FormEvent| if let Some(f) = e.files().into_iter().next() { save(Some(f)) } } }
                    if server.logo.is_some() { button { r#type: "button", onclick: move |_| save(None), {t("admin.s_logo_remove")} } }
                }
            }
            p { role: "status", if done() { {t("common.saved")} } }
            Problem { text: (task.error)() }
        }
    }
}
#[derive(Clone, PartialEq)]
struct Shown {
    name: String, imprint: String, privacy: String, joining: Registration, teams: bool, channels: bool, notices: bool, reset: bool, bot: bool, cards: bool, hello: String, color: String, days: String, keep: String, upload: String, session: String,
}

const ROLES: [&str; 5] = ["newcomer", "member", "guest", "bot", "admin"];
const DEEDS: [(&str, &str); 7] = [("role", "a_set_role"), ("join", "a_join"), ("leave", "a_leave"), ("block", "a_block"), ("unblock", "a_unblock"), ("sign_out", "a_sign_out"), ("reset_totp", "a_reset_totp")];

#[derive(Clone, PartialEq)]
enum Picked { These(HashSet<UserAddr>), All }

/// `waiting`: shows at first only people who signed up on their own.
#[component]
fn Accounts(waiting: bool) -> Element {
    let q = use_signal(String::new);
    let mut role = use_signal(|| if waiting { "newcomer".to_owned() } else { String::new() });
    let adding = use_signal(|| false);
    let mut state = use_signal(String::new);
    let group = use_signal(|| None::<(GroupId, String)>);
    let mut picked = use_signal(|| Picked::These(HashSet::new()));
    let mut note = use_signal(String::new);
    let list = use_pages::<AccountInfo>(move || {
        let g = group().map(|g| g.0.to_string()).unwrap_or_default();
        Some(query("/v1/admin/accounts", &[("q", &q()), ("role", &role()), ("blocked", &state()), ("group", &g)]))
    });
    let ondone = use_later(move |n: usize| { note.set(tn("admin.a_done", n, &[])); picked.set(Picked::These(HashSet::new())); go(list.reload()); });
    // Another question, another selection: nobody should change people they no longer see.
    use_effect(move || { q(); role(); state(); group(); picked.set(Picked::These(HashSet::new())); });
    let items = list.items.read();
    let total = (list.total)();
    let own = me();
    let all_shown = move || Picked::These(list.items.peek().iter().map(|a| a.info.user.clone()).collect());
    let has = |u: &UserAddr| match &*picked.read() { Picked::All => true, Picked::These(p) => p.contains(u) };
    let n = match &*picked.read() { Picked::All => total, Picked::These(p) => p.len() };
    let page = !items.is_empty() && items.iter().all(|a| has(&a.info.user));
    let every = *picked.read() == Picked::All;
    let toggle = move |u: UserAddr, on: bool| {
        let mut p = match picked.peek().clone() { Picked::These(p) => p, Picked::All => list.items.peek().iter().map(|a| a.info.user.clone()).collect() };
        if on { p.insert(u); } else { p.remove(&u); }
        picked.set(Picked::These(p));
    };
    let whom = move || match picked.peek().clone() {
        Picked::These(p) => Whom::Users(p.into_iter().collect()),
        Picked::All => Whom::All(Filter { q: val(q), role: role.peek().parse().ok(), blocked: state.peek().parse().ok(), group: group.peek().as_ref().map(|g| g.0), offset: 0, limit: None }),
    };
    let filters: Vec<_> = [(String::new(), t("admin.a_all_roles"))].into_iter().chain(roles(&ROLES)).collect();
    rsx! {
        div { class: "toolbar",
            Field { label: t("admin.a_find"), value: q }
            Adder { label: t("set.invite"), open: adding, Invite {} }
        }
        div { class: "filters",
            Select { label: t("admin.a_role"), value: role(), onchange: move |v| role.set(v), options: filters }
            Select { label: t("admin.a_state"), value: state(), onchange: move |v| state.set(v), options: vec![(String::new(), t("admin.a_all")), ("false".into(), t("admin.a_active")), ("true".into(), t("admin.a_blocked"))] }
            GroupChoice { label: t("admin.a_group"), value: group }
        }
        Problem { text: (list.error)() }
        if !items.is_empty() { Check { label: t("admin.a_select_page"), checked: page, onchange: move |on| picked.set(if on { all_shown() } else { Picked::These(HashSet::new()) }) } }
        if page && total > items.len() { Check { label: tv("admin.a_select_all", &[("total", &total)]), checked: every, onchange: move |on| picked.set(if on { Picked::All } else { all_shown() }) } }
        ul { class: "box accounts",
            for a in items.iter() {
                li { key: "{a.info.user}", class: "row",
                    input { r#type: "checkbox", aria_label: tv("admin.a_select", &[("name", &format!("{} {}", a.info.display_name, short(&a.info.user)))]), checked: has(&a.info.user),
                        onchange: { let u = a.info.user.clone(); let mut toggle = toggle; move |e: FormEvent| toggle(u.clone(), e.checked()) } }
                    span { class: "grow",
                        "{a.info.display_name} " span { class: "quiet", {short(&a.info.user)} if own.as_ref() == Some(&a.info.user) { " (" {t("common.you")} ")" } } br {}
                        span { class: "quiet small",
                            {a.last_seen.map_or_else(|| t("admin.a_never"), |d| tv("admin.a_seen", &[("date", &date_time(d))]))}
                            if !a.groups.is_empty() { ". " {t("admin.groups")} ": " {a.groups.join(", ")} }
                        }
                    }
                    if a.info.deactivated { span { class: "tag", {t("admin.a_blocked")} } }
                    span { class: "tag", {t(&format!("role.{}", a.info.role))} }
                }
            }
        }
        More { shown: items.len(), total, loaded: (list.loaded)(), onmore: move |()| list.more() }
        p { role: "status", "{note}" }
        if n > 0 {
            Bulk { n, whom: Callback::new(move |()| whom()), ondone }
        }
    }
}

#[component]
fn Bulk(n: usize, whom: Callback<(), Whom>, ondone: Later<usize>) -> Element {
    let mut deed = use_signal(|| "role".to_owned());
    let mut role = use_signal(|| "member".to_owned());
    let group = use_signal(|| None::<(GroupId, String)>);
    let mut password = use_signal(String::new);
    let task = use_task();
    let grouped = matches!(deed.read().as_str(), "join" | "leave");
    let admin = *deed.read() == "role" && *role.read() == "admin";
    let act = move |()| {
        let whom = whom.call(());
        task.run(async move {
            let mut action = json!({ "do": val(deed) });
            if grouped { action["group"] = json!(group.peek().as_ref().map(|g| g.0)); }
            if *deed.peek() == "role" { action["role"] = json!(val(role)); }
            let mut body = json!({ "whom": whom, "action": action });
            if admin { body["confirm"] = client()?.proof(&Secret::Password(val(password))).await?; }
            let r = api("POST", "/v1/admin/accounts", body).await?;
            password.set(String::new());
            ondone.call(r["changed"].as_u64().and_then(|n| n.try_into().ok()).unwrap_or(0));
            Ok(())
        });
    };
    let submit = move |()| {
        if grouped && group.peek().is_none() { return }
        let d = val(deed);
        let name = DEEDS.iter().find(|x| x.0 == d).map(|x| t(&format!("admin.{}", x.1))).unwrap_or_default();
        if n > 1 || d == "block" || d == "reset_totp" { ask(tn("admin.a_apply_ask", n, &[]), name, act) } else { act(()) }
    };
    rsx! {
        section { class: "bulk",
            h4 { {tn("admin.a_selected", n, &[])} }
            Form { look: "inline", task, submit: t("admin.a_apply"), onsubmit: submit,
                Select { label: t("admin.a_action"), value: deed(), onchange: move |v| deed.set(v), options: DEEDS.iter().map(|(d, k)| ((*d).to_owned(), t(&format!("admin.{k}")))).collect::<Vec<_>>() }
                if *deed.read() == "role" { Select { label: t("admin.a_role"), value: role(), onchange: move |v| role.set(v), options: roles(&ROLES) } }
                if grouped { GroupChoice { label: t("admin.a_group"), value: group } }
                if admin { Field { label: t("set.current"), kind: "password", value: password, autocomplete: "current-password", required: true } }
            }
        }
    }
}

/// A line that opens to show more.
#[component]
fn Fold(title: String, about: String, children: Element) -> Element {
    let mut open = use_signal(|| false);
    rsx! {
        li {
            button { class: "row", aria_expanded: "{open}", onclick: move |_| open.toggle(), strong { "{title}" } " " span { class: "quiet grow", "{about}" } Icon { name: fold(open()) } }
            if open() { div { class: "inside", {children} } }
        }
    }
}

/// Name and description of something new, or of something that is there already.
#[component]
fn NameForm(label: String, #[props(default)] name: Option<String>, #[props(default)] about: String, submit: String, method: &'static str, path: String, ondone: Later) -> Element {
    let new = name.is_none();
    let mut name = use_signal(|| name.unwrap_or_default());
    let mut about = use_signal(|| about);
    let mut saved = use_signal(|| false);
    let task = use_task();
    rsx! {
        Form { task, submit, saved: saved(),
            onsubmit: move |()| { let path = path.clone(); task.run(async move {
                saved.set(false);
                api(method, &path, json!({ "name": val(name), "description": val(about) })).await?;
                if new { name.set(String::new()); about.set(String::new()); }
                saved.set(true);
                ondone.call(());
                Ok(())
            }) },
            Field { label, value: name, required: true, focus: new }
            Field { label: t("admin.g_description"), value: about, optional: true }
        }
    }
}
/// Deletes something after a question. At the end of everything else.
#[component]
fn Delete(label: String, question: String, path: String, ondone: Later) -> Element {
    let task = use_task();
    rsx! {
        Problem { text: (task.error)() }
        div { class: "buttons", button { class: "with-icon final", onclick: { let label = label.clone(); move |_| { let path = path.clone(); ask(question.clone(), label.clone(), move |()| { let path = path.clone(); task.run(async move { api("DELETE", &path, Value::Null).await?; ondone.call(()); Ok(()) }) }) } }, Icon { name: "bin" } "{label}" } }
    }
}

#[component]
fn Groups() -> Element {
    let q = use_signal(String::new);
    let list = use_pages::<GroupInfo>(move || Some(query("/v1/groups", &[("q", &q())])));
    let reload = use_later(move |()| go(list.reload()));
    let mut adding = use_signal(|| false);
    let made = use_later(move |()| { adding.set(false); reload.call(()) });
    rsx! {
        p { {t("admin.g_text")} }
        div { class: "toolbar",
            Field { label: t("details.find"), value: q }
            Adder { label: t("admin.g_new"), open: adding, NameForm { label: t("admin.g_name"), submit: t("admin.g_create"), method: "POST", path: "/v1/admin/groups", ondone: made } }
        }
        Problem { text: (list.error)() }
        ul { class: "box", for g in list.items.read().iter() { Fold { key: "{g.id}", title: g.name.clone(), about: people(g.members), GroupPane { g: g.clone(), reload } } } }
        More { shown: list.items.read().len(), total: (list.total)(), loaded: (list.loaded)(), onmore: move |()| list.more() }
    }
}

#[component]
fn GroupPane(g: GroupInfo, reload: Later) -> Element {
    let id = g.id;
    let q = use_signal(String::new);
    let people = use_pages::<AccountInfo>(move || Some(query("/v1/admin/accounts", &[("group", &id.to_string()), ("q", &q())])));
    let task = use_task();
    let change = move |user: UserAddr, what: &'static str| task.run(async move {
        api("POST", "/v1/admin/accounts", json!({ "whom": { "users": [user] }, "action": { "do": what, "group": id } })).await?;
        people.reload().await;
        reload.call(());
        Ok(())
    });
    let total = (people.total)();
    rsx! {
        PersonPicker { label: t("admin.g_add"), exclude: people.items.read().iter().map(|a| a.info.user.clone()).collect::<Vec<_>>(), focus: false, onpick: move |s: Someone| change(s.user, "join") }
        if total > 20 || !q.read().is_empty() { Field { label: t("details.find"), value: q } }
        Problem { text: (task.error)().or_else(|| (people.error)()) }
        ul { class: "plain-list", aria_label: tv("teams.members", &[("name", &g.name)]),
            for a in people.items.read().iter() {
                li { key: "{a.info.user}", class: "row",
                    span { class: "grow", "{a.info.display_name} " span { class: "quiet", {short(&a.info.user)} } }
                    IconButton { icon: "close", label: tv("details.remove", &[("name", &a.info.display_name)]), onclick: { let u = a.info.user.clone(); move |()| change(u.clone(), "leave") } }
                }
            }
        }
        More { shown: people.items.read().len(), total, loaded: (people.loaded)(), onmore: move |()| people.more() }
        NameForm { label: t("admin.g_name"), name: g.name.clone(), about: g.description.clone(), submit: t("common.save"), method: "PATCH", path: "/v1/admin/groups/{id}", ondone: reload }
        Delete { label: t("admin.g_delete"), question: tv("admin.g_delete_ask", &[("name", &g.name)]), path: "/v1/admin/groups/{id}", ondone: reload }
    }
}

#[derive(Clone, PartialEq, Deserialize)]
struct TeamRow { id: TeamId, name: String, description: String, members: i64, channels: i64 }

#[component]
fn TeamsArea() -> Element {
    let q = use_signal(String::new);
    let list = use_pages::<TeamRow>(move || Some(query("/v1/admin/teams", &[("q", &q())])));
    let reload = use_later(move |()| go(list.reload()));
    let about = |x: &TeamRow| format!("{}, {}", people(x.members), tn("admin.t_channels", usize::try_from(x.channels).unwrap_or(0), &[]));
    let mut adding = use_signal(|| false);
    let made = use_later(move |()| { adding.set(false); reload.call(()) });
    rsx! {
        div { class: "toolbar",
            Field { label: t("details.find"), value: q }
            Adder { label: t("teams.new"), open: adding, NameForm { label: t("teams.name"), submit: t("teams.create"), method: "POST", path: "/v1/teams", ondone: made } }
        }
        Problem { text: (list.error)() }
        ul { class: "box",
            for x in list.items.read().iter() {
                Fold { key: "{x.id}", title: x.name.clone(), about: about(x),
                    TeamMembers { id: x.id, name: x.name.clone(), admin: true, leave: false, reload }
                    NameForm { label: t("teams.name"), name: x.name.clone(), about: x.description.clone(), submit: t("common.save"), method: "PATCH", path: "/v1/admin/teams/{x.id}", ondone: reload }
                    Delete { label: t("admin.t_delete"), question: tv("admin.t_delete_ask", &[("name", &x.name)]), path: "/v1/admin/teams/{x.id}", ondone: reload }
                }
            }
        }
        More { shown: list.items.read().len(), total: (list.total)(), loaded: (list.loaded)(), onmore: move |()| list.more() }
    }
}

#[derive(Clone, PartialEq, Deserialize)]
struct ChannelRow { id: ChannelId, name: String, team: Option<String>, visibility: String, level: String, archived: bool, newcomers: bool, members: i64, admins: i64 }

#[component]
fn Channels() -> Element {
    let q = use_signal(String::new);
    let list = use_pages::<ChannelRow>(move || Some(query("/v1/admin/channels", &[("q", &q())])));
    let reload = use_later(move |()| go(list.reload()));
    let about = |c: &ChannelRow| {
        let mut a: Vec<String> = c.team.iter().cloned().collect();
        a.push(t(&format!("level.{}", c.level)));
        a.push(people(c.members));
        if c.newcomers { a.push(t("channel.newcomers")) }
        if c.archived { a.push(t("admin.c_archived")) }
        if c.admins == 0 { a.push(t("admin.c_no_admin")) }
        a.join(", ")
    };
    rsx! {
        p { {t("admin.c_text")} }
        Field { label: t("details.find"), value: q }
        Problem { text: (list.error)() }
        ul { class: "box", for c in list.items.read().iter() { Fold { key: "{c.id}", title: c.name.clone(), about: about(c), ChannelPane { c: c.clone(), reload } } } }
        More { shown: list.items.read().len(), total: (list.total)(), loaded: (list.loaded)(), onmore: move |()| list.more() }
    }
}

#[component]
fn ChannelPane(c: ChannelRow, reload: Later) -> Element {
    let id = c.id;
    let archived = c.archived;
    let mut sure = use_signal(|| false);
    let password = use_signal(String::new);
    let task = use_task();
    let erase = use_task();
    let change = move |v: Value| task.after(async move { api("PATCH", &format!("/v1/admin/channels/{id}"), v).await?; reload.call(()); Ok(()) });
    rsx! {
        Problem { text: (task.error)() }
        if c.visibility == "public" && c.level == "open" { Check { label: t("channel.newcomers"), hint: t("channel.newcomers_hint"), checked: c.newcomers, onchange: move |v: bool| change(json!({ "newcomers": v })) } }
        PersonPicker { label: t("admin.c_admin"), exclude: vec![], focus: false, onpick: move |s: Someone| change(json!({ "admin": s.user })) }
        div { class: "buttons",
            button { onclick: move |_| change(json!({ "archived": !archived })), if archived { {t("details.unarchive")} } else { {t("details.archive")} } }
            button { class: "with-icon final", aria_expanded: "{sure}", onclick: move |_| sure.toggle(), Icon { name: "bin" } {t("admin.c_delete")} }
        }
        if sure() {
            Form { task: erase, danger: true, submit: t("admin.c_delete"), working: t("auth.deriving"),
                onsubmit: move |()| erase.run(async move {
                    let confirm = client()?.proof(&Secret::Password(val(password))).await?;
                    api("POST", &format!("/v1/admin/channels/{id}/delete"), json!({ "confirm": confirm })).await?;
                    reload.call(());
                    Ok(())
                }),
                p { {tv("admin.c_delete_text", &[("name", &c.name)])} }
                Field { label: t("set.current"), kind: "password", value: password, autocomplete: "current-password", required: true }
            }
        }
    }
}

#[derive(Clone, PartialEq, Deserialize)]
struct Entry { id: i64, at: DateTime<Utc>, actor: String, action: String, target: String, detail: Value }

#[derive(Clone, PartialEq, Deserialize)]
struct Report { id: uuid::Uuid, reporter: String, accused: String, reason: String, excerpt: Option<String>, messages: Vec<ReportedText>, created_at: DateTime<Utc> }
#[derive(Clone, PartialEq, Deserialize)]
struct ReportedText { text: String, proven: bool }

#[component]
fn Reports() -> Element {
    let mut list = use_signal(|| None::<Vec<Report>>);
    let task = use_task();
    use_hook(move || task.run(async move { list.set(Some(get("/v1/admin/reports").await?)); Ok(()) }));
    let close = move |id: uuid::Uuid| ask(t("admin.r_done_ask"), t("admin.r_done"), move |()| task.run(async move {
        api("DELETE", &format!("/v1/admin/reports/{id}"), Value::Null).await?;
        list.set(Some(get("/v1/admin/reports").await?));
        Ok(())
    }));
    let who = |a: &str| a.parse::<UserAddr>().map_or_else(|_| a.to_owned(), |u| short(&u));
    let system = SNAPSHOT.read().as_ref().map(|s| format!("@system:{}", s.server.server)).unwrap_or_default();
    rsx! {
        p { {t("admin.r_text")} }
        Problem { text: (task.error)() }
        if list.read().as_ref().is_some_and(Vec::is_empty) { p { class: "quiet", {t("admin.r_none")} } }
        if let Some(l) = list().filter(|l| !l.is_empty()) {
            ul { class: "box",
                for r in l {
                    li { key: "{r.id}",
                        Line { title: who(&r.accused), text: format!("{} – {}{}", r.reason, if r.reporter == system { String::new() } else { format!("{}, ", tv("admin.r_by", &[("name", &who(&r.reporter))])) }, date_time(r.created_at)), open: !r.messages.is_empty() || r.excerpt.is_some(),
                            action: rsx! { button { aria_label: tv("req.of", &[("action", &t("admin.r_done")), ("name", &who(&r.accused))]), onclick: move |_| close(r.id), {t("admin.r_done")} } },
                            for (i, m) in r.messages.iter().enumerate() { blockquote { key: "{i}", class: "intro", "{m.text}" br {} span { class: "quiet small", {t(if m.proven { "admin.r_proven" } else { "admin.r_open" })} } } }
                            if let (true, Some(x)) = (r.messages.is_empty(), &r.excerpt) { blockquote { class: "intro", "{x}" br {} span { class: "quiet small", {t("admin.r_open")} } } }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Log() -> Element {
    let mut list = use_signal(Vec::<Entry>::new);
    let mut end = use_signal(|| false);
    let task = use_task();
    let load = move || task.run(async move {
        let before = list.peek().last().map(|e| format!("?before={}", e.id)).unwrap_or_default();
        let more: Vec<Entry> = get(&format!("/v1/admin/audit{before}")).await?;
        end.set(more.len() < 50);
        list.write().extend(more);
        Ok(())
    });
    use_hook(load);
    // The server's own actor is no address.
    let who = |a: &str| a.parse::<UserAddr>().map_or_else(|_| a.to_owned(), |u| short(&u));
    let detail = |d: &Value| if d.is_null() || d.as_object().is_some_and(serde_json::Map::is_empty) { String::new() } else { d.to_string() };
    rsx! {
        p { {t("admin.l_text")} }
        Problem { text: (task.error)() }
        ul { class: "box log",
            for e in list.read().iter() {
                li { key: "{e.id}",
                    span { class: "quiet small", time { datetime: e.at.to_rfc3339(), {date_time(e.at)} } " " {who(&e.actor)} } br {}
                    // The names of actions are the same as in the admin tool.
                    code { "{e.action}" } " {e.target} " span { class: "quiet small", {detail(&e.detail)} }
                }
            }
        }
        if !end() && !list.read().is_empty() { button { onclick: move |_| load(), {t("admin.l_older")} } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn untouched_settings_keep_following_the_server() {
        assert_eq!(changed(&true, true, None), None);
        assert_eq!(changed(&true, false, None), Some(false));
        assert_eq!(text("Relay", "Relay ", None), None);
        assert_eq!(text("https://a.org", "", Some("https://a.org".into())), None);
        assert_eq!(text("", "https://a.org", None), Some("https://a.org".into()));
    }
}
