//! Tells clients that something changed.
//!
//! A client asks "is anything different from what I know?" and the server answers as soon as it
//! is, or after 25 seconds. No connection state is kept: any server process can answer, lost
//! connections need no repair, and proxies need no special settings.

use crate::{Change, Shared, auth::Auth, error::{Answer, fail}};
use axum::{Json, extract::{Query, State}};
use relay_proto::*;
use relay_store::{FEW_KEYS, Session, StoreError};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, time::Duration};
use tokio::{sync::broadcast::error::RecvError, time::Instant};

const TYPING: Duration = Duration::from_secs(6);

#[derive(Deserialize)]
pub struct Params {
    since: Option<String>,
    #[serde(default = "default_wait")]
    wait: u64,
    /// Channels, separated by commas, whose news are no reason to answer. For apps that somebody
    /// wakes up all the time with things nobody sees; they ask without it now and then.
    #[serde(default)]
    slow: String,
    /// False while nobody looks at the app. It hears nothing about who is typing then.
    #[serde(default = "yes")]
    open: bool,
}
fn yes() -> bool {
    true
}
fn default_wait() -> u64 {
    25
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Fails once the session is over: waiting takes long, and whoever was signed out meanwhile gets nothing more.
async fn state(app: &Shared, s: &Session, slow: &HashSet<ChannelId>, open: bool) -> Answer<SyncResponse> {
    let me = &s.user.info.user;
    let (now, notify, preferences, privacy) = app.store.active(s).await.map_err(|e| match e {
        StoreError::NotFound => fail(ErrorCode::Unauthorized, "please sign in"),
        e => e.into(),
    })?;
    let (now, server) = (now.info, app.info());
    let channels = app.store.states(me).await?;
    let mine: HashSet<ChannelId> = channels.iter().map(|c| c.id).collect();
    let (requests, blocked, notes) = (app.store.requests(s.user.id).await?, app.store.blocked(s.user.id).await?, app.store.notes(s.user.id).await?);
    let needs_keys = match s.device { Some(d) => app.store.key_package_count(d).await? < FEW_KEYS, None => false };
    let quiet = |u: &UserAddr| blocked.iter().any(|b| b == u.server() || *b == u.to_string());
    let mut typing: Vec<Typing> = if !open { vec![] } else {
        let mut t = app.typing.lock().unwrap_or_else(|e| e.into_inner());
        t.retain(|_, at| at.elapsed() < TYPING);
        t.keys().filter(|(c, u)| u != me && mine.contains(c) && !quiet(u)).map(|(c, u)| Typing { channel: *c, user: u.clone() }).collect()
    };
    typing.sort_by(|a, b| (a.channel, &a.user).cmp(&(b.channel, &b.user)));
    let seen: Vec<ChannelState> = channels.iter().map(|c| if slow.contains(&c.id) { ChannelState { last_seq: 0, message_seq: 0, ..c.clone() } } else { c.clone() }).collect();
    let digest = Sha256::digest(serde_json::to_vec(&(&now, &server, &seen, &typing, &notify, preferences, &app.store.restored, &privacy, &requests, &blocked, &notes, needs_keys)).unwrap_or_default());
    let cursor = hex(&digest[..12]);
    Ok(SyncResponse { cursor, me: now, server, channels, typing, notify, preferences, restored: app.store.restored.clone(), privacy, requests, blocked, notes, needs_keys })
}

pub async fn sync(State(app): State<Shared>, auth: Auth, Query(q): Query<Params>) -> Answer<Json<SyncResponse>> {
    let slow: HashSet<ChannelId> = q.slow.split(',').take(50).filter_map(|c| c.parse().ok()).collect();
    let (me, session) = (&auth.0.user.info.user, hex(&auth.0.token_hash));
    let mut changes = app.changes.subscribe();
    let mut stopping = app.stopping.subscribe();
    let end = Instant::now() + Duration::from_secs(q.wait.min(30));
    loop {
        let s = state(&app, &auth.0, &slow, q.open).await?;
        if q.since.as_ref() != Some(&s.cursor) || Instant::now() >= end || *stopping.borrow() {
            return Ok(Json(s));
        }
        let mine: HashSet<ChannelId> = s.channels.iter().map(|c| c.id).collect();
        let loud: HashSet<ChannelId> = mine.difference(&slow).copied().collect();
        // While somebody is typing, look again when the note expires.
        let until = if s.typing.is_empty() { end } else { end.min(Instant::now() + TYPING) };
        loop {
            tokio::select! {
                c = changes.recv() => match c {
                    Ok(Change::SignedOut(s)) if s == session => break,
                    Ok(Change::Typing(c, _)) if !q.open || !mine.contains(&c) => continue,
                    Ok(c @ Change::News(_)) if !c.concerns(me, &loud) => continue,
                    Ok(c) if !c.concerns(me, &mine) => continue,
                    Ok(_) | Err(RecvError::Lagged(_)) => break,
                    Err(RecvError::Closed) => return Ok(Json(s)),
                },
                _ = tokio::time::sleep_until(until) => break,
                _ = stopping.changed() => break,
            }
        }
    }
}
