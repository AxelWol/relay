//! Thin layer between TypeScript and [`relay_client`]. No logic lives here.
#![cfg(target_arch = "wasm32")]

use js_sys::{Object, Reflect};
use relay_client::{Client, Error, Key, Login, NewStart, Register, Reset, Secret, client, web::WebStorage};
use relay_proto::SetAvatar;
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
        "key_file" => Secret::KeyFile(Key::from_slice(&js_sys::Uint8Array::new(&value).to_vec()).map_err(bad)?),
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
/// Resolves to `[user name, secret]`; the secret is for sign-in with the kind `key_file`.
#[wasm_bindgen]
pub async fn read_key_file(text: String, passphrase: Option<String>) -> Js<js_sys::Array> {
    let (user, s) = client::read_key_file(&text, passphrase.as_deref()).map_err(err)?;
    let Secret::KeyFile(k) = s else { return Err(bad("unexpected")) };
    Ok(js_sys::Array::of2(&user.name().into(), &js_sys::Uint8Array::from(k.as_bytes().as_slice()).into()))
}
/// Whether place, time and device can be taken out of a file: `clean`, `kept` (it has to stay as it
/// is) or `unknown` (no such kind of file).
#[wasm_bindgen]
pub fn can_clean(mut data: Vec<u8>) -> String {
    use relay_client::scrub::{Done, clean};
    match clean(&mut data) { Done::Clean => "clean", Done::Kept => "kept", Done::Unknown => "unknown" }.into()
}
/// What the page keeps to recognise the code of the app lock.
#[wasm_bindgen]
pub fn make_lock(code: &str) -> Js<String> {
    relay_client::lock::make(code).map_err(err)
}
#[wasm_bindgen]
pub fn check_lock(kept: &str, code: &str) -> bool {
    relay_client::lock::check(kept, code)
}
/// Seconds to wait after so many wrong codes in a row.
#[wasm_bindgen]
pub fn lock_pause(wrong: u32) -> u32 {
    relay_client::lock::pause(wrong)
}
#[wasm_bindgen]
pub async fn request_password_code(base: String, username: String) -> Js<()> {
    client::request_password_code(&base, &username).await.map_err(err)
}

#[wasm_bindgen]
pub struct RelayClient(Client);

#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
impl RelayClient {
    /// Resolves to `[client, recoveryCode]`.
    pub async fn register(base: String, username: String, display_name: String, password: String, invite: Option<String>, device_name: String, allow_org_recovery: bool, language: String) -> Js<js_sys::Array> {
        let r = Client::register(&base, Arc::new(WebStorage), Register { username, display_name, password, invite, language: Some(language), device_name, allow_org_recovery, cookie: true }).await.map_err(err)?;
        Ok(js_sys::Array::of2(&Self(r.client).into(), &r.recovery_code.into()))
    }
    pub async fn login(base: String, username: String, kind: String, value: JsValue, totp: Option<String>, device_name: String) -> Js<RelayClient> {
        let l = Login { username, secret: secret(&kind, value)?, totp, device_name, cookie: true };
        Client::login(&base, Arc::new(WebStorage), l).await.map(Self).map_err(err)
    }
    /// Starts again with new keys. Resolves to `[client, recoveryCode]`.
    pub async fn reset_account(base: String, username: String, code: String, totp: Option<String>, password: String, device_name: String, allow_org_recovery: bool) -> Js<js_sys::Array> {
        let r = Client::reset_account(&base, Arc::new(WebStorage), Reset { username, code, totp, password, device_name, allow_org_recovery, cookie: true }).await.map_err(err)?;
        Ok(js_sys::Array::of2(&Self(r.client).into(), &r.recovery_code.into()))
    }
    /// A device was stolen: replaces all keys and takes along what this one knows. Resolves to
    /// `[client, recoveryCode]`; this client is signed out.
    pub async fn new_identity(&self, kind: String, proof: JsValue, totp: Option<String>, password: String, device_name: String, allow_org_recovery: bool) -> Js<js_sys::Array> {
        let r = self.0.new_identity(NewStart { proof: secret(&kind, proof)?, totp, password, device_name, allow_org_recovery, cookie: true }).await.map_err(err)?;
        Ok(js_sys::Array::of2(&Self(r.client).into(), &r.recovery_code.into()))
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
    /// What to tell the person now. `reading` is the conversation on the screen.
    pub async fn notices(&self, reading: Option<String>) -> Js {
        let c = reading.map(|r| id(&r)).transpose()?;
        out(&self.0.notices(c).await)
    }
    pub async fn timeline(&self, channel: String) -> Js {
        out(&self.0.timeline(id(&channel)?).await)
    }
    pub async fn comparison(&self, channel: String) -> Js {
        out(&self.0.comparison(id(&channel)?).await)
    }
    pub async fn settle_doubts(&self, channel: String) -> Js<()> {
        self.0.settle_doubts(id(&channel)?).await.map_err(err)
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
    pub async fn upload(&self, channel: String, name: String, mime: String, alt: Option<String>, data: Vec<u8>, original: bool) -> Js {
        out(&self.0.upload(id(&channel)?, &name, &mime, alt, data, original).await.map_err(err)?)
    }
    pub async fn download(&self, channel: String, attachment: JsValue) -> Js<Vec<u8>> {
        self.0.download(id(&channel)?, &input(attachment)?).await.map_err(err)
    }
    /// For showing a file on the screen: refuses pictures and films that could stop the page.
    pub async fn view(&self, channel: String, attachment: JsValue) -> Js<Vec<u8>> {
        self.0.view(id(&channel)?, &input(attachment)?).await.map_err(err)
    }
    pub async fn search(&self, q: String, archive: bool) -> Js {
        out(&self.0.search(&q, archive).await.map_err(err)?)
    }
    pub async fn report(&self, channel: String, event: String, reason: String, include_text: bool) -> Js<()> {
        self.0.report(id(&channel)?, id(&event)?, &reason, include_text).await.map_err(err)
    }
    /// `channel` and `events`: messages to show to whoever decides about the report.
    pub async fn report_person(&self, user: String, channel: Option<String>, events: Vec<String>, reason: String) -> Js<()> {
        let c = channel.map(|c| id(&c)).transpose()?;
        let events = events.iter().map(|e| id(e)).collect::<Js<Vec<_>>>()?;
        self.0.report_person(&id(&user)?, c, &events, &reason).await.map_err(err)
    }

    pub async fn set_privacy(&self, change: JsValue) -> Js<()> {
        self.0.set_privacy(&input(change)?).await.map_err(err)
    }
    /// `who`: an address, or the name of a server.
    pub async fn block(&self, who: String, on: bool) -> Js<()> {
        self.0.block(&who, on).await.map_err(err)
    }
    /// `false`: the conversation opens as soon as the other server answers.
    pub async fn accept_request(&self, channel: String) -> Js<bool> {
        self.0.accept_request(id(&channel)?).await.map_err(err)
    }
    pub async fn decline_request(&self, channel: String) -> Js<()> {
        self.0.decline_request(id(&channel)?).await.map_err(err)
    }
    pub async fn look_up(&self, user: String) -> Js {
        out(&self.0.look_up(&id(&user)?).await.map_err(err)?)
    }
    pub async fn note_seen(&self, note: String) -> Js<()> {
        self.0.note_seen(id(&note)?).await.map_err(err)
    }
    pub async fn storage_facts(&self) -> Js {
        out(&self.0.storage_facts().await.map_err(err)?)
    }
    /// After an error with the code `confirm_needed`; then the same action works.
    pub async fn confirm_again(&self, kind: String, current: JsValue) -> Js<()> {
        self.0.confirm_again(&secret(&kind, current)?).await.map_err(err)
    }
    pub async fn rename_device(&self, device: String, name: String) -> Js<()> {
        self.0.rename_device(id(&device)?, &name).await.map_err(err)
    }
    /// Say `false` while the page is in the background.
    pub fn set_open(&self, yes: bool) {
        self.0.set_open(yes);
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
    pub async fn add_members(&self, channel: String, users: Vec<String>, role: String) -> Js<()> {
        let users = users.iter().map(|u| id(u)).collect::<Js<Vec<_>>>()?;
        self.0.add_members(id(&channel)?, &users, id(&role)?).await.map_err(err)
    }
    pub async fn readmit(&self, channel: String, user: String) -> Js<()> {
        self.0.readmit(id(&channel)?, &id(&user)?).await.map_err(err)
    }
    pub async fn accept_readers(&self, channel: String, users: Vec<String>) -> Js<()> {
        let users = users.iter().map(|u| id(u)).collect::<Js<Vec<_>>>()?;
        self.0.accept_readers(id(&channel)?, &users).await.map_err(err)
    }
    pub async fn renew_encryption(&self, channel: String) -> Js<()> {
        self.0.renew_encryption(id(&channel)?).await.map_err(err)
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
    /// `{ mime, data }` of the picture next to a name.
    pub async fn picture(&self, user: String, avatar: String) -> Js {
        let (mime, data) = self.0.picture(&id(&user)?, &id(&avatar)?).await.map_err(err)?;
        let o = Object::new();
        Reflect::set(&o, &"mime".into(), &mime.into())?;
        Reflect::set(&o, &"data".into(), &js_sys::Uint8Array::from(data.as_slice()))?;
        Ok(o.into())
    }
    /// `seed` for a drawn face, `image` for a picture, neither for the initials.
    pub async fn set_avatar(&self, seed: Option<String>, image: Option<Vec<u8>>) -> Js<()> {
        let a = match (seed, image) { (_, Some(d)) => SetAvatar::Image { data: d.into() }, (Some(seed), _) => SetAvatar::Drawn { seed }, _ => SetAvatar::None };
        self.0.set_avatar(a).await.map_err(err)
    }
    pub async fn join(&self, channel: String, hub: String) -> Js<()> {
        self.0.join(id(&channel)?, &hub).await.map_err(err)
    }
    /// The conversation with the welcome bot.
    pub async fn welcome(&self, language: String, again: bool) -> Js<String> {
        self.0.welcome(&language, again).await.map(|c| c.to_string()).map_err(err)
    }
    pub async fn my_card(&self) -> Js {
        self.0.my_card().await.map_err(err)?.map_or(Ok(JsValue::UNDEFINED), |c| out(&c))
    }
    pub async fn save_card(&self, card: JsValue, published: bool) -> Js {
        out(&self.0.save_card(&input(card)?, published).await.map_err(err)?)
    }
    pub async fn delete_card(&self) -> Js<()> {
        self.0.delete_card().await.map_err(err)
    }
    pub async fn card_of(&self, user: String) -> Js {
        self.0.card_of(&id(&user)?).await.map_err(err)?.map_or(Ok(JsValue::UNDEFINED), |c| out(&c))
    }
    /// `{ name, text }`, a file for address books.
    pub async fn vcard(&self, card: JsValue) -> Js {
        let c: relay_proto::CardEntry = input(card)?;
        out(&serde_json::json!({ "name": c.file_name(), "text": c.to_vcard() }))
    }
    /// The channel with the cards of everybody.
    pub async fn community(&self) -> Js<String> {
        self.0.community().await.map(|c| c.to_string()).map_err(err)
    }
    pub async fn delete_channel(&self, channel: String) -> Js<()> {
        self.0.delete_channel(id(&channel)?).await.map_err(err)
    }
    /// `{ name, messages, files, missing, data }`
    pub async fn backup(&self, channel: String, files: bool) -> Js {
        let b = self.0.backup(id(&channel)?, files).await.map_err(err)?;
        let o = out(&b)?;
        Reflect::set(&o, &"data".into(), &js_sys::Uint8Array::from(b.data.as_slice()))?;
        Ok(o)
    }
    pub async fn load_thread(&self, channel: String, message: String) -> Js<()> {
        self.0.load_thread(id(&channel)?, id(&message)?).await.map_err(err)
    }
    /// One step such as `{ kind: "favourite", channel, on }`; all devices follow.
    pub async fn change_prefs(&self, change: JsValue) -> Js<()> {
        self.0.change_prefs(input(change)?).await.map_err(err)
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
    pub async fn change_password_by_mail(&self, code: String, new: String) -> Js<()> {
        self.0.change_password_by_mail(&code, &new).await.map_err(err)
    }
    pub async fn set_mail_address(&self, kind: String, current: JsValue, address: String, language: String) -> Js<()> {
        self.0.set_mail_address(&secret(&kind, current)?, &address, &language).await.map_err(err)
    }
    pub async fn new_key_file(&self, kind: String, current: JsValue, passphrase: Option<String>) -> Js<String> {
        self.0.new_key_file(&secret(&kind, current)?, passphrase.as_deref()).await.map_err(err)
    }
    /// For actions of administrators that need the password.
    pub async fn proof(&self, kind: String, current: JsValue) -> Js {
        out(&self.0.proof(&secret(&kind, current)?).await.map_err(err)?)
    }
    pub async fn earlier_keys(&self) -> Js {
        out(&self.0.earlier_keys().await.map_err(err)?)
    }
    pub async fn open_earlier_keys(&self, keys: JsValue, kind: String, old: JsValue) -> Js<()> {
        self.0.open_earlier_keys(&input(keys)?, &secret(&kind, old)?).await.map_err(err)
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
    pub async fn allow_org_recovery(&self, yes: bool) -> Js<()> {
        self.0.allow_org_recovery(yes).await.map_err(err)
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
