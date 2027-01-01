//! Channels: following the encryption group, reading and writing.

use crate::{Client, Error, Result, http::escape, state::State, view::*};
use relay_crypto::{Key, attachment, group::Change, message};
use relay_proto::{policy::{Action, allowed}, *};
use reqwest::Method;
use serde_json::{Value, json};
use std::collections::HashMap;

const PAGE: i64 = 100;
/// A device that missed more than this joins anew instead of replaying everything.
const FAR_BEHIND: i64 = 2000;
const TRIES: usize = 8;

impl Client {
    /// Brings one channel up to date.
    pub(crate) async fn refresh(&self, st: &mut State, s: &ChannelState) -> Result<()> {
        let id = s.id;
        let ch = st.chans.entry(id).or_default();
        ch.read_seq = s.read_seq;
        ch.notify = s.notify;
        let newest = ch.items.keys().next_back().copied().unwrap_or(0);
        if ch.info.is_some() && ch.version == s.version && newest >= s.last_seq && !ch.waiting {
            return Ok(());
        }
        self.load_news(st, id).await?;
        if let Some(ch) = st.chans.get_mut(&id) {
            ch.version = s.version;
        }
        Ok(())
    }

    pub(crate) async fn info(&self, st: &mut State, id: ChannelId) -> Result<ChannelInfo> {
        let info: ChannelInfo = self.http.get(&format!("/v1/channels/{id}")).await?;
        let ch = st.chans.entry(id).or_default();
        // The level decides whether messages get encrypted. A server must not lower it.
        if ch.info.as_ref().is_some_and(|i| i.level != info.level || i.hub != info.hub) {
            return Err(Error::Invalid("level_changed", "the server tried to change the security level of a channel"));
        }
        // Who leaves keeps the name and the picture next to what they wrote.
        for m in ch.info.replace(info.clone()).into_iter().flat_map(|old| old.members) {
            if info.role_of(&m.user).is_none() { ch.people.insert(m.user.clone(), Some(m)); }
        }
        Ok(info)
    }

    pub(crate) async fn catch_up(&self, st: &mut State, id: ChannelId) -> Result<()> {
        self.load_news(st, id).await?;
        self.save(st).await
    }
    /// Loads new events, follows changes of the encryption group and repairs what it can. The
    /// caller saves: with many channels, the state has several megabytes, too much to write it
    /// for each of them. Whatever must not get lost is saved before it is sent.
    async fn load_news(&self, st: &mut State, id: ChannelId) -> Result<()> {
        let info = self.info(st, id).await?;
        let e2ee = info.level.is_e2ee();
        let ch = st.chans.entry(id).or_default();
        let seen = ch.items.keys().next_back().copied();
        let applied = st.crypto_seq.get(&id).copied().unwrap_or(0);
        // After a long absence only the newest part is loaded; the rest follows when scrolling back.
        let mut after = seen.unwrap_or(0).max((info.last_seq - PAGE).max(0));
        if seen.is_some_and(|s| info.last_seq - s <= FAR_BEHIND) {
            after = seen.unwrap_or(0);
        } else {
            ch.items.clear();
        }
        if !ch.loaded || ch.items.is_empty() {
            ch.from = after + 1;
            ch.loaded = true;
        }
        if info.level == SecurityLevel::Protected && !ch.links_loaded {
            let l: Vec<EpochLinkPayload> = self.http.get(&format!("/v1/channels/{id}/links")).await?;
            ch.links.extend(l.into_iter().map(|l| (l.epoch, l.sealed)));
            ch.links_loaded = true;
        }

        let mut broken = false;
        if e2ee {
            // Group changes must not be skipped, however old they are.
            let mut at = applied;
            while at < after {
                let page: Vec<Event> = self.http.get(&format!("/v1/channels/{id}/events?commits=true&after={at}&limit=200")).await?;
                let Some(last) = page.last().map(|e| e.seq) else { break };
                for e in page.iter().filter(|e| e.seq <= after) {
                    broken |= !self.follow(st, id, e);
                }
                at = last;
            }
        }
        let mut fresh: Vec<Event> = vec![];
        loop {
            let page: Vec<Event> = self.http.get(&format!("/v1/channels/{id}/events?after={after}&limit=500")).await?;
            let Some(last) = page.last() else { break };
            after = last.seq;
            let more = page.len() == 500;
            for e in page {
                if e.channel != id {
                    return Err(Error::Offline("unexpected answer".into()));
                }
                if e2ee && e.kind == EventKind::Commit && e.seq > applied {
                    broken |= !self.follow(st, id, &e);
                }
                if e.kind == EventKind::EpochLink && let Ok(l) = serde_json::from_value::<EpochLinkPayload>(e.payload.clone()) {
                    st.chans.entry(id).or_default().links.insert(l.epoch, l.sealed);
                }
                fresh.push(e);
            }
            if !more {
                break;
            }
        }
        if e2ee {
            let member = info.role_of(st.me()).is_some();
            if member && (broken || st.device.epoch(id).is_none()) {
                if info.epoch.is_none() && &info.created_by == st.me() {
                    self.set_up(st, id).await?;
                } else if info.epoch.is_some() {
                    self.join_alone(st, id).await?;
                }
            }
            if st.device.epoch(id).is_some() {
                // Also when somebody else let this device in.
                st.chans.entry(id).or_default().waiting = false;
            }
            st.learn_current(id)?;
            st.unroll(id);
            if info.level == SecurityLevel::Protected {
                self.repair_links(st, id).await?;
            }
        }
        st.crypto_seq.insert(id, after.max(applied));
        self.take_in(st, id, fresh);
        self.meet(st, id).await;
        // Keys that just arrived may open earlier messages.
        st.retry_locked(id);
        let locked = st.chans[&id].items.values().filter(|i| i.problem == Some(crate::state::Problem::NoKey)).count();
        if e2ee && locked != st.chans[&id].locked {
            // Another device of ours may have archived the key in the meantime.
            self.fetch_vault(st).await?;
            st.unroll(id);
            st.retry_locked(id);
            let ch = st.chans.entry(id).or_default();
            ch.locked = ch.items.values().filter(|i| i.problem == Some(crate::state::Problem::NoKey)).count();
        }
        if e2ee && st.device.epoch(id).is_some() {
            self.tidy(st, id).await?;
        }
        Ok(())
    }

    /// Fetches the names of people who write in a large channel, whose list is shortened.
    async fn meet(&self, st: &mut State, id: ChannelId) {
        let Some(ch) = st.chans.get(&id).filter(|c| c.info.as_ref().is_some_and(|i| i.is_partial())) else { return };
        let named = ch.items.values().filter_map(|i| i.event.payload.get("user")?.as_str()?.parse().ok());
        let mut who: Vec<UserAddr> = ch.items.values().map(|i| i.event.sender.clone()).chain(named).filter(|u| !ch.people.contains_key(u) && member(ch, u).is_none()).collect();
        who.sort();
        who.dedup();
        for part in who.chunks(100) {
            let list = part.iter().map(|u| u.to_string()).collect::<Vec<_>>().join(",");
            // Without an answer, addresses are shown instead of names until next time.
            let Ok(p) = self.http.get::<Page<Member>>(&format!("/v1/channels/{id}/members?limit=200&users={}", escape(&list))).await else { return };
            let ch = st.chans.entry(id).or_default();
            ch.people.extend(part.iter().map(|u| (u.clone(), p.items.iter().find(|m| &m.user == u).cloned())));
        }
    }

    fn take_in(&self, st: &mut State, id: ChannelId, events: Vec<Event>) {
        for e in events {
            if e.kind == EventKind::Deleted && let Some(target) = e.payload.get("target").and_then(|t| t.as_str()).and_then(|t| t.parse::<EventId>().ok()) {
                for i in st.chans.entry(id).or_default().items.values_mut().filter(|i| i.event.id == target) {
                    i.event.kind = EventKind::Deleted;
                    i.event.payload = json!({ "target": target });
                    i.content = None;
                    i.problem = None;
                }
            }
            let i = st.read(e);
            st.insert(i);
        }
    }

    /// Applies one change of the encryption group. `false` means this device lost track.
    fn follow(&self, st: &mut State, id: ChannelId, e: &Event) -> bool {
        let Ok(p) = serde_json::from_value::<CommitPayload>(e.payload.clone()) else { return false };
        let me = st.device.id();
        match st.device.epoch(id) {
            Some(have) if p.epoch <= have => true,
            Some(have) if p.epoch == have + 1 && !p.commit.0.is_empty() => {
                let _ = st.device.abandon(id);
                match st.device.apply(id, &p.commit) {
                    Ok(a) => {
                        for c in &a.added {
                            st.pin(&c.user, &c.identity_key);
                        }
                        // Without the group, this device knows that it is out and can be let in again.
                        if a.evicted { st.device.forget(id).is_ok() } else { st.learn_current(id).is_ok() }
                    }
                    Err(_) => false,
                }
            }
            _ => match p.welcome {
                Some(w) if p.welcome_for.contains(&me) => st.device.join(id, &w).is_ok() && st.learn_current(id).is_ok(),
                // Not in the group (yet); handled after all changes were seen.
                _ => true,
            },
        }
    }

    /// A device that joined on its own could not always link to the epoch before. Whoever knows
    /// both keys adds the link, so that newcomers see the whole history.
    async fn repair_links(&self, st: &mut State, id: ChannelId) -> Result<()> {
        let Some(keys) = st.keys.get(&id) else { return Ok(()) };
        let links = &st.chans[&id].links;
        let missing: Vec<(u64, B64)> = keys.iter().filter(|(e, _)| !links.contains_key(e))
            .filter_map(|(e, k)| Some((*e, message::seal_link(id, *e, k, keys.get(&e.checked_sub(1)?)?)))).collect();
        for (epoch, sealed) in missing {
            let ev = SendEvent::EpochLink { id: EventId::new(), payload: EpochLinkPayload { epoch, sealed: sealed.clone() } };
            match self.http.call::<_, Value>(Method::POST, &format!("/v1/channels/{id}/events"), &ev).await {
                Ok(_) => { st.chans.entry(id).or_default().links.insert(epoch, sealed); }
                Err(Error::Offline(e)) => return Err(Error::Offline(e)),
                Err(_) => break, // For example, not a member any more.
            }
        }
        Ok(())
    }

    fn post(change: &Change, base: Option<u64>, link: Option<B64>, members: Vec<MemberChange>) -> PostCommit {
        PostCommit {
            base_epoch: base, link, members, group_info: change.group_info.clone(),
            payload: CommitPayload { epoch: change.epoch, commit: change.commit.clone(), welcome: change.welcome.clone(), welcome_for: change.welcome_for.clone() },
        }
    }
    async fn post_commit(&self, id: ChannelId, p: &PostCommit) -> Result<()> {
        self.http.call::<_, Value>(Method::POST, &format!("/v1/channels/{id}/commits"), p).await.map(|_| ())
    }

    /// Creates the encryption group of a new channel.
    async fn set_up(&self, st: &mut State, id: ChannelId) -> Result<()> {
        let c = st.device.create_group(id)?;
        self.save(st).await?;
        match self.post_commit(id, &Self::post(&c, None, None, vec![])).await {
            Ok(()) => st.learn_current(id),
            // Another device of the same person was faster.
            Err(e) if e.is(ErrorCode::StaleEpoch) => {
                st.device.forget(id)?;
                self.join_alone(st, id).await
            }
            Err(e) => Err(e),
        }
    }

    /// Joins with the help of another device of the same person that is already in the group.
    async fn join_alone(&self, st: &mut State, id: ChannelId) -> Result<()> {
        let level = st.chans[&id].info.as_ref().map(|i| i.level);
        for _ in 0..TRIES {
            let g: GroupInfoResponse = self.http.get(&format!("/v1/channels/{id}/group-info")).await?;
            let c = match st.device.join_by_itself(id, &g.group_info) {
                Ok(c) => c,
                Err(relay_crypto::CryptoError::NoGroup) => {
                    st.chans.entry(id).or_default().waiting = true;
                    return Ok(());
                }
                Err(e) => return Err(e.into()),
            };
            let link = match (level, st.key(id, g.epoch)) {
                (Some(SecurityLevel::Protected), Some(prev)) => Some(message::seal_link(id, c.epoch, &st.device.epoch_key(id)?, prev)),
                _ => None,
            };
            self.save(st).await?;
            match self.post_commit(id, &Self::post(&c, Some(g.epoch), link, vec![])).await {
                Ok(()) => {
                    st.chans.entry(id).or_default().waiting = false;
                    return st.learn_current(id);
                }
                Err(e) => {
                    st.device.forget(id)?;
                    if !e.is(ErrorCode::StaleEpoch) {
                        return Err(e);
                    }
                }
            }
        }
        Err(Error::Offline("the channel is very busy".into()))
    }

    /// Changes the encryption group and the member list in one step.
    async fn change_group(&self, st: &mut State, id: ChannelId, add: &[ClaimedKeys], drop: &(dyn Fn(&State, &DeviceCertificate) -> bool + Sync), members: Vec<MemberChange>) -> Result<()> {
        for _ in 0..TRIES {
            if self.try_change(st, id, add, drop, members.clone()).await? {
                return Ok(());
            }
            Box::pin(self.catch_up(st, id)).await?;
        }
        Err(Error::Offline("the channel is very busy".into()))
    }
    /// `false` means that somebody else was faster.
    async fn try_change(&self, st: &mut State, id: ChannelId, add: &[ClaimedKeys], drop: &(dyn Fn(&State, &DeviceCertificate) -> bool + Sync), members: Vec<MemberChange>) -> Result<bool> {
        let base = st.device.epoch(id).ok_or(Error::Waiting)?;
        let c = st.device.change(id, add, |c| drop(st, c))?;
        let next = st.device.next_epoch_key(id)?;
        let protected = st.chans.get(&id).and_then(|c| c.info.as_ref()).is_some_and(|i| i.level == SecurityLevel::Protected);
        let link = st.key(id, base).filter(|_| protected).map(|prev| message::seal_link(id, c.epoch, &next, prev));
        self.save(st).await?;
        match self.post_commit(id, &Self::post(&c, Some(base), link, members)).await {
            Ok(()) => {
                st.device.confirm(id)?;
                st.learn_current(id)?;
                self.save(st).await?;
                Ok(true)
            }
            Err(e) => {
                st.device.abandon(id)?;
                if e.is(ErrorCode::StaleEpoch) { Ok(false) } else { Err(e) }
            }
        }
    }

    /// Makes the encryption group match the member list, but only in the safe direction: whoever
    /// is no longer a member gets removed. Nobody is ever added because the server says so;
    /// that takes an encrypted request by a member.
    pub(crate) async fn tidy(&self, st: &mut State, id: ChannelId) -> Result<()> {
        let Some(mut info) = st.chans.get(&id).and_then(|c| c.info.clone()).filter(|i| i.level.is_e2ee()) else { return Ok(()) };
        let Some(epoch) = st.device.epoch(id) else { return Ok(()) };
        // A member list from before the group's last change does not know who was just added.
        // Going by it would lock them out.
        if info.epoch.is_none_or(|e| e < epoch) {
            info = self.info(st, id).await?;
        }
        if info.epoch != Some(epoch) || info.role_of(st.me()).is_none() {
            return Ok(());
        }
        let Ok(group) = st.device.members(id) else { return Ok(()) };
        // A device of ours that this one does not know may just as well be new as removed.
        if !st.my_devices.is_empty() && group.iter().any(|c| &c.user == st.me() && !st.my_devices.contains(&c.device)) {
            self.know_devices(st).await?;
        }
        let members: Vec<UserAddr> = info.members.iter().map(|m| m.user.clone()).collect();
        let stale = move |st: &State, c: &DeviceCertificate| !members.contains(&c.user) || (&c.user == st.me() && !st.my_devices.is_empty() && !st.my_devices.contains(&c.device));
        let mut add = vec![];
        let invited: Vec<_> = st.chans[&id].invited.iter().filter(|u| info.role_of(u).is_some() && !group.iter().any(|c| &c.user == *u)).cloned().collect();
        if allowed(&info, st.user.role, info.role_of(st.me()), Action::AddMember) || info.kind == ChannelKind::Direct {
            for u in invited {
                if let Ok(k) = self.claim(st, &u).await && !k.devices.is_empty() {
                    add.push(k);
                }
            }
        }
        if add.is_empty() && !group.iter().any(|c| c.device != st.device.id() && stale(st, c)) {
            return Ok(());
        }
        if !self.try_change(st, id, &add, &stale, vec![]).await? {
            // Look again who is a member now; this comes back here if there is still something to do.
            Box::pin(self.catch_up(st, id)).await?;
        }
        Ok(())
    }

    // ---- Reading ----

    pub async fn timeline(&self, id: ChannelId) -> Timeline {
        let st = self.st.lock().await;
        st.chans.get(&id).map_or(Timeline { messages: vec![], has_older: false }, |c| timeline(&st, c))
    }
    pub async fn load_older(&self, id: ChannelId) -> Result<()> {
        let st = &mut *self.st.lock().await;
        self.older(st, id, PAGE).await.map(|_| ())
    }
    /// Loads as much as needed to show everything that belongs to a message and its answers.
    pub async fn load_thread(&self, id: ChannelId, message: EventId) -> Result<()> {
        loop {
            // Others get a turn between the pages.
            let st = &mut *self.st.lock().await;
            let Some(ch) = st.chans.get(&id) else { return Ok(()) };
            let by_id: HashMap<EventId, Option<EventId>> = ch.items.values().map(|i| (i.event.id, match &i.content { Some(Content::Text { reply_to, .. }) => *reply_to, _ => None })).collect();
            let mut at = message;
            // Not longer than there are messages: a circle must not keep us here.
            for _ in 0..by_id.len() {
                match by_id.get(&at) { Some(Some(up)) => at = *up, _ => break }
            }
            if by_id.contains_key(&at) || !self.older(st, id, PAGE).await? {
                return Ok(());
            }
        }
    }
    pub(crate) async fn older(&self, st: &mut State, id: ChannelId, limit: i64) -> Result<bool> {
        let from = st.chans.get(&id).map_or(1, |c| c.from);
        if from <= 1 {
            return Ok(false);
        }
        let page: Vec<Event> = self.http.get(&format!("/v1/channels/{id}/events?before={from}&limit={limit}")).await?;
        let first = page.first().map_or(1, |e| e.seq);
        for e in page {
            let i = st.read(e);
            st.insert(i);
        }
        if let Some(c) = st.chans.get_mut(&id) {
            c.from = first;
        }
        self.meet(st, id).await;
        Ok(first > 1)
    }
    pub async fn mark_read(&self, id: ChannelId) -> Result<()> {
        let st = &mut *self.st.lock().await;
        let Some(c) = st.chans.get_mut(&id) else { return Ok(()) };
        let last = c.items.keys().next_back().copied().unwrap_or(0);
        if last <= c.read_seq {
            return Ok(());
        }
        c.read_seq = last;
        self.http.call(Method::PUT, &format!("/v1/channels/{id}/read"), &json!({ "seq": last })).await
    }

    /// Searches everywhere: the server searches open channels, this device the encrypted ones.
    /// Conversations in the archive only count with `archive`.
    pub async fn search(&self, q: &str, archive: bool) -> Result<Vec<SearchResult>> {
        let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return Ok(vec![]);
        }
        let hits: Vec<SearchHit> = self.http.get(&format!("/v1/search?q={}", escape(q))).await?;
        let st = &mut *self.st.lock().await;
        let away: Vec<ChannelId> = st.chans.iter().filter(|(id, c)| channel(st, **id, c).is_some_and(|c| c.archived)).map(|(id, _)| *id).collect();
        let mut out: Vec<SearchResult> = vec![];
        for h in hits.into_iter().filter(|h| archive || !away.contains(&h.event.channel)) {
            let info = st.chans.get(&h.event.channel);
            if let Some(Content::Text { body, .. }) = st_content(&h.event) {
                out.push(SearchResult { channel: h.event.channel, channel_title: h.channel_name, archived: away.contains(&h.event.channel), id: h.event.id, at: h.event.at, sender_name: name(info, &h.event.sender), body });
            }
        }
        let secret: Vec<ChannelId> = st.chans.iter().filter(|(id, c)| (archive || !away.contains(id)) && c.info.as_ref().is_some_and(|i| i.level.is_e2ee())).map(|(id, _)| *id).collect();
        for id in secret {
            while self.older(st, id, 500).await? {}
            let (Some(ch), me) = (st.chans.get(&id), st.me()) else { continue };
            let channel_title = ch.info.as_ref().map(|i| title(i, me)).unwrap_or_default();
            for m in timeline(st, ch).messages {
                let text = format!("{} {}", m.body, m.attachments.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(" ")).to_lowercase();
                if m.system.is_none() && words.iter().all(|w| text.contains(w.as_str())) {
                    out.push(SearchResult { channel: id, channel_title: channel_title.clone(), archived: away.contains(&id), id: m.id, at: m.at, sender_name: m.sender_name, body: m.body });
                }
            }
        }
        out.sort_by_key(|r| std::cmp::Reverse(r.at));
        out.truncate(200);
        Ok(out)
    }

    // ---- Writing ----

    pub async fn send(&self, id: ChannelId, content: Content) -> Result<EventId> {
        content.validate().map_err(|m| Error::Invalid("message", m))?;
        let event = EventId::new();
        let st = &mut *self.st.lock().await;
        st.chans.entry(id).or_default().sending.push((event, content.clone()));
        let r = self.send_locked(st, id, event, content).await;
        match r {
            // Show it right away instead of waiting for the next answer from the server.
            Ok(()) => { let _ = self.catch_up(st, id).await; }
            Err(_) => st.chans.entry(id).or_default().sending.retain(|(e, _)| *e != event),
        }
        r.map(|_| event)
    }
    async fn send_locked(&self, st: &mut State, id: ChannelId, event: EventId, content: Content) -> Result<()> {
        let path = format!("/v1/channels/{id}/events");
        let info = match st.chans.get(&id).and_then(|c| c.info.clone()) {
            Some(i) => i,
            None => self.info(st, id).await?,
        };
        if !info.level.is_e2ee() {
            return self.http.call::<_, Value>(Method::POST, &path, &SendEvent::Message { id: event, content }).await.map(|_| ());
        }
        let blobs = match &content {
            Content::Text { attachments, .. } => attachments.iter().map(|a| a.blob).collect(),
            _ => vec![],
        };
        for _ in 0..TRIES {
            if st.device.epoch(id).is_none() {
                self.catch_up(st, id).await?;
            }
            // People who left must not be able to read what is written from now on.
            self.tidy(st, id).await?;
            let epoch = st.device.epoch(id).ok_or(Error::Waiting)?;
            let key = st.key(id, epoch).cloned().ok_or(Error::Waiting)?;
            let payload = message::seal_content(&st.device, &key, id, epoch, event, &content)?;
            match self.http.call::<_, Value>(Method::POST, &path, &SendEvent::Encrypted { id: event, payload, blobs: Vec::clone(&blobs) }).await {
                Ok(_) => return Ok(()),
                Err(e) if e.is(ErrorCode::StaleEpoch) => self.catch_up(st, id).await?,
                Err(e) => return Err(e),
            }
        }
        Err(Error::Offline("the channel is very busy".into()))
    }
    pub async fn delete(&self, id: ChannelId, event: EventId) -> Result<()> {
        self.http.call::<_, Value>(Method::DELETE, &format!("/v1/channels/{id}/events/{event}"), &Value::Null).await?;
        let st = &mut *self.st.lock().await;
        self.catch_up(st, id).await
    }
    pub async fn typing(&self, id: ChannelId) -> Result<()> {
        self.http.call(Method::POST, &format!("/v1/channels/{id}/typing"), &Value::Null).await
    }

    /// Encrypts (if the channel does) and uploads a file. Send the result as part of a message.
    pub async fn upload(&self, id: ChannelId, name: &str, mime: &str, alt: Option<String>, data: Vec<u8>) -> Result<Attachment> {
        let (server, max, level) = {
            let st = self.st.lock().await;
            (st.server.server.clone(), st.server.max_upload_bytes, st.chans.get(&id).and_then(|c| c.info.as_ref()).map(|i| i.level).ok_or(Error::Waiting)?)
        };
        let size = data.len() as u64;
        if attachment::sealed_size(size) > max {
            return Err(Error::Invalid("file_too_large", "the file is too large"));
        }
        let key = level.is_e2ee().then(Key::generate);
        let data = match &key {
            Some(k) => attachment::seal_file(k, &data),
            None => data,
        };
        let r: Value = self.http.upload(&format!("/v1/channels/{id}/files"), data).await?;
        let blob = r["blob"].as_str().and_then(|b| b.parse().ok()).ok_or_else(|| Error::Offline("unexpected answer".into()))?;
        Ok(Attachment { blob, server, name: name.into(), mime: mime.into(), size, key: key.map(|k| k.as_bytes().as_slice().into()), alt: alt.filter(|a| !a.trim().is_empty()) })
    }
    pub async fn download(&self, id: ChannelId, a: &Attachment) -> Result<Vec<u8>> {
        let b = self.http.bytes(&format!("/v1/files/{}?channel={id}&server={}", a.blob, escape(&a.server)), a.size as usize).await?;
        Ok(match &a.key {
            Some(k) => attachment::open_file(&Key::from_slice(&k.0)?, &b)?,
            None => b,
        })
    }

    // ---- Channels and members ----

    pub async fn create_channel(&self, r: CreateChannel) -> Result<ChannelId> {
        policy::validate_channel(r.kind, r.team, r.visibility, r.level, r.federated).map_err(|m| Error::Invalid("channel", m))?;
        let st = &mut *self.st.lock().await;
        if r.kind == ChannelKind::Direct {
            let mut want = r.members.clone();
            want.push(st.me().clone());
            want.sort();
            want.dedup();
            // One conversation per group of people, not a new one each time.
            let have = st.chans.iter().find(|(_, c)| c.info.as_ref().is_some_and(|i| i.kind == ChannelKind::Direct && i.members.iter().map(|m| &m.user).eq(want.iter())));
            if let Some((id, _)) = have {
                return Ok(*id);
            }
        }
        let info: ChannelInfo = self.http.call(Method::POST, "/v1/channels", &r).await?;
        let id = info.id;
        st.chans.entry(id).or_default().info = Some(info);
        if r.level.is_e2ee() {
            self.set_up(st, id).await?;
            let mut add = vec![];
            let mut later = vec![];
            let me = st.me().clone();
            for u in r.members.iter().filter(|u| **u != me) {
                let k = self.claim(st, u).await?;
                if k.devices.is_empty() { later.push(u.clone()) } else { add.push(k) }
            }
            if !add.is_empty() {
                self.change_group(st, id, &add, &|_, _| false, vec![]).await?;
            }
            for user in later {
                self.send_locked(st, id, EventId::new(), Content::Invite { user }).await?;
            }
        }
        self.catch_up(st, id).await?;
        Ok(id)
    }

    pub async fn add_member(&self, id: ChannelId, user: &UserAddr, role: Role) -> Result<()> {
        self.add_members(id, std::slice::from_ref(user), role).await
    }
    /// Joins a public channel, here or on a connected server, and waits until it can be read.
    pub async fn join(&self, id: ChannelId, hub: &str) -> Result<()> {
        self.http.call::<_, Value>(Method::POST, &format!("/v1/channels/{id}/join"), &JoinChannel { hub: hub.into() }).await?;
        let st = &mut *self.st.lock().await;
        self.info(st, id).await?;
        self.catch_up(st, id).await
    }
    /// The conversation with the welcome bot, also if the person had left it. `again`: it repeats its
    /// first message. The bot answers in this language from now on.
    pub async fn welcome(&self, language: &str, again: bool) -> Result<ChannelId> {
        #[derive(serde::Deserialize)]
        struct Opened { channel: ChannelId }
        let Opened { channel: id } = self.http.call(Method::POST, "/v1/welcome", &serde_json::json!({ "language": language, "again": again })).await?;
        let st = &mut *self.st.lock().await;
        self.info(st, id).await?;
        self.catch_up(st, id).await?;
        Ok(id)
    }
    /// Adds people. In encrypted channels, many at once cost no more than one.
    pub async fn add_members(&self, id: ChannelId, users: &[UserAddr], role: Role) -> Result<()> {
        let st = &mut *self.st.lock().await;
        let info = self.info(st, id).await?;
        let change = |u: &UserAddr| MemberChange { user: u.clone(), role: Some(role) };
        if info.level.is_e2ee() {
            if info.role_of(st.me()).is_none() || !allowed(&info, st.user.role, info.role_of(st.me()), Action::AddMember) {
                return Err(Error::Invalid("not_allowed", "you cannot add people to this channel"));
            }
            if st.device.epoch(id).is_none() {
                self.catch_up(st, id).await?;
            }
            for part in users.chunks(50) {
                let (mut now, mut later) = (vec![], vec![]);
                for u in part {
                    let k = self.claim(st, u).await?;
                    if k.devices.is_empty() { later.push(u) } else { now.push(k) }
                }
                if !now.is_empty() {
                    let changes = now.iter().map(|k| change(&k.user)).collect();
                    self.change_group(st, id, &now, &|_, _| false, changes).await?;
                }
                for u in later {
                    self.http.call::<_, Value>(Method::PUT, &format!("/v1/channels/{id}/members"), &change(u)).await?;
                    self.catch_up(st, id).await?;
                    self.send_locked(st, id, EventId::new(), Content::Invite { user: u.clone() }).await?;
                }
            }
        } else {
            for u in users {
                self.http.call::<_, Value>(Method::PUT, &format!("/v1/channels/{id}/members"), &change(u)).await?;
            }
        }
        self.catch_up(st, id).await
    }
    /// Lets somebody in again who lost their keys and started with new ones. Call this only after
    /// asking them, in person or by phone, whether it was really them.
    pub async fn readmit(&self, id: ChannelId, user: &UserAddr) -> Result<()> {
        let st = &mut *self.st.lock().await;
        let info = self.info(st, id).await?;
        if info.kind != ChannelKind::Direct && !allowed(&info, st.user.role, info.role_of(st.me()), Action::AddMember) {
            return Err(Error::Invalid("not_allowed", "you cannot add people to this channel"));
        }
        if info.role_of(user).is_none() {
            return Err(Error::Invalid("not_member", "this person is not in the channel"));
        }
        let k = self.accept(st, user).await?;
        if k.devices.is_empty() {
            return Err(Error::Invalid("no_device", "this person has no device yet; try again once they are signed in"));
        }
        let (u, new) = (user.clone(), k.identity_key.clone());
        if !st.device.members(id)?.iter().any(|c| c.user == u && c.identity_key == new) {
            self.change_group(st, id, &[k], &move |_, c| c.user == u && c.identity_key != new, vec![]).await?;
        }
        self.catch_up(st, id).await
    }
    /// Removes somebody. In encrypted channels the keys change in the same step.
    pub async fn remove_member(&self, id: ChannelId, user: &UserAddr) -> Result<()> {
        let st = &mut *self.st.lock().await;
        let change = MemberChange { user: user.clone(), role: None };
        let in_group = st.device.people(id).is_ok_and(|p| p.contains(user));
        if in_group && user != st.me() {
            let u = user.clone();
            self.change_group(st, id, &[], &move |_, c| c.user == u, vec![change]).await?;
        } else {
            self.http.call::<_, Value>(Method::PUT, &format!("/v1/channels/{id}/members"), &change).await?;
        }
        if user == st.me() {
            st.chans.remove(&id);
            st.device.forget(id)?;
            return self.save(st).await;
        }
        self.catch_up(st, id).await
    }
    /// Deletes an archived channel with all messages and files, for everybody and for good. Of a
    /// private conversation, only the own part goes: the others keep theirs. That with the welcome
    /// bot is erased.
    pub async fn delete_channel(&self, id: ChannelId) -> Result<()> {
        let me = self.me().await;
        let direct = self.st.lock().await.chans.get(&id).and_then(|c| c.info.as_ref()).is_some_and(|i| i.kind == ChannelKind::Direct || i.is_welcome(me.server()));
        if direct { return self.remove_member(id, &me).await; }
        self.http.call::<_, Value>(Method::DELETE, &format!("/v1/channels/{id}"), &Value::Null).await?;
        let st = &mut *self.st.lock().await;
        st.chans.remove(&id);
        st.device.forget(id)?;
        self.save(st).await
    }
    pub async fn set_role(&self, id: ChannelId, user: &UserAddr, role: Role) -> Result<()> {
        self.http.call::<_, Value>(Method::PUT, &format!("/v1/channels/{id}/members"), &MemberChange { user: user.clone(), role: Some(role) }).await?;
        let st = &mut *self.st.lock().await;
        self.catch_up(st, id).await
    }
    pub async fn update_channel(&self, id: ChannelId, u: &UpdateChannel) -> Result<()> {
        self.http.call::<_, Value>(Method::PATCH, &format!("/v1/channels/{id}"), u).await?;
        let st = &mut *self.st.lock().await;
        self.catch_up(st, id).await
    }
    /// Reports a message to the administrators. In encrypted channels they see its text only if
    /// the reporting person agrees.
    pub async fn report(&self, id: ChannelId, event: EventId, reason: &str, include_text: bool) -> Result<()> {
        let excerpt = if include_text {
            self.timeline(id).await.messages.into_iter().find(|m| m.id == event).map(|m| m.body)
        } else {
            None
        };
        self.http.call(Method::POST, "/v1/reports", &Report { channel: id, event, reason: reason.into(), excerpt }).await
    }
}

fn st_content(e: &Event) -> Option<Content> {
    serde_json::from_value(e.payload.clone()).ok()
}
