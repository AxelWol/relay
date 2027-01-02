//! Connection to other Relay servers.

use crate::{App, Change, Shared, blobs, error::{Answer, fail}, jobs};
use axum::{Json, body::Bytes, extract::State, http::{HeaderMap, Uri}, response::Response};
use futures_util::StreamExt;
use relay_federation::{Act, AskAvatar, AskBlob, AskJoin, AskUser, FedError, HEADER_NONCE, HEADER_ORIGIN, HEADER_SIGNATURE, HEADER_TIME, Signed, What};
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
pub async fn profile_news(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Json<()>> {
    let (peer, u) = from_peer::<UserInfo>(&app, &h, &uri, &body).await?;
    if u.user.server() != peer.server {
        return Err(fail(ErrorCode::Forbidden, "not a person of your server"));
    }
    app.store.set_remote_profile(&u).await?;
    Ok(Json(()))
}
pub async fn discover(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Json<Vec<ChannelInfo>>> {
    let (_, q) = from_peer::<String>(&app, &h, &uri, &body).await?;
    Ok(Json(app.store.discover_for_peers(&q).await?))
}
pub async fn join(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Json<()>> {
    let (peer, q) = from_peer::<AskJoin>(&app, &h, &uri, &body).await?;
    if q.user.server() != peer.server {
        return Err(fail(ErrorCode::Forbidden, "a server can only speak for its own people"));
    }
    app.store.join_from_peer(q.channel, &q.user).await?;
    learn_name(&app, &q.user).await;
    Ok(Json(()))
}

/// Asks all connected servers at the same time. A slow one does not hold up the others for long.
pub async fn find(app: &Shared, query: &str) -> Answer<FoundElsewhere> {
    let peers: Vec<Peer> = app.store.peers().await?.into_iter().filter(|p| p.enabled).collect();
    let answers = futures_util::future::join_all(peers.iter().map(|p| tokio::time::timeout(Duration::from_secs(4), app.fed.discover(p, query)))).await;
    let mut out = FoundElsewhere::default();
    for (p, a) in peers.iter().zip(answers) {
        match a {
            Ok(Ok(v)) => out.channels.extend(v.into_iter().filter(|c| c.hub == p.server && c.federated)),
            _ => out.silent.push(p.server.clone()),
        }
    }
    Ok(out)
}
/// Joins a public channel of another server and waits for the copy.
pub async fn join_elsewhere(app: &Shared, a: &Actor, channel: ChannelId, hub: &str) -> Answer<()> {
    let peer = app.store.peer(hub).await?;
    app.fed.join(&peer, &AskJoin { user: a.addr.clone(), channel }).await?;
    let end = Instant::now() + Duration::from_secs(20);
    while app.store.access(channel, a).await.is_err() {
        if Instant::now() > end {
            return Err(fail(ErrorCode::PeerUnavailable, "the other server has not sent the channel yet"));
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    Ok(())
}

pub async fn deleted(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Json<()>> {
    let (peer, id) = from_peer::<ChannelId>(&app, &h, &uri, &body).await?;
    app.store.delete_copy(&peer.server, id).await?;
    Ok(Json(()))
}
pub async fn avatar(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Vec<u8>> {
    let (peer, q) = from_peer::<AskAvatar>(&app, &h, &uri, &body).await?;
    let gone = || fail(ErrorCode::NotFound, "not found");
    if app.store.local(&q.user).is_none() || !app.store.shares_channel(&peer.server, &q.user).await? {
        return Err(gone());
    }
    app.store.avatar(&q.user, &q.hash).await?.ok_or_else(gone)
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
    let hub = app.store.hub(channel).await?;
    if hub == app.cfg.server {
        return perform(app, a, channel, what).await;
    }
    // Same answer as for a channel that does not exist.
    app.store.access(channel, a).await?;
    let peer = app.store.peer(&hub).await?;
    let files = match &what {
        What::Send(SendEvent::Encrypted { id, blobs, .. }) => Some((*id, blobs.clone())),
        What::Send(SendEvent::Message { id, content: Content::Text { attachments, .. } }) => Some((*id, attachments.iter().map(|a| a.blob).collect())),
        _ => None,
    };
    let plain = if let What::Retract { target, .. } = &what { Some(What::Delete(*target)) } else { None };
    let act = |what| Act { user: a.addr.clone(), device: a.device, channel, what };
    let v = match (app.fed.act(&peer, &act(what)).await, plain) {
        // An older server does not know signed deletions. The message goes all the same.
        (Err(relay_federation::FedError::Refused(e)), Some(plain)) if e.code == ErrorCode::BadRequest => app.fed.act(&peer, &act(plain)).await?,
        (r, _) => r?,
    };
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
                // In the conversation with the welcome bot only the bot answers.
                if app.store.is_welcome_channel(channel).await? { crate::welcome::answer(app, channel, &a.addr, content) } else { app.plugins.notify(app, channel, &a.addr, content) }
            }
            value(serde_json::to_value(e))
        }
        What::Erase => {
            let c = app.store.delete_archived(channel, a).await?;
            app.store.audit(&a.addr.to_string(), "channel.deleted", &channel.to_string(), json!({ "name": c.name })).await?;
            Ok(Value::Null)
        }
        What::Commit(c) => {
            crate::groups::check(app, a, channel, &c).await?;
            let epoch = app.store.commit(channel, &c, a).await?;
            for m in c.members.iter().filter(|m| m.role.is_some()) {
                learn_name(app, &m.user).await;
            }
            Ok(json!({ "epoch": epoch }))
        }
        What::Member(m) => {
            let ch = app.store.change_member(channel, &m, a).await?;
            learn_name(app, &m.user).await;
            value(serde_json::to_value(ch))
        }
        What::Update(u) => value(serde_json::to_value(app.store.update_channel(channel, &u, a).await?)),
        What::Delete(_) | What::Retract { .. } => {
            let (id, proof) = match &what { What::Retract { target, proof } => (*target, Some(proof)), What::Delete(id) => (*id, None), _ => unreachable!() };
            let e = app.store.delete_event(channel, id, proof, a).await?;
            let app = app.clone();
            tokio::spawn(async move { jobs::clean(&app).await });
            value(serde_json::to_value(e))
        }
        What::GroupInfo => {
            let ch = app.store.access(channel, a).await?;
            if ch.role_of(&a.addr).is_none() {
                return Err(fail(ErrorCode::NotFound, "not found"));
            }
            value(serde_json::to_value(app.store.group_info(channel).await?))
        }
    }
}

/// Asks the other server for the name and labels of a new member. Without an answer, the address
/// is shown, and `clean` asks again later.
pub async fn learn_name(app: &App, u: &UserAddr) {
    if u.server() == app.cfg.server {
        return;
    }
    let r = async {
        let peer = app.store.peer(u.server()).await.map_err(|e| e.to_string())?;
        let p = app.fed.profile(&peer, u).await.map_err(|e| e.to_string())?;
        app.store.set_remote_profile(&p).await.map_err(|e| e.to_string())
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
        let next = async { while let Ok(Change::Person(_) | Change::SignedOut(_)) = changes.recv().await {} };
        let _ = tokio::time::timeout(Duration::from_secs(5), next).await;
        while changes.try_recv().is_ok() {}
    }
}

async fn push_one(app: &App, p: &Peer, push: Push) -> Result<(), String> {
    let r = tokio::time::timeout(Duration::from_secs(30), app.fed.push(p, &push)).await.map_err(|_| "no answer in time".to_owned())?.map_err(|e| e.to_string())?;
    // Never trust the other side with more than it was sent.
    let have = r.have_seq.clamp(0, push.channel.last_seq);
    app.store.pushed(&p.server, &push, have).await.map_err(|e| e.to_string())
}

async fn deliver_to(app: &App, p: &Peer) -> Result<usize, String> {
    let mut n = 0;
    for u in app.store.profile_news(&p.server).await.map_err(|e| e.to_string())? {
        app.fed.tell_profile(p, &u.info).await.map_err(|e| e.to_string())?;
        app.store.profile_told(&p.server, &u).await.map_err(|e| e.to_string())?;
        n += 1;
    }
    for id in app.store.deleted_channels(&p.server).await.map_err(|e| e.to_string())? {
        app.fed.tell_deleted(p, id).await.map_err(|e| e.to_string())?;
        app.store.deletion_told(&p.server, id).await.map_err(|e| e.to_string())?;
        n += 1;
    }
    loop {
        let pushes = app.store.pushes(&p.server).await.map_err(|e| e.to_string())?;
        if pushes.is_empty() {
            return Ok(n);
        }
        // Several channels at the same time, but each one in order.
        let mut done = futures_util::stream::iter(pushes.into_iter().map(|push| push_one(app, p, push)).collect::<Vec<_>>()).buffer_unordered(8);
        while let Some(r) = done.next().await {
            r?;
            n += 1;
        }
        if n > 1000 {
            return Ok(n); // Let the other servers have a turn.
        }
    }
}
