//! Some changes to the account need proof that it is really its owner who sits here.

use crate::{platform, secret::*, store::*, texts::t, ui::*};
use dioxus::prelude::*;
use relay_client::{Result, client::sign_in_methods};
use relay_proto::CredentialKind;
use std::future::Future;

#[derive(Clone, Copy, PartialEq)]
enum Ask { No, Open, Answer(bool) }
static ASK: GlobalSignal<Ask> = Signal::global(|| Ask::No);

/// Runs an action. If the server wants proof first, asks for it once and runs the action again.
pub async fn confirmed<T, F: Future<Output = Result<T>>>(f: impl Fn() -> F) -> Result<T> {
    let first = f().await;
    if !matches!(&first, Err(e) if e.code() == "confirm_needed") { return first }
    *ASK.write() = Ask::Open;
    while *ASK.peek() == Ask::Open { platform::sleep(50).await; }
    let yes = *ASK.peek() == Ask::Answer(true);
    *ASK.write() = Ask::No;
    if yes { f().await } else { first }
}

#[component]
pub fn Proof() -> Element {
    if ASK() == Ask::Open { rsx! { ProofDialog {} } } else { rsx! {} }
}
#[component]
fn ProofDialog() -> Element {
    let mut kinds = use_signal(|| vec![CredentialKind::Password]);
    let input = use_secret(CredentialKind::Password);
    let mut task = use_task();
    use_hook(move || go(async move {
        let Some(u) = me() else { return };
        // Passkeys work only in browsers, and there only in the other client.
        if let Ok(l) = sign_in_methods(&base(), u.name()).await && let Ok(mut k) = kinds.try_write() {
            for m in l { if m.kind != CredentialKind::Passkey && !k.contains(&m.kind) { k.push(m.kind) } }
        }
    }));
    let name = |k: CredentialKind| t(match k { CredentialKind::RecoveryCode => "auth.code", CredentialKind::KeyFile => "auth.key_file", _ => "auth.password" });
    let close = move |()| *ASK.write() = Ask::Answer(false);
    rsx! {
        Dialog { title: t("confirm.title"), onclose: close,
            p { {t("confirm.text")} }
            Form { task, submit: t("confirm.do"), working: t("auth.deriving"),
                extra: rsx! { button { r#type: "button", onclick: move |_| close(()), {t("common.cancel")} } },
                onsubmit: move |()| task.run(async move { client()?.confirm_again(&input.read().await?.0).await?; *ASK.write() = Ask::Answer(true); Ok(()) }),
                if kinds.read().len() > 1 {
                    Select { label: t("set.confirm_with"), value: word((input.kind)()), options: kinds.read().iter().map(|k| (word(*k), name(*k))).collect::<Vec<_>>(),
                        onchange: move |v: String| { input.ask_for(v.parse().unwrap_or(CredentialKind::Password)); task.error.set(None) } }
                }
                SecretField { input }
            }
        }
    }
}
