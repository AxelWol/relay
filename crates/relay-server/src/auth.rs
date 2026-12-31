use crate::{Shared, error::{Answer, Failure, fail}, limit::network};
use axum::{extract::{ConnectInfo, FromRequest, FromRequestParts, Request}, http::{HeaderMap, header, request::Parts}};
use relay_proto::ErrorCode;
use relay_store::{Actor, Session, StoreError};
use serde::de::DeserializeOwned;
use std::{net::SocketAddr, time::Duration};

/// How long the server holds back somebody who is too fast, before it refuses.
const PATIENCE: Duration = Duration::from_secs(10);

/// The `__Host-` prefix makes browsers insist on HTTPS and on this exact host.
pub const COOKIE: &str = "__Host-relay";
/// Browsers do not let other sites set this header, which rules out forged requests.
pub const CLIENT_HEADER: &str = "x-relay-client";

/// A signed-in person.
pub struct Auth(pub Session);
impl Auth {
    pub fn actor(&self) -> Actor {
        Actor { addr: self.0.user.info.user.clone(), role: self.0.user.info.role, device: self.0.device }
    }
}

fn token(h: &HeaderMap) -> Option<String> {
    if let Some(v) = h.get(header::AUTHORIZATION) {
        return v.to_str().ok()?.strip_prefix("Bearer ").map(str::to_owned);
    }
    h.get(CLIENT_HEADER)?;
    h.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';'))
        .find_map(|c| c.trim().strip_prefix(COOKIE)?.strip_prefix('=').map(str::to_owned))
}

impl FromRequestParts<Shared> for Auth {
    type Rejection = Failure;
    async fn from_request_parts(p: &mut Parts, app: &Shared) -> Answer<Self> {
        let denied = || fail(ErrorCode::Unauthorized, "please sign in");
        let s = app.store.session(&token(&p.headers).ok_or_else(denied)?).await.map_err(|e| match e {
            StoreError::NotFound => denied(),
            e => e.into(),
        })?;
        // Every device on its own: a new one that fetches the whole history must not block the others.
        let who = format!("device {} {:?}", s.user.id, s.device);
        match app.limits.wait(who, app.cfg.requests_per_minute, app.cfg.requests_per_minute / 4.0, PATIENCE) {
            Some(d) if d.is_zero() => {}
            Some(d) => tokio::time::sleep(d).await,
            None => return Err(fail(ErrorCode::RateLimited, "too many requests; please wait a moment")),
        }
        Ok(Self(s))
    }
}

/// Network address of the caller, for rate limits only.
pub struct From_(pub String);
impl FromRequestParts<Shared> for From_ {
    type Rejection = Failure;
    async fn from_request_parts(p: &mut Parts, app: &Shared) -> Answer<Self> {
        let direct = p.extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip());
        // Only the last entry was written by our own proxy; the ones before it can be forged.
        let forwarded = || p.headers.get_all("x-forwarded-for").iter().next_back()?.to_str().ok()?.rsplit(',').next()?.trim().parse().ok();
        let ip = if app.cfg.trust_proxy { forwarded().or(direct) } else { direct };
        Ok(Self(ip.map(network).unwrap_or_else(|| "unknown".into())))
    }
}
impl From_ {
    pub fn limit(&self, app: &Shared, what: &str, per_minute: f64, burst: f64) -> Answer<()> {
        if app.limits.allow(format!("{what} {}", self.0), per_minute, burst) { Ok(()) } else { Err(fail(ErrorCode::RateLimited, "too many attempts; please wait a few minutes")) }
    }
}

/// JSON body whose errors look like all other errors.
pub struct Input<T>(pub T);
impl<T: DeserializeOwned> FromRequest<Shared> for Input<T> {
    type Rejection = Failure;
    async fn from_request(r: Request, app: &Shared) -> Answer<Self> {
        match axum::Json::<T>::from_request(r, app).await {
            Ok(axum::Json(v)) => Ok(Self(v)),
            Err(e) if e.status() == 413 => Err(fail(ErrorCode::TooLarge, "the request is too large")),
            Err(e) => Err(fail(ErrorCode::BadRequest, e.body_text())),
        }
    }
}
