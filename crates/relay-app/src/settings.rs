//! Profile, display, security, devices, data.

use crate::{auth::{RecoveryCode, apply_look, set_language}, cards::MyCardForm, confirm::confirmed, dom, face::FaceSettings, lists::GroupChoice, platform::{self, Saved}, privacy::PrivacyArea, secret::*, store::*, texts::{LANG, Lang, date_time, t, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::{EarlierKeys, NewStart, Secret, prefs::Change};
use relay_proto::{CredentialKind, DefaultNotify, DeviceInfo, GroupId, Notify, OrgRecoveryInfo};
use serde::Deserialize;
use serde_json::{Value, json};

#[component]
pub fn Settings(#[props(default = "profile")] at: &'static str, onclose: EventHandler<()>) -> Element {
    let mut area = use_signal(|| at);
    let mut mail = use_signal(|| None::<MailSettings>);
    use_hook(|| go(async move { let _ = load_me().await; if let Ok(m) = mail_settings().await { mail.set(m) } }));
    if SNAPSHOT.read().is_none() { return rsx! {} }
    let cards = SNAPSHOT.read().as_ref().is_some_and(|s| s.server.cards);
    let areas: Vec<_> = ["profile", "card", "look", "notices", "privacy", "security", "devices", "data"].into_iter().filter(|id| cards || *id != "card").map(|id| Area { id, label: t(&format!("set.{id}")), apart: id == "privacy" }).collect();
    rsx! {
        Panes { title: t("set.title"), areas, area, onclose,
            match area() {
                "card" => rsx! { MyCardForm {} },
                "look" => rsx! { Look {} },
                "notices" => rsx! { Notices { mail } MailAddress { mail } },
                "privacy" => rsx! { PrivacyArea { area } },
                "security" => rsx! { Security { mail, onmail: move |()| area.set("notices") } Earlier {} },
                "devices" => rsx! { Devices {} },
                "data" => rsx! { Data {} },
                _ => rsx! { Profile {} },
            }
        }
    }
}

#[component]
fn Profile() -> Element {
    let name = use_signal(|| SNAPSHOT.peek().as_ref().map(|s| s.me.display_name.clone()).unwrap_or_default());
    let mut saved = use_signal(|| false);
    let task = use_task();
    let Some(user) = SNAPSHOT.read().as_ref().map(|s| s.me.user.to_string()) else { return rsx! {} };
    rsx! {
        Group { title: t("set.seen"),
            FaceSettings {}
            Form { look: "inline", task, submit: t("common.save"), saved: saved(),
                onsubmit: move |()| task.run(async move {
                    saved.set(false);
                    api("PATCH", "/v1/me", json!({ "display_name": val(name) })).await?;
                    if let Some(s) = SNAPSHOT.write().as_mut() { s.me.display_name = val(name); }
                    saved.set(true);
                    Ok(())
                }),
                Field { label: t("auth.display_name"), value: name, required: true, autocomplete: "name" }
            }
            Line { title: t("set.address"), mono: user.clone(), text: t("set.address_text"), action: rsx! { CopyButton { text: user } } }
        }
        Group { SignOut { title: t("set.sign_out"), text: t("set.sign_out_text") } }
    }
}

/// Signs out this device. In the profile, where people look for it, and in the list of devices.
#[component]
fn SignOut(title: String, #[props(default)] tag: String, text: String) -> Element {
    let out = use_task();
    let error = (out.error)();
    rsx! {
        Line { title, tag, text, open: error.is_some(),
            action: rsx! { button { onclick: move |_| ask(t("set.sign_out_ask"), t("set.sign_out"), move |()| out.run(async { sign_out(client()?).await; Ok(()) })), {t("set.sign_out")} } },
            Problem { text: error }
        }
    }
}

#[component]
fn Look() -> Element {
    // The snapshot changes with every choice, also with one made on another device.
    let _ = SNAPSHOT.read();
    let theme = platform::setting("theme").unwrap_or_else(|| "auto".into());
    let look = use_task();
    rsx! {
        Group {
            Select { label: t("set.language"), value: LANG().code().to_owned(), options: Lang::ALL.map(|l| (l.code().into(), l.name().into())).to_vec(), onchange: move |l: String| { set_language(Lang::from(&l)); look.after(prefer(Change::Language { language: l })) } }
            Select { label: t("set.theme"), value: theme, options: vec![("auto".into(), t("set.theme_auto")), ("light".into(), t("set.theme_light")), ("dark".into(), t("set.theme_dark"))],
                onchange: move |v: String| { platform::set_setting("theme", &v); apply_look(); look.after(prefer(Change::Theme { theme: v })) } }
            Problem { text: (look.error)() }
        }
    }
}

#[derive(Clone, PartialEq, Deserialize)]
struct MailSettings { address: Option<String>, waiting: bool }
async fn mail_settings() -> relay_client::Result<Option<MailSettings>> { get("/v1/me/mail").await.map(Some) }

/// All choices for how often somebody hears about new messages.
pub fn often() -> Vec<(String, String)> { Notify::ALL.iter().map(|n| (n.to_string(), t(&format!("notify.{n}")))).collect() }

#[component]
fn Notices(mail: Signal<Option<MailSettings>>) -> Element {
    // Until somebody changes it here, what the server says counts, also if it comes a moment later.
    let mut chosen = use_signal(|| None::<DefaultNotify>);
    let mut allowed = use_signal(platform::notice_state);
    let task = use_task();
    let mut change = move |n: DefaultNotify| {
        chosen.set(Some(n));
        task.after(async move {
            // What was chosen last, whichever request comes first.
            let n = chosen.try_peek().ok().and_then(|c| *c).unwrap_or(n);
            let r = api("PUT", "/v1/me/notify", json!(n)).await;
            if r.is_err() && let Ok(mut c) = chosen.try_write() { *c = None; }
            r.map(drop)
        });
    };
    let by_mail = SNAPSHOT.read().as_ref().is_some_and(|s| s.server.email_notices);
    let n = chosen().or_else(|| SNAPSHOT.read().as_ref().map(|s| s.notify)).unwrap_or_default();
    rsx! {
        Group { text: format!("{} {}", t("set.notices_text"), t("set.notice_what")),
            Select { label: t("set.notice_app"), value: n.app.to_string(), options: often(), onchange: move |v: String| if let Ok(app) = v.parse() { change(DefaultNotify { app, ..n }) } }
            if n.app != Notify::Off && *allowed.read() == "default" { div { button { onclick: move |_| go(async move { platform::ask_notices().await; allowed.set(platform::notice_state()); }), {t("set.notice_permit")} } } }
            if n.app != Notify::Off && *allowed.read() == "denied" { p { class: "hint", {t("set.notice_blocked")} } }
            if platform::PHONE { p { class: "hint", {t("set.notice_phone")} } }
            if by_mail {
                Select { label: t("set.notice_mail"), value: n.mail.to_string(), options: often(), onchange: move |v: String| if let Ok(mail) = v.parse() { change(DefaultNotify { mail, ..n }) } }
                if n.mail != Notify::Off && mail.read().as_ref().is_some_and(|m| m.address.is_none()) { p { class: "hint", {t("set.notice_no_mail")} } }
            }
            Problem { text: (task.error)() }
        }
    }
}

#[component]
fn MailAddress(mail: Signal<Option<MailSettings>>) -> Element {
    let mut mail = mail;
    let mut open = use_signal(|| false);
    let address = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut code = use_signal(String::new);
    let mut note = use_signal(String::new);
    let mut task = use_task();
    let used = SNAPSHOT.read().as_ref().is_some_and(|s| s.server.email_notices || s.server.email_reset);
    let Some(m) = mail() else { return rsx! {} };
    if !used && m.address.is_none() { return rsx! {} }
    let remove = move |()| ask(t("set.mail_remove_ask"), t("set.mail_remove"), move |()| task.run(async move { api("DELETE", "/v1/me/mail", Value::Null).await?; note.set(String::new()); mail.set(mail_settings().await?); Ok(()) }));
    let error = (task.error)();
    rsx! {
        Group { title: t("set.mail"),
            Line { title: m.address.as_ref().map(|a| tv("set.mail_now", &[("address", a)])).unwrap_or_default(), text: t("set.mail_text"), note: note(), open: open() || (!m.waiting && error.is_some()),
                action: rsx! {
                    button { aria_expanded: "{open}", onclick: move |_| { open.toggle(); note.set(String::new()); task.error.set(None) }, {t("set.mail_change")} }
                    if m.address.is_some() { IconButton { icon: "bin", label: t("set.mail_remove"), onclick: remove } }
                },
                if open() {
                    Form { task, submit: t("auth.mail_send"), working: t("auth.deriving"),
                        onsubmit: move |()| task.run(async move {
                            let to = address.peek().trim().to_owned();
                            client()?.set_mail_address(&Secret::Password(val(password)), &to, LANG.peek().code()).await?;
                            note.set(tv("set.mail_sent", &[("address", &to)]));
                            password.set(String::new());
                            open.set(false);
                            mail.set(mail_settings().await?);
                            Ok(())
                        }),
                        Field { label: t("set.mail"), kind: "email", name: "email", value: address, autocomplete: "email", required: true, focus: true }
                        Field { label: t("set.current"), kind: "password", value: password, autocomplete: "current-password", required: true }
                    }
                } else { Problem { text: error } }
            }
            if m.waiting && !open() {
                Form { look: "inline", task, submit: t("set.mail_confirm"),
                    onsubmit: move |()| task.run(async move {
                        api("POST", "/v1/me/mail/confirm", json!({ "code": code.peek().trim() })).await?;
                        code.set(String::new());
                        note.set(t("set.mail_done"));
                        mail.set(mail_settings().await?);
                        Ok(())
                    }),
                    Field { label: t("auth.mail_code"), value: code, autocomplete: "one-time-code", mono: true, required: true }
                }
            }
        }
    }
}

/// A new password without the old one, on a device that still has the keys.
#[component]
fn Forgot(mail: Signal<Option<MailSettings>>, ondone: Later<String>, onmail: EventHandler<()>) -> Element {
    let by_server = SNAPSHOT.read().as_ref().is_some_and(|s| s.server.email_reset);
    let own = mail.read().as_ref().and_then(|m| m.address.clone()).filter(|_| by_server);
    let can_mail = own.is_some();
    let mut by_mail = use_signal(|| can_mail);
    let mut sent = use_signal(|| false);
    let code = use_signal(String::new);
    let fresh = use_signal(String::new);
    let ask_code = use_task();
    let mut task = use_task();
    let input = use_secret(CredentialKind::RecoveryCode);
    let mut ways = vec![("recovery_code".to_owned(), t("auth.code")), ("key_file".to_owned(), t("auth.key_file"))];
    if can_mail { ways.insert(0, ("mail".into(), t("auth.mail_code"))) }
    rsx! {
        div {
            p { {t(if can_mail { "set.forgot_text" } else { "set.forgot_no_mail" })} }
            if by_server && !can_mail { button { r#type: "button", class: "link", onclick: move |_| onmail.call(()), {t("set.mail_change")} } }
            Select { label: t("set.confirm_with"), value: if by_mail() { "mail".to_owned() } else { word((input.kind)()) }, options: ways,
                onchange: move |v: String| { by_mail.set(v == "mail"); input.ask_for(v.parse().unwrap_or(CredentialKind::RecoveryCode)); task.error.set(None) } }
            if by_mail() && !sent() {
                Form { task: ask_code, submit: t("auth.mail_send"), onsubmit: move |()| ask_code.run(async move { api("POST", "/v1/me/password-code", json!({})).await?; sent.set(true); Ok(()) }), "" }
            } else {
                Form { task, submit: t("set.change_password"), working: t("auth.deriving"),
                    onsubmit: move |()| task.run(async move {
                        let c = client()?;
                        if val(by_mail) { c.change_password_by_mail(code.peek().trim(), &val(fresh)).await? } else { c.change_password(&input.read().await?.0, &val(fresh)).await? }
                        keep_new_password(&val(fresh)).await;
                        ondone.call(t("set.password_changed"));
                        Ok(())
                    }),
                    if by_mail() {
                        p { role: "status", {tv("set.mail_sent", &[("address", &own.unwrap_or_default())])} }
                        Field { label: t("auth.mail_code"), value: code, autocomplete: "one-time-code", mono: true, required: true, focus: true }
                    } else { SecretField { input } }
                    Field { label: t("set.new_password"), hint: t("auth.password_hint"), kind: "password", value: fresh, autocomplete: "new-password", required: true, minlength: 12 }
                }
            }
        }
    }
}
/// A device that keeps the password should keep the new one.
async fn keep_new_password(new: &str) {
    if platform::WEB || platform::setting("keep_password").is_none_or(|v| v.is_empty()) { return }
    if let Some(u) = me() { platform::remember_password(&base(), u.name(), Some(new)).await; }
}

/// After a new start: what was written before it opens with a secret from that time.
#[component]
fn Earlier() -> Element {
    let mut list = use_signal(Vec::<EarlierKeys>::new);
    let load = move || go(async move { if let Ok(c) = client() && let Ok(l) = c.earlier_keys().await { list.set(l) } });
    use_hook(load);
    let reload = use_later(move |()| load());
    if list.read().is_empty() { return rsx! {} }
    rsx! {
        Group { title: t("set.earlier"),
            for k in list() { EarlierEntry { key: "{k.id}", k, reload } }
        }
    }
}
#[component]
fn EarlierEntry(k: EarlierKeys, reload: Later) -> Element {
    // Passkeys work only in browsers.
    let mut kinds: Vec<CredentialKind> = k.methods.iter().map(|m| m.kind).filter(|k| *k != CredentialKind::Passkey).collect();
    kinds.dedup();
    let input = use_secret(kinds.first().copied().unwrap_or(CredentialKind::Password));
    let mut done = use_signal(|| false);
    let task = use_task();
    let name = |k: CredentialKind| t(match k { CredentialKind::RecoveryCode => "auth.code", CredentialKind::KeyFile => "auth.key_file", _ => "auth.password" });
    let at = date_time(k.at);
    let id = k.id.clone();
    let keys = use_signal(|| k);
    rsx! {
        div {
            p { {tv("set.earlier_text", &[("date", &at)])} }
            p { role: "status", if done() { {t("set.earlier_done")} } }
            Form { task, submit: t("set.earlier_open"), working: t("auth.deriving"),
                extra: rsx! { button { r#type: "button", class: "final", onclick: move |_| { let id = id.clone(); ask(t("set.earlier_forget_ask"), t("set.earlier_forget"), move |()| { let id = id.clone(); task.run(async move { let path = format!("/v1/me/retired/{}", relay_client::http::escape(&id)); confirmed(|| api("DELETE", &path, Value::Null)).await?; reload.call(()); Ok(()) }) }) }, {t("set.earlier_forget")} } },
                onsubmit: move |()| task.run(async move {
                    client()?.open_earlier_keys(&val(keys), &input.read().await?.0).await?;
                    refresh().await;
                    input.clear();
                    done.set(true);
                    Ok(())
                }),
                Select { label: t("set.earlier_with"), value: word((input.kind)()), options: kinds.iter().map(|k| (word(*k), name(*k))).collect::<Vec<_>>(), onchange: move |v: String| input.ask_for(v.parse().unwrap_or(CredentialKind::Password)) }
                SecretField { input }
            }
        }
    }
}

/// Administrators together may open the account, if the person agrees.
#[component]
fn Org(o: OrgRecoveryInfo) -> Element {
    let task = use_task();
    let Some(me) = ME() else { return rsx! {} };
    let yes = me["org_recovery"] == true;
    let error = (task.error)();
    let text = if yes { tv("set.org_yes", &[("threshold", &o.threshold)]) } else { format!("{} {}", t("set.org_no"), tv("auth.org_recovery_hint", &[("threshold", &o.threshold)])) };
    rsx! {
        Line { title: t("set.org"), text, open: error.is_some(),
            action: rsx! { button { aria_disabled: "{task.busy}", onclick: move |_| task.run(async move { let c = client()?; confirmed(|| c.allow_org_recovery(!yes)).await?; load_me().await }), {t(if yes { "set.org_end" } else { "set.org_allow" })} } },
            Problem { text: error }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum What { Password, Code, File, Totp }

#[component]
fn Security(mail: Signal<Option<MailSettings>>, onmail: EventHandler<()>) -> Element {
    let mut password = use_signal(String::new);
    let mut fresh = use_signal(String::new);
    let mut digits = use_signal(String::new);
    let mut note = use_signal(|| None::<(What, String)>);
    let mut code = use_signal(|| None::<String>);
    let mut totp = use_signal(|| None::<Value>);
    let mut what = use_signal(|| None::<What>);
    let mut lost = use_signal(|| false);
    let mut phrase = use_signal(String::new);
    // A new key file that is not in a safe place yet.
    let mut unsaved = use_signal(|| None::<String>);
    let mut task = use_task();
    let mut choose = move |w: What| {
        let v = if *what.peek() == Some(w) { None } else { Some(w) };
        what.set(v); lost.set(false); phrase.set(String::new()); password.set(String::new()); note.set(None); code.set(None); totp.set(None); task.error.set(None);
    };
    let finish = use_later(move |text: String| {
        let at = *what.peek();
        note.set(at.map(|w| (w, text)));
        what.set(None); phrase.set(String::new()); password.set(String::new()); fresh.set(String::new()); digits.set(String::new());
        go(async { let _ = load_me().await; });
    });
    let current = rsx! { Field { label: t("set.current"), kind: "password", value: password, autocomplete: "current-password", required: true } };
    let on = ME.read().as_ref().map(|m| m["totp"] == true);
    let org = SNAPSHOT.read().as_ref().and_then(|s| s.server.org_recovery.clone());
    let secret = move || Secret::Password(val(password));
    let said = |w: What| note.read().as_ref().filter(|n| n.0 == w).map(|n| n.1.clone()).unwrap_or_default();
    let open = |w: What| what() == Some(w);
    rsx! {
        Group { title: t("auth.sign_in"),
            Line { title: t("auth.password"), note: said(What::Password), open: open(What::Password),
                action: rsx! { button { aria_expanded: "{open(What::Password)}", onclick: move |_| choose(What::Password), {t("set.change_password")} } },
                if lost() { Forgot { mail, ondone: finish, onmail } } else {
                    Form { task, submit: t("set.change_password"), working: t("auth.deriving"),
                        extra: rsx! { button { r#type: "button", class: "link", onclick: move |_| { lost.set(true); task.error.set(None) }, {t("set.forgot")} } },
                        onsubmit: move |()| task.run(async move { client()?.change_password(&secret(), &val(fresh)).await?; keep_new_password(&val(fresh)).await; finish.call(t("set.password_changed")); Ok(()) }),
                        {current.clone()}
                        Field { label: t("set.new_password"), hint: t("auth.password_hint"), kind: "password", value: fresh, autocomplete: "new-password", required: true, minlength: 12 }
                    }
                }
            }
            if let Some(on) = on {
                Line { title: t("set.totp"), text: t(if on { "set.totp_on" } else { "set.totp_text" }), open: open(What::Totp),
                    action: rsx! { button { aria_expanded: "{open(What::Totp)}", aria_label: format!("{}: {}", t("set.totp"), t(if on { "set.totp_disable" } else { "set.totp_enable" })), onclick: move |_| choose(What::Totp), {t(if on { "set.totp_disable" } else { "set.totp_enable" })} } },
                    if on {
                        Form { task, danger: true, submit: t("set.totp_disable"), working: t("auth.deriving"),
                            onsubmit: move |()| task.run(async move { client()?.disable_totp(&secret()).await?; finish.call(String::new()); Ok(()) }),
                            {current.clone()}
                        }
                    } else if let Some(x) = totp() {
                        Form { task, submit: t("set.totp_enable"),
                            onsubmit: { let secret = x["secret"].clone(); move |()| { let secret = secret.clone(); task.run(async move {
                                let code: String = digits.peek().chars().filter(|c| !c.is_whitespace()).collect();
                                confirmed(|| api("POST", "/v1/me/totp", json!({ "secret": secret, "code": code }))).await?;
                                finish.call(String::new());
                                Ok(())
                            }) } },
                            p { {t("set.totp_scan")} }
                            Qr { text: x["uri"].as_str().unwrap_or_default().to_owned(), label: t("set.totp_qr") }
                            p { class: "code", {x["text"].as_str().unwrap_or_default()} }
                            CopyButton { text: x["text"].as_str().unwrap_or_default().to_owned() }
                            Field { label: t("auth.totp"), hint: t("auth.totp_hint"), value: digits, inputmode: "numeric", autocomplete: "one-time-code", required: true }
                        }
                    } else {
                        Form { task, submit: t("common.next"), onsubmit: move |()| task.run(async move { totp.set(Some(api("GET", "/v1/me/totp", Value::Null).await?)); Ok(()) }), "" }
                    }
                }
            }
        }
        Group { title: t("set.lost"),
            Line { title: t("auth.code"), text: t("set.code_text"), note: said(What::Code), open: open(What::Code),
                action: rsx! { button { aria_expanded: "{open(What::Code)}", onclick: move |_| choose(What::Code), {t("set.new_code")} } },
                match code() {
                    Some(c) => rsx! { RecoveryCode { code: c, ondone: move |()| finish.call(String::new()) } },
                    None => rsx! {
                        Form { task, submit: t("set.new_code"), working: t("auth.deriving"),
                            onsubmit: move |()| task.run(async move { code.set(Some(client()?.new_recovery_code(&secret()).await?)); Ok(()) }),
                            p { {t("set.new_code_text")} } {current.clone()}
                        }
                    },
                }
            }
            Line { title: t("auth.key_file"), text: t("set.file_text"), note: said(What::File), open: open(What::File),
                action: rsx! { button { aria_expanded: "{open(What::File)}", onclick: move |_| choose(What::File), {t("set.key_file")} } },
                Form { task, submit: t("set.key_file"), working: t("auth.deriving"),
                    onsubmit: move |()| task.run(async move {
                        if unsaved.peek().is_none() {
                            let phrase = Some(val(phrase)).filter(|p| !p.is_empty());
                            let text = client()?.new_key_file(&secret(), phrase.as_deref()).await?;
                            unsaved.set(Some(text));
                        }
                        let text = val(unsaved).unwrap_or_default();
                        let name = me().map(|u| u.name().to_owned()).unwrap_or_default();
                        match platform::save(&format!("relay-{name}.relaykey"), text.into_bytes()).await? {
                            Saved::Cancelled => return Ok(()),
                            Saved::Done => finish.call(t("set.key_file_done")),
                            Saved::At(p) => finish.call(format!("{} {}", t("set.key_file_done"), tv("file.saved", &[("path", &p)]))),
                        }
                        unsaved.set(None);
                        Ok(())
                    }),
                    if unsaved.read().is_some() { p { class: "warning", {t("set.key_file_open")} } } else {
                        p { {t("set.key_file_text")} } {current.clone()}
                        Field { label: t("set.key_file_pass"), hint: t("set.key_file_pass_hint"), kind: "password", value: phrase, autocomplete: "new-password", optional: true }
                    }
                }
            }
            if let Some(o) = org { Org { o } }
        }
    }
}

fn qr_path(text: &str) -> Option<(i32, String)> {
    let q = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).ok()?;
    let mut d = String::new();
    for y in 0..q.size() { for x in 0..q.size() { if q.get_module(x, y) { d.push_str(&format!("M{} {}h1v1h-1z", x + 4, y + 4)); } } }
    Some((q.size() + 8, d))
}
#[component]
fn Qr(text: String, label: String) -> Element {
    let Some((n, d)) = qr_path(&text) else { return rsx! {} };
    rsx! {
        svg { class: "qr", role: "img", "aria-label": "{label}", view_box: "0 0 {n} {n}", width: "200", height: "200",
            rect { width: "{n}", height: "{n}", fill: "#fff" } path { d: "{d}", fill: "#000" }
        }
    }
}

/// Each line works on its own. The server signs the device out at once, but renewing the keys of many
/// channels takes a while, and nobody who has lost two devices should have to wait for that.
#[component]
fn OtherDevice(d: DeviceInfo, list: Signal<Vec<DeviceInfo>>) -> Element {
    let task = use_task();
    let (busy, error, mut list) = ((task.busy)(), (task.error)(), list);
    let remove = move |()| task.run(async move {
        let c = client()?;
        confirmed(|| c.remove_device(d.id)).await?;
        refresh().await;
        // The settings may be closed by now.
        if let (Ok(new), Ok(mut l)) = (c.devices().await, list.try_write()) { *l = new; }
        // The button that was pressed disappears with its line: go on at the heading.
        dom::relay_lost();
        Ok(())
    });
    let question = tv("set.device_ask", &[("name", &d.name)]);
    rsx! {
        Line { title: d.name.clone(), text: tv("set.device_seen", &[("date", &date_time(d.last_seen))]), note: if busy { t("set.device_going") } else { String::new() }, open: error.is_some(),
            action: rsx! {
                button { aria_disabled: "{busy}", aria_label: tv("set.device_remove", &[("name", &d.name)]),
                    onclick: move |_| if !busy { ask(question.clone(), t("set.sign_out"), remove) },
                    {t("set.sign_out")}
                }
            },
            Problem { text: error }
        }
    }
}

#[component]
fn Devices() -> Element {
    let mut list = use_signal(Vec::<DeviceInfo>::new);
    let task = use_task();
    use_hook(move || task.run(async move { list.set(client()?.devices().await?); Ok(()) }));
    let mut devices = list();
    devices.sort_by_key(|d| !d.current);
    rsx! {
        Problem { text: (task.error)() }
        ul { class: "box",
            for d in devices {
                li { key: "{d.id}",
                    if d.current { SignOut { title: d.name.clone(), tag: t("set.device_this"), text: tv("set.device_seen", &[("date", &date_time(d.last_seen))]) } } else {
                        OtherDevice { d, list }
                    }
                }
            }
        }
        Stolen {}
    }
}

/// Whoever has a stolen device has the keys of the account. Signing the device out does not change that.
#[component]
fn Stolen() -> Element {
    let org = SNAPSHOT.read().as_ref().and_then(|s| s.server.org_recovery.clone()).filter(|_| ME().is_some_and(|m| m["org_recovery"] == true));
    let allow = org.is_some();
    let mut open = use_signal(|| false);
    let input = use_secret(CredentialKind::RecoveryCode);
    let (password, totp) = (use_signal(String::new), use_signal(String::new));
    let mut ask_totp = use_signal(|| false);
    let task = use_task();
    let start = move |()| task.run(async move {
        let proof = input.read().await?.0;
        let r = client()?.new_identity(NewStart { proof, totp: ask_totp.peek().then(|| totp.peek().clone()), password: val(password), device_name: platform::device_name(), allow_org_recovery: allow, cookie: platform::WEB }).await;
        match r {
            Ok(r) => {
                if !platform::WEB && platform::setting("keep_password").is_some_and(|v| !v.is_empty()) && let Some(u) = me() { platform::remember_password(&base(), u.name(), Some(&password.peek())).await; }
                *CODE.write() = Some(r.recovery_code);
                signed_in(r.client).await;
            }
            Err(e) if e.code() == "totp_required" && !*ask_totp.peek() => ask_totp.set(true),
            Err(e) => return Err(e),
        }
        Ok(())
    });
    rsx! {
        Group { title: t("set.stolen"),
            Line { text: t("set.stolen_text"), open: open(), action: rsx! { button { class: "final", aria_expanded: "{open}", onclick: move |_| open.toggle(), {t("set.stolen_go")} } },
                if open() {
                    Form { task, submit: t("set.stolen_go"), working: t("auth.deriving"), onsubmit: start,
                        ul { class: "points", for n in 1..5 { li { key: "{n}", {t(&format!("set.stolen_{n}"))} } } }
                        Select { label: t("set.stolen_proof"), value: word((input.kind)()), options: vec![("recovery_code".to_owned(), t("auth.code")), ("key_file".to_owned(), t("auth.key_file"))], onchange: move |v: String| input.ask_for(v.parse().unwrap_or(CredentialKind::RecoveryCode)) }
                        SecretField { input }
                        Field { label: t("set.new_password"), hint: t("auth.password_hint"), kind: "password", name: "password", value: password, autocomplete: "new-password", required: true, minlength: 12 }
                        if ask_totp() { Field { label: t("auth.totp"), hint: t("auth.totp_hint"), value: totp, inputmode: "numeric", autocomplete: "one-time-code", required: true, focus: true } }
                        if let Some(o) = &org { p { class: "quiet small", {tv("set.org_yes", &[("threshold", &o.threshold)])} } }
                    }
                }
            }
        }
    }
}

#[component]
pub fn Invite() -> Element {
    let group = use_signal(|| None::<(GroupId, String)>);
    let mut role = use_signal(|| "member".to_owned());
    let mut link = use_signal(|| None::<String>);
    let task = use_task();
    rsx! {
        Form { task, submit: t("set.invite_create"),
            onsubmit: move |()| task.run(async move {
                let r = api("POST", "/v1/invites", json!({ "role": val(role), "team": null, "group": group.peek().as_ref().map(|g| g.0) })).await?;
                link.set(r["token"].as_str().map(|x| format!("{}/#invite={x}", base())));
                Ok(())
            }),
            Select { label: t("set.invite_role"), value: role(), onchange: move |v| role.set(v), options: roles(&["member", "newcomer", "guest", "bot", "admin"]) }
            if *role.read() != "newcomer" { GroupChoice { label: t("admin.invite_group"), value: group } }
        }
        if let Some(l) = link() { div { role: "status", p { {t("set.invite_done")} } p { class: "code small", "{l}" } CopyButton { text: l } } }
    }
}

#[component]
fn Data() -> Element {
    let mut sure = use_signal(|| false);
    let mut saved = use_signal(|| None::<String>);
    let password = use_signal(String::new);
    let save = use_task();
    let erase = use_task();
    let error = (save.error)();
    let download = move |_| save.run(async move {
        let v = api("GET", "/v1/me/export", Value::Null).await?;
        let name = me().map(|u| u.name().to_owned()).unwrap_or_default();
        let at = platform::save(&format!("relay-{name}.json"), serde_json::to_vec_pretty(&v).unwrap_or_default()).await?;
        saved.set(if let Saved::At(p) = at { Some(p) } else { None });
        Ok(())
    });
    let profile = SNAPSHOT.read().as_ref().map(|s| word(s.server.crypto_profile)).unwrap_or_default();
    rsx! {
        Group {
            Line { text: t("set.export_text"), note: saved().map(|p| tv("file.saved", &[("path", &p)])).unwrap_or_default(), open: error.is_some(),
                action: rsx! { button { aria_disabled: "{save.busy}", onclick: download, {t("set.export")} } },
                Problem { text: error }
            }
            p { class: "quiet small", {tv("set.profile_info", &[("profile", &profile)])} }
        }
        Group {
            Line { text: t("set.erase_text"), open: sure(),
                action: rsx! { button { class: "final", aria_expanded: "{sure}", onclick: move |_| sure.toggle(), {t("set.erase")} } },
                Form { task: erase, danger: true, submit: t("set.erase"), working: t("auth.deriving"),
                    onsubmit: move |()| {
                        // Asked before: once the account is gone, the server ends the waiting request, and the app forgets who this was.
                        let (base, user) = (base(), me());
                        erase.run(async move { client()?.erase_account(&Secret::Password(val(password))).await?; if let Some(u) = user { platform::remember_password(&base, u.name(), None).await; } signed_out(); Ok(()) })
                    },
                    Field { label: t("set.current"), kind: "password", value: password, autocomplete: "current-password", required: true }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn qr_code_has_a_quiet_zone() {
        let (n, d) = super::qr_path("otpauth://totp/x?secret=ABC").unwrap();
        assert!(n >= 29 && d.starts_with("M4 4h1"));
    }
}
