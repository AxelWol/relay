use crate::{Shared, admin::{self, List}, auth::{Auth, COOKIE, From_, Input, hold}, blobs, cards, error::{Answer, fail}, federation::{self, dispatch}, mail::tell_owner, sync};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{Next, from_fn},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use relay_federation::What;
use relay_proto::*;
use relay_store::{CodeFor, LoginOutcome, MailSettings, ResetOutcome, Retired, RetiredKeys, Session, StoreError, User};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

const MB: usize = 1024 * 1024;

pub fn router(app: Shared) -> Router {
    let big = |m: usize| DefaultBodyLimit::max(m * MB);
    Router::new()
        .route("/.well-known/relay", get(async |State(a): State<Shared>| Json(a.info())))
        .route("/healthz", get(async |State(a): State<Shared>| -> Answer<&'static str> { a.store.ping().await?; Ok("ok") }))
        .route("/v1/logo/{hash}", get(blobs::logo))
        .route("/v1/register", post(register))
        .route("/v1/prelogin", post(prelogin))
        .route("/v1/login", post(login))
        .route("/v1/logout", post(logout))
        .route("/v1/me", get(me).patch(update_me))
        .route("/v1/me/credentials", post(set_credential))
        .route("/v1/me/passkeys/{label}", delete(remove_passkey))
        .route("/v1/me/totp", get(new_totp).post(enable_totp).delete(disable_totp))
        .route("/v1/me/mail", get(mail_settings).post(new_address).delete(remove_address))
        .route("/v1/me/mail/confirm", post(confirm_address))
        .route("/v1/me/notify", put(set_notify))
        .route("/v1/me/card", get(cards::mine).put(cards::save).delete(cards::remove))
        .route("/v1/cards", get(cards::list))
        .route("/v1/cards/filters", get(cards::filters))
        .route("/v1/cards/{user}", get(cards::one).delete(cards::hide))
        .route("/v1/community", post(cards::community))
        .route("/v1/me/avatar", put(set_avatar).layer(big(1)))
        .route("/v1/avatars/{user}/{hash}", get(blobs::avatar))
        .route("/v1/me/preferences", get(preferences).put(set_preferences).layer(big(1)))
        .route("/v1/me/password-code", post(own_password_code))
        .route("/v1/me/retired", get(retired))
        .route("/v1/me/retired/{id}", post(open_retired).delete(forget_retired))
        .route("/v1/password-code", post(password_code))
        .route("/v1/reset", post(reset))
        .route("/v1/me/new-identity", post(new_identity))
        .route("/v1/groups", get(groups))
        .route("/v1/me/org-recovery", put(org_recovery))
        .route("/v1/me/export", get(export))
        .route("/v1/me/erase", post(erase))
        .route("/v1/devices", get(devices).post(add_device))
        .route("/v1/devices/{id}", delete(remove_device).patch(rename_device))
        .route("/v1/me/confirm", post(confirm_again))
        .route("/v1/me/notes/{id}", delete(note_seen))
        .route("/v1/me/privacy", get(privacy).patch(set_privacy))
        .route("/v1/me/blocks", put(block))
        .route("/v1/requests/{channel}", delete(decline_request))
        .route("/v1/requests/{channel}/accept", post(accept_request))
        .route("/v1/privacy", get(storage_facts))
        .route("/v1/vault", get(vault).put(put_vault).layer(big(4)))
        .route("/v1/users", get(users))
        .route("/v1/users/{user}", get(person))
        .route("/v1/invites", post(create_invite))
        .route("/v1/keys", post(upload_keys).layer(big(4)))
        .route("/v1/keys/count", get(count_keys))
        .route("/v1/keys/claim", post(claim_keys))
        .route("/v1/teams", get(teams).post(create_team))
        .route("/v1/teams/{id}/members", get(team_members).put(set_team_member))
        .route("/v1/teams/{id}/groups", get(team_groups).put(link_team))
        .route("/v1/channels", get(channels).post(create_channel))
        .route("/v1/channels/discover", get(discover))
        .route("/v1/channels/discover/elsewhere", get(discover_elsewhere))
        .route("/v1/channels/{id}/join", post(join_channel))
        .route("/v1/channels/{id}", get(channel).patch(update_channel).delete(delete_channel))
        .route("/v1/channels/{id}/members", get(channel_members).put(change_member))
        .route("/v1/channels/{id}/groups", get(channel_groups).put(link_channel))
        .route("/v1/channels/{id}/notify", put(channel_notify))
        .route("/v1/channels/{id}/events", get(events).post(send))
        .route("/v1/channels/{id}/events/{event}", delete(delete_event))
        .route("/v1/channels/{id}/commits", post(commit).layer(big(20)))
        .route("/v1/channels/{id}/group-info", get(group_info))
        .route("/v1/channels/{id}/links", get(links))
        .route("/v1/channels/{id}/read", put(set_read))
        .route("/v1/channels/{id}/typing", post(typing))
        .route("/v1/channels/{id}/webhooks", get(webhooks).post(create_webhook))
        .route("/v1/channels/{id}/webhooks/{hook}", delete(remove_webhook))
        .route("/v1/channels/{id}/files", post(blobs::upload).layer(DefaultBodyLimit::disable()))
        .route("/v1/files/{id}", get(blobs::download))
        .route("/v1/sync", get(sync::sync))
        .route("/v1/search", get(search))
        .route("/v1/commands", get(commands))
        .route("/v1/welcome", post(welcome_bot))
        .route("/v1/reports", post(report))
        .route("/hooks/{token}", post(webhook))
        .route("/fed/v1/push", post(federation::push).layer(big(64)))
        .route("/fed/v1/act", post(federation::act).layer(big(24)))
        .route("/fed/v1/keys", post(federation::keys))
        .route("/fed/v1/profile", post(federation::profile))
        .route("/fed/v1/profile-news", post(federation::profile_news))
        .route("/fed/v1/discover", post(federation::discover))
        .route("/fed/v1/join", post(federation::join))
        .route("/fed/v1/request", post(federation::request))
        .route("/fed/v1/accepted", post(federation::accepted))
        .route("/fed/v1/deleted", post(federation::deleted))
        .route("/fed/v1/avatar", post(federation::avatar))
        .route("/fed/v1/blob", post(federation::blob))
        .merge(admin::router())
        .fallback(async || fail(ErrorCode::NotFound, "not found"))
        .layer(DefaultBodyLimit::max(MB))
        .layer(from_fn(headers))
        .with_state(app)
}

/// The API returns data only; browsers must never treat an answer as a page.
async fn headers(r: Request, next: Next) -> Response {
    let mut r = next.run(r).await;
    let h = r.headers_mut();
    for (k, v) in [
        (header::CACHE_CONTROL, "no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; frame-ancestors 'none'; sandbox"),
        (header::REFERRER_POLICY, "no-referrer"),
    ] {
        h.insert(k, HeaderValue::from_static(v));
    }
    r
}

type S = State<Shared>;
pub type Done = Answer<StatusCode>;
pub const DONE: Done = Ok(StatusCode::NO_CONTENT);

fn with_cookie(token: String, cookie: bool, r: SessionResponse) -> Response {
    if !cookie {
        return Json(SessionResponse { token: Some(token), ..r }).into_response();
    }
    let c = format!("{COOKIE}={token}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=2592000");
    ([(header::SET_COOKIE, c)], Json(r)).into_response()
}

async fn register(State(app): S, from: From_, Input(r): Input<RegisterRequest>) -> Answer<Response> {
    from.limit(&app, "register", app.cfg.sign_ups_per_hour / 60.0, (app.cfg.sign_ups_per_hour / 6.0).max(1.0))?;
    let u = app.store.register(&r, app.registration()).await?;
    app.store.audit(&u.info.user.to_string(), "account.created", &u.id.to_string(), json!({ "role": u.info.role })).await?;
    // The account exists now. Neither an odd language nor a silent bot is a reason to fail.
    if let Some(l) = &r.language { let _ = app.store.set_language(u.id, l).await; }
    if app.effective().welcome_bot == Some(true) && u.info.role != ServerRole::Bot && let Err(e) = crate::welcome::open(&app, &u, false).await { tracing::warn!(error = ?e, "no welcome"); }
    let token = app.store.create_session(u.id, Some(r.device.id), &r.device.name).await?;
    Ok(with_cookie(token, r.cookie, SessionResponse { user: u.info, token: None, sealed_account_key: r.credentials[0].sealed_account_key.clone(), sealed_identity: r.sealed_identity, identity_key: r.identity_key }))
}
#[derive(Deserialize)]
struct Commands { channel: Option<ChannelId> }
/// The commands that work in a channel.
async fn commands(State(app): S, a: Auth, Query(q): Query<Commands>) -> Answer<Json<Vec<Value>>> {
    Ok(Json(match q.channel {
        Some(c) if app.store.access(c, &a.actor()).await?.is_welcome(&app.cfg.server) => crate::welcome::commands(&app.store.language(a.0.user.id).await?, app.effective().cards == Some(true)),
        _ => app.plugins.commands(),
    }))
}
#[derive(Deserialize)]
struct Welcome {
    language: Option<String>,
    /// Repeat the welcome message in a conversation that exists.
    #[serde(default)]
    again: bool,
}
async fn welcome_bot(State(app): S, Auth(s): Auth, Input(w): Input<Welcome>) -> Answer<Json<Value>> {
    if let Some(l) = &w.language { app.store.set_language(s.user.id, l).await?; }
    Ok(Json(json!({ "channel": crate::welcome::open(&app, &s.user, w.again).await? })))
}
async fn prelogin(State(app): S, from: From_, Input(r): Input<PreloginRequest>) -> Answer<Json<PreloginResponse>> {
    from.limit(&app, "prelogin", 30.0, 60.0)?;
    Ok(Json(app.store.prelogin(&r.username.to_ascii_lowercase()).await?))
}
async fn login(State(app): S, from: From_, Input(r): Input<LoginRequest>) -> Answer<Response> {
    from.limit(&app, "login", 10.0, 30.0)?;
    match app.store.login(&r, &from.0).await? {
        LoginOutcome::Ok { user, sealed_account_key, sealed_identity, identity_key } => {
            let token = app.store.create_session(user.id, None, &r.device_name).await?;
            if matches!(r.kind, CredentialKind::RecoveryCode | CredentialKind::KeyFile) {
                app.store.audit(&user.info.user.to_string(), &format!("login.{}", r.kind.as_str()), &user.id.to_string(), json!({})).await?;
            }
            Ok(with_cookie(token, r.cookie, SessionResponse { user: user.info, token: None, sealed_account_key, sealed_identity, identity_key }))
        }
        LoginOutcome::Denied { warn } => {
            if let Some(u) = warn { tell_owner(&app, u, NoteKind::Attempts, "", None, None).await; }
            Err(fail(ErrorCode::Unauthorized, "name or password is not correct"))
        }
        LoginOutcome::TotpNeeded => Err(fail(ErrorCode::TotpRequired, "please enter the code from your authenticator app")),
        LoginOutcome::Locked => Err(fail(ErrorCode::RateLimited, "too many failed attempts; please wait before you try again")),
    }
}
async fn logout(State(app): S, Auth(s): Auth) -> Answer<Response> {
    // The device goes too, so that nobody encrypts for it any more.
    match s.device {
        Some(d) => { app.store.remove_device(s.user.id, d).await?; }
        None => app.store.end_session(&s.token_hash).await?,
    }
    Ok(([(header::SET_COOKIE, format!("{COOKIE}=; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=0"))], StatusCode::NO_CONTENT).into_response())
}

async fn me(State(app): S, Auth(s): Auth) -> Answer<Json<Value>> {
    let totp = app.store.has_totp(s.user.id).await?;
    let recoverable = app.store.org_recovery_blob(s.user.id).await?.is_some();
    Ok(Json(json!({ "user": s.user.info, "device": s.device, "totp": totp, "org_recovery": recoverable })))
}
#[derive(Deserialize)]
struct UpdateMe {
    display_name: Option<String>,
    language: Option<String>,
}
async fn update_me(State(app): S, Auth(s): Auth, Input(u): Input<UpdateMe>) -> Done {
    if let Some(l) = &u.language { app.store.set_language(s.user.id, l).await?; }
    if let Some(n) = &u.display_name { app.store.set_display_name(&s.user, n).await?; }
    DONE
}

/// Sensitive changes need the password again, so an unattended screen is not enough.
#[derive(Serialize, Deserialize)]
pub struct Confirm {
    pub kind: CredentialKind,
    pub auth_key: B64,
}
pub async fn confirm(app: &Shared, u: &User, c: &Confirm) -> Answer<()> {
    if !app.limits.allow(format!("confirm {}", u.id), 0.5, 10.0) {
        return Err(fail(ErrorCode::RateLimited, "too many attempts; please wait a few minutes"));
    }
    if app.store.check_secret(u.id, c.kind, &c.auth_key).await? { Ok(()) } else { Err(fail(ErrorCode::Forbidden, "the password is not correct")) }
}
/// For everything that changes how somebody signs in, gets back in, or on which devices: whoever
/// has signed in or confirmed in the last minutes can go on, everybody else has to confirm first.
async fn fresh(app: &Shared, s: &Session) -> Answer<()> {
    if app.store.is_confirmed(s).await? { Ok(()) } else { Err(fail(ErrorCode::ConfirmNeeded, "please confirm first that it is you")) }
}
async fn confirm_again(State(app): S, Auth(s): Auth, Input(c): Input<Confirm>) -> Done {
    confirm(&app, &s.user, &c).await?;
    app.store.confirmed(&s).await?;
    DONE
}
async fn note_seen(State(app): S, Auth(s): Auth, Path(id): Path<Uuid>) -> Done {
    app.store.note_seen(&s.user, id).await?;
    DONE
}
/// A new password may also be confirmed with a code from an e-mail, on a device that is signed in
/// and therefore still has the account key. Nothing gets lost that way.
#[derive(Deserialize)]
#[serde(untagged)]
enum ConfirmNew {
    Secret(Confirm),
    Mail { email_code: String },
}
#[derive(Deserialize)]
struct NewCredential {
    confirm: ConfirmNew,
    credential: CredentialSetup,
}
async fn set_credential(State(app): S, Auth(s): Auth, Input(r): Input<NewCredential>) -> Done {
    match &r.confirm {
        ConfirmNew::Secret(c) => confirm(&app, &s.user, c).await?,
        ConfirmNew::Mail { email_code } if r.credential.kind == CredentialKind::Password && app.email_reset() => {
            app.store.use_code(s.user.id, CodeFor::Password, email_code).await?.ok_or(StoreError::WrongCode)?;
        }
        ConfirmNew::Mail { .. } => return Err(fail(ErrorCode::Forbidden, "please confirm with your password")),
    }
    app.store.set_credential(&s, &r.credential).await?;
    app.store.audit(&s.user.info.user.to_string(), "credential.changed", &s.user.id.to_string(), json!({ "kind": r.credential.kind })).await?;
    let (kind, detail) = match r.credential.kind {
        CredentialKind::Password => (NoteKind::Password, ""),
        CredentialKind::RecoveryCode => (NoteKind::RecoveryCode, ""),
        CredentialKind::KeyFile => (NoteKind::KeyFile, ""),
        CredentialKind::Passkey => (NoteKind::PasskeyAdded, r.credential.label.as_str()),
    };
    tell_owner(&app, s.user.id, kind, detail, s.device, None).await;
    DONE
}
async fn remove_passkey(State(app): S, Auth(s): Auth, Path(label): Path<String>) -> Done {
    fresh(&app, &s).await?;
    app.store.remove_passkey(s.user.id, &label).await?;
    app.store.audit(&s.user.info.user.to_string(), "credential.removed", &s.user.id.to_string(), json!({ "kind": "passkey" })).await?;
    tell_owner(&app, s.user.id, NoteKind::PasskeyRemoved, &label, s.device, None).await;
    DONE
}
async fn new_totp(State(app): S, Auth(s): Auth) -> Json<Value> {
    let secret = relay_crypto::totp::new_secret();
    let b32 = relay_crypto::totp::base32(&secret);
    let uri = format!("otpauth://totp/Relay:{}%40{}?secret={b32}&issuer=Relay", s.user.info.user.name(), app.cfg.server);
    Json(json!({ "secret": B64(secret), "text": b32, "uri": uri }))
}
#[derive(Deserialize)]
struct EnableTotp {
    secret: B64,
    code: String,
}
async fn enable_totp(State(app): S, Auth(s): Auth, Input(r): Input<EnableTotp>) -> Done {
    if app.store.has_totp(s.user.id).await? {
        return Err(fail(ErrorCode::Conflict, "two-factor sign-in is already on"));
    }
    if r.secret.0.len() < 16 || r.secret.0.len() > 64 {
        return Err(fail(ErrorCode::BadRequest, "invalid secret"));
    }
    fresh(&app, &s).await?;
    app.store.enable_totp(s.user.id, &r.secret.0, &r.code).await?;
    app.store.audit(&s.user.info.user.to_string(), "totp.enabled", &s.user.id.to_string(), json!({})).await?;
    tell_owner(&app, s.user.id, NoteKind::TotpOn, "", s.device, None).await;
    DONE
}
async fn disable_totp(State(app): S, Auth(s): Auth, Input(c): Input<Confirm>) -> Done {
    confirm(&app, &s.user, &c).await?;
    app.store.disable_totp(s.user.id).await?;
    app.store.audit(&s.user.info.user.to_string(), "totp.disabled", &s.user.id.to_string(), json!({})).await?;
    tell_owner(&app, s.user.id, NoteKind::TotpOff, "", s.device, None).await;
    DONE
}
#[derive(Deserialize)]
struct OrgRecovery {
    /// `None` takes the agreement back.
    sealed: Option<B64>,
}
async fn org_recovery(State(app): S, Auth(s): Auth, Input(r): Input<OrgRecovery>) -> Done {
    if r.sealed.is_some() && app.store.org_recovery().is_none() {
        return Err(fail(ErrorCode::BadRequest, "this server does not offer recovery by the organisation"));
    }
    if r.sealed.as_ref().is_some_and(|b| b.0.len() > 8192) {
        return Err(fail(ErrorCode::BadRequest, "invalid data"));
    }
    fresh(&app, &s).await?;
    let before = app.store.org_recovery_blob(s.user.id).await?.is_some();
    app.store.set_org_recovery_blob(s.user.id, r.sealed.as_ref()).await?;
    // Apps renew the agreement by themselves now and then. Only a change is news.
    if before != r.sealed.is_some() {
        tell_owner(&app, s.user.id, if before { NoteKind::OrgRecoveryOff } else { NoteKind::OrgRecoveryOn }, "", s.device, None).await;
    }
    DONE
}
async fn export(State(app): S, Auth(s): Auth) -> Answer<Json<Value>> {
    if !app.limits.allow(format!("export {}", s.user.id), 0.1, 3.0) {
        return Err(fail(ErrorCode::RateLimited, "please wait before the next export"));
    }
    Ok(Json(app.store.export_user(&s.user).await?))
}
#[derive(Deserialize)]
struct Erase {
    confirm: Confirm,
    #[serde(default)]
    keep_messages: bool,
}
async fn erase(State(app): S, Auth(s): Auth, Input(r): Input<Erase>) -> Done {
    confirm(&app, &s.user, &r.confirm).await?;
    app.store.erase_user(s.user.info.user.name(), !r.keep_messages).await?;
    app.store.audit("self", "account.erased", &s.user.id.to_string(), json!({ "messages_erased": !r.keep_messages })).await?;
    let a = app.clone();
    tokio::spawn(async move { crate::jobs::clean(&a).await });
    DONE
}

async fn mail_settings(State(app): S, Auth(s): Auth) -> Answer<Json<MailSettings>> {
    Ok(Json(app.store.mail_settings(s.user.id).await?))
}
#[derive(Deserialize)]
struct NewAddress {
    confirm: Confirm,
    address: String,
    language: String,
}
/// Whoever controls the address can set a new password, so this needs the current one.
async fn new_address(State(app): S, Auth(s): Auth, Input(r): Input<NewAddress>) -> Done {
    let mail = app.mail.as_ref().ok_or_else(|| fail(ErrorCode::BadRequest, "this server does not send e-mail"))?;
    confirm(&app, &s.user, &r.confirm).await?;
    let (to, code) = app.store.new_address(&s.user, &r.address, &r.language).await?;
    mail.code(&app.name(), &to, "address", &code).await.map_err(|e| {
        tracing::warn!(error = %e, "code not sent");
        fail(ErrorCode::BadRequest, "the e-mail could not be sent; please check the address")
    })?;
    DONE
}
#[derive(Deserialize)]
struct Code {
    code: String,
}
async fn confirm_address(State(app): S, Auth(s): Auth, Input(c): Input<Code>) -> Done {
    // The old address hears about it, too: it can still set a new password until now.
    let old = app.store.letter_to(s.user.id).await?;
    app.store.confirm_address(s.user.id, &c.code).await?;
    tell_owner(&app, s.user.id, NoteKind::Email, "", s.device, old).await;
    app.store.audit(&s.user.info.user.to_string(), "email.confirmed", &s.user.id.to_string(), json!({})).await?;
    DONE
}
async fn remove_address(State(app): S, Auth(s): Auth) -> Done {
    fresh(&app, &s).await?;
    let old = app.store.letter_to(s.user.id).await?;
    app.store.remove_address(s.user.id).await?;
    if old.is_some() { tell_owner(&app, s.user.id, NoteKind::EmailRemoved, "", s.device, old).await; }
    app.store.audit(&s.user.info.user.to_string(), "email.removed", &s.user.id.to_string(), json!({})).await?;
    DONE
}
async fn set_avatar(State(app): S, Auth(s): Auth, Input(a): Input<SetAvatar>) -> Done {
    // Everybody in all channels of the person loads it again.
    if !app.limits.allow(format!("avatar {}", s.user.id), 6.0, 10.0) {
        return Err(fail(ErrorCode::RateLimited, "too many new pictures; please wait a moment"));
    }
    app.store.set_avatar(&s.user, &a).await?;
    DONE
}
async fn preferences(State(app): S, Auth(s): Auth) -> Answer<Json<SealedPreferences>> {
    Ok(Json(app.store.preferences(s.user.id).await?))
}
async fn set_preferences(State(app): S, Auth(s): Auth, Input(p): Input<SealedPreferences>) -> Done {
    app.store.set_preferences(&s.user, &p).await?;
    DONE
}
async fn set_notify(State(app): S, Auth(s): Auth, Input(n): Input<DefaultNotify>) -> Done {
    app.store.set_notify(&s.user, &n).await?;
    DONE
}
async fn channel_notify(State(app): S, Auth(s): Auth, Path(c): Path<ChannelId>, Input(n): Input<ChannelNotify>) -> Done {
    app.store.set_channel_notify(c, &s.user.info.user, &n).await?;
    DONE
}

/// Always gives the same answer, at the same speed, so that nobody learns who has an account.
async fn password_code(State(app): S, from: From_, Input(r): Input<PreloginRequest>) -> Done {
    from.limit(&app, "password-code", 1.0, 5.0)?;
    send_password_code(app, r.username);
    DONE
}
async fn own_password_code(State(app): S, Auth(s): Auth) -> Done {
    if !app.email_reset() || app.store.mail_settings(s.user.id).await?.address.is_none() {
        return Err(fail(ErrorCode::BadRequest, "this account has no e-mail address"));
    }
    send_password_code(app, s.user.info.user.name().to_owned());
    DONE
}
fn send_password_code(app: Shared, username: String) {
    tokio::spawn(async move {
        let Some(mail) = app.mail.as_ref().filter(|_| app.email_reset()) else { return };
        match app.store.password_code(&username).await {
            Ok(Some((user, to, code))) => {
                // Only in the apps: the e-mail is the code itself.
                if let Err(e) = app.store.note(user, NoteKind::CodeSent, "", None).await { tracing::error!(error = %e, "note lost"); }
                if let Err(e) = mail.code(&app.name(), &to, "password", &code).await { tracing::warn!(error = %e, "code not sent") }
            }
            Ok(None) => {}
            Err(e) => tracing::error!(error = %e, "code not created"),
        }
    });
}
async fn reset(State(app): S, from: From_, Input(r): Input<ResetRequest>) -> Answer<Response> {
    from.limit(&app, "reset", 5.0, 10.0)?;
    if !app.email_reset() {
        return Err(fail(ErrorCode::Forbidden, "this server does not offer new passwords by e-mail"));
    }
    match app.store.reset_account(&r).await? {
        ResetOutcome::Ok(u) => {
            app.store.audit(&u.info.user.to_string(), "account.new_keys", &u.id.to_string(), json!({})).await?;
            new_session(&app, *u, r.keys, r.cookie).await
        }
        ResetOutcome::Denied => Err(StoreError::WrongCode.into()),
        ResetOutcome::TotpNeeded => Err(fail(ErrorCode::TotpRequired, "please enter the code from your authenticator app")),
    }
}
/// Signs the new device of somebody in who starts with new keys.
async fn new_session(app: &Shared, u: User, k: FreshKeys, cookie: bool) -> Answer<Response> {
    let token = app.store.create_session(u.id, Some(k.device.id), &k.device.name).await?;
    Ok(with_cookie(token, cookie, SessionResponse { user: u.info, token: None, sealed_account_key: k.credentials[0].sealed_account_key.clone(), sealed_identity: k.sealed_identity, identity_key: k.identity_key }))
}
/// After a theft: all keys are replaced, and every device is signed out.
async fn new_identity(State(app): S, Auth(s): Auth, Input(r): Input<NewIdentity>) -> Answer<Response> {
    if !app.limits.allow(format!("confirm {}", s.user.id), 0.5, 10.0) {
        return Err(fail(ErrorCode::RateLimited, "too many attempts; please wait a few minutes"));
    }
    match app.store.new_identity(&s.user, &r).await? {
        ResetOutcome::Ok(u) => {
            app.store.audit(&u.info.user.to_string(), "account.new_identity", &u.id.to_string(), json!({})).await?;
            for kind in [NoteKind::Password, NoteKind::RecoveryCode] { tell_owner(&app, u.id, kind, "", Some(r.keys.device.id), None).await; }
            new_session(&app, *u, r.keys, r.cookie).await
        }
        ResetOutcome::Denied => Err(StoreError::WrongCode.into()),
        ResetOutcome::TotpNeeded => Err(fail(ErrorCode::TotpRequired, "please enter the code from your authenticator app")),
    }
}
async fn retired(State(app): S, Auth(s): Auth) -> Answer<Json<Vec<Retired>>> {
    Ok(Json(app.store.retired(s.user.id).await?))
}
async fn open_retired(State(app): S, Auth(s): Auth, Path(id): Path<Uuid>, Input(c): Input<Confirm>) -> Answer<Json<RetiredKeys>> {
    if !app.limits.allow(format!("confirm {}", s.user.id), 0.5, 10.0) {
        return Err(fail(ErrorCode::RateLimited, "too many attempts; please wait a few minutes"));
    }
    Ok(Json(app.store.open_retired(s.user.id, id, c.kind, &c.auth_key).await?))
}
async fn forget_retired(State(app): S, Auth(s): Auth, Path(id): Path<Uuid>) -> Done {
    fresh(&app, &s).await?;
    app.store.forget_retired(s.user.id, id).await?;
    DONE
}

async fn devices(State(app): S, Auth(s): Auth) -> Answer<Json<Vec<DeviceInfo>>> {
    Ok(Json(app.store.devices(&s).await?))
}
async fn add_device(State(app): S, Auth(s): Auth, Input(d): Input<DeviceSetup>) -> Done {
    app.store.add_device(&s, &d).await?;
    tell_owner(&app, s.user.id, NoteKind::DeviceAdded, &d.name, Some(d.id), None).await;
    DONE
}
async fn remove_device(State(app): S, Auth(s): Auth, Path(d): Path<DeviceId>) -> Done {
    // Everybody can leave. But whoever finds an open app must not lock its owner out everywhere else.
    if s.device != Some(d) { fresh(&app, &s).await?; }
    let name = app.store.remove_device(s.user.id, d).await?;
    if s.device != Some(d) { tell_owner(&app, s.user.id, NoteKind::DeviceRemoved, &name, s.device, None).await; }
    DONE
}
#[derive(Deserialize)]
struct NewName {
    name: String,
}
async fn rename_device(State(app): S, Auth(s): Auth, Path(d): Path<DeviceId>, Input(n): Input<NewName>) -> Done {
    app.store.rename_device(s.user.id, d, &n.name).await?;
    DONE
}

async fn privacy(State(app): S, Auth(s): Auth) -> Answer<Json<Privacy>> {
    Ok(Json(app.store.privacy(s.user.id).await?))
}
async fn set_privacy(State(app): S, Auth(s): Auth, Input(c): Input<PrivacyChange>) -> Answer<Json<Privacy>> {
    Ok(Json(app.store.set_privacy(&s.user, &c).await?))
}
#[derive(Deserialize)]
struct Block {
    /// An address, or the name of a server.
    who: String,
    blocked: bool,
}
async fn block(State(app): S, Auth(s): Auth, Input(b): Input<Block>) -> Done {
    app.store.block(&s.user, &b.who, b.blocked).await?;
    DONE
}
async fn accept_request(State(app): S, Auth(s): Auth, Path(c): Path<ChannelId>) -> Answer<Json<Value>> {
    Ok(Json(json!({ "channel": c, "waiting": !federation::accept(&app, &s.user, c).await? })))
}
async fn decline_request(State(app): S, Auth(s): Auth, Path(c): Path<ChannelId>) -> Done {
    federation::decline(&app, &s.user, c).await?;
    DONE
}
async fn storage_facts(State(app): S, Auth(s): Auth) -> Answer<Json<StorageFacts>> {
    Ok(Json(StorageFacts {
        connected: app.store.peers().await?.into_iter().filter(|p| p.enabled).map(|p| p.server).collect(),
        audit_days: app.cfg.audit_days, session_days: app.store.session_days(),
        used_bytes: app.store.space_used(&s.user.info.user).await?, max_bytes: app.store.rules.space,
    }))
}
/// Everything that looks for something shares one limit, so that nobody copies the whole directory.
async fn search_limit(app: &Shared, s: &Session) -> Answer<()> {
    hold(app, format!("search {}", s.user.id), 1.0, app.cfg.limits.search).await
}
/// One person: somebody from here, or from a connected server whose full address is known.
async fn person(State(app): S, Auth(s): Auth, Path(u): Path<UserAddr>) -> Answer<Json<Profile>> {
    search_limit(&app, &s).await?;
    if let Some(name) = app.store.local(&u) { return Ok(Json(app.store.person(&s.user, name).await?)); }
    let gone = || fail(ErrorCode::NotFound, "not found");
    if s.user.info.role.is_limited() { return Err(gone()); }
    let peer = app.store.peer(u.server()).await.map_err(|_| gone())?;
    Ok(Json(Profile { user: app.fed.profile(&peer, &u).await?, since: None }))
}
async fn vault(State(app): S, Auth(s): Auth) -> Answer<Json<Vec<VaultEntry>>> {
    Ok(Json(app.store.vault(s.user.id).await?))
}
async fn put_vault(State(app): S, Auth(s): Auth, Input(v): Input<Vec<VaultEntry>>) -> Done {
    app.store.put_vault(s.user.id, &v).await?;
    DONE
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    q: String,
    channel: Option<ChannelId>,
}
async fn users(State(app): S, auth: Auth, Query(q): Query<Search>) -> Answer<Json<Vec<UserInfo>>> {
    // Guests are outsiders: they do not get to browse the staff directory.
    if auth.0.user.info.role.is_limited() {
        return Err(fail(ErrorCode::Forbidden, "guests and new members cannot search for people"));
    }
    search_limit(&app, &auth.0).await?;
    Ok(Json(app.store.people(&auth.0.user, &q.q, 50).await?))
}
#[derive(Deserialize)]
struct NewInvite {
    role: ServerRole,
    team: Option<TeamId>,
    group: Option<GroupId>,
    #[serde(default = "one")]
    uses: i32,
    #[serde(default = "week")]
    days: i32,
}
fn one() -> i32 { 1 }
fn week() -> i32 { 7 }
async fn create_invite(State(app): S, Auth(s): Auth, Input(r): Input<NewInvite>) -> Answer<Json<Value>> {
    if s.user.info.role != ServerRole::Admin {
        return Err(fail(ErrorCode::Forbidden, "only administrators of the server can invite people"));
    }
    let by = s.user.info.user.to_string();
    let (token, expires_at) = app.store.create_invite(&by, r.role, r.team, r.group, r.uses, r.days).await?;
    app.store.audit(&by, "invite.created", r.role.as_str(), json!({ "uses": r.uses, "days": r.days })).await?;
    Ok(Json(json!({ "token": token, "expires_at": expires_at })))
}

async fn upload_keys(State(app): S, Auth(s): Auth, Input(k): Input<KeyPackageUpload>) -> Answer<Json<Value>> {
    let d = s.device.ok_or_else(|| fail(ErrorCode::BadRequest, "this session has no device"))?;
    Ok(Json(json!({ "count": app.store.add_key_packages(d, &k).await? })))
}
async fn count_keys(State(app): S, Auth(s): Auth) -> Answer<Json<Value>> {
    let d = s.device.ok_or_else(|| fail(ErrorCode::BadRequest, "this session has no device"))?;
    Ok(Json(json!({ "count": app.store.key_package_count(d).await? })))
}
#[derive(Deserialize)]
struct Claim {
    user: UserAddr,
    /// The channel that the person gets added to.
    channel: Option<ChannelId>,
}
/// Nobody gets keys of a stranger. The answer is empty then, the same as for somebody who does not exist.
async fn claim_keys(State(app): S, auth: Auth, Input(c): Input<Claim>) -> Answer<Json<ClaimedKeys>> {
    if !app.limits.allow(format!("claim {}", auth.0.user.id), 60.0, 300.0) {
        return Err(fail(ErrorCode::RateLimited, "too many requests; please wait a moment"));
    }
    let me = &auth.0.user.info.user;
    Ok(Json(match app.store.local(&c.user) {
        Some(_) => federation::give_keys(&app, &c.user, &me.to_string(), app.store.may_have_keys(&c.user, me, c.channel).await?).await?,
        None => {
            let peer = app.store.peer(c.user.server()).await.map_err(|_| fail(ErrorCode::NotFound, format!("this server is not connected with {}", c.user.server())))?;
            app.fed.keys(&peer, &c.user, me, c.channel).await?
        }
    }))
}

async fn teams(State(app): S, Auth(s): Auth) -> Answer<Json<Vec<TeamInfo>>> {
    Ok(Json(app.store.teams_of(s.user.id).await?))
}
async fn create_team(State(app): S, Auth(s): Auth, Input(r): Input<CreateTeam>) -> Answer<Json<TeamInfo>> {
    Ok(Json(app.store.create_team(&r, Some(&s.user)).await?))
}
/// Role in a team. Administrators of the server look after all teams; what they do is logged.
async fn role_in_team(app: &Shared, s: &Session, t: TeamId) -> Answer<Role> {
    let r = app.store.team_role(t, s.user.id).await?;
    if s.user.info.role == ServerRole::Admin { Ok(Role::Admin) } else { Ok(r.ok_or(StoreError::NotFound)?) }
}
async fn team_members(State(app): S, Auth(s): Auth, Path(t): Path<TeamId>, Query(l): Query<List>) -> Answer<Json<relay_proto::Page<Member>>> {
    role_in_team(&app, &s, t).await?;
    Ok(Json(app.store.team_members(t, &l.q, l.offset, l.limit()).await?))
}
#[derive(Deserialize)]
struct Link {
    group: GroupId,
    role: Option<Role>,
}
async fn groups(State(app): S, Auth(s): Auth, Query(l): Query<List>) -> Answer<Json<relay_proto::Page<GroupInfo>>> {
    if s.user.info.role.is_limited() {
        return Err(fail(ErrorCode::Forbidden, "guests and new members cannot see groups"));
    }
    Ok(Json(app.store.groups(&l.q, l.offset, l.limit()).await?))
}
async fn team_groups(State(app): S, Auth(s): Auth, Path(t): Path<TeamId>) -> Answer<Json<Vec<GroupLink>>> {
    role_in_team(&app, &s, t).await?;
    Ok(Json(app.store.team_groups(t).await?))
}
async fn link_team(State(app): S, Auth(s): Auth, Path(t): Path<TeamId>, Input(l): Input<Link>) -> Done {
    if role_in_team(&app, &s, t).await? != Role::Admin {
        return Err(fail(ErrorCode::Forbidden, "only administrators of the team can change its members"));
    }
    app.store.link_team(t, l.group, l.role, &s.user.info.user).await?;
    app.store.audit(&s.user.info.user.to_string(), "team.group", &t.to_string(), json!({ "group": l.group, "role": l.role })).await?;
    DONE
}
async fn channel_groups(State(app): S, auth: Auth, Path(c): Path<ChannelId>) -> Answer<Json<Vec<GroupLink>>> {
    Ok(Json(app.store.channel_groups(c, &auth.actor()).await?))
}
async fn link_channel(State(app): S, auth: Auth, Path(c): Path<ChannelId>, Input(l): Input<Link>) -> Done {
    app.store.link_channel(c, l.group, l.role, &auth.actor()).await?;
    DONE
}
async fn channel_members(State(app): S, auth: Auth, Path(c): Path<ChannelId>, Query(m): Query<List>) -> Answer<Json<relay_proto::Page<Member>>> {
    let users: Vec<UserAddr> = m.users.split(',').filter_map(|u| u.parse().ok()).take(200).collect();
    Ok(Json(app.store.channel_members(c, &auth.actor(), &m.q, &users, m.offset, m.limit()).await?))
}
#[derive(Deserialize)]
struct TeamChange {
    username: String,
    role: Option<Role>,
}
async fn set_team_member(State(app): S, Auth(s): Auth, Path(t): Path<TeamId>, Input(c): Input<TeamChange>) -> Done {
    let mine = role_in_team(&app, &s, t).await?;
    let leaving = c.role.is_none() && c.username == s.user.info.user.name();
    if mine != Role::Admin && !leaving {
        return Err(fail(ErrorCode::Forbidden, "only administrators of the team can change its members"));
    }
    app.store.set_team_member(t, &c.username, c.role).await?;
    if app.store.team_role(t, s.user.id).await? != Some(Role::Admin) && !leaving {
        app.store.audit(&s.user.info.user.to_string(), "team.member", &t.to_string(), json!({ "user": c.username, "role": c.role })).await?;
    }
    DONE
}

async fn channels(State(app): S, auth: Auth) -> Answer<Json<Vec<ChannelInfo>>> {
    Ok(Json(app.store.my_channels(&auth.0.user.info.user).await?))
}
async fn create_channel(State(app): S, auth: Auth, Input(r): Input<CreateChannel>) -> Answer<Json<ChannelInfo>> {
    let a = auth.actor();
    hold(&app, format!("create {}", a.addr), 1.0, app.cfg.limits.create).await?;
    let more = r.members.iter().filter(|m| **m != a.addr).count();
    if more > 1 && a.role != ServerRole::Admin { hold(&app, format!("add {}", a.addr), more as f64, app.cfg.limits.add).await?; }
    let c = app.store.create_channel(&r, &a).await?;
    if c.invited.iter().any(|i| i.user.server() != app.cfg.server) { federation::ask_all(&app, c.id).await?; }
    futures_util::future::join_all(c.members.iter().map(|m| federation::learn_name(&app, &m.user))).await;
    Ok(Json(app.store.channel_for(c.id, &a).await?))
}
async fn discover(State(app): S, auth: Auth, Query(q): Query<Search>) -> Answer<Json<Vec<ChannelInfo>>> {
    search_limit(&app, &auth.0).await?;
    Ok(Json(app.store.discover(&auth.actor(), &q.q).await?))
}
/// Public channels of connected servers, apart from our own because it can take longer.
async fn discover_elsewhere(State(app): S, auth: Auth, Query(q): Query<Search>) -> Answer<Json<FoundElsewhere>> {
    // Who may only see part of this server gets to see nothing of others.
    if auth.actor().role.is_limited() {
        return Ok(Json(FoundElsewhere::default()));
    }
    if q.q.len() > 200 {
        return Err(fail(ErrorCode::BadRequest, "please enter less"));
    }
    search_limit(&app, &auth.0).await?;
    federation::find(&app, &q.q).await.map(Json)
}
async fn join_channel(State(app): S, auth: Auth, Path(c): Path<ChannelId>, Input(j): Input<JoinChannel>) -> Answer<Json<Value>> {
    let a = auth.actor();
    if j.hub == app.cfg.server {
        app.store.change_member(c, &MemberChange { user: a.addr.clone(), role: Some(Role::Member) }, &a).await?;
    } else if a.role.is_limited() {
        return Err(fail(ErrorCode::NotFound, "not found"));
    } else {
        federation::join_elsewhere(&app, &a, c, &j.hub).await?;
    }
    Ok(Json(Value::Null))
}
async fn channel(State(app): S, auth: Auth, Path(c): Path<ChannelId>) -> Answer<Json<ChannelInfo>> {
    Ok(Json(app.store.channel_for(c, &auth.actor()).await?))
}
async fn update_channel(State(app): S, auth: Auth, Path(c): Path<ChannelId>, Input(u): Input<UpdateChannel>) -> Answer<Json<Value>> {
    dispatch(&app, &auth.actor(), c, What::Update(u)).await.map(Json)
}
async fn delete_channel(State(app): S, auth: Auth, Path(c): Path<ChannelId>) -> Answer<Json<Value>> {
    dispatch(&app, &auth.actor(), c, What::Erase).await.map(Json)
}
async fn change_member(State(app): S, auth: Auth, Path(c): Path<ChannelId>, Input(m): Input<MemberChange>) -> Answer<Json<Value>> {
    dispatch(&app, &auth.actor(), c, What::Member(m)).await.map(Json)
}
#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    after: i64,
    before: Option<i64>,
    #[serde(default = "page")]
    limit: i64,
    #[serde(default)]
    commits: bool,
}
fn page() -> i64 { 100 }
async fn events(State(app): S, auth: Auth, Path(c): Path<ChannelId>, Query(p): Query<Page>) -> Answer<Json<Vec<Event>>> {
    app.store.access(c, &auth.actor()).await?;
    if p.commits {
        return Ok(Json(app.store.commits(c, p.after, p.limit).await?));
    }
    Ok(Json(app.store.events(c, p.after, p.before, p.limit).await?))
}
async fn send(State(app): S, auth: Auth, Path(c): Path<ChannelId>, Input(e): Input<SendEvent>) -> Answer<Json<Value>> {
    let a = auth.actor();
    app.typing.lock().unwrap_or_else(|e| e.into_inner()).remove(&(c, a.addr.clone()));
    dispatch(&app, &a, c, What::Send(e)).await.map(Json)
}
async fn delete_event(State(app): S, auth: Auth, Path((c, e)): Path<(ChannelId, EventId)>, body: axum::body::Bytes) -> Answer<Json<Value>> {
    // The body is optional, and some clients send `null`.
    let proof = if body.is_empty() { None } else { serde_json::from_slice::<Option<DeleteMessage>>(&body).map_err(|_| fail(ErrorCode::BadRequest, "the body is not valid"))?.and_then(|b| b.proof) };
    let what = match proof { Some(proof) => What::Retract { target: e, proof }, None => What::Delete(e) };
    dispatch(&app, &auth.actor(), c, what).await.map(Json)
}
async fn commit(State(app): S, auth: Auth, Path(c): Path<ChannelId>, Input(p): Input<PostCommit>) -> Answer<Json<Value>> {
    dispatch(&app, &auth.actor(), c, What::Commit(p)).await.map(Json)
}
async fn group_info(State(app): S, auth: Auth, Path(c): Path<ChannelId>) -> Answer<Json<Value>> {
    dispatch(&app, &auth.actor(), c, What::GroupInfo).await.map(Json)
}
async fn links(State(app): S, auth: Auth, Path(c): Path<ChannelId>) -> Answer<Json<Vec<EpochLinkPayload>>> {
    app.store.access(c, &auth.actor()).await?;
    Ok(Json(app.store.links(c).await?))
}
#[derive(Deserialize)]
struct Read {
    seq: i64,
}
async fn set_read(State(app): S, auth: Auth, Path(c): Path<ChannelId>, Input(r): Input<Read>) -> Done {
    app.store.set_read(c, &auth.0.user.info.user, r.seq).await?;
    DONE
}
async fn typing(State(app): S, auth: Auth, Path(c): Path<ChannelId>) -> Done {
    let a = auth.actor();
    if app.store.access(c, &a).await?.role_of(&a.addr).is_none() {
        return Err(StoreError::NotFound.into());
    }
    // Apps do not send it then. The server makes sure.
    if !app.store.privacy(auth.0.user.id).await?.typing { return DONE; }
    let new = app.typing.lock().unwrap_or_else(|e| e.into_inner()).insert((c, a.addr.clone()), std::time::Instant::now()).is_none();
    if new {
        let _ = app.changes.send(crate::Change::Typing(c, a.addr));
    }
    DONE
}
async fn search(State(app): S, auth: Auth, Query(q): Query<Search>) -> Answer<Json<Vec<SearchHit>>> {
    if q.q.trim().is_empty() || q.q.len() > 500 {
        return Err(fail(ErrorCode::BadRequest, "please enter what to search for"));
    }
    search_limit(&app, &auth.0).await?;
    Ok(Json(app.store.search(&auth.0.user.info.user, &q.q, q.channel, 100).await?))
}
async fn report(State(app): S, auth: Auth, Input(r): Input<Report>) -> Done {
    if r.evidence.len() + r.events.len() > MAX_EVIDENCE || r.evidence.iter().any(|e| e.content.len() > 64 * 1024) {
        return Err(fail(ErrorCode::BadRequest, "too much for one report"));
    }
    if !app.limits.allow(format!("report {}", auth.0.user.id), 0.5, 10.0) {
        return Err(fail(ErrorCode::RateLimited, "too many reports; please wait a few minutes"));
    }
    let ch = match r.channel { Some(c) => Some(app.store.access(c, &auth.actor()).await?), None if r.accused.is_some() => None, None => return Err(fail(ErrorCode::BadRequest, "what is the report about?")) };
    let mut messages = vec![];
    for e in &r.evidence {
        let Some(ch) = &ch else { return Err(fail(ErrorCode::BadRequest, "the channel of the messages is missing")) };
        messages.push(look_at(&app, ch, e).await?);
    }
    for e in &r.events {
        let Some(ch) = ch.as_ref().filter(|c| !c.level.is_e2ee()) else { return Err(fail(ErrorCode::BadRequest, "encrypted messages need their signature")) };
        let sent = app.store.event(ch.id, *e).await?;
        messages.push(Reported { event: *e, text: serde_json::from_value(sent.payload).map(said).unwrap_or_default(), proven: true });
    }
    app.store.add_report(&auth.0.user.info.user, &r, &messages).await?;
    app.store.audit(&auth.0.user.info.user.to_string(), "report.created", &r.accused.as_ref().map(|a| a.to_string()).unwrap_or_default(), json!({})).await?;
    DONE
}
fn said(c: Content) -> String {
    match c {
        Content::Text { body, .. } | Content::Edit { body, .. } => body,
        _ => String::new(),
    }
}
/// Finds out whether a reported message was really sent like this.
async fn look_at(app: &Shared, ch: &ChannelInfo, e: &Evidence) -> Answer<Reported> {
    let sent = app.store.event(ch.id, e.event).await?;
    let suite = relay_crypto::suite::Suite(app.cfg.profile);
    let content = relay_crypto::message::check_evidence(suite, ch.id, e);
    let owner = app.store.identity_keys(std::slice::from_ref(&sent.sender)).await?;
    // The signature alone shows only that somebody has signed it. It has to be whoever sent it.
    let proven = content.is_ok() && e.certificate.user == sent.sender && owner.first().is_some_and(|(_, k)| *k == e.certificate.identity_key);
    let text = content.ok().or_else(|| serde_json::from_str(&e.content).ok()).map(said).unwrap_or_default();
    Ok(Reported { event: e.event, text: text.chars().take(4000).collect(), proven })
}

async fn webhooks(State(app): S, auth: Auth, Path(c): Path<ChannelId>) -> Answer<Json<Vec<Value>>> {
    Ok(Json(app.store.webhooks(c, &auth.actor()).await?))
}
async fn remove_webhook(State(app): S, auth: Auth, Path((c, hook)): Path<(ChannelId, String)>) -> Done {
    app.store.remove_webhook(c, &hook, &auth.actor()).await?;
    app.store.audit(&auth.0.user.info.user.to_string(), "webhook.removed", &c.to_string(), json!({})).await?;
    DONE
}
#[derive(Deserialize)]
struct NewWebhook {
    name: String,
}
async fn create_webhook(State(app): S, auth: Auth, Path(c): Path<ChannelId>, Input(r): Input<NewWebhook>) -> Answer<Json<Value>> {
    let token = app.store.create_webhook(c, &r.name, &auth.actor()).await?;
    app.store.audit(&auth.0.user.info.user.to_string(), "webhook.created", &c.to_string(), json!({ "name": r.name })).await?;
    Ok(Json(json!({ "path": format!("/hooks/{token}") })))
}
#[derive(Deserialize)]
struct Hook {
    text: String,
}
async fn webhook(State(app): S, from: From_, Path(token): Path<String>, Input(h): Input<Hook>) -> Done {
    from.limit(&app, "hook", 120.0, 60.0)?;
    let (channel, name) = app.store.webhook(&token).await?;
    app.store.post_as_integration(channel, &name, &h.text).await?;
    DONE
}
