//! Signing in, registering, recovery code.

use crate::{dom, face::Logo, platform, secret::*, store::*, texts::{LANG, Lang, t, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::{Client, Login, Register, Reset, Secret, client};
use relay_proto::{CredentialKind, ServerInfo};

/// `chat.example.org` as people type it. Without encryption only the own computer is accepted.
fn base(text: &str) -> String {
    let s = text.trim().trim_end_matches('/');
    if s.contains("://") { s.into() } else if s.starts_with("localhost") || s.starts_with("127.0.0.1") { format!("http://{s}") } else { format!("https://{s}") }
}

#[component]
pub fn Auth() -> Element {
    let invite = use_signal(platform::invite);
    let mut new = use_signal(|| !invite.peek().is_empty());
    let address = use_signal(|| platform::server().or_else(|| platform::setting("server")).unwrap_or_default());
    let keep = use_signal(|| platform::setting("server").is_none_or(|s| !s.is_empty()));
    let mut server = use_signal(|| None::<ServerInfo>);
    let task = use_task();
    let connect = move || {
        let at = base(&address.peek());
        task.run(async move {
            let s = client::server_info(&at).await?;
            apply_brand(&s);
            server.set(Some(s));
            Ok(())
        });
    };
    use_hook(move || if !address.peek().is_empty() { connect() });
    let s = server();
    rsx! {
        main { class: "start",
            div { class: "brand",
                Logo { server: s.clone(), base: base(&address()), size: "56" }
                p { class: "name", {s.as_ref().map_or("Relay", |s| s.title())} }
                p { {t("app.tagline")} }
            }
            div { class: "sheet",
                match &s {
                    Some(s) => rsx! {
                        if new() { SignUp { server: s.clone(), base: base(&address()), given: invite(), keep } } else { SignIn { server: s.clone(), base: base(&address()), keep } }
                        p {
                            {if new() { t("auth.have_account") } else { t("auth.no_account") }} " "
                            button { class: "link", onclick: move |_| new.toggle(), {if new() { t("auth.sign_in") } else { t("auth.register") }} }
                        }
                        if !platform::WEB { p { button { class: "link", onclick: move |_| server.set(None), {t("auth.server")} } } }
                    },
                    None if platform::WEB => rsx! { Problem { text: (task.error)() } },
                    None => rsx! {
                        h1 { {t("auth.server")} }
                        Form { task, submit: t("common.next"), onsubmit: move |()| connect(),
                            Field { label: t("auth.server"), hint: t("auth.server_hint"), value: address, required: true, focus: true, inputmode: "url" }
                        }
                    },
                }
            }
            footer {
                select { class: "language", aria_label: t("set.language"), onchange: move |e| set_language(Lang::from(&e.value())),
                    for l in Lang::ALL { option { key: "{l.code()}", value: l.code(), lang: l.code(), selected: l == LANG(), {l.name()} } }
                }
                if let Some(u) = s.as_ref().and_then(|s| s.imprint_url.clone()) { a { href: "{u}", rel: "noreferrer", {t("auth.imprint")} } }
                if let Some(u) = s.as_ref().and_then(|s| s.privacy_url.clone()) { a { href: "{u}", rel: "noreferrer", {t("auth.privacy")} } }
            }
        }
    }
}
pub fn set_language(l: Lang) {
    *LANG.write() = l;
    platform::set_setting("lang", l.code());
    apply_look();
}
pub fn apply_look() { dom::relay_look(LANG.peek().code(), &platform::look(platform::setting("theme").unwrap_or_else(|| "auto".into()))); }

/// Colour and, in browsers, the icon of the organisation.
pub fn apply_brand(s: &ServerInfo) {
    let (light, dark) = s.colors.as_ref().map_or(("", ""), |c| (&c.light, &c.dark));
    let icon = s.logo.as_ref().filter(|_| platform::WEB).map(|h| format!("/v1/logo/{h}")).unwrap_or_default();
    dom::relay_brand(light, dark, &icon);
}

#[derive(Clone, Copy, PartialEq)]
enum Way { Secret(CredentialKind), Mail }

/// Keeps for the next time what the person chose to keep.
async fn remember(base: &str, user: &str, yes: bool, password: Option<&str>) {
    if !platform::WEB {
        platform::set_setting("server", if yes { base } else { "" });
        platform::set_setting("user", if yes { user } else { "" });
        platform::set_setting("keep_password", if yes && password.is_some() { "yes" } else { "" });
    }
    platform::remember_password(base, user, password.filter(|_| yes)).await;
}

#[component]
fn SignIn(server: ServerInfo, base: String, keep: Signal<bool>) -> Element {
    const PASSWORD: Way = Way::Secret(CredentialKind::Password);
    let mut way = use_signal(|| PASSWORD);
    let mut help = use_signal(|| false);
    let name = use_signal(|| platform::setting("user").unwrap_or_default());
    let known = use_hook(|| !name.peek().is_empty());
    let mut keep_password = use_signal(|| platform::setting("keep_password").is_some_and(|v| !v.is_empty()));
    let totp = use_signal(String::new);
    let mut ask_totp = use_signal(|| false);
    let mut task = use_task();
    let input = use_secret(CredentialKind::Password);
    let base = use_signal(|| base);
    use_hook(move || if *keep_password.peek() {
        go(async move {
            let found = platform::password(&val(base), &val(name)).await;
            let mut text = input.text;
            if let (Some(p), Ok(true)) = (found, text.try_peek().map(|t| t.is_empty())) { text.set(p); }
        });
    });
    let login = move |()| task.run(async move {
        let base = val(base);
        let (secret, user) = input.read().await?;
        let username = user.map_or_else(|| val(name), |u| u.name().to_owned());
        let password = match &secret { Secret::Password(p) => Some(p.clone()), _ => None };
        let l = Login { username: username.clone(), secret, totp: ask_totp.peek().then(|| totp.peek().clone()), device_name: platform::device_name(), cookie: platform::WEB };
        match Client::login(&base, platform::storage().await?, l).await {
            Ok(c) => {
                // Who signs in another way does not change what was kept.
                if password.is_some() { remember(&base, &username, val(keep), password.as_deref().filter(|_| val(keep_password))).await; }
                signed_in(c).await;
            }
            Err(e) if e.code() == "totp_required" && !*ask_totp.peek() => ask_totp.set(true),
            Err(e) => return Err(e),
        }
        Ok(())
    });
    let mut change = move |w: Way| {
        way.set(w);
        help.set(w == Way::Mail);
        input.ask_for(if let Way::Secret(k) = w { k } else { CredentialKind::Password });
        task.error.set(None);
    };
    if way() == Way::Mail { return rsx! { NewStart { server, base: base(), name, onback: move |()| change(PASSWORD) } } }
    let mut others = vec![(PASSWORD, "auth.use_password"), (Way::Secret(CredentialKind::RecoveryCode), "auth.use_code"), (Way::Secret(CredentialKind::KeyFile), "auth.use_key_file")];
    if server.email_reset { others.push((Way::Mail, "auth.use_mail")) }
    others.retain(|o| o.0 != way());
    let password = way() == PASSWORD;
    rsx! {
        h1 { {tv("auth.sign_in_title", &[("server", &server.display_name)])} }
        Form { task, onsubmit: login, submit: t("auth.sign_in"), working: t("auth.deriving"),
            // A key file knows whose it is.
            if way() != Way::Secret(CredentialKind::KeyFile) { Field { label: t("auth.username"), name: "username", value: name, autocomplete: "username", required: true, focus: !known } }
            SecretField { input, focus: known }
            if password {
                if !platform::WEB { Check { label: t("auth.remember_server"), hint: t("auth.remember_server_hint"), checked: keep(), onchange: move |v| keep.set(v) } }
                if (keep() || platform::WEB) && platform::can_remember_password() { Check { label: t("auth.remember_password"), hint: t("auth.remember_password_hint"), checked: keep_password(), onchange: move |v| keep_password.set(v) } }
            }
            if ask_totp() { Field { label: t("auth.totp"), hint: t("auth.totp_hint"), value: totp, inputmode: "numeric", autocomplete: "one-time-code", required: true, focus: true } }
        }
        p { button { class: "link", aria_expanded: "{help}", onclick: move |_| help.toggle(), {t("auth.forgot")} } }
        if help() {
            section { class: "ways",
                p { {t("auth.ways_text")} }
                ul {
                    li { {t("auth.way_device")} }
                    for (w, label) in others { li { key: "{label}", button { class: "link", onclick: move |_| change(w), {t(label)} } } }
                }
                p { class: "hint", {t("auth.lost_all")} }
            }
        }
    }
}

/// Everything is lost except the e-mail address: the account goes on with new keys.
#[component]
fn NewStart(server: ServerInfo, base: String, name: Signal<String>, onback: EventHandler<()>) -> Element {
    let mut sent = use_signal(|| false);
    let code = use_signal(String::new);
    let password = use_signal(String::new);
    let totp = use_signal(String::new);
    let mut ask_totp = use_signal(|| false);
    let mut org = use_signal(|| false);
    let ask = use_task();
    let task = use_task();
    let base = use_signal(|| base);
    let start = move |()| task.run(async move {
        let r = Client::reset_account(&val(base), platform::storage().await?, Reset {
            username: val(name), code: code.peek().trim().to_owned(), totp: ask_totp.peek().then(|| totp.peek().clone()), password: val(password),
            device_name: platform::device_name(), allow_org_recovery: val(org), cookie: platform::WEB,
        }).await;
        match r {
            Ok(r) => {
                *CODE.write() = Some(r.recovery_code);
                signed_in(r.client).await;
            }
            Err(e) if e.code() == "totp_required" && !*ask_totp.peek() => ask_totp.set(true),
            Err(e) => return Err(e),
        }
        Ok(())
    });
    rsx! {
        h1 { {t("auth.mail_title")} }
        if sent() {
            Form { task, submit: t("auth.mail_go"), working: t("auth.deriving"), onsubmit: start,
                p { role: "status", {t("auth.mail_sent")} }
                Field { label: t("auth.mail_code"), value: code, autocomplete: "one-time-code", mono: true, required: true, focus: true }
                Field { label: t("set.new_password"), hint: t("auth.password_hint"), kind: "password", name: "password", value: password, autocomplete: "new-password", required: true, minlength: 12 }
                if ask_totp() { Field { label: t("auth.totp"), hint: t("auth.totp_hint"), value: totp, inputmode: "numeric", autocomplete: "one-time-code", required: true, focus: true } }
                if let Some(o) = &server.org_recovery { Check { label: t("auth.org_recovery"), hint: tv("auth.org_recovery_hint", &[("threshold", &o.threshold)]), checked: org(), onchange: move |v| org.set(v) } }
            }
        } else {
            Form { task: ask, submit: t("auth.mail_send"), onsubmit: move |()| ask.run(async move { client::request_password_code(&val(base), &val(name)).await?; sent.set(true); Ok(()) }),
                p { {t("auth.mail_text")} }
                p { class: "warning", {t("auth.mail_warn")} }
                Field { label: t("auth.username"), name: "username", value: name, autocomplete: "username", required: true, focus: true }
            }
        }
        p { button { class: "link", onclick: move |_| onback.call(()), {t("auth.use_password")} } }
    }
}

#[component]
fn SignUp(server: ServerInfo, base: String, given: String, keep: Signal<bool>) -> Element {
    let display = use_signal(String::new);
    let name = use_signal(String::new);
    let password = use_signal(String::new);
    let invite = use_signal(|| given);
    let mut org = use_signal(|| false);
    let task = use_task();
    let go = move |()| {
        let base = base.clone();
        task.run(async move {
            let r = Client::register(&base, platform::storage().await?, Register {
                username: val(name), display_name: Some(val(display).trim().to_owned()).filter(|d| !d.is_empty()).unwrap_or_else(|| val(name)),
                password: val(password), invite: Some(val(invite).trim().to_owned()).filter(|i| !i.is_empty()), language: Some(LANG.peek().code().into()),
                device_name: platform::device_name(), allow_org_recovery: val(org), cookie: platform::WEB,
            }).await?;
            *CODE.write() = Some(r.recovery_code);
            if !platform::WEB { remember(&base, &val(name), val(keep), None).await; }
            signed_in(r.client).await;
            // What a new person sees first.
            let bot = SNAPSHOT.peek().as_ref().and_then(|s| s.channels.iter().find(|c| c.bot)).map(|c| c.id);
            if bot.is_some() { open(bot).await; }
            Ok(())
        });
    };
    rsx! {
        h1 { {tv("auth.register_title", &[("server", &server.display_name)])} }
        Form { task, onsubmit: go, submit: t("auth.register"), working: t("auth.deriving"),
            if server.starts_as_newcomer && invite.read().is_empty() { p { {t("auth.newcomer")} } }
            if !server.open_registration { Field { label: t("auth.invite"), hint: t("auth.invite_hint"), value: invite, required: true, mono: true } }
            Field { label: t("auth.display_name"), name: "name", value: display, autocomplete: "name", required: true, focus: true }
            Field { label: t("auth.username"), hint: t("auth.username_hint"), name: "username", value: name, autocomplete: "username", required: true, lower: true }
            Field { label: t("auth.password"), hint: t("auth.password_hint"), kind: "password", name: "password", value: password, autocomplete: "new-password", required: true, minlength: 12 }
            if let Some(o) = &server.org_recovery {
                Check { label: t("auth.org_recovery"), hint: tv("auth.org_recovery_hint", &[("threshold", &o.threshold)]), checked: org(), onchange: move |v| org.set(v) }
            }
            if !platform::WEB { Check { label: t("auth.remember_server"), hint: t("auth.remember_server_hint"), checked: keep(), onchange: move |v| keep.set(v) } }
        }
    }
}

#[component]
pub fn RecoveryCode(code: String, ondone: EventHandler<()>) -> Element {
    let mut ok = use_signal(|| false);
    rsx! {
        div {
            p { {t("recovery.text")} }
            p { class: "code", "data-testid": "recovery-code", "{code}" }
            p { {t("recovery.how")} }
            div { class: "buttons no-print",
                CopyButton { text: "{code}" }
                if !platform::PHONE { button { onclick: move |_| dom::relay_print(), {t("recovery.print")} } }
            }
            div { class: "no-print",
                Check { label: t("recovery.check"), checked: ok(), onchange: move |v| ok.set(v) }
                button { class: "primary", disabled: !ok(), onclick: move |_| ondone.call(()), {t("recovery.done")} }
            }
        }
    }
}
#[component]
pub fn FirstCode(code: String) -> Element {
    rsx! { Page { title: t("recovery.title"), RecoveryCode { code, ondone: move |()| *CODE.write() = None } } }
}
#[component]
pub fn Page(title: String, children: Element) -> Element {
    rsx! { main { class: "start", div { class: "sheet", h1 { "{title}" } {children} } } }
}

#[cfg(test)]
mod tests {
    #[test]
    fn server_addresses() {
        assert_eq!(super::base(" chat.example.org/ "), "https://chat.example.org");
        assert_eq!(super::base("localhost:8080"), "http://localhost:8080");
        assert_eq!(super::base("https://a.org"), "https://a.org");
    }
}
