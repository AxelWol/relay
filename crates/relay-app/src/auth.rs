//! Signing in, registering, recovery code.

use crate::{dom, platform, store::*, texts::{LANG, Lang, t, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::{Client, Login, Register, Secret, client};
use relay_proto::ServerInfo;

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
    let mut server = use_signal(|| None::<ServerInfo>);
    let task = use_task();
    let connect = move || {
        let at = base(&address.peek());
        task.run(async move {
            server.set(Some(client::server_info(&at).await?));
            platform::set_setting("server", &at);
            Ok(())
        });
    };
    use_hook(move || if !address.peek().is_empty() { connect() });
    let other = if LANG() == Lang::De { Lang::En } else { Lang::De };
    let s = server();
    rsx! {
        main { class: "start",
            div { class: "brand",
                img { src: crate::ICON, alt: "", width: "56", height: "56" }
                p { class: "name", "Relay" }
                p { {t("app.tagline")} }
            }
            div { class: "sheet",
                match &s {
                    Some(s) => rsx! {
                        if new() { SignUp { server: s.clone(), base: base(&address()), given: invite() } } else { SignIn { server: s.clone(), base: base(&address()) } }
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
                button { class: "link", lang: other.code(), onclick: move |_| set_language(other), if other == Lang::De { "Deutsch" } else { "English" } }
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
pub fn apply_look() { dom::relay_look(LANG.peek().code(), &platform::setting("theme").unwrap_or_else(|| "auto".into())); }

#[component]
fn SignIn(server: ServerInfo, base: String) -> Element {
    let mut code = use_signal(|| false);
    let name = use_signal(String::new);
    let mut value = use_signal(String::new);
    let totp = use_signal(String::new);
    let mut ask_totp = use_signal(|| false);
    let mut task = use_task();
    let login = move |()| {
        let base = base.clone();
        task.run(async move {
            let v = value.peek().clone();
            let l = Login {
                username: val(name), secret: if *code.peek() { Secret::RecoveryCode(v) } else { Secret::Password(v) },
                totp: ask_totp.peek().then(|| totp.peek().clone()), device_name: platform::device_name(), cookie: platform::WEB,
            };
            match Client::login(&base, platform::storage().await?, l).await {
                Ok(c) => signed_in(c).await,
                Err(e) if e.code() == "totp_required" && !*ask_totp.peek() => ask_totp.set(true),
                Err(e) => return Err(e),
            }
            Ok(())
        });
    };
    let mut change = move |c: bool| { code.set(c); value.set(String::new()); task.error.set(None); };
    rsx! {
        h1 { {tv("auth.sign_in_title", &[("server", &server.display_name)])} }
        Form { task, onsubmit: login, submit: t("auth.sign_in"), working: t("auth.deriving"),
            Field { label: t("auth.username"), name: "username", value: name, autocomplete: "username", required: true, focus: true }
            if code() {
                Field { label: t("auth.code"), hint: t("auth.code_hint"), value, mono: true, required: true, focus: true }
            } else {
                Field { label: t("auth.password"), kind: "password", name: "password", value, autocomplete: "current-password", required: true }
            }
            if ask_totp() { Field { label: t("auth.totp"), hint: t("auth.totp_hint"), value: totp, inputmode: "numeric", autocomplete: "one-time-code", required: true, focus: true } }
        }
        if code() {
            p { class: "hint", {t("auth.lost_all")} }
            p { button { class: "link", onclick: move |_| change(false), {t("auth.use_password")} } }
        } else {
            p { {t("auth.forgot")} " " button { class: "link", onclick: move |_| change(true), {t("auth.use_code")} } }
        }
    }
}

#[component]
fn SignUp(server: ServerInfo, base: String, given: String) -> Element {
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
                password: val(password), invite: Some(val(invite).trim().to_owned()).filter(|i| !i.is_empty()),
                device_name: platform::device_name(), allow_org_recovery: val(org), cookie: platform::WEB,
            }).await?;
            *CODE.write() = Some(r.recovery_code);
            signed_in(r.client).await;
            Ok(())
        });
    };
    rsx! {
        h1 { {tv("auth.register_title", &[("server", &server.display_name)])} }
        Form { task, onsubmit: go, submit: t("auth.register"), working: t("auth.deriving"),
            if !server.open_registration { Field { label: t("auth.invite"), hint: t("auth.invite_hint"), value: invite, required: true, mono: true } }
            Field { label: t("auth.display_name"), name: "name", value: display, autocomplete: "name", required: true, focus: true }
            Field { label: t("auth.username"), hint: t("auth.username_hint"), name: "username", value: name, autocomplete: "username", required: true, lower: true }
            Field { label: t("auth.password"), hint: t("auth.password_hint"), kind: "password", name: "password", value: password, autocomplete: "new-password", required: true, minlength: 12 }
            if let Some(o) = &server.org_recovery {
                Check { label: t("auth.org_recovery"), hint: tv("auth.org_recovery_hint", &[("threshold", &o.threshold)]), checked: org(), onchange: move |v| org.set(v) }
            }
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
