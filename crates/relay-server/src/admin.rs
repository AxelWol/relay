//! What administrators do in the clients. Everything here is written to the audit log, and nothing
//! here gives access to messages.

use crate::{App, Shared, auth::{Auth, Input}, error::{Answer, fail}, routes::{Confirm, DONE, Done, confirm}};
use axum::{Json, Router, extract::{DefaultBodyLimit, Path, Query, State}, routing::{delete, get, patch, post, put}};
use relay_proto::*;
use relay_store::{AuditEntry, ReportRow, ChannelRow, Effective, Letter, ManageChannel, TeamRow, User};
use serde::Deserialize;
use serde_json::{Value, json};

type S = State<Shared>;

pub fn router() -> Router<Shared> {
    Router::new()
        .route("/v1/admin/overview", get(overview))
        .route("/v1/admin/settings", get(settings).put(change_settings))
        .route("/v1/admin/accounts", get(accounts).post(act))
        .route("/v1/admin/groups", post(create_group))
        .route("/v1/admin/groups/{id}", patch(update_group).delete(delete_group))
        .route("/v1/admin/teams", get(teams))
        .route("/v1/admin/teams/{id}", patch(update_team).delete(delete_team))
        .route("/v1/admin/channels", get(channels))
        .route("/v1/admin/channels/{id}", patch(manage_channel))
        .route("/v1/admin/channels/{id}/delete", post(delete_channel))
        .route("/v1/admin/audit", get(audit))
        .route("/v1/admin/reports", get(reports))
        .route("/v1/admin/reports/{id}", delete(resolve_report))
        .route("/v1/admin/logo", put(set_logo).layer(DefaultBodyLimit::max(1024 * 1024)))
        .route("/v1/admin/mail-test", post(mail_test))
}

impl App {
    /// The settings that apply now, with every gap filled from the environment or the defaults.
    pub fn effective(&self) -> ServerSettings {
        self.store.settings().with(&self.cfg)
    }
    /// What the organisation calls this server.
    pub fn name(&self) -> String {
        self.effective().display_name.unwrap_or_default()
    }
    pub fn max_upload(&self) -> u64 {
        self.store.settings().max_upload_mb.map_or(self.cfg.max_upload, |m| m as u64 * 1024 * 1024)
    }
    pub fn registration(&self) -> Registration {
        self.store.settings().registration.unwrap_or(self.cfg.registration)
    }
    pub fn email_notices(&self) -> bool {
        self.mail.is_some() && self.store.settings().email_notices.unwrap_or(true)
    }
    pub fn email_reset(&self) -> bool {
        self.mail.is_some() && self.store.settings().email_reset.unwrap_or(true)
    }
}

/// A signed-in administrator of the server.
pub struct Admin(pub User);
impl axum::extract::FromRequestParts<Shared> for Admin {
    type Rejection = crate::error::Failure;
    async fn from_request_parts(p: &mut axum::http::request::Parts, app: &Shared) -> Answer<Self> {
        let Auth(s) = Auth::from_request_parts(p, app).await?;
        if s.user.info.role == ServerRole::Admin { Ok(Self(s.user)) } else { Err(fail(ErrorCode::Forbidden, "only administrators of the server can do this")) }
    }
}
impl Admin {
    pub async fn log(&self, app: &App, action: &str, target: impl ToString, detail: Value) -> Answer<()> {
        Ok(app.store.audit(&self.0.info.user.to_string(), action, &target.to_string(), detail).await?)
    }
}

#[derive(Deserialize)]
pub struct List {
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub offset: i64,
    #[serde(default = "fifty")]
    pub limit: i64,
    /// Addresses separated by commas, to look up certain people.
    #[serde(default)]
    pub users: String,
}
fn fifty() -> i64 { 50 }
impl List {
    pub fn limit(&self) -> i64 {
        self.limit.clamp(1, 200)
    }
}

async fn overview(State(app): S, _: Admin) -> Answer<Json<Value>> {
    let newcomers = app.store.accounts(&Filter { role: Some(ServerRole::Newcomer), blocked: Some(false), limit: Some(1), ..Default::default() }).await?.total;
    Ok(Json(json!({
        "version": env!("CARGO_PKG_VERSION"), "reports": app.store.open_reports().await?.len(), "stats": app.store.stats().await?, "newcomers": newcomers, "crypto_profile": app.cfg.profile,
        "mail": app.cfg.mail.as_ref().map(|m| &m.from), "last_backup": app.store.setting::<Value>("last_backup").await?, "org_recovery": app.store.setting::<Value>("org_recovery").await?.is_some(),
    })))
}
async fn reports(State(app): S, _: Admin) -> Answer<Json<Vec<ReportRow>>> {
    Ok(Json(app.store.open_reports().await?))
}
/// Done with it. What it quotes is deleted.
async fn resolve_report(State(app): S, a: Admin, Path(id): Path<uuid::Uuid>) -> Done {
    app.store.resolve_report(id).await?;
    a.log(&app, "report.resolved", id, json!({})).await?;
    DONE
}
async fn settings(State(app): S, _: Admin) -> Json<Value> {
    Json(json!({ "settings": *app.store.settings(), "effective": app.effective() }))
}
async fn change_settings(State(app): S, a: Admin, Input(n): Input<ServerSettings>) -> Answer<Json<Value>> {
    let old = serde_json::to_value(&*app.store.settings()).map_err(crate::error::internal)?;
    app.store.change_settings(&n).await?;
    let new = serde_json::to_value(&n).map_err(crate::error::internal)?;
    let changed: serde_json::Map<String, Value> = new.as_object().into_iter().flatten().filter(|(k, v)| old.get(k) != Some(v)).map(|(k, v)| (k.clone(), v.clone())).collect();
    a.log(&app, "settings.changed", "server", Value::Object(changed)).await?;
    Ok(Json(json!({ "settings": n, "effective": app.effective() })))
}

#[derive(Deserialize)]
struct NewLogo {
    /// Nothing takes the logo away.
    data: Option<B64>,
}
async fn set_logo(State(app): S, a: Admin, Input(n): Input<NewLogo>) -> Answer<Json<Value>> {
    app.store.set_logo(n.data.map(|d| d.0)).await?;
    let logo = app.store.logo().map(|l| l.hash.clone());
    a.log(&app, "settings.changed", "server", json!({ "logo": logo })).await?;
    Ok(Json(json!({ "logo": logo })))
}

async fn accounts(State(app): S, _: Admin, Query(f): Query<Filter>) -> Answer<Json<Page<AccountInfo>>> {
    Ok(Json(app.store.accounts(&f).await?))
}
#[derive(Deserialize)]
struct Act {
    whom: Whom,
    action: AccountAction,
    confirm: Option<Confirm>,
}
async fn act(State(app): S, a: Admin, Input(r): Input<Act>) -> Answer<Json<Value>> {
    // Somebody at an unattended screen must not be able to stay in charge.
    if r.action == (AccountAction::Role { role: ServerRole::Admin }) {
        confirm(&app, &a.0, &r.confirm.ok_or_else(|| fail(ErrorCode::BadRequest, "please confirm with your password"))?).await?;
    }
    let n = app.store.act_on_accounts(&r.whom, &r.action, &a.0.info.user).await?;
    let target = match &r.whom {
        Whom::Users(u) if u.len() <= 20 => u.iter().map(|u| u.to_string()).collect::<Vec<_>>().join(" "),
        _ => format!("{n} accounts"),
    };
    a.log(&app, "accounts.changed", target, json!({ "action": r.action, "count": n })).await?;
    Ok(Json(json!({ "changed": n })))
}

#[derive(Deserialize)]
struct NewGroup {
    name: String,
    #[serde(default)]
    description: String,
}
async fn create_group(State(app): S, a: Admin, Input(g): Input<NewGroup>) -> Answer<Json<GroupInfo>> {
    let g = app.store.create_group(&g.name, &g.description).await?;
    a.log(&app, "group.created", &g.name, json!({})).await?;
    Ok(Json(g))
}
async fn update_group(State(app): S, a: Admin, Path(id): Path<GroupId>, Input(g): Input<NewGroup>) -> Done {
    app.store.update_group(id, &g.name, &g.description).await?;
    a.log(&app, "group.changed", &g.name, json!({ "id": id })).await?;
    DONE
}
async fn delete_group(State(app): S, a: Admin, Path(id): Path<GroupId>) -> Done {
    let g = app.store.group(id).await?;
    app.store.delete_group(id, &a.0.info.user).await?;
    a.log(&app, "group.deleted", &g.name, json!({ "members": g.members })).await?;
    DONE
}

async fn teams(State(app): S, _: Admin, Query(l): Query<List>) -> Answer<Json<Page<TeamRow>>> {
    Ok(Json(app.store.all_teams(&l.q, l.offset, l.limit()).await?))
}
async fn update_team(State(app): S, a: Admin, Path(id): Path<TeamId>, Input(t): Input<CreateTeam>) -> Done {
    app.store.update_team(id, &t).await?;
    a.log(&app, "team.changed", id, json!({ "name": t.name })).await?;
    DONE
}
async fn delete_team(State(app): S, a: Admin, Path(id): Path<TeamId>) -> Done {
    app.store.delete_team(id).await?;
    a.log(&app, "team.deleted", id, json!({})).await?;
    DONE
}

async fn channels(State(app): S, _: Admin, Query(l): Query<List>) -> Answer<Json<Page<ChannelRow>>> {
    Ok(Json(app.store.all_channels(&l.q, l.offset, l.limit()).await?))
}
async fn manage_channel(State(app): S, a: Admin, Path(id): Path<ChannelId>, Input(m): Input<ManageChannel>) -> Done {
    app.store.manage_channel(id, &m, &a.0.info.user).await?;
    a.log(&app, "channel.managed", id, json!({ "archived": m.archived, "newcomers": m.newcomers, "admin": m.admin })).await?;
    DONE
}
#[derive(Deserialize)]
struct Sure {
    confirm: Confirm,
}
async fn delete_channel(State(app): S, a: Admin, Path(id): Path<ChannelId>, Input(r): Input<Sure>) -> Done {
    confirm(&app, &a.0, &r.confirm).await?;
    let name = app.store.channel(id).await?.name;
    app.store.delete_channel(id).await?;
    a.log(&app, "channel.deleted", id, json!({ "name": name })).await?;
    let app = app.clone();
    tokio::spawn(async move { crate::jobs::clean(&app).await });
    DONE
}

#[derive(Deserialize)]
struct Before {
    before: Option<i64>,
}
async fn audit(State(app): S, _: Admin, Query(b): Query<Before>) -> Answer<Json<Vec<AuditEntry>>> {
    Ok(Json(app.store.audit_log(b.before, 50).await?))
}

#[derive(Deserialize)]
struct Test {
    address: String,
    #[serde(default)]
    language: String,
}
async fn mail_test(State(app): S, a: Admin, Input(t): Input<Test>) -> Done {
    let mail = app.mail.as_ref().ok_or_else(|| fail(ErrorCode::BadRequest, "no mail server is set up"))?;
    if !app.limits.allow(format!("mail-test {}", a.0.id), 2.0, 5.0) {
        return Err(fail(ErrorCode::RateLimited, "too many attempts; please wait a moment"));
    }
    // Administrators need the real reason to repair it. It contains no password.
    mail.test(&app.name(), &Letter { address: t.address, language: t.language, name: a.0.info.display_name.clone() }).await.map_err(|e| fail(ErrorCode::BadRequest, format!("not sent: {e}")))?;
    DONE
}
