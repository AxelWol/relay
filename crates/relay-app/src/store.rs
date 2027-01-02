//! What is on screen, and the actions that change it.

use crate::{dom, platform, texts::{self, LANG}};
use dioxus::{core::Runtime, prelude::*};
use relay_client::{Client, Error, Result, view::{ChannelView, Snapshot, Timeline}};
use relay_proto::{ChannelId, Content, EventId, UserAddr};
use serde_json::Value;
use std::{cell::RefCell, future::Future, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase { Loading, Elsewhere, Broken, WrongKey, Out, In }

pub static PHASE: GlobalSignal<Phase> = Signal::global(|| Phase::Loading);
pub static ONLINE: GlobalSignal<bool> = Signal::global(|| true);
pub static SNAPSHOT: GlobalSignal<Option<Snapshot>> = Signal::global(|| None);
pub static CURRENT: GlobalSignal<Option<ChannelId>> = Signal::global(|| None);
pub static TIMELINE: GlobalSignal<Option<Timeline>> = Signal::global(|| None);
pub static PENDING: GlobalSignal<Vec<Outgoing>> = Signal::global(Vec::new);
/// The recovery code after registration, until the person has written it down.
pub static CODE: GlobalSignal<Option<String>> = Signal::global(|| None);
/// Answer of `/v1/me`.
pub static ME: GlobalSignal<Option<Value>> = Signal::global(|| None);
/// Read out by screen readers.
pub static LIVE: GlobalSignal<Vec<(u64, String)>> = Signal::global(Vec::new);
/// Where the reader was when they opened the conversation. What came later stays marked while they are here.
pub static MARK: GlobalSignal<Option<Mark>> = Signal::global(|| None);
/// Marked are the messages after `from`, up to `to`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mark { pub channel: ChannelId, pub from: i64, pub to: Option<i64>, read: i64 }
impl Mark {
    pub fn new(channel: ChannelId, from: i64) -> Self { Self { channel, from, to: None, read: from } }
    pub fn has(&self, seq: i64) -> bool { seq > self.from && self.to.is_none_or(|to| seq <= to) }
    /// The mark after a look at the newest message. `caught`: the reader is at the end and the window
    /// is visible. What arrives before their eyes is not new to them. What arrives while they are
    /// away or read further up is.
    pub fn look(self, last: i64, caught: bool) -> Self {
        if caught { return Self { to: self.to.or(Some(last)), read: last, ..self } }
        if self.to.is_some() && last > self.read { Self::new(self.channel, self.read) } else { self }
    }
}
/// `focus`, `visible` or `hidden`: whether somebody looks at the window.
pub static WINDOW: GlobalSignal<String> = Signal::global(|| "focus".into());
static CLIENT: GlobalSignal<Option<Arc<Client>>> = Signal::global(|| None);

/// A message on its way. It stays with its error if it could not be sent.
#[derive(Clone, PartialEq)]
pub struct Outgoing {
    pub id: u64,
    pub channel: ChannelId,
    pub text: String,
    pub mentions: Vec<UserAddr>,
    pub reply_to: Option<EventId>,
    pub files: Vec<Added>,
    pub uploading: Option<String>,
    pub error: Option<String>,
}
/// A file to send. `original`: with everything that is in it, such as the place of a photo.
#[derive(Clone, PartialEq)]
pub struct Added {
    pub file: dioxus::html::FileData,
    pub alt: String,
    pub original: bool,
    /// Whether place, time and device can be taken out of it, once that is known.
    pub found: Option<relay_client::scrub::Done>,
}
pub fn number() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
}

/// What the parts of the screen remember. Dioxus forgets it when the last holder is gone, and the
/// app would end if something was written there afterwards.
#[derive(Clone, Default)]
pub struct Hold(#[expect(dead_code, reason = "holding is all it does")] Vec<Owner<UnsyncStorage>>);
thread_local! { static HELD: RefCell<Option<Hold>> = const { RefCell::new(None) }; }
impl Hold {
    /// Of the part that is at work now and of everything around it.
    pub fn now() -> Self {
        // Work that is already held may have outlived its part of the screen, so do not look there.
        if let Some(h) = HELD.with_borrow(Clone::clone) { return h }
        let Some(runtime) = Runtime::try_current() else { return Self::default() };
        Self(std::iter::successors(runtime.try_current_scope_id(), |s| runtime.parent_scope(*s)).map(|s| runtime.scope_owner(s)).collect())
    }
    pub fn during<T>(&self, f: impl FnOnce() -> T) -> T {
        let before = HELD.replace(Some(self.clone()));
        let r = f();
        HELD.set(before);
        r
    }
}

/// Runs work that has to finish even if the part of the screen that started it closes.
/// Not for work without an end: it would keep everything that was typed there.
pub fn go(f: impl Future<Output = ()> + 'static) {
    let (hold, mut f) = (Hold::now(), Box::pin(f));
    dioxus::core::spawn_forever(std::future::poll_fn(move |cx| hold.during(|| f.as_mut().poll(cx))));
}

pub fn client() -> Result<Arc<Client>> {
    CLIENT.peek().clone().ok_or(Error::Invalid("unauthorized", "not signed in"))
}
/// The address of the server, for links.
pub fn base() -> String { client().map(|c| c.address().to_owned()).unwrap_or_default() }
pub fn me() -> Option<UserAddr> { SNAPSHOT.read().as_ref().map(|s| s.me.user.clone()) }
pub fn channel(id: ChannelId) -> Option<ChannelView> { SNAPSHOT.read().as_ref()?.channels.iter().find(|c| c.id == id).cloned() }
pub fn announce(text: String) {
    let id = number();
    LIVE.write().push((id, text));
    go(async move { platform::sleep(8000).await; LIVE.write().retain(|(i, _)| *i != id); });
}

pub fn boot(steal: bool) {
    *PHASE.write() = Phase::Loading;
    go(async move {
        let lost = || { *CLIENT.write() = None; *PHASE.write() = Phase::Elsewhere; };
        if !platform::lock(steal, lost).await {
            *PHASE.write() = Phase::Elsewhere;
            return;
        }
        let r = async { Client::resume(platform::storage().await?).await }.await;
        match r {
            Ok(Some(c)) => signed_in(c).await,
            Ok(None) => *PHASE.write() = Phase::Out,
            Err(e) => {
                eprintln!("{e}");
                *PHASE.write() = if e.code() == "wrong_key" { Phase::WrongKey } else { Phase::Broken };
            }
        }
    });
}
pub async fn signed_in(c: Client) {
    let c = Arc::new(c);
    *CLIENT.write() = Some(c.clone());
    c.set_open(*WINDOW.peek() != "hidden");
    refresh().await;
    *PHASE.write() = Phase::In;
    dioxus::core::spawn_forever(follow(c));
    let _ = load_me().await;
}
pub async fn load_me() -> Result<()> {
    let v = api("GET", "/v1/me", Value::Null).await?;
    *ME.write() = Some(v);
    Ok(())
}
/// Signs out. `follow` stops first: the server ends its request at once, and it must not clean up a
/// second time while somebody already signs in again.
pub async fn sign_out(c: Arc<Client>) {
    *CLIENT.write() = None;
    let _ = c.logout().await;
    signed_out();
}
pub fn signed_out() {
    *CLIENT.write() = None;
    *PHASE.write() = Phase::Out;
    *SNAPSHOT.write() = None;
    *TIMELINE.write() = None;
    *CURRENT.write() = None;
    *ME.write() = None;
    *CODE.write() = None;
    *MARK.write() = None;
    PENDING.write().clear();
    crate::lock::set(None);
}

/// Waits for news from the server as long as somebody is signed in.
async fn follow(c: Arc<Client>) {
    let mut pause = 1000;
    let same = |c: &Arc<Client>| CLIENT.peek().as_ref().is_some_and(|x| Arc::ptr_eq(x, c));
    while same(&c) {
        match c.poll(25).await {
            Ok(changed) => {
                pause = 1000;
                if !*ONLINE.peek() { *ONLINE.write() = true; }
                if changed && same(&c) { refresh().await; }
                // Also without news: what waits for its hour or day may be due.
                notices().await;
            }
            Err(e) if !same(&c) || e.code() == "moved" => return,
            Err(e) if e.code() == "unauthorized" => {
                sign_out(c).await;
                return;
            }
            Err(_) => {
                if *ONLINE.peek() { *ONLINE.write() = false; }
                platform::sleep(pause).await;
                pause = (pause * 2).min(30_000);
            }
        }
    }
}

/// Reads the newest state of the client and changes only what is different.
pub async fn refresh() {
    let Ok(c) = client() else { return };
    let (s, current, t) = loop {
        let asked = *CURRENT.peek();
        let s = c.snapshot().await;
        let current = asked.filter(|id| s.channels.iter().any(|c| c.id == *id));
        let t = match current { Some(id) => Some(c.timeline(id).await), None => None };
        if client().is_err() { return } // signed out meanwhile
        // What was opened meanwhile may be too new for this snapshot. That does not mean it is gone.
        if *CURRENT.peek() == asked { break (s, current, t) }
    };
    look_of(&s.prefs);
    if SNAPSHOT.peek().as_ref().is_none_or(|o| (&o.server.colors, &o.server.logo) != (&s.server.colors, &s.server.logo)) { crate::auth::apply_brand(&s.server); }
    if SNAPSHOT.peek().as_ref() != Some(&s) { *SNAPSHOT.write() = Some(s); }
    let before = MARK.peek().as_ref().map(|m| m.channel);
    if before != current {
        let mark = SNAPSHOT.peek().iter().flat_map(|s| &s.channels).find(|c| Some(c.id) == current).map(|c| Mark::new(c.id, c.read_seq));
        *MARK.write() = mark;
    }
    if *CURRENT.peek() != current { *CURRENT.write() = current; }
    if *TIMELINE.peek() != t { *TIMELINE.write() = t; }
}
/// Colours and language chosen on another device.
fn look_of(p: &relay_client::prefs::Prefs) {
    let mut new = false;
    if let Some(x) = p.theme.as_deref().filter(|x| ["auto", "light", "dark"].contains(x)) && platform::setting("theme").unwrap_or_else(|| "auto".into()) != x {
        platform::set_setting("theme", x);
        new = true;
    }
    if let Some(l) = p.language.as_deref().and_then(texts::Lang::known) && *texts::LANG.peek() != l { crate::auth::set_language(l); }
    if new { crate::auth::apply_look(); }
}
/// Changes a personal setting, which all devices of this person share.
pub async fn prefer(c: relay_client::prefs::Change) -> Result<()> {
    let r = client()?.change_prefs(c).await;
    refresh().await;
    r
}
/// Notices of the operating system: where there is something new and how much, never the text.
async fn notices() {
    let Ok(c) = client() else { return };
    if !platform::may_notify() { return }
    let reading = CURRENT.peek().filter(|_| *WINDOW.peek() == "focus");
    // Behind the app lock, a notice does not even say where it is.
    let locked = crate::lock::is_locked();
    for n in c.notices(reading).await { platform::notice(if locked { "Relay" } else { &n.title }, &texts::tn("notice.count", n.count, &[]), n.channel); }
}
/// Somebody looks at the window, or stopped doing so.
pub fn window_state(state: String) {
    if state == "hidden" {
        // Who comes back sees what arrived meanwhile.
        let last = TIMELINE.peek().as_ref().and_then(|t| t.messages.last()).map(|m| m.seq);
        let ch = *CURRENT.peek();
        if let (Some(c), Some(seq)) = (ch, last) { *MARK.write() = Some(Mark::new(c, seq)); }
    }
    // Others see that somebody is typing only while the app is open, and so does this person.
    if let Ok(c) = client() { c.set_open(state != "hidden"); }
    crate::lock::look();
    if state == "focus" { go(platform::learn_wifi()); }
    *WINDOW.write() = state;
    // The phone may have been set to dark meanwhile.
    if cfg!(target_os = "android") { crate::auth::apply_look(); }
}
pub async fn open(id: Option<ChannelId>) {
    *TIMELINE.write() = None;
    *CURRENT.write() = id;
    refresh().await;
}
/// Opens the conversation with the welcome bot. `again`: it repeats its first message.
pub async fn ask_bot(again: bool) -> Result<()> {
    let id = client()?.welcome(LANG.peek().code(), again).await?;
    open(Some(id)).await;
    Ok(())
}
/// Loads history until a certain message is there, then moves to it.
pub async fn open_at(channel: ChannelId, message: EventId) {
    if *CURRENT.peek() != Some(channel) { open(Some(channel)).await; }
    loop {
        let more = match TIMELINE.peek().as_ref() {
            Some(t) => t.has_older && !t.messages.iter().any(|m| m.id == message),
            None => false,
        };
        let Ok(c) = client() else { return };
        if !more || *CURRENT.peek() != Some(channel) || c.load_older(channel).await.is_err() { break }
        refresh().await;
    }
    platform::sleep(50).await;
    dom::relay_to(&format!("m-{message}"));
}
pub async fn api(method: &str, path: &str, body: Value) -> Result<Value> { client()?.api(method, path, &body).await }
pub async fn get<T: serde::de::DeserializeOwned>(path: &str) -> Result<T> {
    serde_json::from_value(api("GET", path, Value::Null).await?).map_err(|_| Error::Invalid("unknown", "unexpected answer of the server"))
}

pub fn post(mut m: Outgoing) {
    m.error = None;
    m.uploading = None;
    { let mut p = PENDING.write(); p.retain(|x| x.id != m.id); p.push(m.clone()); }
    let update = |id: u64, f: &dyn Fn(&mut Outgoing)| if let Some(x) = PENDING.write().iter_mut().find(|x| x.id == id) { f(x) };
    go(async move {
        let r = async {
            let c = client()?;
            let mut attachments = vec![];
            for Added { file: f, alt, original, .. } in &m.files {
                update(m.id, &|x| x.uploading = Some(f.name()));
                let data = f.read_bytes().await.map_err(|_| Error::Invalid("file", "the file could not be read"))?;
                let mime = platform::mime(f);
                attachments.push(c.upload(m.channel, &f.name(), &mime, Some(alt.trim().to_owned()).filter(|a| !a.is_empty()), data.to_vec(), *original).await?);
            }
            c.send(m.channel, Content::Text { body: m.text.clone(), reply_to: m.reply_to, mentions: m.mentions.clone(), attachments }).await
        }.await;
        match r {
            Ok(_) => { refresh().await; discard(m.id); }
            Err(e) => { let e = texts::error(&e); update(m.id, &|x| { x.error = Some(e.clone()); x.uploading = None; }); }
        }
    });
}
pub fn discard(id: u64) { PENDING.write().retain(|x| x.id != id); }

/// Address as people type it: short for the own server.
pub fn short(u: &UserAddr) -> String {
    let own = SNAPSHOT.peek().as_ref().is_some_and(|s| s.server.server == u.server());
    if own { format!("@{}", u.name()) } else { u.to_string() }
}
/// `kim`, `@kim` or `@kim:chat.example.org` as a full address.
pub fn address(text: &str, server: &str) -> Option<UserAddr> {
    let s = text.trim().to_lowercase();
    let s = s.strip_prefix('@').unwrap_or(&s);
    let (name, server) = s.split_once(':').unwrap_or((s, server));
    UserAddr::new(name, server).ok()
}
fn addressed(text: &str) -> Vec<&str> {
    text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '!' | '?' | '"')).map(|w| w.trim_end_matches(['.', ':', '-'])).filter(|w| w.starts_with('@')).collect()
}
/// Mentioned people in a channel that is so large that this device does not know everybody.
pub async fn mentions_in(channel: ChannelId, text: &str, own: &str) -> Vec<UserAddr> {
    let mut users: Vec<_> = addressed(text).into_iter().filter_map(|w| address(w, own)).map(|u| u.to_string()).collect();
    users.sort();
    users.dedup();
    if users.is_empty() { return vec![] }
    let list = relay_client::http::escape(&users[..users.len().min(50)].join(","));
    let found = get::<relay_proto::Page<relay_proto::Member>>(&format!("/v1/channels/{channel}/members?limit=200&users={list}")).await;
    found.map(|p| p.items.into_iter().map(|m| m.user).collect()).unwrap_or_default()
}
/// Members whose address is written in the text.
pub fn mentions(text: &str, members: &[relay_proto::Member], own: &str) -> Vec<UserAddr> {
    let words = addressed(text);
    members.iter().map(|m| &m.user).filter(|u| words.iter().any(|w| *w == u.to_string() || (u.server() == own && w.strip_prefix('@') == Some(u.name())))).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn work_may_outlive_its_part_of_the_screen() {
        static OPEN: GlobalSignal<bool> = Signal::global(|| true);
        static SEEN: GlobalSignal<Vec<i32>> = Signal::global(Vec::new);
        thread_local! { static WAITING: RefCell<Vec<std::task::Waker>> = const { RefCell::new(vec![]) }; }
        /// Until the loop below comes round again.
        async fn turn() {
            let mut waited = false;
            std::future::poll_fn(|cx| {
                if std::mem::replace(&mut waited, true) { return std::task::Poll::Ready(()) }
                WAITING.with_borrow_mut(|w| w.push(cx.waker().clone()));
                std::task::Poll::Pending
            }).await;
        }
        fn app() -> Element { rsx! { if OPEN() { Outer {} } } }
        #[component]
        fn Outer() -> Element {
            let mut list = use_signal(Vec::new);
            // What a dialog calls when its own work is done, like loading a list again.
            let reload = crate::ui::use_later(move |n: i32| go(async move { turn().await; list.push(n); SEEN.write().extend(list()); }));
            rsx! { Inner { reload } }
        }
        #[component]
        fn Inner(reload: crate::ui::Later<i32>) -> Element {
            let mut text = use_signal(|| 1);
            use_hook(move || go(async move { turn().await; text += 1; reload.call(text()); }));
            rsx! { "{text}" }
        }
        let mut dom = VirtualDom::new(app);
        dom.rebuild_in_place();
        let round = |dom: &mut VirtualDom| {
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            while std::pin::pin!(dom.wait_for_work()).poll(&mut cx).is_ready() { dom.render_immediate(&mut dioxus::core::NoOpMutations); }
        };
        round(&mut dom);
        dom.in_runtime(|| Runtime::current().in_scope(ScopeId::ROOT, || *OPEN.write() = false));
        round(&mut dom);
        assert_eq!(dioxus_ssr::render(&dom), "");
        for _ in 0..3 {
            WAITING.take().into_iter().for_each(std::task::Waker::wake);
            round(&mut dom);
        }
        assert_eq!(dom.in_runtime(|| Runtime::current().in_scope(ScopeId::ROOT, || SEEN.read().clone())), [2]);
    }
    #[test]
    fn only_what_was_not_seen_is_new() {
        let fresh = |m: Mark, s: std::ops::RangeInclusive<i64>| s.filter(|s| m.has(*s)).collect::<Vec<_>>();
        let m = Mark::new(ChannelId::new(), 5).look(8, false);
        assert_eq!(fresh(m, 5..=8), [6, 7, 8]);
        let m = m.look(8, true).look(9, true);
        assert_eq!(fresh(m, 7..=9), [7, 8]);
        let m = m.look(9, false).look(10, false).look(11, false);
        assert_eq!(fresh(m, 8..=11), [10, 11]);
    }
    #[test]
    fn addresses_and_mentions() {
        assert_eq!(address("kim", "a.org").unwrap().to_string(), "@kim:a.org");
        assert_eq!(address(" @Kim:B.org ", "a.org").unwrap().to_string(), "@kim:b.org");
        assert!(address("kim meier", "a.org").is_none());
        let m: Vec<relay_proto::Member> = ["@kim:a.org", "@kim:b.org", "@eva:a.org"].iter()
            .map(|u| serde_json::from_value(serde_json::json!({ "user": u, "display_name": "x", "role": "member" })).unwrap()).collect();
        let found: Vec<_> = mentions("@kim, siehe @kim:b.org. Nicht x@eva", &m, "a.org").iter().map(ToString::to_string).collect();
        assert_eq!(found, ["@kim:a.org", "@kim:b.org"]);
    }
}
