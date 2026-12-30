//! Connection to other Relay servers.

use crate::{App, Shared, blobs, error::{Answer, fail}, jobs};
use axum::{Json, body::Bytes, extract::State, http::{HeaderMap, Uri}, response::Response};
use relay_federation::{Act, AskBlob, AskUser, FedError, HEADER_NONCE, HEADER_ORIGIN, HEADER_SIGNATURE, HEADER_TIME, Signed, What};
use relay_proto::*;
use relay_store::{Actor, Peer, Push, PushAnswer};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{collections::HashMap, time::{Duration, Instant}};

/// Checks the signature and returns the sending server with the decoded body.
async fn from_peer<T: DeserializeOwned>(app: &App, h: &HeaderMap, uri: &Uri, body: &Bytes) -> Answer<(Peer, T)> {
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).map(str::to_owned).ok_or(FedError::Signature);
    let s = Signed { origin: get(HEADER_ORIGIN)?, time: get(HEADER_TIME)?.parse().map_err(|_| FedError::Signature)?, nonce: get(HEADER_NONCE)?, signature: get(HEADER_SIGNATURE)? };
    let peer = app.store.peer(&s.origin).await.map_err(|_| FedError::Signature)?;
    app.guard.check(&s, &peer.public_key, &app.cfg.server, uri.path(), body)?;
    if !app.limits.allow(format!("peer {}", peer.server), 6000.0, 1000.0) {
        return Err(fail(ErrorCode::RateLimited, "too many requests"));
    }
    Ok((peer, serde_json::from_slice(body).map_err(|e| fail(ErrorCode::BadRequest, e.to_string()))?))
}

pub async fn push(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Json<PushAnswer>> {
    let (peer, p) = from_peer::<Push>(&app, &h, &uri, &body).await?;
    let a = app.store.mirror(&peer.server, &p).await?;
    if p.events.iter().any(|e| e.kind == EventKind::Deleted) {
        let app = app.clone();
        tokio::spawn(async move { jobs::clean(&app).await });
    }
    Ok(Json(a))
}

pub async fn act(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Json<Value>> {
    let (peer, a) = from_peer::<Act>(&app, &h, &uri, &body).await?;
    if a.user.server() != peer.server {
        return Err(fail(ErrorCode::Forbidden, "a server can only speak for its own people"));
    }
    let ch = app.store.channel(a.channel).await?;
    let Some(m) = ch.members.iter().find(|m| m.user == a.user) else { return Err(fail(ErrorCode::NotFound, "not found")) };
    if ch.hub != app.cfg.server || !ch.federated {
        return Err(fail(ErrorCode::NotFound, "not found"));
    }
    let role = if m.guest { ServerRole::Guest } else if m.bot { ServerRole::Bot } else { ServerRole::Member };
    perform(&app, &Actor { addr: a.user, role, device: a.device }, a.channel, a.what).await.map(Json)
}

pub async fn keys(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Json<ClaimedKeys>> {
    let (_, q) = from_peer::<AskUser>(&app, &h, &uri, &body).await?;
    let name = app.store.local(&q.user).ok_or_else(|| fail(ErrorCode::NotFound, "not found"))?;
    Ok(Json(app.store.claim_keys(name).await?))
}
pub async fn profile(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Json<UserInfo>> {
    let (_, q) = from_peer::<AskUser>(&app, &h, &uri, &body).await?;
    let name = app.store.local(&q.user).ok_or_else(|| fail(ErrorCode::NotFound, "not found"))?;
    Ok(Json(app.store.user(name).await?.info))
}
pub async fn blob(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Response> {
    let (peer, q) = from_peer::<AskBlob>(&app, &h, &uri, &body).await?;
    let b = app.store.blob(q.blob).await?;
    if !app.store.server_in_channel(b.channel, &peer.server).await? {
        return Err(fail(ErrorCode::NotFound, "not found"));
    }
    blobs::serve(&app, q.blob, q.range.as_deref()).await
}

/// Carries out something in a channel: here, or at the server that manages it.
pub async fn dispatch(app: &Shared, a: &Actor, channel: ChannelId, what: What) -> Answer<Value> {
    let hub = app.store.channel(channel).await?.hub;
    if hub == app.cfg.server {
        return perform(app, a, channel, what).await;
    }
    // Same answer as for a channel that does not exist.
    app.store.channel_for(channel, a).await?;
    let peer = app.store.peer(&hub).await?;
    let files = match &what {
        What::Send(SendEvent::Encrypted { id, blobs, .. }) => Some((*id, blobs.clone())),
        What::Send(SendEvent::Message { id, content: Content::Text { attachments, .. } }) => Some((*id, attachments.iter().map(|a| a.blob).collect())),
        _ => None,
    };
    let v = app.fed.act(&peer, &Act { user: a.addr.clone(), device: a.device, channel, what }).await?;
    if let Some((id, blobs)) = files {
        app.store.attach_blobs(channel, id, a, &blobs).await?;
    }
    Ok(v)
}

async fn perform(app: &Shared, a: &Actor, channel: ChannelId, what: What) -> Answer<Value> {
    let value = |v: Result<Value, serde_json::Error>| v.map_err(crate::error::internal);
    match what {
        What::Send(ev) => {
            let e = app.store.send(channel, &ev, a).await?;
            if let SendEvent::Message { content, .. } = &ev {
                app.plugins.notify(app, channel, &a.addr, content);
            }
            value(serde_json::to_value(e))
        }
        What::Commit(c) => {
            let epoch = app.store.commit(channel, &c, a).await?;
            for m in c.members.iter().filter(|m| m.role.is_some()) {
                learn_name(app, channel, &m.user).await;
            }
            Ok(json!({ "epoch": epoch }))
        }
        What::Member(m) => {
            let ch = app.store.change_member(channel, &m, a).await?;
            learn_name(app, channel, &m.user).await;
            value(serde_json::to_value(ch))
        }
        What::Update(u) => value(serde_json::to_value(app.store.update_channel(channel, &u, a).await?)),
        What::Delete(id) => {
            let e = app.store.delete_event(channel, id, a).await?;
            let app = app.clone();
            tokio::spawn(async move { jobs::clean(&app).await });
            value(serde_json::to_value(e))
        }
        What::GroupInfo => {
            let ch = app.store.channel_for(channel, a).await?;
            if ch.role_of(&a.addr).is_none() {
                return Err(fail(ErrorCode::NotFound, "not found"));
            }
            value(serde_json::to_value(app.store.group_info(channel).await?))
        }
    }
}

/// Asks the other server for the name and labels of a new member. Without an answer, the address
/// is shown.
async fn learn_name(app: &Shared, channel: ChannelId, u: &UserAddr) {
    if u.server() == app.cfg.server {
        return;
    }
    let r = async {
        let peer = app.store.peer(u.server()).await.map_err(|e| e.to_string())?;
        let p = app.fed.profile(&peer, u).await.map_err(|e| e.to_string())?;
        app.store.set_remote_profile(channel, &p).await.map_err(|e| e.to_string())
    };
    if let Err(e) = r.await {
        tracing::info!(error = %e, "no profile from the other server");
    }
}

/// Sends news from our channels to the other servers. What could not be delivered stays in the
/// database and is sent later, however long that takes.
pub async fn deliver(app: Shared) {
    let mut changes = app.changes.subscribe();
    let mut waiting: HashMap<String, (Instant, Duration)> = HashMap::new();
    loop {
        let due: Vec<Peer> = app.store.peers().await.unwrap_or_default().into_iter()
            .filter(|p| p.enabled && waiting.get(&p.server).is_none_or(|(at, _)| Instant::now() >= *at)).collect();
        // All at once, so that one slow server does not hold up the others.
        let results = futures_util::future::join_all(due.iter().map(|p| deliver_to(&app, p))).await;
        for (p, r) in due.into_iter().zip(results) {
            match r {
                Ok(0) => {}
                Ok(_) => {
                    waiting.remove(&p.server);
                    let _ = app.store.peer_result(&p.server, None).await;
                }
                Err(e) => {
                    let pause = waiting.get(&p.server).map_or(Duration::from_secs(2), |(_, d)| (*d * 2).min(Duration::from_secs(600)));
                    tracing::warn!(peer = p.server, error = %e, ?pause, "not delivered");
                    waiting.insert(p.server.clone(), (Instant::now() + pause, pause));
                    let _ = app.store.peer_result(&p.server, Some(&e)).await;
                }
            }
        }
        // Wake up for news or for the next attempt.
        let _ = tokio::time::timeout(Duration::from_secs(5), changes.recv()).await;
        while changes.try_recv().is_ok() {}
    }
}

async fn deliver_to(app: &App, p: &Peer) -> Result<usize, String> {
    let mut n = 0;
    loop {
        let pushes = app.store.pushes(&p.server).await.map_err(|e| e.to_string())?;
        if pushes.is_empty() {
            return Ok(n);
        }
        for push in pushes {
            let r = tokio::time::timeout(Duration::from_secs(30), app.fed.push(p, &push)).await.map_err(|_| "no answer in time".to_owned())?.map_err(|e| e.to_string())?;
            // Never trust the other side with more than it was sent.
            let have = r.have_seq.clamp(0, push.channel.last_seq);
            app.store.pushed(&p.server, &push, have).await.map_err(|e| e.to_string())?;
            n += 1;
        }
        if n > 1000 {
            return Ok(n); // Let the other servers have a turn.
        }
    }
}
