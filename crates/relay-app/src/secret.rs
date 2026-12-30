//! Everything that opens an account: password, recovery code or key file.

use crate::{texts::t, ui::*};
use dioxus::{html::FileData, prelude::*};
use relay_client::{Error, Result, Secret, client::read_key_file};
use relay_proto::{CredentialKind, UserAddr};

/// A field for one kind of secret, and what was entered.
#[derive(Clone, Copy, PartialEq)]
pub struct Input {
    pub kind: Signal<CredentialKind>,
    pub text: Signal<String>,
    file: Signal<Option<FileData>>,
    pass: Signal<String>,
    locked: Signal<bool>,
}
pub fn use_secret(kind: CredentialKind) -> Input {
    Input { kind: use_signal(|| kind), text: use_signal(String::new), file: use_signal(|| None), pass: use_signal(String::new), locked: use_signal(|| false) }
}
impl Input {
    pub fn clear(self) {
        let Self { mut text, mut file, mut pass, mut locked, .. } = self;
        text.set(String::new());
        file.set(None);
        pass.set(String::new());
        locked.set(false);
    }
    pub fn ask_for(self, kind: CredentialKind) {
        let mut k = self.kind;
        k.set(kind);
        self.clear();
    }
    /// A key file also says whose it is.
    pub async fn read(self) -> Result<(Secret, Option<UserAddr>)> {
        let text = val(self.text);
        match *self.kind.peek() {
            CredentialKind::RecoveryCode => return Ok((Secret::RecoveryCode(text), None)),
            CredentialKind::KeyFile => {}
            _ => return Ok((Secret::Password(text), None)),
        }
        let bad = || Error::Invalid("key_file", "no key file");
        // A key file has a few hundred bytes. Do not read a film into memory.
        let file = val(self.file).filter(|f| f.size() < 100_000).ok_or_else(bad)?;
        let text = file.read_string().await.map_err(|_| bad())?;
        let pass = Some(val(self.pass)).filter(|p| !p.is_empty());
        match read_key_file(&text, pass.as_deref()) {
            Ok((user, secret)) => Ok((secret, Some(user))),
            Err(e) => {
                let mut locked = self.locked;
                if e.code() == "key_file_passphrase" { locked.set(true) }
                Err(e)
            }
        }
    }
}

#[component]
pub fn SecretField(input: Input, #[props(default)] focus: bool) -> Element {
    let Input { kind, text, mut file, mut pass, mut locked } = input;
    rsx! {
        match kind() {
            CredentialKind::KeyFile => rsx! {
                FileField { label: t("auth.key_file"), hint: t("auth.key_file_hint"), accept: ".relaykey,.json", onchange: move |f| { file.set(f); locked.set(false); pass.set(String::new()) } }
                if locked() { Field { label: t("auth.key_file_pass"), kind: "password", value: pass, required: true, focus: true } }
            },
            CredentialKind::RecoveryCode => rsx! { Field { label: t("auth.code"), hint: t("auth.code_hint"), value: text, mono: true, required: true, focus } },
            _ => rsx! { Field { label: t("auth.password"), kind: "password", name: "password", value: text, autocomplete: "current-password", required: true, focus } },
        }
    }
}
