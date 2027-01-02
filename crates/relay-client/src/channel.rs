//! Channels: following the encryption group, reading and writing.

use crate::{Client, Error, Result, http::escape, prefs::Change, scrub, state::State, view::*};
use relay_crypto::{Key, attachment, group::Change as GroupChange, message};
use relay_proto::{policy::{Action, allowed}, *};
use reqwest::Method;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

pub(crate) const PAGE: i64 = 100;
/// A device that missed more than this joins anew instead of replaying everything.
const FAR_BEHIND: i64 = 2000;
/// At the start, this many are loaded at most to compare them with what was seen last time.
const COMPARE: i64 = 500;
const TRIES: usize = 8;

impl Client {
    /// Brings one channel up to date.
    pub(crate) async fn refresh(&self, st: &mut State, s: &ChannelState) -> Result<()> {
        let id = s.id;
        let ch = st.chans.entry(id).or_default();
        ch.read_seq = s.read_seq;
        ch.notify = s.notify;
        let newest = ch.items.keys().next_back().copied().unwrap_or(0);
        if ch.info.is_some() && ch.version == s.version && newest >= s.last_seq && !ch.waiting && !ch.broken {
            return Ok(());
        }
        self.load_news(st, id).await?;
        if let Some(ch) = st.chans.get_mut(&id) {
            ch.version = s.version;
        }
        Ok(())
    }

    pub(crate) async fn info(&self, st: &mut State, id: ChannelId) -> Result<ChannelInfo> {
        let mut info: ChannelInfo = self.http.get(&format!("/v1/channels/{id}")).await?;
        if info.id != id {
            return Err(Error::Offline("unexpected answer".into()));
        }
        // The level decides whether messages get encrypted. A server must not lower it, not even
        // after a restart or for a new device.
        let tampered = st.compare(&mut info);
        let ch = st.chans.entry(id).or_default();
        ch.tampered = tampered;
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
        st.take_stock(id);
        let ch = st.chans.entry(id).or_default();
        let seen = ch.items.keys().next_back().copied();
        let applied = st.crypto_seq.get(&id).copied().unwrap_or(0);
        // After a long absence only the newest part is loaded; the rest follows when scrolling back.
        let mut after = seen.unwrap_or(0).max((info.last_seq - PAGE).max(0));
        if seen.is_some_and(|s| info.last_seq - s <= FAR_BEHIND) {
            after = seen.unwrap_or(0);
        } else {
            // What this device saw last time is compared with what the server says now.
            if seen.is_none() && let Some(m) = st.known.get(&id).and_then(|k| k.seen.iter().filter(|s| s.own && info.last_seq - s.mark.seq <= COMPARE).map(|s| s.mark.seq).min()) { after = after.min(m); }
            ch.items.clear();
        }
        if !ch.loaded || ch.items.is_empty() {
            ch.from = after + 1;
            ch.loaded = true;
        }
        if info.level == SecurityLevel::Protected && !ch.links_loaded {
            let l: Vec<EpochLinkPayload> = self.http.get(&format!("/v1/channels/{id}/links")).await?;
            ch.links_loaded = true;
            for l in l { st.add_link(id, l); }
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
                    st.add_link(id, l);
                }
                fresh.push(e);
            }
            if !more {
                break;
            }
        }
        if e2ee {
            let member = info.role_of(st.me()).is_some();
            // Also if an earlier attempt to follow failed: then this device is behind.
            let behind = |st: &State| info.epoch.is_some_and(|e| st.device.epoch(id).is_none_or(|have| have < e));
            if member && (broken || behind(st) || (info.epoch.is_none() && st.device.epoch(id).is_none())) {
                if info.epoch.is_none() && &info.created_by == st.me() {
                    self.set_up(st, id).await?;
                } else if info.epoch.is_some() {
                    self.join_alone(st, id).await?;
                    // After a new start nobody else is there who could let this device in.
                    let alone = !info.is_partial() && info.invited.is_empty() && info.members.iter().all(|m| &m.user == st.me());
                    if alone && st.chans[&id].waiting && may_renew(&info, st.user.role, st.me()) {
                        return Box::pin(self.renew(st, id)).await;
                    }
                }
            }
            if st.device.epoch(id).is_some() && !behind(st) {
                // Also when somebody else let this device in.
                let ch = st.chans.entry(id).or_default();
                (ch.waiting, ch.broken) = (false, false);
            }
            st.learn_current(id)?;
            st.unroll(id);
            if info.level == SecurityLevel::Protected && st.sound(id) {
                self.repair_links(st, id).await?;
            }
        }
        st.crypto_seq.insert(id, after.max(applied));
        let commits: Vec<_> = fresh.iter().filter(|e| e.kind == EventKind::Commit).filter_map(|e| Some((e.payload.get("epoch")?.as_u64()?, e.seq, e.at))).collect();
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
        if e2ee {
            st.note_turn(id, &commits);
            st.compare_log(id, info.last_seq);
        }
        if e2ee && st.device.epoch(id).is_some() && let Err(e @ Error::Offline(_)) = self.tidy(st, id).await {
            return Err(e); // Anything else is said when somebody writes.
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
                    (i.content, i.problem, i.log) = (None, None, None);
                }
            }
            let i = st.read(e);
            st.count_noise(&i);
            st.insert(i);
        }
    }

    /// Applies one change of the encryption group. `false` means this device lost track.
    fn follow(&self, st: &mut State, id: ChannelId, e: &Event) -> bool {
        let Ok(p) = serde_json::from_value::<CommitPayload>(e.payload.clone()) else { return false };
        let have = st.device.epoch(id);
        if let Some(have) = have {
            if p.epoch <= have { return true }
            if p.epoch == have + 1 && !p.commit.0.is_empty() {
                let _ = st.device.abandon(id);
                let before = st.device.members(id).unwrap_or_default();
                if let Ok(a) = st.device.apply(id, &p.commit) {
                    // Without the group, this device knows that it is out and can be let in again.
                    if a.evicted && st.device.forget(id).is_err() { return false }
                    return st.settle(id, &before, a.by.as_ref()).is_ok() && st.learn_current(id).is_ok();
                }
            }
        }
        match p.welcome {
            Some(w) if p.welcome_for.contains(&st.device.id()) => self.welcomed(st, id, &w, have.is_some()).unwrap_or(false),
            // Not in the group (yet); handled after all changes were seen. Whoever was in it lost track.
            _ => have.is_none(),
        }
    }
    /// Joins with a welcome message. A group this device is in gives way only to one in which it
    /// knows everybody: the server could have made up the new one.
    fn welcomed(&self, st: &mut State, id: ChannelId, w: &B64, has: bool) -> Result<bool> {
        let (old, known) = (st.device.keep()?, st.known.get(&id).cloned());
        let by = st.device.join(id, w)?;
        st.vet(id, &by)?;
        if has && !st.sound(id) {
            st.device.back(old)?;
            st.known.extend(known.map(|k| (id, k)));
            return Ok(false);
        }
        st.learn_current(id)?;
        Ok(true)
    }

    /// A device that joined on its own could not always link to the epoch before. Whoever knows
    /// both keys adds the link, so that newcomers see the whole history.
    async fn repair_links(&self, st: &mut State, id: ChannelId) -> Result<()> {
        for (epoch, sealed) in st.missing_links(id) {
            let ev = SendEvent::EpochLink { id: EventId::new(), payload: EpochLinkPayload { epoch, sealed: sealed.clone() } };
            match self.http.call::<_, Value>(Method::POST, &format!("/v1/channels/{id}/events"), &ev).await {
                Ok(_) => st.add_link(id, EpochLinkPayload { epoch, sealed }),
                Err(Error::Offline(e)) => return Err(Error::Offline(e)),
                Err(_) => {} // For example, not a member any more. Once is enough.
            }
            st.chans.entry(id).or_default().linked.insert(epoch);
        }
        Ok(())
    }

    fn post(change: &GroupChange, base: Option<u64>, link: Option<B64>, members: Vec<MemberChange>) -> PostCommit {
        PostCommit {
            base_epoch: base, link, members, renew: false, group_info: change.group_info.clone(),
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
            Ok(()) => {
                let own = st.device.certificate.clone();
                st.vet(id, &own)?;
                st.learn_current(id)
            }
            // Another device of the same person was faster.
            Err(e) if e.is(ErrorCode::StaleEpoch) => {
                st.device.forget(id)?;
                self.join_alone(st, id).await
            }
            Err(e) => Err(e),
        }
    }

    /// Joins with the help of another device of the same person that is already in the group. If
    /// that fails, everything stays as it was.
    async fn join_alone(&self, st: &mut State, id: ChannelId) -> Result<()> {
        let level = st.chans[&id].info.as_ref().map(|i| i.level);
        for _ in 0..TRIES {
            let g: GroupInfoResponse = self.http.get(&format!("/v1/channels/{id}/group-info")).await?;
            // Somebody has just added this device, and the invitation is among the news that come
            // next. Going in alone now would mean to miss what was written in between.
            let read = st.chans[&id].info.as_ref().and_then(|i| i.epoch);
            if st.device.epoch(id).is_none() && read.is_some_and(|e| e < g.epoch) && st.device.is_in(&g.group_info) {
                st.chans.entry(id).or_default().waiting = true;
                return Ok(());
            }
            let (old, known) = (st.device.keep()?, st.known.get(&id).cloned());
            let (c, by) = match st.device.join_by_itself(id, &g.group_info) {
                Ok(c) => c,
                Err(relay_crypto::CryptoError::NoGroup) => {
                    st.chans.entry(id).or_default().waiting = true;
                    return Ok(());
                }
                // What the server has is damaged. Earlier messages stay readable.
                Err(_) => {
                    st.chans.entry(id).or_default().broken = true;
                    return Ok(());
                }
            };
            st.vet(id, &by)?;
            // The key from before goes only to people who belong here.
            let link = match (level, st.key(id, g.epoch)) {
                (Some(SecurityLevel::Protected), Some(prev)) if st.sound(id) => Some(message::seal_link(id, c.epoch, &st.device.epoch_key(id)?, prev)),
                _ => None,
            };
            self.save(st).await?;
            match self.post_commit(id, &Self::post(&c, Some(g.epoch), link, vec![])).await {
                Ok(()) => {
                    let ch = st.chans.entry(id).or_default();
                    (ch.waiting, ch.broken) = (false, false);
                    return st.learn_current(id);
                }
                Err(e) => {
                    st.device.back(old)?;
                    st.known.extend(known.map(|k| (id, k)));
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
        let before = st.device.members(id)?;
        let c = st.device.change(id, add, |c| drop(st, c))?;
        let next = st.device.next_epoch_key(id)?;
        let protected = st.chans.get(&id).and_then(|c| c.info.as_ref()).is_some_and(|i| i.level == SecurityLevel::Protected);
        let link = if protected { Some(message::seal_link(id, c.epoch, &next, &st.device.epoch_key(id)?)) } else { None };
        self.save(st).await?;
        match self.post_commit(id, &Self::post(&c, Some(base), link, members)).await {
            Ok(()) => {
                st.device.confirm(id)?;
                st.settle(id, &before, None)?;
                st.learn_current(id)?;
                st.note_turn(id, &[]);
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
    /// that takes an encrypted request by a member. `true`: this device is up to date, and there
    /// was nothing to do.
    pub(crate) async fn tidy(&self, st: &mut State, id: ChannelId) -> Result<bool> {
        let Some(mut info) = st.chans.get(&id).and_then(|c| c.info.clone()).filter(|i| i.level.is_e2ee()) else { return Ok(true) };
        let Some(epoch) = st.device.epoch(id) else { return Ok(false) };
        // A member list from before the group's last change does not know who was just added.
        // Going by it would lock them out.
        if info.epoch.is_none_or(|e| e < epoch) {
            info = self.info(st, id).await?;
        }
        if info.epoch != Some(epoch) || info.role_of(st.me()).is_none() {
            return Ok(false);
        }
        let Ok(group) = st.device.members(id) else { return Ok(false) };
        // A device of ours that this one does not know may just as well be new as removed.
        if !st.my_devices.is_empty() && group.iter().any(|c| &c.user == st.me() && !st.my_devices.contains(&c.device)) {
            self.know_devices(st).await?;
        }
        let members: Vec<UserAddr> = info.members.iter().map(|m| m.user.clone()).collect();
        // A device that was removed once comes back only if somebody adds it, not with an old state
        // of the group. Its owner stays in with the others.
        let stays = |c: &DeviceCertificate| st.known.get(&id).is_some_and(|k| group.iter().any(|g| g.user == c.user && g.identity_key == c.identity_key && !k.gone.contains(&g.device)));
        let gone: Vec<DeviceId> = if info.role_of(st.me()) > Some(Role::Reader) { group.iter().filter(|c| st.known.get(&id).is_some_and(|k| k.gone.contains(&c.device)) && stays(c)).map(|c| c.device).collect() } else { vec![] };
        // People whose new keys the owner of this device has accepted, while their old ones are still in.
        let back: BTreeSet<UserAddr> = group.iter().filter(|c| &c.user != st.me() && info.role_of(&c.user).is_some() && st.pins.get(&c.user).is_some_and(|p| p.replaced(&c.identity_key))).map(|c| c.user.clone()).collect();
        let (mut add, mut returned) = (vec![], BTreeSet::new());
        if !back.is_empty() && st.may_send(id).is_ok() && (allowed(&info, st.user.role, info.role_of(st.me()), Action::AddMember) || info.kind == ChannelKind::Direct) {
            for u in back {
                let there = group.iter().any(|c| c.user == u && st.pins.get(&u).is_some_and(|p| p.is(&c.identity_key)));
                match if there { None } else { self.claim(st, &u, Some(id)).await.ok() } {
                    Some(k) if !k.devices.is_empty() => { add.push(k); returned.insert(u); }
                    _ if there => { returned.insert(u); }
                    _ => {}
                }
            }
        }
        let stale = move |st: &State, c: &DeviceCertificate| !members.contains(&c.user) || gone.contains(&c.device) || (returned.contains(&c.user) && st.pins.get(&c.user).is_some_and(|p| p.replaced(&c.identity_key))) || (&c.user == st.me() && !st.my_devices.is_empty() && !st.my_devices.contains(&c.device));
        let invited: Vec<_> = st.invited(id).into_iter().filter(|u| info.role_of(u).is_some() && !group.iter().any(|c| c.user == *u)).collect();
        if !invited.is_empty() && st.may_send(id).is_ok() && (allowed(&info, st.user.role, info.role_of(st.me()), Action::AddMember) || info.kind == ChannelKind::Direct) {
            for u in invited {
                if let Ok(k) = self.claim(st, &u, Some(id)).await && !k.devices.is_empty() {
                    add.push(k);
                }
            }
        }
        if add.is_empty() && !group.iter().any(|c| c.device != st.device.id() && stale(st, c)) {
            return Ok(true);
        }
        if !self.try_change(st, id, &add, &stale, vec![]).await? {
            // Look again who is a member now; this comes back here if there is still something to do.
            Box::pin(self.catch_up(st, id)).await?;
        }
        Ok(false)
    }

    /// These people belong in the channel, although this device has not seen who added them. Call
    /// this only after somebody checked, and with the people they were shown.
    pub async fn accept_readers(&self, id: ChannelId, users: &[UserAddr]) -> Result<()> {
        let st = &mut *self.st.lock().await;
        let epoch = st.device.epoch(id);
        let mut pins = vec![];
        if let Some(k) = st.known.get_mut(&id) {
            for u in users {
                if let Some(key) = k.strangers.remove(u) {
                    k.people.insert(u.clone(), key.clone());
                    pins.push((u.clone(), key));
                }
            }
            if k.strangers.is_empty() { k.epoch = epoch.unwrap_or(k.epoch); }
        }
        for (u, key) in pins { st.pin(&u, &key); }
        st.learn_current(id)?;
        self.catch_up(st, id).await
    }
    /// Sets up the encryption anew if the group on the server is damaged. Everybody on the member
    /// list gets in with the keys that are known for them. Earlier messages stay readable for those
    /// who can read them now.
    pub async fn renew_encryption(&self, id: ChannelId) -> Result<()> {
        self.renew(&mut *self.st.lock().await, id).await
    }
    async fn renew(&self, st: &mut State, id: ChannelId) -> Result<()> {
        let info = self.info(st, id).await?;
        if !info.level.is_e2ee() || !may_renew(&info, st.user.role, st.me()) {
            return Err(Error::Invalid("not_allowed", "only channel administrators can set up the encryption anew"));
        }
        if st.chans[&id].tampered { st.may_send(id)?; }
        let past = info.epoch.ok_or(Error::Waiting)?.max(st.device.epoch(id).unwrap_or(0));
        let (mut now, mut later) = (vec![], vec![]);
        for m in &info.members {
            let mut k = self.claim(st, &m.user, Some(id)).await?;
            k.devices.retain(|d| d.device != st.device.id());
            if &m.user != st.me() && k.devices.is_empty() { later.push(m.user.clone()) } else if !k.devices.is_empty() { now.push(k) }
        }
        let (old, known) = (st.device.keep()?, st.known.get(&id).cloned());
        let c = st.device.renew_group(id, past, &now)?;
        let p = PostCommit { renew: true, ..Self::post(&c, info.epoch, None, vec![]) };
        if let Err(e) = self.post_commit(id, &p).await {
            st.device.back(old)?;
            return Err(e);
        }
        st.device.confirm(id)?;
        let own = st.device.certificate.clone();
        if let Some(k) = st.known.get_mut(&id) { k.epoch = 0; }
        st.vet(id, &own)?;
        if let (Some(k), Some(was)) = (st.known.get_mut(&id), known) { k.since = was.since; }
        st.chans.entry(id).or_default().broken = false;
        st.learn_current(id)?;
        self.catch_up(st, id).await?;
        for user in later {
            self.send_locked(st, id, EventId::new(), Content::Invite { user }).await?;
        }
        self.catch_up(st, id).await
    }

    // ---- Reading ----

    pub async fn timeline(&self, id: ChannelId) -> Timeline {
        let st = self.st.lock().await;
        st.chans.get(&id).map_or(Timeline { messages: vec![], has_older: false }, |c| timeline(&st, c))
    }
    /// A number for the newest events of an encrypted conversation. Whoever reads out the same one
    /// sees the same. Comes with the time of the newest event.
    pub async fn comparison(&self, id: ChannelId) -> Option<Comparison> {
        let st = self.st.lock().await;
        let (number, at) = crate::transcript::number(id, st.chans.get(&id).filter(|_| st.encrypted(id).is_some())?)?;
        Some(Comparison { number, at })
    }
    /// The owner of this device has looked into what did not fit. The places stay marked.
    pub async fn settle_doubts(&self, id: ChannelId) -> Result<()> {
        let st = &mut *self.st.lock().await;
        if let Some(k) = st.known.get_mut(&id) { k.doubts.iter_mut().for_each(|d| d.settled = true); }
        self.save(st).await
    }
    pub async fn load_older(&self, id: ChannelId) -> Result<()> {
        let st = &mut *self.st.lock().await;
        self.older(st, id, PAGE).await?;
        self.look_back(st, id);
        Ok(())
    }
    /// Earlier messages were loaded: they are compared as well.
    pub(crate) fn look_back(&self, st: &mut State, id: ChannelId) {
        st.compare_log(id, 0);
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
                self.look_back(st, id);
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

    /// Searches everywhere: the server searches open channels if the person allows that, this device
    /// everything else. Conversations in the archive only count with `archive`.
    pub async fn search(&self, q: &str, archive: bool) -> Result<Vec<SearchResult>> {
        let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return Ok(vec![]);
        }
        // What somebody searches for says a lot. Without an open channel the server learns nothing.
        let ask = { let st = self.st.lock().await; st.prefs.now.server_search != Some(false) && st.chans.values().filter_map(|c| c.info.as_ref()).any(|i| !i.level.is_e2ee()) };
        let hits: Vec<SearchHit> = if ask { self.http.get(&format!("/v1/search?q={}", escape(q))).await? } else { vec![] };
        let st = &mut *self.st.lock().await;
        let away: Vec<ChannelId> = st.chans.iter().filter(|(id, c)| channel(st, **id, c).is_some_and(|c| c.archived)).map(|(id, _)| *id).collect();
        let mut out: Vec<SearchResult> = vec![];
        // In encrypted channels the server finds nothing. If it says so, it made that up.
        for h in hits.into_iter().filter(|h| (archive || !away.contains(&h.event.channel)) && st.encrypted(h.event.channel).is_none() && !st.blocks(&h.event.sender)) {
            let info = st.chans.get(&h.event.channel);
            if let Some(Content::Text { body, .. }) = st_content(&h.event) {
                out.push(SearchResult { channel: h.event.channel, channel_title: h.channel_name, archived: away.contains(&h.event.channel), id: h.event.id, at: h.event.at, sender_name: name(info, &h.event.sender), body });
            }
        }
        let secret: Vec<ChannelId> = st.chans.iter().filter(|(id, c)| (archive || !away.contains(id)) && c.info.as_ref().is_some_and(|i| i.level.is_e2ee() || !ask)).map(|(id, _)| *id).collect();
        for id in secret {
            while self.older(st, id, 500).await? {}
            self.look_back(st, id);
            let (Some(ch), me) = (st.chans.get(&id), st.me()) else { continue };
            let channel_title = ch.info.as_ref().map(|i| title(i, me)).unwrap_or_default();
            for m in timeline(st, ch).messages {
                let text = format!("{} {}", m.body, m.attachments.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(" ")).to_lowercase();
                if m.system.is_none() && !m.hidden && words.iter().all(|w| text.contains(w.as_str())) {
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
            Ok(()) => {
                let _ = self.catch_up(st, id).await;
                // Whoever writes to somebody in private knows them.
                let others: Vec<UserAddr> = st.chans.get(&id).and_then(|c| c.info.as_ref()).filter(|i| i.kind == ChannelKind::Direct).map(|i| i.members.iter().map(|m| m.user.clone()).filter(|u| !st.is_contact(u)).collect()).unwrap_or_default();
                for user in others { let _ = self.change_prefs_in(st, Change::Contact { user, at: Some(chrono::Utc::now()) }).await; }
            }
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
            st.may_send(id)?;
            return self.http.call::<_, Value>(Method::POST, &path, &SendEvent::Message { id: event, content }).await.map(|_| ());
        }
        let blobs = match &content {
            Content::Text { attachments, .. } => attachments.iter().map(|a| a.blob).collect(),
            _ => vec![],
        };
        let mut renew = true;
        for _ in 0..TRIES {
            // First of all: with such a server there is no point in changing the group either.
            st.same_level(id)?;
            if st.device.epoch(id).is_none() {
                self.catch_up(st, id).await?;
            }
            // People who left must not be able to read what is written from now on, and nobody may
            // be in the group who does not belong there.
            if !self.tidy(st, id).await? {
                let on_server = st.chans.get(&id).and_then(|c| c.info.as_ref()).and_then(|i| i.epoch);
                if on_server != st.device.epoch(id) { self.catch_up(st, id).await?; }
                let ch = &st.chans[&id];
                if ch.broken { return Err(Error::Invalid("broken", "the encryption group of this channel is damaged")) }
                if ch.waiting { return Err(Error::Waiting) }
                continue;
            }
            st.may_send(id)?;
            if std::mem::take(&mut renew) && st.key_is_old(id) {
                match self.try_change(st, id, &[], &|_, _| false, vec![]).await {
                    Ok(_) => { self.catch_up(st, id).await?; continue }
                    Err(e @ Error::Offline(_)) => return Err(e),
                    Err(_) => {} // The message is more important.
                }
            }
            let epoch = st.device.epoch(id).ok_or(Error::Waiting)?;
            let key = st.key(id, epoch).cloned().ok_or(Error::Waiting)?;
            let log = st.next_log(id);
            let payload = message::seal_content(&st.device, &key, id, epoch, event, &content, log.as_ref())?;
            match self.http.call::<_, Value>(Method::POST, &path, &SendEvent::Encrypted { id: event, payload, blobs: Vec::clone(&blobs) }).await {
                Ok(_) => {
                    if let Some(k) = st.known.get_mut(&id) { k.sent += 1; }
                    return Ok(());
                }
                Err(e) if e.is(ErrorCode::StaleEpoch) => self.catch_up(st, id).await?,
                Err(e) => return Err(e),
            }
        }
        Err(Error::Offline("the channel is very busy".into()))
    }
    pub async fn delete(&self, id: ChannelId, event: EventId) -> Result<()> {
        let st = &mut *self.st.lock().await;
        // Who deletes signs for it. Without a key, others see that nobody has.
        let key = st.device.epoch(id).filter(|_| st.sound(id)).and_then(|e| Some((e, st.key(id, e)?)));
        let digest = st.chans.get(&id).and_then(|c| c.items.values().find(|i| i.event.id == event)?.digest).map(|d| d.to_vec().into());
        let proof = key.map(|(epoch, k)| message::seal_deletion(&st.device, k, id, epoch, &Deletion { target: event, digest })).transpose()?;
        self.http.call::<_, Value>(Method::DELETE, &format!("/v1/channels/{id}/events/{event}"), &DeleteMessage { proof }).await?;
        self.catch_up(st, id).await
    }
    pub async fn typing(&self, id: ChannelId) -> Result<()> {
        self.http.call(Method::POST, &format!("/v1/channels/{id}/typing"), &Value::Null).await
    }

    /// Encrypts (if the channel does) and uploads a file. Send the result as part of a message.
    /// Unless it is to stay as it is (`original`) or the person has switched that off, it loses what
    /// it says about place, time and device.
    pub async fn upload(&self, id: ChannelId, name: &str, mime: &str, alt: Option<String>, mut data: Vec<u8>, original: bool) -> Result<Attachment> {
        if !original && self.st.lock().await.prefs.now.strip != Some(false) { scrub::clean(&mut data); }
        let (server, max, level) = {
            let st = self.st.lock().await;
            st.may_send(id)?;
            (st.server.server.clone(), st.server.max_upload_bytes, st.chans.get(&id).and_then(|c| c.info.as_ref()).map(|i| i.level).ok_or(Error::Waiting)?)
        };
        let size = data.len() as u64;
        if attachment::sealed_size(size) > max {
            return Err(Error::Invalid("file_too_large", "the file is too large"));
        }
        let key = level.is_e2ee().then(Key::generate);
        let sha256 = Some(relay_crypto::log::checksum(&data).to_vec().into());
        let data = match &key {
            Some(k) => attachment::seal_file(k, &data),
            None => data,
        };
        let r: Value = self.http.upload(&format!("/v1/channels/{id}/files"), data).await?;
        let blob = r["blob"].as_str().and_then(|b| b.parse().ok()).ok_or_else(|| Error::Offline("unexpected answer".into()))?;
        Ok(Attachment { blob, server, name: name.into(), mime: mime.into(), size, key: key.map(|k| k.as_bytes().as_slice().into()), sha256, alt: alt.filter(|a| !a.trim().is_empty()) })
    }
    pub async fn download(&self, id: ChannelId, a: &Attachment) -> Result<Vec<u8>> {
        let b = self.http.bytes(&format!("/v1/files/{}?channel={id}&server={}", a.blob, escape(&a.server)), a.size as usize).await?;
        let b = match &a.key {
            Some(k) => attachment::open_file(&Key::from_slice(&k.0)?, &b)?,
            None => b,
        };
        // Everybody in the channel knows the key, so it does not prove who made the file.
        if a.sha256.as_ref().is_some_and(|s| s.0 != relay_crypto::log::checksum(&b)) {
            return Err(Error::Invalid("file_changed", "this is not the file that was sent"));
        }
        Ok(b)
    }
    /// Like `download`, for showing the file at once: refuses what would bring the device to a halt.
    pub async fn view(&self, id: ChannelId, a: &Attachment) -> Result<Vec<u8>> {
        let b = self.download(id, a).await?;
        if crate::measure::fits(&b) { Ok(b) } else { Err(Error::Invalid("too_large_to_show", "the picture or film is too large to show")) }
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
            let have = st.chans.iter().find(|(_, c)| c.info.as_ref().is_some_and(|i| {
                let mut all: Vec<&UserAddr> = i.members.iter().map(|m| &m.user).chain(i.invited.iter().map(|i| &i.user)).collect();
                all.sort();
                i.kind == ChannelKind::Direct && all.into_iter().eq(want.iter())
            }));
            if let Some((id, _)) = have {
                return Ok(*id);
            }
        }
        let mut info: ChannelInfo = self.http.call(Method::POST, "/v1/channels", &r).await?;
        let id = info.id;
        // What was asked for counts, not what the server makes of it.
        let same = (info.kind, info.level, info.visibility, info.federated) == (r.kind, r.level, r.visibility, r.federated)
            && info.keys_stay == r.keys_stay && info.hub == st.server.server && &info.created_by == st.me() && st.encrypted(id).is_none() && !st.chans.contains_key(&id);
        if !same || st.compare(&mut info) {
            return Err(Error::Invalid("level_changed", "the server created another channel than the one asked for"));
        }
        let inside: Vec<UserAddr> = info.members.iter().map(|m| m.user.clone()).collect();
        st.chans.entry(id).or_default().info = Some(info);
        if r.level.is_e2ee() {
            self.set_up(st, id).await?;
            let mut add = vec![];
            let mut later = vec![];
            let me = st.me().clone();
            for u in r.members.iter().filter(|u| **u != me) {
                // Who was asked first gets in with one of our devices after saying yes.
                let k = if inside.contains(u) { Some(self.claim(st, u, Some(id)).await?).filter(|k| !k.devices.is_empty()) } else { None };
                match k { Some(k) => add.push(k), None => later.push(u.clone()) }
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
            // The server knows who has to be asked first. Only the others get the keys right away.
            for u in users {
                self.http.call::<_, Value>(Method::PUT, &format!("/v1/channels/{id}/members"), &change(u)).await?;
            }
            self.catch_up(st, id).await?;
            let info = self.info(st, id).await?;
            for part in users.chunks(50) {
                let (mut now, mut later) = (vec![], vec![]);
                for u in part {
                    let asked = info.invited.iter().any(|i| i.user == *u);
                    let k = if asked { None } else { Some(self.claim(st, u, Some(id)).await?).filter(|k| !k.devices.is_empty()) };
                    match k { Some(k) => now.push(k), None => later.push(u) }
                }
                if !now.is_empty() { self.change_group(st, id, &now, &|_, _| false, vec![]).await?; }
                for u in later { self.send_locked(st, id, EventId::new(), Content::Invite { user: u.clone() }).await?; }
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
        let k = self.accept(st, user, Some(id)).await?;
        if k.devices.is_empty() {
            return Err(Error::Invalid("no_device", "this person has no device yet; try again once they are signed in"));
        }
        let (u, new) = (user.clone(), k.identity_key.clone());
        if !st.device.members(id)?.iter().any(|c| c.user == u && c.identity_key == new) {
            self.change_group(st, id, &[k], &move |_, c| c.user == u && c.identity_key != new, vec![]).await?;
        }
        self.catch_up(st, id).await?;
        self.let_back(st, user).await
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
        let r = Report { channel: Some(id), event: Some(event), reason: reason.into(), ..self.evidence(id, if include_text { std::slice::from_ref(&event) } else { &[] }).await };
        self.http.call(Method::POST, "/v1/reports", &r).await
    }
    /// Reports a person, with some of their messages if somebody chooses to.
    pub async fn report_person(&self, user: &UserAddr, id: Option<ChannelId>, events: &[EventId], reason: &str) -> Result<()> {
        let mut r = match id { Some(id) => self.evidence(id, events).await, None => Report { channel: None, event: None, accused: None, reason: String::new(), excerpt: None, events: vec![], evidence: vec![] } };
        // The channel of a request is none this person could see into.
        if r.events.is_empty() && r.evidence.is_empty() { r.channel = None; }
        (r.accused, r.reason) = (Some(user.clone()), reason.to_owned());
        self.http.call(Method::POST, "/v1/reports", &r).await
    }
    /// Messages in a form that the server can check: with the signature of whoever wrote them, but
    /// without the key of the conversation.
    async fn evidence(&self, id: ChannelId, events: &[EventId]) -> Report {
        let st = self.st.lock().await;
        let mut r = Report { channel: Some(id), event: None, accused: None, reason: String::new(), excerpt: None, events: vec![], evidence: vec![] };
        let Some(ch) = st.chans.get(&id) else { return r };
        for i in ch.items.values().filter(|i| events.contains(&i.event.id)).take(MAX_EVIDENCE) {
            if i.event.kind == EventKind::Message { r.events.push(i.event.id); }
            if let Ok(p) = serde_json::from_value::<EncryptedPayload>(i.event.payload.clone()) && i.event.kind == EventKind::Encrypted { r.evidence.extend(st.reveal(id, i.event.id, &p)); }
        }
        r
    }
}

/// Who may set up the encryption of a channel anew.
pub(crate) fn may_renew(info: &ChannelInfo, role: ServerRole, me: &UserAddr) -> bool {
    let mine = info.role_of(me);
    mine.is_some() && (info.kind == ChannelKind::Direct || allowed(info, role, mine, Action::ChangeSettings))
}

fn st_content(e: &Event) -> Option<Content> {
    serde_json::from_value(e.payload.clone()).ok()
}
