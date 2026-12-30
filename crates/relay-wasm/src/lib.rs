//! Thin layer between TypeScript and [`relay_client`]. No logic lives here.
#![cfg(target_arch = "wasm32")]

use js_sys::{Object, Reflect};
use relay_client::{Client, Error, Login, Register, Secret, client, web::WebStorage};
use relay_proto::*;
use serde::{Serialize, de::DeserializeOwned};
use serde_wasm_bindgen::Serializer;
use std::sync::Arc;
use wasm_bindgen::prelude::*;

type Js<T = JsValue> = Result<T, JsValue>;

/// Errors arrive in TypeScript as `{ code, message }`; the code is translated there.
fn err(e: Error) -> JsValue {
    let o = js_sys::Error::new(&e.to_string());
    let _ = Reflect::set(&o, &"code".into(), &e.code().into());
    o.into()
}
fn bad(e: impl std::fmt::Display) -> JsValue {
    js_sys::Error::new(&e.to_string()).into()
}
fn out<T: Serialize>(v: &T) -> Js {
    v.serialize(&Serializer::json_compatible()).map_err(bad)
}
fn id<T: std::str::FromStr<Err: std::fmt::Display>>(s: &str) -> Js<T> {
    s.parse().map_err(bad)
}
fn input<T: DeserializeOwned>(v: JsValue) -> Js<T> {
    serde_wasm_bindgen::from_value(v).map_err(bad)
}
fn secret(kind: &str, value: JsValue) -> Js<Secret> {
    Ok(match kind {
        "password" => Secret::Password(value.as_string().unwrap_or_default()),
        "recovery_code" => Secret::RecoveryCode(value.as_string().unwrap_or_default()),
        "passkey" => Secret::Passkey(js_sys::Uint8Array::new(&value).to_vec()),
        k => return Err(bad(format!("unknown kind {k}"))),
    })
}

#[wasm_bindgen]
pub async fn server_info(base: String) -> Js {
    out(&client::server_info(&base).await.map_err(err)?)
}
#[wasm_bindgen]
pub async fn sign_in_methods(base: String, username: String) -> Js {
    out(&client::sign_in_methods(&base, &username).await.map_err(err)?)
}

#[wasm_bindgen]
pub struct RelayClient(Client);

#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
impl RelayClient {
    /// Resolves to `[client, recoveryCode]`.
    pub async fn register(base: String, username: String, display_name: String, password: String, invite: Option<String>, device_name: String, allow_org_recovery: bool) -> Js<js_sys::Array> {
        let r = Client::register(&base, Arc::new(WebStorage), Register { username, display_name, password, invite, device_name, allow_org_recovery, cookie: true }).await.map_err(err)?;
        Ok(js_sys::Array::of2(&Self(r.client).into(), &r.recovery_code.into()))
    }
    pub async fn login(base: String, username: String, kind: String, value: JsValue, totp: Option<String>, device_name: String) -> Js<RelayClient> {
        let l = Login { username, secret: secret(&kind, value)?, totp, device_name, cookie: true };
        Client::login(&base, Arc::new(WebStorage), l).await.map(Self).map_err(err)
    }
    pub async fn resume() -> Js<Option<RelayClient>> {
        Ok(Client::resume(Arc::new(WebStorage)).await.map_err(err)?.map(Self))
    }

    pub async fn poll(&self, wait: u32) -> Js<bool> {
        self.0.poll(wait.into()).await.map_err(err)
    }
    pub async fn snapshot(&self) -> Js {
        out(&self.0.snapshot().await)
    }
    pub async fn timeline(&self, channel: String) -> Js {
        out(&self.0.timeline(id(&channel)?).await)
    }
    pub async fn load_older(&self, channel: String) -> Js<()> {
        self.0.load_older(id(&channel)?).await.map_err(err)
    }
    pub async fn mark_read(&self, channel: String) -> Js<()> {
        self.0.mark_read(id(&channel)?).await.map_err(err)
    }
    pub async fn typing(&self, channel: String) -> Js<()> {
        self.0.typing(id(&channel)?).await.map_err(err)
    }
    /// `content` is a message, edit or reaction as in the protocol.
    pub async fn send(&self, channel: String, content: JsValue) -> Js<String> {
        self.0.send(id(&channel)?, input(content)?).await.map(|e| e.to_string()).map_err(err)
    }
    pub async fn delete(&self, channel: String, event: String) -> Js<()> {
        self.0.delete(id(&channel)?, id(&event)?).await.map_err(err)
    }
    pub async fn upload(&self, channel: String, name: String, mime: String, alt: Option<String>, data: Vec<u8>) -> Js {
        out(&self.0.upload(id(&channel)?, &name, &mime, alt, data).await.map_err(err)?)
    }
    pub async fn download(&self, channel: String, attachment: JsValue) -> Js<Vec<u8>> {
        self.0.download(id(&channel)?, &input(attachment)?).await.map_err(err)
    }
    pub async fn search(&self, q: String) -> Js {
        out(&self.0.search(&q).await.map_err(err)?)
    }
    pub async fn report(&self, channel: String, event: String, reason: String, include_text: bool) -> Js<()> {
        self.0.report(id(&channel)?, id(&event)?, &reason, include_text).await.map_err(err)
    }

    pub async fn create_channel(&self, r: JsValue) -> Js<String> {
        self.0.create_channel(input(r)?).await.map(|c| c.to_string()).map_err(err)
    }
    pub async fn update_channel(&self, channel: String, u: JsValue) -> Js<()> {
        self.0.update_channel(id(&channel)?, &input(u)?).await.map_err(err)
    }
    pub async fn add_member(&self, channel: String, user: String, role: String) -> Js<()> {
        self.0.add_member(id(&channel)?, &id(&user)?, id(&role)?).await.map_err(err)
    }
    pub async fn remove_member(&self, channel: String, user: String) -> Js<()> {
        self.0.remove_member(id(&channel)?, &id(&user)?).await.map_err(err)
    }
    pub async fn set_role(&self, channel: String, user: String, role: String) -> Js<()> {
        self.0.set_role(id(&channel)?, &id(&user)?, id(&role)?).await.map_err(err)
    }

    pub async fn person(&self, user: String) -> Js {
        out(&self.0.person(&id(&user)?).await.map_err(err)?)
    }
    pub async fn mark_verified(&self, user: String, yes: bool) -> Js<()> {
        self.0.mark_verified(&id(&user)?, yes).await.map_err(err)
    }
    pub async fn accept_new_identity(&self, user: String) -> Js<()> {
        self.0.accept_new_identity(&id(&user)?).await.map_err(err)
    }

    pub async fn change_password(&self, kind: String, current: JsValue, new: String) -> Js<()> {
        self.0.change_password(&secret(&kind, current)?, &new).await.map_err(err)
    }
    pub async fn new_recovery_code(&self, kind: String, current: JsValue) -> Js<String> {
        self.0.new_recovery_code(&secret(&kind, current)?).await.map_err(err)
    }
    pub async fn add_passkey(&self, kind: String, current: JsValue, credential_id: String, salt: Vec<u8>, prf: Vec<u8>) -> Js<()> {
        let salt: [u8; 32] = salt.try_into().map_err(|_| bad("the salt has 32 bytes"))?;
        self.0.add_passkey(&secret(&kind, current)?, &credential_id, salt, &prf).await.map_err(err)
    }
    pub async fn disable_totp(&self, kind: String, current: JsValue) -> Js<()> {
        self.0.disable_totp(&secret(&kind, current)?).await.map_err(err)
    }
    pub async fn allow_org_recovery(&self) -> Js<()> {
        self.0.allow_org_recovery().await.map_err(err)
    }
    pub async fn devices(&self) -> Js {
        out(&self.0.devices().await.map_err(err)?)
    }
    pub async fn remove_device(&self, device: String) -> Js<()> {
        self.0.remove_device(id(&device)?).await.map_err(err)
    }
    pub async fn logout(&self) -> Js<()> {
        self.0.logout().await.map_err(err)
    }
    pub async fn erase_account(&self, kind: String, current: JsValue) -> Js<()> {
        self.0.erase_account(&secret(&kind, current)?).await.map_err(err)
    }

    /// Parts of the API without encryption: teams, people, discovery, two-factor sign-in.
    pub async fn api(&self, method: String, path: String, body: JsValue) -> Js {
        let body: serde_json::Value = if body.is_undefined() { serde_json::Value::Null } else { input(body)? };
        out(&self.0.api(&method, &path, &body).await.map_err(err)?)
    }
}

#[wasm_bindgen(start)]
fn start() {
    // Panics are bugs; make them visible instead of a silent "unreachable".
    std::panic::set_hook(Box::new(|p| {
        let _ = Reflect::apply(&Reflect::get(&Reflect::get(&js_sys::global(), &"console".into()).unwrap_or(Object::new().into()), &"error".into()).unwrap_or_default().into(), &JsValue::NULL, &js_sys::Array::of1(&p.to_string().into()));
    }));
}
