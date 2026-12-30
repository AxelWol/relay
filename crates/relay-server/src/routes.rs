use crate::{Shared, auth::{Auth, COOKIE, From_, Input}, blobs, error::{Answer, fail}, federation::{self, dispatch}, sync};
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
use relay_store::{LoginOutcome, StoreError, User};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const MB: usize = 1024 * 1024;

pub fn router(app: Shared) -> Router {
    let big = |m: usize| DefaultBodyLimit::max(m * MB);
    Router::new()
        .route("/.well-known/relay", get(async |State(a): State<Shared>| a.info().await.map(Json)))
        .route("/healthz", get(async |State(a): State<Shared>| -> Answer<&'static str> { a.store.ping().await?; Ok("ok") }))
        .route("/v1/register", post(register))
        .route("/v1/prelogin", post(prelogin))
        .route("/v1/login", post(login))
        .route("/v1/logout", post(logout))
        .route("/v1/me", get(me).patch(update_me))
        .route("/v1/me/credentials", post(set_credential))
        .route("/v1/me/passkeys/{label}", delete(remove_passkey))
        .route("/v1/me/totp", get(new_totp).post(enable_totp).delete(disable_totp))
        .route("/v1/me/org-recovery", put(org_recovery))
        .route("/v1/me/export", get(export))
        .route("/v1/me/erase", post(erase))
        .route("/v1/devices", get(devices).post(add_device))
        .route("/v1/devices/{id}", delete(remove_device))
        .route("/v1/vault", get(vault).put(put_vault).layer(big(4)))
        .route("/v1/users", get(users))
        .route("/v1/invites", post(create_invite))
        .route("/v1/keys", post(upload_keys).layer(big(4)))
        .route("/v1/keys/count", get(count_keys))
        .route("/v1/keys/claim", post(claim_keys))
        .route("/v1/teams", get(teams).post(create_team))
        .route("/v1/teams/{id}/members", get(team_members).put(set_team_member))
        .route("/v1/channels", get(channels).post(create_channel))
        .route("/v1/channels/discover", get(discover))
        .route("/v1/channels/{id}", get(channel).patch(update_channel))
        .route("/v1/channels/{id}/members", put(change_member))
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
        .route("/v1/commands", get(async |State(a): State<Shared>, _: Auth| Json(a.plugins.commands())))
        .route("/v1/reports", post(report))
        .route("/hooks/{token}", post(webhook))
        .route("/fed/v1/push", post(federation::push).layer(big(64)))
        .route("/fed/v1/act", post(federation::act).layer(big(24)))
        .route("/fed/v1/keys", post(federation::keys))
        .route("/fed/v1/profile", post(federation::profile))
        .route("/fed/v1/blob", post(federation::blob))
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
type Done = Answer<StatusCode>;
const DONE: Done = Ok(StatusCode::NO_CONTENT);

fn with_cookie(token: String, cookie: bool, r: SessionResponse) -> Response {
    if !cookie {
        return Json(SessionResponse { token: Some(token), ..r }).into_response();
    }
    let c = format!("{COOKIE}={token}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=2592000");
    ([(header::SET_COOKIE, c)], Json(r)).into_response()
}

async fn register(State(app): S, from: From_, Input(r): Input<RegisterRequest>) -> Answer<Response> {
    from.limit(&app, "register", app.cfg.sign_ups_per_hour / 60.0, (app.cfg.sign_ups_per_hour / 6.0).max(1.0))?;
    let u = app.store.register(&r, app.cfg.open_registration).await?;
    app.store.audit(&u.info.user.to_string(), "account.created", &u.id.to_string(), json!({ "role": u.info.role })).await?;
    let token = app.store.create_session(u.id, Some(r.device.id), &r.device.name).await?;
    Ok(with_cookie(token, r.cookie, SessionResponse { user: u.info, token: None, sealed_account_key: r.credentials[0].sealed_account_key.clone(), sealed_identity: r.sealed_identity, identity_key: r.identity_key }))
}
async fn prelogin(State(app): S, from: From_, Input(r): Input<PreloginRequest>) -> Answer<Json<PreloginResponse>> {
    from.limit(&app, "prelogin", 30.0, 60.0)?;
    Ok(Json(app.store.prelogin(&r.username.to_ascii_lowercase()).await?))
}
async fn login(State(app): S, from: From_, Input(r): Input<LoginRequest>) -> Answer<Response> {
    from.limit(&app, "login", 10.0, 30.0)?;
    match app.store.login(&r).await? {
        LoginOutcome::Ok { user, sealed_account_key, sealed_identity, identity_key } => {
            let token = app.store.create_session(user.id, None, &r.device_name).await?;
            if r.kind == CredentialKind::RecoveryCode {
                app.store.audit(&user.info.user.to_string(), "login.recovery_code", &user.id.to_string(), json!({})).await?;
            }
            Ok(with_cookie(token, r.cookie, SessionResponse { user: user.info, token: None, sealed_account_key, sealed_identity, identity_key }))
        }
        LoginOutcome::Denied => Err(fail(ErrorCode::Unauthorized, "name or password is not correct")),
        LoginOutcome::TotpNeeded => Err(fail(ErrorCode::TotpRequired, "please enter the code from your authenticator app")),
        LoginOutcome::Locked => Err(fail(ErrorCode::RateLimited, "too many failed attempts; please wait before you try again")),
    }
}
async fn logout(State(app): S, Auth(s): Auth) -> Answer<Response> {
    // The device goes too, so that nobody encrypts for it any more.
    match s.device {
        Some(d) => app.store.remove_device(s.user.id, d).await?,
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
    display_name: String,
}
async fn update_me(State(app): S, Auth(s): Auth, Input(u): Input<UpdateMe>) -> Done {
    app.store.set_display_name(&s.user, &u.display_name).await?;
    DONE
}

/// Sensitive changes need the password again, so an unattended screen is not enough.
#[derive(Serialize, Deserialize)]
pub struct Confirm {
    pub kind: CredentialKind,
    pub auth_key: B64,
}
async fn confirm(app: &Shared, u: &User, c: &Confirm) -> Answer<()> {
    if !app.limits.allow(format!("confirm {}", u.id), 3.0, 10.0) {
        return Err(fail(ErrorCode::RateLimited, "too many attempts; please wait a few minutes"));
    }
    if app.store.check_secret(u.id, c.kind, &c.auth_key).await? { Ok(()) } else { Err(fail(ErrorCode::Forbidden, "the password is not correct")) }
}
#[derive(Deserialize)]
struct NewCredential {
    confirm: Confirm,
    credential: CredentialSetup,
}
async fn set_credential(State(app): S, Auth(s): Auth, Input(r): Input<NewCredential>) -> Done {
    confirm(&app, &s.user, &r.confirm).await?;
    app.store.set_credential(&s, &r.credential).await?;
    app.store.audit(&s.user.info.user.to_string(), "credential.changed", &s.user.id.to_string(), json!({ "kind": r.credential.kind })).await?;
    DONE
}
async fn remove_passkey(State(app): S, Auth(s): Auth, Path(label): Path<String>) -> Done {
    app.store.remove_passkey(s.user.id, &label).await?;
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
    app.store.enable_totp(s.user.id, &r.secret.0, &r.code).await?;
    app.store.audit(&s.user.info.user.to_string(), "totp.enabled", &s.user.id.to_string(), json!({})).await?;
    DONE
}
async fn disable_totp(State(app): S, Auth(s): Auth, Input(c): Input<Confirm>) -> Done {
    confirm(&app, &s.user, &c).await?;
    app.store.disable_totp(s.user.id).await?;
    app.store.audit(&s.user.info.user.to_string(), "totp.disabled", &s.user.id.to_string(), json!({})).await?;
    DONE
}
#[derive(Deserialize)]
struct OrgRecovery {
    sealed: B64,
}
async fn org_recovery(State(app): S, Auth(s): Auth, Input(r): Input<OrgRecovery>) -> Done {
    if app.store.setting::<OrgRecoveryInfo>("org_recovery").await?.is_none() {
        return Err(fail(ErrorCode::BadRequest, "this server does not offer recovery by the organisation"));
    }
    if r.sealed.0.len() > 8192 {
        return Err(fail(ErrorCode::BadRequest, "invalid data"));
    }
    app.store.set_org_recovery_blob(s.user.id, Some(&r.sealed)).await?;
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

async fn devices(State(app): S, Auth(s): Auth) -> Answer<Json<Vec<DeviceInfo>>> {
    Ok(Json(app.store.devices(&s).await?))
}
async fn add_device(State(app): S, Auth(s): Auth, Input(d): Input<DeviceSetup>) -> Done {
    app.store.add_device(&s, &d).await?;
    DONE
}
async fn remove_device(State(app): S, Auth(s): Auth, Path(d): Path<DeviceId>) -> Done {
    app.store.remove_device(s.user.id, d).await?;
    DONE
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
    if auth.0.user.info.role == ServerRole::Guest {
        return Err(fail(ErrorCode::Forbidden, "guests cannot search for people"));
    }
    Ok(Json(app.store.users(&q.q, 50).await?.into_iter().filter(|u| !u.info.deactivated).map(|u| u.info).collect()))
}
#[derive(Deserialize)]
struct NewInvite {
    role: ServerRole,
    team: Option<TeamId>,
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
    let (token, expires_at) = app.store.create_invite(&by, r.role, r.team, r.uses, r.days).await?;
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
}
async fn claim_keys(State(app): S, auth: Auth, Input(c): Input<Claim>) -> Answer<Json<ClaimedKeys>> {
    if !app.limits.allow(format!("claim {}", auth.0.user.id), 60.0, 300.0) {
        return Err(fail(ErrorCode::RateLimited, "too many requests; please wait a moment"));
    }
    Ok(Json(match app.store.local(&c.user) {
        Some(name) => app.store.claim_keys(name).await?,
        None => {
            let peer = app.store.peer(c.user.server()).await.map_err(|_| fail(ErrorCode::NotFound, format!("this server is not connected with {}", c.user.server())))?;
            app.fed.keys(&peer, &c.user).await?
        }
    }))
}

async fn teams(State(app): S, Auth(s): Auth) -> Answer<Json<Vec<TeamInfo>>> {
    Ok(Json(app.store.teams_of(s.user.id).await?))
}
async fn create_team(State(app): S, Auth(s): Auth, Input(r): Input<CreateTeam>) -> Answer<Json<TeamInfo>> {
    Ok(Json(app.store.create_team(&r, Some(&s.user)).await?))
}
async fn team_members(State(app): S, Auth(s): Auth, Path(t): Path<TeamId>) -> Answer<Json<Vec<Member>>> {
    app.store.team_role(t, s.user.id).await?.ok_or(StoreError::NotFound)?;
    Ok(Json(app.store.team_members(t).await?))
}
#[derive(Deserialize)]
struct TeamChange {
    username: String,
    role: Option<Role>,
}
async fn set_team_member(State(app): S, Auth(s): Auth, Path(t): Path<TeamId>, Input(c): Input<TeamChange>) -> Done {
    let mine = app.store.team_role(t, s.user.id).await?.ok_or(StoreError::NotFound)?;
    let leaving = c.role.is_none() && c.username == s.user.info.user.name();
    if mine != Role::Admin && !leaving {
        return Err(fail(ErrorCode::Forbidden, "only administrators of the team can change its members"));
    }
    if mine == Role::Admin && c.username == s.user.info.user.name() && c.role != Some(Role::Admin)
        && app.store.team_members(t).await?.iter().filter(|m| m.role == Role::Admin).count() == 1 {
        return Err(fail(ErrorCode::Conflict, "make somebody else an administrator of this team first"));
    }
    app.store.set_team_member(t, &c.username, c.role).await?;
    DONE
}

async fn channels(State(app): S, auth: Auth) -> Answer<Json<Vec<ChannelInfo>>> {
    Ok(Json(app.store.my_channels(&auth.0.user.info.user).await?))
}
async fn create_channel(State(app): S, auth: Auth, Input(r): Input<CreateChannel>) -> Answer<Json<ChannelInfo>> {
    Ok(Json(app.store.create_channel(&r, &auth.actor()).await?))
}
async fn discover(State(app): S, auth: Auth, Query(q): Query<Search>) -> Answer<Json<Vec<ChannelInfo>>> {
    Ok(Json(app.store.discover(&auth.actor(), &q.q).await?))
}
async fn channel(State(app): S, auth: Auth, Path(c): Path<ChannelId>) -> Answer<Json<ChannelInfo>> {
    Ok(Json(app.store.channel_for(c, &auth.actor()).await?))
}
async fn update_channel(State(app): S, auth: Auth, Path(c): Path<ChannelId>, Input(u): Input<UpdateChannel>) -> Answer<Json<Value>> {
    dispatch(&app, &auth.actor(), c, What::Update(u)).await.map(Json)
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
    app.store.channel_for(c, &auth.actor()).await?;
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
async fn delete_event(State(app): S, auth: Auth, Path((c, e)): Path<(ChannelId, EventId)>) -> Answer<Json<Value>> {
    dispatch(&app, &auth.actor(), c, What::Delete(e)).await.map(Json)
}
async fn commit(State(app): S, auth: Auth, Path(c): Path<ChannelId>, Input(p): Input<PostCommit>) -> Answer<Json<Value>> {
    dispatch(&app, &auth.actor(), c, What::Commit(p)).await.map(Json)
}
async fn group_info(State(app): S, auth: Auth, Path(c): Path<ChannelId>) -> Answer<Json<Value>> {
    dispatch(&app, &auth.actor(), c, What::GroupInfo).await.map(Json)
}
async fn links(State(app): S, auth: Auth, Path(c): Path<ChannelId>) -> Answer<Json<Vec<EpochLinkPayload>>> {
    app.store.channel_for(c, &auth.actor()).await?;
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
    if app.store.channel_for(c, &a).await?.role_of(&a.addr).is_none() {
        return Err(StoreError::NotFound.into());
    }
    let new = app.typing.lock().unwrap_or_else(|e| e.into_inner()).insert((c, a.addr), std::time::Instant::now()).is_none();
    if new {
        let _ = app.changes.send(crate::Change { channel: c, access: false });
    }
    DONE
}
async fn search(State(app): S, auth: Auth, Query(q): Query<Search>) -> Answer<Json<Vec<SearchHit>>> {
    if q.q.trim().is_empty() || q.q.len() > 500 {
        return Err(fail(ErrorCode::BadRequest, "please enter what to search for"));
    }
    Ok(Json(app.store.search(&auth.0.user.info.user, &q.q, q.channel, 100).await?))
}
async fn report(State(app): S, auth: Auth, Input(r): Input<Report>) -> Done {
    app.store.channel_for(r.channel, &auth.actor()).await?;
    app.store.add_report(&auth.0.user.info.user, &r).await?;
    DONE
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
