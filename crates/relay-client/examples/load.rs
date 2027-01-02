//! Fills Relay servers with accounts and channels and puts them under load, with the same code
//! that the real clients use, encryption included. `deploy/pair.sh` starts it in a container.
//!
//!   load fill DIR URL URL                       1000 accounts and 100 channels on each server
//!   load run DIR [connect] [steady=SECONDS,MESSAGES_PER_SECOND] [ramp=SECONDS] [files] [search]
//!   load login URL                              how long a new device of the busiest person takes
//!
//! DIR keeps the accounts between the two. All of them have the password below, so this is only
//! for servers that nobody else can reach.

use relay_client::{storage::FileStorage, *};
use relay_proto::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::{BTreeMap, HashMap}, path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed}}, time::{Duration, Instant}};
use tokio::{sync::Semaphore, task::JoinSet, time::sleep};

const PASSWORD: &str = "korrekt pferd batterie";
const PEOPLE: usize = 1000;
const CHANNELS: usize = 100;
const FIRST: [&str; 40] = [
    "Anna", "Ben", "Carla", "David", "Emma", "Felix", "Greta", "Hannes", "Ida", "Jonas", "Klara", "Leon", "Mia", "Noah", "Olga", "Paul", "Rosa", "Samir", "Tilda", "Umut",
    "Vera", "Willi", "Yara", "Zoe", "Amir", "Bella", "Cem", "Dora", "Elias", "Frida", "Georg", "Helena", "Igor", "Jana", "Kofi", "Lina", "Marek", "Nora", "Oskar", "Petra",
];
const LAST: [[&str; 25]; 2] = [
    ["Berger", "Okafor", "Rossi", "Lind", "Hansen", "Petersen", "Jensen", "Claasen", "Friis", "Lorenz", "Thomsen", "Brandt", "Kruse", "Ahrens", "Behrens", "Dierks", "Evers", "Harms", "Janssen", "Lübke", "Meents", "Onken", "Paulsen", "Reimers", "Storm"],
    ["Huber", "Moser", "Bauer", "Gruber", "Wagner", "Steiner", "Pichler", "Mayr", "Brunner", "Winkler", "Egger", "Fuchs", "Lang", "Wolf", "Auer", "Haas", "Koller", "Lechner", "Maier", "Eder", "Strobl", "Zauner", "Rieder", "Kofler", "Seidl"],
];
const AREAS: [&str; 20] = ["Sales", "Purchasing", "Finance", "Legal", "Workshop", "Warehouse", "Research", "Design", "Support", "Training", "Kitchen", "Garden", "Fleet", "Buildings", "IT", "Press", "Events", "Quality", "Safety", "Health"];
const KINDS: [&str; 5] = ["news", "questions", "planning", "projects", "ideas"];
const WORDS: [&str; 24] = ["the", "plan", "for", "Monday", "is", "ready", "and", "we", "need", "two", "more", "people", "from", "workshop", "please", "check", "list", "before", "noon", "thanks", "delivery", "arrives", "tomorrow", "early"];

#[derive(Serialize, Deserialize, Clone)]
struct Chan {
    id: ChannelId,
    level: SecurityLevel,
    federated: bool,
    /// Numbers of the accounts; those of the second server start at `PEOPLE`.
    members: Vec<usize>,
}
#[derive(Serialize, Deserialize, Default)]
struct Plan {
    urls: Vec<String>,
    channels: Vec<Chan>,
}
struct Person {
    c: Client,
    state: Arc<MemoryStorage>,
}
type All = Arc<Vec<Person>>;

fn names(i: usize) -> (String, String) {
    let (first, last) = (FIRST[i % PEOPLE % 40], LAST[i / PEOPLE][i % PEOPLE / 40]);
    (format!("{first}.{last}").to_lowercase().replace('ü', "ue"), format!("{first} {last}"))
}
fn file(dir: &Path, i: usize) -> FileStorage {
    FileStorage { path: dir.join("people").join(format!("{i:04}")), key: Key::from_slice(&[7; 32]).expect("32 bytes") }
}
/// Small and repeatable; nothing here needs to be hard to guess.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }
    fn text(&mut self) -> String {
        (0..6 + self.roll(20)).map(|_| WORDS[self.roll(WORDS.len())]).collect::<Vec<_>>().join(" ")
    }
}

fn read<T: serde::de::DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| Error::Offline(format!("unexpected answer: {e}")))
}

/// Runs a job for many items, some at a time, and returns the results in order.
async fn each<T: Send + 'static, F: Future<Output = T> + Send + 'static>(n: usize, at_once: usize, mut f: impl FnMut(usize) -> F) -> Vec<T> {
    let (gate, mut jobs, mut out) = (Arc::new(Semaphore::new(at_once)), JoinSet::new(), BTreeMap::new());
    for i in 0..n {
        let turn = gate.clone().acquire_owned().await.expect("open");
        let job = f(i);
        jobs.spawn(async move { let r = job.await; drop(turn); (i, r) });
        while let Some(r) = jobs.try_join_next() { let (i, r) = r.expect("job"); out.insert(i, r); }
    }
    while let Some(r) = jobs.join_next().await { let (i, r) = r.expect("job"); out.insert(i, r); }
    out.into_values().collect()
}
fn show(what: &str, mut v: Vec<Duration>) {
    if v.is_empty() { return println!("  {what:34} none"); }
    v.sort();
    let at = |p: f64| v[((v.len() - 1) as f64 * p) as usize].as_secs_f64() * 1000.0;
    println!("  {what:34} {:>7}   half within {:>7.0} ms   95 % {:>7.0} ms   99 % {:>7.0} ms   slowest {:>7.0} ms", v.len(), at(0.5), at(0.95), at(0.99), at(1.0));
}
async fn keep(dir: &Path, all: &All) {
    let (a, d) = (all.clone(), dir.to_owned());
    each(all.len(), 16, move |i| {
        let (a, d) = (a.clone(), d.clone());
        async move { if let Ok(Some(b)) = a[i].state.load().await { file(&d, i).save(&b).await.expect("state saved") } }
    }).await;
}
/// Takes in everything that is new.
async fn settle(all: &All) {
    let a = all.clone();
    each(all.len(), 32, move |i| {
        let a = a.clone();
        async move { for _ in 0..5 { if !a[i].c.poll(0).await.unwrap_or(true) { break } } }
    }).await;
}

async fn fill(dir: PathBuf, urls: Vec<String>) -> Result<()> {
    if dir.join("plan.json").exists() { println!("These servers are filled already."); return Ok(()); }
    let start = Instant::now();
    let u = urls.clone();
    let made = each(PEOPLE * urls.len(), 16, move |i| {
        let (url, (username, display_name)) = (u[i / PEOPLE].clone(), names(i));
        async move {
            let state = Arc::new(MemoryStorage::default());
            let r = Register { username, display_name, password: PASSWORD.into(), invite: None, language: None, device_name: "Load test".into(), allow_org_recovery: false, cookie: false };
            Client::register(&url, state.clone(), r).await.map(|r| Person { c: r.client, state })
        }
    }).await;
    let all: All = Arc::new(made.into_iter().collect::<Result<_>>()?);
    println!("{} accounts in {:.0} s", all.len(), start.elapsed().as_secs_f64());
    for (s, url) in urls.iter().enumerate() { std::fs::write(dir.join(format!("admin-{}", url.split(['/', '.']).nth(2).unwrap_or(""))), names(s * PEOPLE).0).expect("file written"); }
    keep(&dir, &all).await;

    let (start, n) = (Instant::now(), urls.len());
    let a = all.clone();
    let made = each(CHANNELS * n, 8, move |x| {
        let (all, server, i) = (a.clone(), x / CHANNELS, x % CHANNELS);
        async move {
            let level = match i { 0..50 => SecurityLevel::Open, 50..90 => SecurityLevel::Protected, _ => SecurityLevel::Confidential };
            // Every fifth one is shared, except the one for everybody and the confidential ones.
            let federated = i % 5 == 3 && i < 90;
            let home = |k: usize| server * PEOPLE + k % PEOPLE;
            let members: Vec<usize> = if i == 0 { (0..PEOPLE).map(home).collect() } else {
                // The first person is in every tenth and every shared channel, to have something to see.
                let mut m: Vec<usize> = (0..20 + i % 21).map(|k| { let p = i * 37 + k * 13; if federated && k % 2 == 1 { (1 - server) * PEOPLE + p % PEOPLE } else { home(p) } }).collect();
                if i % 10 == 0 || federated { m.push(home(0)); }
                if federated { m.push((1 - server) * PEOPLE); }
                let owner = m[0];
                m.sort_unstable(); m.dedup();
                m.retain(|p| *p != owner); m.insert(0, owner);
                m
            };
            let owner = &all[members[0]].c;
            let name = if i == 0 { "Everybody".into() } else { format!("{} {}", AREAS[i % 20], KINDS[i / 20]) };
            let r = CreateChannel {
                team: None, kind: ChannelKind::Channel, name, topic: String::new(), level, federated, newcomers: false, intro: String::new(), keys_stay: false, members: vec![],
                visibility: if level == SecurityLevel::Open { Visibility::Public } else { Visibility::Private },
            };
            let id = owner.create_channel(r).await?;
            if i == 0 {
                // Everybody joins on their own, as people do in a public channel.
                let (all, who) = (all.clone(), members.clone());
                let joined = each(members.len() - 1, 8, move |k| {
                    let (all, who) = (all.clone(), who[k + 1]);
                    async move { let c = &all[who].c; c.api("PUT", &format!("/v1/channels/{id}/members"), &json!({ "user": c.me().await, "role": "member" })).await }
                }).await;
                for j in joined { j?; }
            } else {
                let mut others = vec![];
                for m in &members[1..] { others.push(all[*m].c.me().await); }
                owner.add_members(id, &others, Role::Member).await?;
            }
            let mut d = Dice(x as u64 * 7919 + 1);
            for _ in 0..5 { owner.send(id, Content::text(d.text())).await?; }
            Ok(Chan { id, level, federated, members })
        }
    }).await;
    let channels: Vec<Chan> = made.into_iter().collect::<Result<_>>()?;
    println!("{} channels with {} places in {:.0} s", channels.len(), channels.iter().map(|c| c.members.len()).sum::<usize>(), start.elapsed().as_secs_f64());

    // Two people on different servers write to each other, end-to-end encrypted.
    let (a, b) = (&all[0].c, &all[PEOPLE].c);
    let direct = CreateChannel { team: None, kind: ChannelKind::Direct, name: String::new(), topic: String::new(), visibility: Visibility::Private, level: SecurityLevel::Protected, federated: true, newcomers: false, intro: String::new(), keys_stay: false, members: vec![b.me().await] };
    let id = a.create_channel(direct).await?;
    a.send(id, Content::text("Hello, can you read this on your server?")).await?;
    let reads = async |c: &Client, text: &str| {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            let _ = c.poll(1).await;
            if c.timeline(id).await.messages.iter().any(|m| m.body == text) { return true; }
        }
        false
    };
    let there = reads(b, "Hello, can you read this on your server?").await;
    if there { b.send(id, Content::text("Yes, and here is my answer.")).await?; }
    let back = reads(a, "Yes, and here is my answer.").await;
    println!("Encrypted conversation between the servers: {}", if there && back { "works in both directions" } else { "FAILED" });

    // Everybody has to find exactly the channels they were added to, also those of the other server.
    let mut want = vec![0; all.len()];
    for c in &channels { for m in &c.members { want[*m] += 1; } }
    for i in [0, PEOPLE] { want[i] += 1; }
    let mut wrong = vec![];
    for _ in 0..10 {
        settle(&all).await;
        wrong.clear();
        for (i, p) in all.iter().enumerate() { if p.c.snapshot().await.channels.iter().filter(|c| !c.waiting).count() != want[i] { wrong.push(i); } }
        if wrong.is_empty() { break; }
        sleep(Duration::from_secs(2)).await;
    }
    println!("People who see all their channels and can read them: {} of {}", all.len() - wrong.len(), all.len());
    keep(&dir, &all).await;
    std::fs::write(dir.join("plan.json"), serde_json::to_vec(&Plan { urls, channels }).expect("plain data")).expect("plan written");
    Ok(())
}

async fn login(url: &str) -> Result<()> {
    let name = names(if url.contains("18082") || url.contains("south") { PEOPLE } else { 0 }).0;
    let start = Instant::now();
    let l = Login { username: name.clone(), secret: Secret::Password(PASSWORD.into()), totp: None, device_name: "Load test, sign-in".into(), cookie: false };
    let c = Client::login(url, Arc::new(MemoryStorage::default()), l).await?;
    let all = c.snapshot().await.channels;
    println!("{name}: {:.1} s for {} channels, {} of them encrypted, {} not open yet", start.elapsed().as_secs_f64(), all.len(), all.iter().filter(|c| c.info.level.is_e2ee()).count(), all.iter().filter(|c| c.waiting).count());
    c.logout().await
}

/// What happened, for the statistics at the end.
#[derive(Default)]
struct Log {
    sent: Mutex<HashMap<EventId, (Instant, usize)>>,
    got: Mutex<HashMap<EventId, Vec<(usize, Instant)>>>,
    errors: Mutex<BTreeMap<String, usize>>,
    unread: AtomicUsize,
    stop: AtomicBool,
}
impl Log {
    fn error(&self, what: &str, e: &Error) {
        let text = match e { Error::Offline(d) => format!("{what}: offline, {d}"), e => format!("{what}: {e}") };
        *self.errors.lock().unwrap().entry(text).or_default() += 1;
    }
}

/// Stays connected like an app does: waits for news and fetches what changed.
async fn follow(all: All, i: usize, log: Arc<Log>, ready: Arc<AtomicUsize>) {
    let c = &all[i].c;
    let (mut cursor, mut known, mut first) = (String::new(), HashMap::<ChannelId, (i64, i64)>::new(), true);
    while !log.stop.load(Relaxed) {
        let r = c.api("GET", &format!("/v1/sync?since={cursor}&wait=25"), &Value::Null).await.and_then(read::<SyncResponse>);
        let r = match r {
            Ok(r) => r,
            Err(e) => { log.error("wait for news", &e); sleep(Duration::from_millis(1000 + (i as u64 * 37) % 1000)).await; continue }
        };
        let mut ok = true;
        for s in &r.channels {
            let old = known.get(&s.id).copied();
            if first || old == Some((s.version, s.last_seq)) { known.insert(s.id, (s.version, s.last_seq)); continue; }
            let after = old.map_or(0, |o| o.1);
            let news = async {
                c.api("GET", &format!("/v1/channels/{}", s.id), &Value::Null).await?;
                read::<Vec<Event>>(c.api("GET", &format!("/v1/channels/{}/events?after={after}&limit=500", s.id), &Value::Null).await?)
            }.await;
            match news {
                Ok(v) => {
                    let now = Instant::now();
                    let last = v.last().map_or(after, |e| e.seq);
                    {
                        let mut got = log.got.lock().unwrap();
                        for e in &v { got.entry(e.id).or_default().push((i, now)); }
                    }
                    known.insert(s.id, (s.version, last));
                    // One in five has the conversation open, so that it counts as read.
                    if i.is_multiple_of(5) && last > after { let _ = c.api("PUT", &format!("/v1/channels/{}/read", s.id), &json!({ "seq": last })).await; }
                }
                Err(e) => { ok = false; log.error("fetch news", &e) }
            }
        }
        if first { ready.fetch_add(1, Relaxed); }
        first = false;
        cursor = if ok { r.cursor } else { String::new() };
    }
}
/// The complete client, which also decrypts and checks everything.
async fn decrypt(all: All, i: usize, log: Arc<Log>) {
    while !log.stop.load(Relaxed) {
        if let Err(e) = all[i].c.poll(25).await { log.error("read and decrypt", &e); sleep(Duration::from_secs(1)).await; }
    }
    let _ = all[i].c.poll(0).await;
    for ch in all[i].c.snapshot().await.channels {
        let bad = all[i].c.timeline(ch.id).await.messages.iter().filter(|m| !matches!(m.state, view::MessageState::Ok)).count();
        log.unread.fetch_add(bad, Relaxed);
    }
}

async fn send(all: &All, plan: &Plan, log: &Log, dice: &Mutex<Dice>) -> Option<Duration> {
    let (ch, who, text) = {
        let mut d = dice.lock().unwrap();
        // Rarely somebody writes to everybody.
        let ch = if d.roll(100) == 0 { d.roll(plan.urls.len()) * CHANNELS } else { d.roll(plan.channels.len() - 2) + 1 };
        let ch = if ch == CHANNELS { ch + 1 } else { ch };
        let m = &plan.channels[ch].members;
        (ch, m[d.roll(m.len())], d.text())
    };
    let start = Instant::now();
    match all[who].c.send(plan.channels[ch].id, Content::text(text)).await {
        Ok(id) => { let t = start.elapsed(); log.sent.lock().unwrap().insert(id, (start, ch)); Some(t) }
        Err(e) => { log.error("send", &e); None }
    }
}

/// How long messages took to arrive, and whether any got lost.
async fn arrived(plan: &Plan, log: &Log) {
    let mut lost = 0;
    for _ in 0..30 {
        lost = { let (s, g) = (log.sent.lock().unwrap(), log.got.lock().unwrap()); s.iter().map(|(id, (_, ch))| plan.channels[*ch].members.len().saturating_sub(g.get(id).map_or(0, Vec::len))).sum() };
        if lost == 0 { break; }
        sleep(Duration::from_secs(1)).await;
    }
    let (sent, mut got) = (std::mem::take(&mut *log.sent.lock().unwrap()), std::mem::take(&mut *log.got.lock().unwrap()));
    let (mut same, mut other, mut everybody, mut twice) = (vec![], vec![], vec![], 0);
    for (id, (at, ch)) in &sent {
        let mut seen = std::collections::HashSet::new();
        for (who, t) in got.remove(id).unwrap_or_default() {
            if !seen.insert(who) { twice += 1; continue; }
            let d = t.saturating_duration_since(*at);
            if ch % CHANNELS == 0 { &mut everybody } else if who / PEOPLE == ch / CHANNELS { &mut same } else { &mut other }.push(d);
        }
    }
    show("arrives, same server", same);
    show("arrives, other server", other);
    show("arrives, channel with 1000 people", everybody);
    println!("  confirmed messages {}, lost {lost}, received twice {twice}", sent.len());
}
fn errors(log: &Log) {
    let e = std::mem::take(&mut *log.errors.lock().unwrap());
    if e.is_empty() { println!("  no errors"); }
    for (k, n) in e { println!("  ERROR {n} x {k}"); }
}

async fn run(dir: PathBuf, steps: Vec<String>) -> Result<()> {
    let plan: Arc<Plan> = Arc::new(serde_json::from_slice(&std::fs::read(dir.join("plan.json")).expect("run 'fill' first")).expect("plan.json is complete"));
    let start = Instant::now();
    let d = dir.clone();
    let got = each(PEOPLE * plan.urls.len(), 200, move |i| {
        let d = d.clone();
        async move {
            let state = Arc::new(MemoryStorage::default());
            let b = file(&d, i).load().await.map_err(Error::Storage)?.ok_or(Error::Invalid("state", "an account is missing"))?;
            state.save(&b).await.map_err(Error::Storage)?;
            let t = Instant::now();
            let c = Client::resume(state.clone()).await?.ok_or(Error::Invalid("state", "an account is signed out"))?;
            Ok::<_, Error>((Person { c, state }, t.elapsed()))
        }
    }).await.into_iter().collect::<Result<Vec<_>>>()?;
    let (people, times): (Vec<_>, Vec<_>) = got.into_iter().unzip();
    let (all, log, ready): (All, _, _) = (Arc::new(people), Arc::new(Log::default()), Arc::new(AtomicUsize::new(0)));
    let mut jobs = JoinSet::new();
    for i in 0..all.len() { jobs.spawn(follow(all.clone(), i, log.clone(), ready.clone())); }
    for i in (0..all.len()).step_by(50) { jobs.spawn(decrypt(all.clone(), i, log.clone())); }
    while ready.load(Relaxed) < all.len() && start.elapsed() < Duration::from_secs(120) { sleep(Duration::from_millis(50)).await; }
    println!("CONNECT  {} of {} people connected after {:.1} s", ready.load(Relaxed), all.len(), start.elapsed().as_secs_f64());
    show("start of an app", times);
    errors(&log);

    let dice = Arc::new(Mutex::new(Dice(start.elapsed().as_nanos() as u64 | 1)));
    for step in &steps {
        let (what, n) = step.split_once('=').unwrap_or((step, ""));
        let n: Vec<u64> = n.split(',').filter_map(|x| x.parse().ok()).collect();
        let arg = |i: usize, d: u64| n.get(i).copied().unwrap_or(d);
        match what {
            "connect" => {}
            "steady" => {
                let (secs, rate) = (arg(0, 60), arg(1, 20).max(1));
                println!("STEADY  {rate} messages per second for {secs} s");
                let mut tick = tokio::time::interval(Duration::from_micros(1_000_000 / rate));
                let mut out = JoinSet::new();
                for _ in 0..secs * rate {
                    tick.tick().await;
                    let (a, p, l, d) = (all.clone(), plan.clone(), log.clone(), dice.clone());
                    out.spawn(async move { send(&a, &p, &l, &d).await });
                }
                show("send", out.join_all().await.into_iter().flatten().collect());
                arrived(&plan, &log).await;
                errors(&log);
            }
            "ramp" => for writers in [10, 50, 200] {
                let secs = arg(0, 10);
                println!("RAMP  {writers} people write without a pause for {secs} s");
                let (mut out, end) = (JoinSet::new(), Instant::now() + Duration::from_secs(secs));
                for _ in 0..writers {
                    let (a, p, l, d) = (all.clone(), plan.clone(), log.clone(), dice.clone());
                    out.spawn(async move { let mut v = vec![]; while Instant::now() < end { v.extend(send(&a, &p, &l, &d).await); } v });
                }
                let v: Vec<Duration> = out.join_all().await.into_iter().flatten().collect();
                println!("  {:.0} messages per second", v.len() as f64 / secs as f64);
                show("send", v);
                arrived(&plan, &log).await;
                errors(&log);
            },
            "files" => {
                println!("FILES  200 files of 2 MB, 20 at a time, sent and fetched by somebody else");
                let (a, p, l) = (all.clone(), plan.clone(), log.clone());
                let begin = Instant::now();
                let r = each(200, 20, move |i| {
                    let (a, p, l) = (a.clone(), p.clone(), l.clone());
                    async move {
                        // Encrypted channels, half of the time across servers.
                        let ch = &p.channels[(i % 2) * CHANNELS + 53 + (i / 2 % 7) * 5];
                        let (from, to) = (ch.members[0], *ch.members.iter().find(|m| **m / PEOPLE != ch.members[0] / PEOPLE && i % 4 < 2).unwrap_or(&ch.members[1]));
                        let data: Vec<u8> = (0..2_000_000u32).map(|x| (x.wrapping_mul(31) ^ i as u32) as u8).collect();
                        let go = async {
                            a[from].c.poll(0).await?;
                            let t = Instant::now();
                            let f = a[from].c.upload(ch.id, "load.bin", "application/octet-stream", None, data.clone(), false).await?;
                            let up = t.elapsed();
                            a[from].c.send(ch.id, Content::Text { body: "file".into(), reply_to: None, mentions: vec![], attachments: vec![f.clone()] }).await?;
                            let t = Instant::now();
                            let back = a[to].c.download(ch.id, &f).await?;
                            if back != data { return Err(Error::Invalid("file", "the file came back changed")); }
                            Ok((up, t.elapsed()))
                        };
                        go.await.map_err(|e| l.error("file", &e)).ok()
                    }
                }).await;
                let (up, down): (Vec<_>, Vec<_>) = r.into_iter().flatten().unzip();
                println!("  {:.0} MB per second in total", (up.len() * 2 + down.len() * 2) as f64 / begin.elapsed().as_secs_f64());
                show("send a file", up);
                show("fetch a file", down);
                errors(&log);
            }
            "search" => {
                println!("SEARCH  1000 searches, 50 at a time");
                let (a, l) = (all.clone(), log.clone());
                let r = each(1000, 50, move |i| {
                    let (a, l) = (a.clone(), l.clone());
                    async move {
                        let t = Instant::now();
                        a[i * 2 % a.len()].c.api("GET", &format!("/v1/search?q={}%20{}", WORDS[i % 24], WORDS[(i / 24 + 5) % 24]), &Value::Null).await.map(|_| t.elapsed()).map_err(|e| l.error("search", &e)).ok()
                    }
                }).await;
                show("search", r.into_iter().flatten().collect());
                errors(&log);
            }
            other => println!("unknown step {other}"),
        }
    }
    log.stop.store(true, Relaxed);
    while tokio::time::timeout(Duration::from_secs(40), jobs.join_next()).await.ok().flatten().is_some() {}
    println!("Messages the 40 complete clients could not decrypt: {}", log.unread.load(Relaxed));
    keep(&dir, &all).await;
    Ok(())
}

#[tokio::main]
async fn main() {
    let mut a = std::env::args().skip(1);
    let (what, dir, rest) = (a.next().unwrap_or_default(), PathBuf::from(a.next().unwrap_or_default()), a.collect::<Vec<_>>());
    let r = match what.as_str() {
        "fill" if rest.len() == 2 => fill(dir, rest).await,
        "run" => run(dir, rest).await,
        "login" => login(&dir.to_string_lossy()).await,
        _ => { eprintln!("load fill DIR URL URL | load run DIR [STEP …] | load login URL"); std::process::exit(2) }
    };
    if let Err(e) = r {
        if let Error::Offline(d) = &e { eprintln!("{d}"); }
        eprintln!("load: {e}");
        std::process::exit(1);
    }
}
