//! Profile, display, security, devices, data.

use crate::{auth::{RecoveryCode, apply_look, set_language}, platform, store::*, texts::{LANG, Lang, date_time, t, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::Secret;
use relay_proto::{DeviceInfo, OrgRecoveryInfo, ServerRole};
use serde_json::{Value, json};

#[component]
pub fn Settings(onclose: EventHandler<()>) -> Element {
    let name = use_signal(|| SNAPSHOT.peek().as_ref().map(|s| s.me.display_name.clone()).unwrap_or_default());
    let mut saved = use_signal(|| false);
    let mut theme = use_signal(|| platform::setting("theme").unwrap_or_else(|| "auto".into()));
    let profile = use_task();
    let out = use_task();
    use_hook(|| go(async { let _ = load_me().await; }));
    let Some(s) = SNAPSHOT() else { return rsx! {} };
    rsx! {
        Dialog { title: t("set.title"), onclose, wide: true,
            section {
                h3 { {t("set.profile")} }
                p { class: "quiet", "{s.me.user}" }
                Form { task: profile, submit: t("common.save"),
                    onsubmit: move |()| profile.run(async move {
                        saved.set(false);
                        api("PATCH", "/v1/me", json!({ "display_name": val(name) })).await?;
                        if let Some(s) = SNAPSHOT.write().as_mut() { s.me.display_name = val(name); }
                        saved.set(true);
                        Ok(())
                    }),
                    Field { label: t("auth.display_name"), value: name, required: true, autocomplete: "name" }
                    p { role: "status", if saved() { {t("common.saved")} } }
                }
            }
            section {
                h3 { {t("set.look")} }
                Select { label: t("set.language"), value: LANG().code().to_owned(), options: vec![("de".into(), "Deutsch".into()), ("en".into(), "English".into())], onchange: move |l: String| set_language(Lang::from(&l)) }
                Select { label: t("set.theme"), value: theme(), options: vec![("auto".into(), t("set.theme_auto")), ("light".into(), t("set.theme_light")), ("dark".into(), t("set.theme_dark"))],
                    onchange: move |v: String| { platform::set_setting("theme", &v); theme.set(v); apply_look(); } }
            }
            Security {}
            Devices {}
            if let Some(o) = s.server.org_recovery.clone() { Org { o } }
            if s.me.role == ServerRole::Admin { Invite {} }
            Data {}
            section {
                p { class: "quiet small", {tv("set.profile_info", &[("profile", &word(s.server.crypto_profile))])} }
                Problem { text: (out.error)() }
                button { onclick: move |_| ask(t("set.sign_out_ask"), t("set.sign_out"), move |()| out.run(async { let _ = client()?.logout().await; signed_out(); Ok(()) })), {t("set.sign_out")} }
            }
        }
    }
}

#[component]
fn Org(o: OrgRecoveryInfo) -> Element {
    let task = use_task();
    let Some(me) = ME() else { return rsx! {} };
    let yes = me["org_recovery"] == true;
    rsx! {
        section {
            h3 { {t("set.org")} }
            p { if yes { {tv("set.org_yes", &[("threshold", &o.threshold)])} } else { {t("set.org_no")} } }
            if !yes {
                Form { task, submit: t("set.org_allow"), onsubmit: move |()| task.run(async { client()?.allow_org_recovery().await?; load_me().await }),
                    p { class: "hint", {tv("auth.org_recovery_hint", &[("threshold", &o.threshold)])} }
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum What { Password, Code, Totp }

#[component]
fn Security() -> Element {
    let mut password = use_signal(String::new);
    let mut fresh = use_signal(String::new);
    let mut digits = use_signal(String::new);
    let mut note = use_signal(String::new);
    let mut code = use_signal(|| None::<String>);
    let mut totp = use_signal(|| None::<Value>);
    let mut what = use_signal(|| None::<What>);
    let mut task = use_task();
    let mut choose = move |w: What| {
        let v = if *what.peek() == Some(w) { None } else { Some(w) };
        what.set(v); password.set(String::new()); note.set(String::new()); code.set(None); totp.set(None); task.error.set(None);
    };
    let mut finish = move |text: String| {
        note.set(text); what.set(None); password.set(String::new()); fresh.set(String::new()); digits.set(String::new());
        go(async { let _ = load_me().await; });
    };
    let current = rsx! { Field { label: t("set.current"), kind: "password", value: password, autocomplete: "current-password", required: true } };
    let on = ME.read().as_ref().map(|m| m["totp"] == true);
    let secret = move || Secret::Password(val(password));
    rsx! {
        section {
            h3 { {t("set.security")} }
            p { role: "status", "{note}" }
            div { class: "stack",
                button { aria_expanded: "{what() == Some(What::Password)}", onclick: move |_| choose(What::Password), {t("set.change_password")} }
                if what() == Some(What::Password) {
                    Form { task, submit: t("set.change_password"), working: t("auth.deriving"),
                        onsubmit: move |()| task.run(async move { client()?.change_password(&secret(), &val(fresh)).await?; finish(t("set.password_changed")); Ok(()) }),
                        {current.clone()}
                        Field { label: t("set.new_password"), hint: t("auth.password_hint"), kind: "password", value: fresh, autocomplete: "new-password", required: true, minlength: 12 }
                    }
                }
                button { aria_expanded: "{what() == Some(What::Code)}", onclick: move |_| choose(What::Code), {t("set.new_code")} }
                if what() == Some(What::Code) {
                    match code() {
                        Some(c) => rsx! { RecoveryCode { code: c, ondone: move |()| finish(String::new()) } },
                        None => rsx! {
                            Form { task, submit: t("set.new_code"), working: t("auth.deriving"),
                                onsubmit: move |()| task.run(async move { code.set(Some(client()?.new_recovery_code(&secret()).await?)); Ok(()) }),
                                p { {t("set.new_code_text")} } {current.clone()}
                            }
                        },
                    }
                }
                if let Some(on) = on {
                    button { aria_expanded: "{what() == Some(What::Totp)}", onclick: move |_| choose(What::Totp), {t("set.totp")} ": " {if on { t("set.totp_disable") } else { t("set.totp_enable") }} }
                    if what() == Some(What::Totp) {
                        if on {
                            Form { task, danger: true, submit: t("set.totp_disable"), working: t("auth.deriving"),
                                onsubmit: move |()| task.run(async move { client()?.disable_totp(&secret()).await?; finish(String::new()); Ok(()) }),
                                p { {t("set.totp_on")} } {current.clone()}
                            }
                        } else if let Some(x) = totp() {
                            Form { task, submit: t("set.totp_enable"),
                                onsubmit: { let secret = x["secret"].clone(); move |()| { let secret = secret.clone(); task.run(async move {
                                    let code: String = digits.peek().chars().filter(|c| !c.is_whitespace()).collect();
                                    api("POST", "/v1/me/totp", json!({ "secret": secret, "code": code })).await?;
                                    finish(t("set.totp_on"));
                                    Ok(())
                                }) } },
                                p { {t("set.totp_scan")} }
                                Qr { text: x["uri"].as_str().unwrap_or_default().to_owned(), label: t("set.totp_qr") }
                                p { class: "code", {x["text"].as_str().unwrap_or_default()} }
                                CopyButton { text: x["text"].as_str().unwrap_or_default().to_owned() }
                                Field { label: t("auth.totp"), hint: t("auth.totp_hint"), value: digits, inputmode: "numeric", autocomplete: "one-time-code", required: true }
                            }
                        } else {
                            Form { task, submit: t("common.next"), onsubmit: move |()| task.run(async move { totp.set(Some(api("GET", "/v1/me/totp", Value::Null).await?)); Ok(()) }), p { {t("set.totp_text")} } }
                        }
                    }
                }
            }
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

#[component]
fn Devices() -> Element {
    let mut list = use_signal(Vec::<DeviceInfo>::new);
    let task = use_task();
    use_hook(move || task.run(async move { list.set(client()?.devices().await?); Ok(()) }));
    rsx! {
        section {
            h3 { {t("set.devices")} }
            Problem { text: (task.error)() }
            ul { class: "plain-list",
                for d in list() {
                    li { key: "{d.id}", class: "row",
                        span { class: "grow", "{d.name} " if d.current { span { class: "tag", {t("set.device_this")} } } br {} span { class: "quiet small", {tv("set.device_seen", &[("date", &date_time(d.last_seen))])} } }
                        if !d.current {
                            button { aria_label: tv("set.device_remove", &[("name", &d.name)]),
                                onclick: move |_| ask(tv("set.device_ask", &[("name", &d.name)]), t("set.sign_out"), move |()| task.run(async move { let c = client()?; c.remove_device(d.id).await?; list.set(c.devices().await?); refresh().await; Ok(()) })),
                                {t("set.sign_out")}
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Invite() -> Element {
    let mut role = use_signal(|| "member".to_owned());
    let mut link = use_signal(|| None::<String>);
    let task = use_task();
    rsx! {
        section {
            h3 { {t("set.invite")} }
            Form { task, submit: t("set.invite_create"),
                onsubmit: move |()| task.run(async move {
                    let r = api("POST", "/v1/invites", json!({ "role": val(role), "team": null })).await?;
                    let base = platform::server().or_else(|| platform::setting("server")).unwrap_or_default();
                    link.set(r["token"].as_str().map(|x| format!("{base}/#invite={x}")));
                    Ok(())
                }),
                Select { label: t("set.invite_role"), value: role(), onchange: move |v| role.set(v), options: roles(&["member", "guest", "bot", "admin"]) }
            }
            if let Some(l) = link() { div { role: "status", p { {t("set.invite_done")} } p { class: "code small", "{l}" } CopyButton { text: l } } }
        }
    }
}

#[component]
fn Data() -> Element {
    let mut sure = use_signal(|| false);
    let mut saved = use_signal(|| None::<String>);
    let password = use_signal(String::new);
    let save = use_task();
    let erase = use_task();
    rsx! {
        section {
            h3 { {t("set.data")} }
            Form { task: save, submit: t("set.export"),
                onsubmit: move |()| save.run(async move {
                    let v = api("GET", "/v1/me/export", Value::Null).await?;
                    let name = me().map(|u| u.name().to_owned()).unwrap_or_default();
                    saved.set(platform::save(&format!("relay-{name}.json"), serde_json::to_vec_pretty(&v).unwrap_or_default()).await?);
                    Ok(())
                }),
                p { {t("set.export_text")} }
            }
            p { role: "status", class: "hint", if let Some(p) = saved() { {tv("file.saved", &[("path", &p)])} } }
            button { aria_expanded: "{sure}", onclick: move |_| sure.toggle(), {t("set.erase")} }
            if sure() {
                Form { task: erase, danger: true, submit: t("set.erase"), working: t("auth.deriving"),
                    onsubmit: move |()| erase.run(async move { client()?.erase_account(&Secret::Password(val(password))).await?; signed_out(); Ok(()) }),
                    p { {t("set.erase_text")} }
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
