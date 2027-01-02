use crate::{Shared, error::{Answer, Failure, fail}, limit::{network, wide_network}, sync::hex};
use axum::{extract::{ConnectInfo, FromRequest, FromRequestParts, Request}, http::{HeaderMap, header, request::Parts}};
use relay_proto::ErrorCode;
use relay_store::{Actor, Rate, Session, StoreError};
use sha2::{Digest, Sha256};
use serde::de::DeserializeOwned;
use std::{net::SocketAddr, time::Duration};

/// How long the server holds back somebody who is too fast, before it refuses.
const PATIENCE: Duration = Duration::from_secs(10);
/// Tokens that do not exist, for one network.
const WRONG_TOKENS: Rate = Rate { burst: 120.0, per_minute: 60.0 };

/// Holds somebody back who is too fast, or refuses if they go on. `n`: how often this counts.
pub async fn hold(app: &Shared, key: String, n: f64, r: Rate) -> Answer<()> {
    match app.limits.take(key, n, r.per_minute, r.burst, PATIENCE) {
        Some(d) if d.is_zero() => Ok(()),
        Some(d) => { tokio::time::sleep(d).await; Ok(()) }
        None => Err(fail(ErrorCode::RateLimited, "that was a lot at once; please wait a while")),
    }
}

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
        let token = token(&p.headers).ok_or_else(denied)?;
        let all = Rate { burst: app.cfg.requests_per_minute / 4.0, per_minute: app.cfg.requests_per_minute };
        // Limits come before the database, or questions alone could keep it busy. A token that was
        // right before is not held up by wrong ones from the same network.
        let key = format!("token {}", hex(&Sha256::digest(token.as_bytes())));
        let known = app.limits.knows(&key);
        let from = From_::from_request_parts(p, app).await?;
        if known { hold(app, key.clone(), 1.0, all).await?; } else if app.limits.spent(&format!("wrong token {}", from.0), WRONG_TOKENS.per_minute) {
            return Err(fail(ErrorCode::RateLimited, "too many attempts; please wait a few minutes"));
        }
        let s = app.store.session(&token).await.map_err(|e| match e {
            StoreError::NotFound => {
                app.limits.allow(format!("wrong token {}", from.0), WRONG_TOKENS.per_minute, WRONG_TOKENS.burst);
                denied()
            }
            e => e.into(),
        })?;
        if !known { app.limits.allow(key, all.per_minute, all.burst); }
        // All devices of a person together.
        hold(app, format!("person {}", s.user.id), 1.0, all).await?;
        Ok(Self(s))
    }
}

/// Network address of the caller, for rate limits only.
pub struct From_(pub String, Option<String>);
impl FromRequestParts<Shared> for From_ {
    type Rejection = Failure;
    async fn from_request_parts(p: &mut Parts, app: &Shared) -> Answer<Self> {
        let direct = p.extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip());
        // Only the last entry was written by our own proxy; the ones before it can be forged.
        let forwarded = || p.headers.get_all("x-forwarded-for").iter().next_back()?.to_str().ok()?.rsplit(',').next()?.trim().parse().ok();
        let ip = if app.cfg.trust_proxy { forwarded().or(direct) } else { direct };
        Ok(Self(ip.map(network).unwrap_or_else(|| "unknown".into()), ip.and_then(wide_network)))
    }
}
impl From_ {
    pub fn limit(&self, app: &Shared, what: &str, per_minute: f64, burst: f64) -> Answer<()> {
        let wide = self.1.as_ref().is_none_or(|w| app.limits.allow(format!("{what} {w}/48"), per_minute * 10.0, burst * 10.0));
        if wide && app.limits.allow(format!("{what} {}", self.0), per_minute, burst) { Ok(()) } else { Err(fail(ErrorCode::RateLimited, "too many attempts; please wait a few minutes")) }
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
