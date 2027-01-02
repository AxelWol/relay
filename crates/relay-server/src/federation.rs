//! Connection to other Relay servers.

use crate::{App, Change, Shared, auth::hold, blobs, error::{Answer, fail}, jobs};
use axum::{Json, body::Bytes, extract::State, http::{HeaderMap, Uri}, response::Response};
use futures_util::StreamExt;
use relay_federation::{Act, AskAvatar, AskBlob, AskJoin, AskUser, Asked, FedError, SaidYes, HEADER_NONCE, HEADER_ORIGIN, HEADER_SIGNATURE, HEADER_TIME, Signed, What};
use relay_proto::*;
use relay_store::{Actor, Answered, Ask, Peer, Push, PushAnswer, Rate, StoreError, User};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{collections::HashMap, time::{Duration, Instant}};

/// Checks the signature and returns the sending server with the decoded body.
async fn from_peer<T: DeserializeOwned>(app: &App, h: &HeaderMap, uri: &Uri, body: &Bytes) -> Answer<(Peer, T)> {
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).map(str::to_owned).ok_or(FedError::Signature);
    let s = Signed { origin: get(HEADER_ORIGIN)?, time: get(HEADER_TIME)?.parse().map_err(|_| FedError::Signature)?, nonce: get(HEADER_NONCE)?, signature: get(HEADER_SIGNATURE)? };
    let peer = app.store.peer(&s.origin).await.map_err(|_| FedError::Signature)?;
    relay_federation::check(&s, &peer.public_key, &app.cfg.server, uri.path(), body)?;
    if !app.limits.allow(format!("peer {}", peer.server), 6000.0, 1000.0) {
        return Err(fail(ErrorCode::RateLimited, "too many requests"));
    }
    if !app.store.first_time(&s.origin, &s.nonce).await? {
        return Err(FedError::Replay.into());
    }
    Ok((peer, serde_json::from_slice(body).map_err(|e| fail(ErrorCode::BadRequest, e.to_string()))?))
}

pub async fn push(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Json<PushAnswer>> {
    let (peer, p) = from_peer::<Push>(&app, &h, &uri, &body).await?;
    let (a, forged) = app.store.mirror(&peer.server, &p).await?;
    if !forged.is_empty() {
        tracing::error!(peer = peer.server, channel = %p.channel.id, people = forged.join(", "), "this server sent messages in the name of people from here who did not write them");
        app.store.audit(&peer.server, "federation.forged", &p.channel.id.to_string(), json!({ "people": forged })).await?;
    }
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
    let who = Actor { addr: a.user, role, device: a.device };
    charge(&app, &who, a.channel, &a.what).await?;
    perform(&app, &who, a.channel, a.what).await.map(Json)
}

pub async fn keys(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Json<ClaimedKeys>> {
    let (peer, q) = from_peer::<AskUser>(&app, &h, &uri, &body).await?;
    if app.store.local(&q.user).is_none() || q.by.as_ref().is_some_and(|b| b.server() != peer.server) {
        return Err(fail(ErrorCode::NotFound, "not found"));
    }
    // An older server does not say who asks. Then all its people share what one may have.
    let (may, by) = match &q.by {
        Some(by) => (app.store.may_have_keys(&q.user, by, q.channel).await?, by.to_string()),
        None => (app.store.server_may_have_keys(&q.user, &peer.server).await?, peer.server.clone()),
    };
    give_keys(&app, &q.user, &by, may).await.map(Json)
}
/// Hands out keys of somebody from here, or an empty answer that says nothing about why.
pub async fn give_keys(app: &Shared, user: &UserAddr, by: &str, may: bool) -> Answer<ClaimedKeys> {
    let Some(name) = app.store.local(user).filter(|_| may) else { return Ok(relay_store::Store::no_keys(user)) };
    // So many single-use keys an hour for one pair, and for one person from everybody together.
    // After that only the reusable one, so that nobody can use them up for the others.
    let once = by == user.to_string() || (app.limits.allow(format!("keys {user} {by}"), 10.0 / 60.0, 10.0) && app.limits.allow(format!("keys {user}"), 1.0, 60.0));
    if !once && app.limits.allow(format!("keys limited {by}"), 1.0 / 1440.0, 1.0) {
        app.store.audit(by, "keys.limited", &user.to_string(), json!({})).await?;
    }
    Ok(app.store.claim_keys(name, once).await?)
}
pub async fn profile(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Json<UserInfo>> {
    let (peer, q) = from_peer::<AskUser>(&app, &h, &uri, &body).await?;
    Ok(Json(app.store.profile_for(&peer.server, &q.user).await?))
}
/// A channel of another server wants to have somebody from here.
pub async fn request(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Json<Asked>> {
    let (peer, a) = from_peer::<Ask>(&app, &h, &uri, &body).await?;
    Ok(Json(Asked { added: app.store.request_from(&peer.server, &a).await? }))
}
/// Somebody of another server has accepted a request from here.
pub async fn accepted(State(app): State<Shared>, h: HeaderMap, uri: Uri, body: Bytes) -> Answer<Json<()>> {
    let (peer, q) = from_peer::<SaidYes>(&app, &h, &uri, &body).await?;
    if q.user.user.server() != peer.server {
        return Err(fail(ErrorCode::Forbidden, "a server can only speak for its own people"));
    }
    app.store.come_in(q.channel, &q.user, true).await?;
    Ok(Json(()))
}

/// Asks the servers of everybody who was just invited to a channel. Who cannot be asked now is asked
/// later, see `deliver_to`.
pub async fn ask_all(app: &Shared, channel: ChannelId) -> Answer<()> {
    let servers = app.store.asking(channel).await?;
    let ask = async |s: &String| {
        let Ok(p) = app.store.peer(s).await else { return };
        match tokio::time::timeout(Duration::from_secs(5), ask_peer(app, &p, Some(channel))).await {
            Ok(Ok(_)) => {}
            Ok(Err(e)) => tracing::info!(peer = s, error = e, "not asked yet"),
            Err(_) => tracing::info!(peer = s, "not asked yet"),
        }
    };
    futures_util::future::join_all(servers.iter().map(ask)).await;
    Ok(())
}
async fn ask_peer(app: &App, p: &Peer, channel: Option<ChannelId>) -> Result<usize, String> {
    let asks = app.store.untold(&p.server, channel).await.map_err(|e| e.to_string())?;
    for a in &asks {
        let c = a.request.channel;
        let added = match app.fed.request(p, a).await {
            Ok(Some(i)) => Some(i),
            Ok(None) => None,
            // An older server does not know requests. Its people are added as before.
            Err(FedError::Refused(e)) if e.code == ErrorCode::NotFound => Some(UserInfo { user: a.user.clone(), display_name: a.user.name().into(), role: ServerRole::Member, deactivated: false, avatar: None }),
            Err(FedError::Refused(e)) if e.code == ErrorCode::Forbidden => None,
            Err(e) => return Err(e.to_string()),
        };
        match added {
            Some(i) => match app.store.come_in(c, &i, false).await {
                // Somebody took the invitation back in the meantime, or the channel is full.
                Ok(()) | Err(StoreError::NotFound | StoreError::Forbidden(_) | StoreError::Invalid(_) | StoreError::Conflict(_)) => app.store.asked(c, &a.user).await.map_err(|e| e.to_string())?,
                Err(e) => return Err(e.to_string()),
            },
            None => app.store.asked(c, &a.user).await.map_err(|e| e.to_string())?,
        }
    }
    Ok(asks.len())
}
/// Tells another server who has accepted its requests.
async fn tell_accepted(app: &App, p: &Peer) -> Result<usize, String> {
    let all = app.store.accepted(&p.server).await.map_err(|e| e.to_string())?;
    for a in &all {
        let r = match app.fed.said_yes(p, &SaidYes { channel: a.channel, user: a.user.clone() }).await {
            Ok(()) => app.store.accept_told(&a.user.user, a.channel).await,
            Err(FedError::Refused(_)) => app.store.drop_request(&a.user.user, a.channel).await,
            Err(e) => return Err(e.to_string()),
        };
        r.map_err(|e| e.to_string())?;
    }
    Ok(all.len())
}
/// Somebody from here accepts a request. `false`: the other server cannot be reached right now.
pub async fn accept(app: &Shared, u: &User, channel: ChannelId) -> Answer<bool> {
    let hub = app.store.requests(u.id).await?.into_iter().find(|r| r.channel == channel).map(|r| r.hub);
    if app.store.accept(u, channel).await? == Answered::Joined { return Ok(true); }
    let Some(hub) = hub else { return Ok(false) };
    let peer = app.store.peer(&hub).await?;
    if !matches!(tokio::time::timeout(Duration::from_secs(8), tell_accepted(app, &peer)).await, Ok(Ok(_))) { return Ok(false); }
    let a = Actor { addr: u.info.user.clone(), role: u.info.role, device: None };
    let end = Instant::now() + Duration::from_secs(10);
    while app.store.access(channel, &a).await.is_err() {
        if Instant::now() > end { return Ok(false); }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok(true)
}
pub async fn decline(app: &Shared, u: &User, channel: ChannelId) -> Answer<()> {
    if let Some(hub) = app.store.decline(u, channel).await? {
        // An older server counts the person as a member already.
        let peer = app.store.peer(&hub).await?;
        let me = u.info.user.clone();
        let r = app.fed.act(&peer, &Act { user: me.clone(), device: None, channel, what: What::Member(MemberChange { user: me, role: None }) }).await;
        if let Err(e) = r { tracing::info!(error = %e, "could not leave the channel"); }
    }
    Ok(())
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
    // From now on the other server may count the person as a member.
    app.store.expect_join(&a.addr, channel, hub).await?;
    if let Err(e) = app.fed.join(&peer, &AskJoin { user: a.addr.clone(), channel }).await {
        app.store.drop_request(&a.addr, channel).await?;
        return Err(e.into());
    }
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
    // Only for those who may have the picture.
    if app.store.profile_for(&peer.server, &q.user).await?.avatar.is_none() { return Err(gone()); }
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
    charge(app, a, channel, &what).await?;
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
    // Before it leaves: the answer may get lost, and the message comes back all the same.
    let noted = if let What::Send(SendEvent::Message { id, content }) = &what {
        app.store.note_sent(channel, *id, &a.addr, content).await?;
        Some(*id)
    } else { None };
    let plain = if let What::Retract { target, .. } = &what { Some(What::Delete(*target)) } else { None };
    let act = |what| Act { user: a.addr.clone(), device: a.device, channel, what };
    let v = match (app.fed.act(&peer, &act(what)).await, plain) {
        // An older server does not know signed deletions. The message goes all the same.
        (Err(relay_federation::FedError::Refused(e)), Some(plain)) if e.code == ErrorCode::BadRequest => app.fed.act(&peer, &act(plain)).await?,
        (Err(e @ relay_federation::FedError::Refused(_)), None) => {
            if let Some(id) = noted { app.store.not_sent(channel, id, &a.addr).await?; }
            return Err(e.into());
        }
        (r, _) => r?,
    };
    if let Some((id, blobs)) = files {
        app.store.attach_blobs(channel, id, a, &blobs).await?;
    }
    Ok(v)
}

/// Counts what somebody does against their limits.
async fn charge(app: &Shared, a: &Actor, channel: ChannelId, what: &What) -> Answer<()> {
    let (l, who) = (&app.cfg.limits, &a.addr);
    // Looking after a server means adding many people.
    let add = async |n: usize| if n == 0 || a.role == ServerRole::Admin { Ok(()) } else { hold(app, format!("add {who}"), n as f64, l.add).await };
    match what {
        What::Send(ev) => {
            hold(app, format!("send {who}"), 1.0, l.send).await?;
            // Nobody sees these, but every device of everybody wakes up for them.
            if matches!(ev, SendEvent::Message { content: Content::Reaction { .. } | Content::Edit { .. }, .. } | SendEvent::EpochLink { .. }) {
                hold(app, format!("unseen {who} {channel}"), 1.0, l.unseen()).await?;
            }
        }
        What::Delete(_) | What::Retract { .. } | What::Update(_) | What::Erase => hold(app, format!("send {who}"), 1.0, l.send).await?,
        What::Member(m) => add(usize::from(m.user != *who)).await?,
        What::Commit(c) => {
            add(c.members.iter().filter(|m| m.user != *who).count()).await?;
            hold(app, format!("group {who}"), 1.0, l.group).await?;
            if c.members.is_empty() { hold(app, format!("group {who} {channel}"), 1.0, l.renewals()).await?; }
            let size = c.payload.commit.0.len() + c.payload.welcome.as_ref().map_or(0, |w| w.0.len()) + c.group_info.0.len();
            hold(app, format!("group bytes {who}"), size as f64 / 1024.0 / 1024.0, Rate { burst: l.group_mb, per_minute: l.group_mb / 1440.0 }).await?;
        }
        What::GroupInfo => {}
    }
    Ok(())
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
            ask_all(app, channel).await?;
            for m in c.members.iter().filter(|m| m.role.is_some()) {
                learn_name(app, &m.user).await;
            }
            Ok(json!({ "epoch": epoch }))
        }
        What::Member(m) => {
            let mut ch = app.store.change_member(channel, &m, a).await?;
            if ch.invited.iter().any(|i| i.user == m.user) && m.user.server() != app.cfg.server {
                ask_all(app, channel).await?;
                ch = app.store.channel(channel).await?;
            } else {
                learn_name(app, &m.user).await;
            }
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
        let next = async { while let Ok(Change::Person(_) | Change::SignedOut(_) | Change::Typing(..)) = changes.recv().await {} };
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
        let shown = app.store.shown_elsewhere(u.clone()).await.map_err(|e| e.to_string())?;
        app.fed.tell_profile(p, &shown).await.map_err(|e| e.to_string())?;
        app.store.profile_told(&p.server, &u, shown.avatar.is_some()).await.map_err(|e| e.to_string())?;
        n += 1;
    }
    n += tell_accepted(app, p).await?;
    n += ask_peer(app, p, None).await?;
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
