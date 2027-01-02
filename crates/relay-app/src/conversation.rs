//! Messages of the open conversation and the field to write in.

use crate::{cards::{Community, FaceButton}, details::Details, dom, face::Face, media::{INLINE, Item, Kind, Thumb, Viewer, gather, loads}, people::*, platform, requests::{Warnings, hint_text, unblock}, store::*, texts::{date_time, day, local_day, size, t, time, tn, tv, when}, ui::*, write::{Command, EmojiPicker, Help, Toolbar, search}};
use dioxus::{html::FileData, prelude::*};
use relay_client::{scrub::{Done, clean}, transcript::{DoubtKind, Gone}, Error, prefs::Change, format::{Block, Span, Style}, view::{ChannelView, DoubtView, MessageState, MessageView, System}};
use relay_proto::*;

const QUICK: [&str; 6] = ["👍", "❤️", "😄", "🎉", "👀", "✅"];

fn pieces(spans: Vec<Span>) -> Element {
    rsx! {
        for (i, s) in spans.into_iter().enumerate() {
            Piece { key: "{i}", s }
        }
    }
}
#[component]
fn Piece(s: Span) -> Element {
    let text = match s.style {
        Style::Code => rsx! { code { "{s.text}" } },
        Style::Mention => rsx! { span { class: "mention", "{s.text}" } },
        Style::Link => rsx! { a { href: "{s.text}", target: "_blank", rel: "noopener noreferrer nofollow", "{s.text}" } },
        Style::Text => rsx! { span { "{s.text}" } },
    };
    match (s.bold, s.italic) {
        (true, true) => rsx! { strong { em { {text} } } },
        (true, false) => rsx! { strong { {text} } },
        (false, true) => rsx! { em { {text} } },
        _ => text,
    }
}
#[component]
pub fn Text(blocks: Vec<Block>) -> Element {
    rsx! {
        for (i, b) in blocks.into_iter().enumerate() {
            match b {
                Block::Text { spans } => rsx! { Fragment { key: "{i}", {pieces(spans)} } },
                Block::Code { text } => rsx! { pre { key: "{i}", tabindex: "0", code { "{text}" } } },
                // Headings begin with h3: h1 is the conversation, h2 the day.
                Block::Heading { size, depth: 1, spans } => rsx! { h3 { key: "{i}", class: "size{size}", {pieces(spans)} } },
                Block::Heading { size, depth: 2, spans } => rsx! { h4 { key: "{i}", class: "size{size}", {pieces(spans)} } },
                Block::Heading { size, spans, .. } => rsx! { h5 { key: "{i}", class: "size{size}", {pieces(spans)} } },
                Block::List { start: None, items } => rsx! { ul { key: "{i}", for (n, x) in items.into_iter().enumerate() { li { key: "{n}", {pieces(x)} } } } },
                Block::List { start: Some(first), items } => rsx! { ol { key: "{i}", start: "{first}", for (n, x) in items.into_iter().enumerate() { li { key: "{n}", {pieces(x)} } } } },
            }
        }
    }
}

#[component]
fn File(channel: ChannelId, a: Attachment, trusted: bool, onopen: EventHandler<()>) -> Element {
    let kind = Kind::of(&a);
    let audio = kind.is_none() && INLINE.contains(&a.mime.as_str());
    let mut url = use_signal(|| None::<String>);
    let mut saved = use_signal(|| None::<String>);
    let task = use_task();
    let load = use_callback({
        let a = a.clone();
        move |save: bool| {
            let a = a.clone();
            task.run(async move {
                let data = client()?.download(channel, &a).await?;
                if save { saved.set(if let platform::Saved::At(p) = platform::save(&a.name, data).await? { Some(p) } else { None }); }
                else if let Ok(mut u) = url.try_write() { *u = Some(platform::media(&data, &a.mime)); }
                Ok(())
            });
        }
    });
    use_drop(move || if let Some(u) = url.peek().as_ref() { platform::free(u) });
    let bytes = size(a.size);
    let alt = a.alt.clone().unwrap_or_else(|| a.name.clone());
    rsx! {
        figure { class: "file",
            if let Some(kind) = kind { Thumb { channel, auto: loads(&a, trusted), a: a.clone(), kind, onopen } }
            if let Some(u) = url() { audio { src: "{u}", controls: true, aria_label: "{alt}" } }
            if let (true, Some(x)) = (kind != Some(Kind::Image), &a.alt) { figcaption { "{x}" } }
            div { class: "buttons",
                if audio && url.read().is_none() { button { onclick: move |_| load.call(false), {tv("file.open", &[("name", &a.name), ("size", &bytes)])} } }
                button { class: "plain", onclick: move |_| load.call(true), {tv("file.save", &[("name", &a.name), ("size", &bytes)])} }
            }
            p { role: "status", class: "hint", if let Some(p) = saved() { {tv("file.saved", &[("path", &p)])} } }
            Problem { text: (task.error)() }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Actions { reply: EventHandler<MessageView>, edit: Later<MessageView>, person: EventHandler<Someone>, media: EventHandler<String>,
    /// Opens the thread of a message. Not given inside a thread.
    thread: Option<EventHandler<EventId>> }

/// One sentence about a place where not everybody sees the same.
fn doubt(d: &DoubtView) -> String {
    tv(&format!("sys.{}{}", word(d.kind), if d.user.is_some() { "_by" } else { "" }), &[("user", &d.user.as_deref().unwrap_or_default())])
}
fn doubt_of(s: &System) -> Option<DoubtView> {
    let (kind, user) = match s {
        System::Missing { user } => (DoubtKind::Missing, user), System::Order { user } => (DoubtKind::Order, user), System::Differs { user } => (DoubtKind::Differs, user),
        System::Changed => (DoubtKind::Changed, &None), _ => return None,
    };
    Some(DoubtView { kind, user: user.clone() })
}

#[component]
fn Row(c: ChannelView, m: MessageView, head: bool, fresh: bool, answer: Option<(String, String)>, on: Actions) -> Element {
    let mut open = use_signal(|| false);
    let mut report = use_signal(|| false);
    let mut more = use_signal(|| false);
    let mut shown = use_signal(|| false);
    let task = use_task();
    let (id, channel) = (m.id, c.id);
    let by = m.sender_name.clone();
    let iso = m.at.to_rfc3339();
    // The same message can be on the screen twice.
    let pre = if on.thread.is_some() { "m" } else { "t" };
    if let Some(s) = &m.system {
        if let System::Several { added, removed, group } = s {
            let by_group = group.is_some();
            let text = tv(if by_group { "sys.several_group" } else { "sys.several" }, &[("by", &by), ("group", &group.as_deref().unwrap_or_default()), ("added", added), ("removed", removed)]);
            return rsx! { li { id: "{pre}-{id}", class: "system", "{text} " time { datetime: "{iso}", {time(m.at)} } } };
        }
        if let Some(d) = doubt_of(s) { return rsx! { li { id: "{pre}-{id}", class: "system doubt", {doubt(&d)} } } }
        let (kind, user, role) = match s {
            System::Added { user } => ("added", user.clone(), String::new()), System::Joined => ("joined", String::new(), String::new()),
            System::Removed { user } => ("removed", user.clone(), String::new()), System::Left => ("left", String::new(), String::new()),
            System::Role { user, role } => ("role", user.clone(), t(&format!("role.{}", word(*role)))), System::NewKeys { user } => ("new_keys", user.clone(), String::new()), System::Renewed => ("renewed", String::new(), String::new()), System::Settings { .. } | System::Several { .. } | System::Missing { .. } | System::Order { .. } | System::Differs { .. } | System::Changed => ("settings", String::new(), String::new()),
        };
        let text = tv(&format!("sys.{kind}"), &[("by", &by), ("user", &user), ("role", &role)]);
        return rsx! { li { id: "{pre}-{id}", class: "system", "{text} " time { datetime: "{iso}", {time(m.at)} } } };
    }
    if m.hidden && !shown() { return rsx! { li { id: "{pre}-{id}", class: "system", tabindex: "-1", {t("block.hidden")} " " button { class: "link", onclick: move |_| shown.set(true), {t("block.show")} } } } }
    let mut react = move |emoji: String, remove: bool| { open.set(false); task.run(async move {
        client()?.send(channel, Content::Reaction { target: id, emoji, remove }).await?;
        refresh().await;
        Ok(())
    }) };
    let names = |users: &[UserAddr]| users.iter().map(|u| c.info.members.iter().find(|x| x.user == *u).map_or_else(|| short(u), |x| x.display_name.clone())).collect::<Vec<_>>().join(", ");
    let readable = matches!(m.state, MessageState::Ok | MessageState::IdentityChanged);
    let status = match m.state {
        MessageState::Deleted => Some(match &m.gone { Some(Gone::By { user }) => tv("msg.deleted_by", &[("name", user)]), Some(Gone::Expired) => t("msg.expired"), Some(Gone::Unsigned) => t("msg.unsigned"), _ => t("msg.deleted") }),
        MessageState::NoKey => Some(t("msg.no_key")), MessageState::Forged => Some(t("msg.forged")), _ => None,
    };
    let who = Someone { user: m.sender.clone(), name: by.clone() };
    let actions = tv("msg.actions", &[("name", &by)]);
    let class = format!("message{}{}{}", if m.mentions_me { " for-me" } else { "" }, if fresh { " fresh" } else { "" }, if head { " head" } else { "" });
    let has = |e: &str| m.reactions.iter().any(|r| r.emoji == e && r.mine);
    rsx! {
        li { id: "{pre}-{id}", class, tabindex: "-1",
            if head {
                FaceButton { onclick: { let w = who.clone(); move |()| on.person.call(w.clone()) }, Face { user: m.via.clone().unwrap_or_else(|| m.sender.to_string()), name: m.via.clone().unwrap_or_else(|| by.clone()), avatar: if m.via.is_some() { None } else { m.sender_avatar.clone() } } }
                p { class: "by",
                    button { class: "name", title: "{m.sender}", onclick: { let w = who.clone(); move |_| on.person.call(w.clone()) }, {m.via.clone().unwrap_or_else(|| by.clone())} }
                    if m.via.is_some() { span { class: "tag", {tv("msg.via", &[("name", &if by == m.sender.to_string() { short(&m.sender) } else { by.clone() })])} } }
                    if m.bot { span { class: "tag", {t("msg.bot")} } }
                    time { datetime: "{iso}", {time(m.at)} }
                    if fresh { span { class: "tag new", {t("chat.new_mark")} } }
                }
            } else { span { class: "sr", "{by}, " {time(m.at)} if fresh { ", " {t("chat.new_mark")} } } }
            if let Some(w) = m.written { p { class: "quiet small", {tv("msg.written", &[("time", &date_time(w))])} } }
            if m.state == MessageState::IdentityChanged {
                p { class: "warning", {tv("msg.identity", &[("name", &by)])} " " button { onclick: move |_| on.person.call(who.clone()), {t("msg.check")} } }
            }
            if let (Some(r), true) = (m.reply_to, readable && (answer.is_some() || on.thread.is_some())) {
                button { class: "quote", onclick: move |_| if on.thread.is_some() { go(open_at(channel, r)) } else { dom::relay_to(&format!("t-{r}")) },
                    match &answer {
                        Some((name, body)) => rsx! { strong { "{name}" } " " {if body.is_empty() { t("msg.file") } else { body.chars().take(120).collect() }} },
                        None => rsx! { {t("msg.reply_gone")} },
                    }
                }
            }
            if let Some(s) = status { p { class: "quiet", em { "{s}" } } }
            else if !m.body.is_empty() { div { class: "body", Text { blocks: m.blocks.clone() } if m.edited { span { class: "quiet small", " (" {t("msg.edited")} ")" } } } }
            if readable { Warnings { list: m.warnings.clone() } }
            if readable && !m.attachments.is_empty() {
                div { class: "file-row", for (i, a) in m.attachments.iter().cloned().enumerate() { File { key: "{a.blob}", channel, a, trusted: m.trusted, onopen: move |()| on.media.call(format!("{id}/{i}")) } } }
            }
            if !m.reactions.is_empty() {
                ul { class: "reactions",
                    for r in m.reactions.clone() {
                        li { key: "{r.emoji}",
                            button { aria_pressed: "{r.mine}", aria_label: tn("msg.reaction", r.users.len(), &[("emoji", &r.emoji), ("names", &names(&r.users))]), title: names(&r.users),
                                onclick: { let e = r.emoji.clone(); move |_| react(e.clone(), r.mine) }, "{r.emoji} {r.users.len()}" }
                        }
                    }
                }
            }
            if let (Some(show), true) = (on.thread, m.answers > 0) {
                button { class: "link answers", onclick: move |_| show.call(id), {tn("msg.answers", m.answers, &[("time", &m.last_answer.map(when).unwrap_or_default())])} }
            }
            if readable {
                div { class: "actions",
                    button { class: "plain toggle", aria_expanded: "{open}", aria_label: "{actions}", onclick: move |_| open.toggle(), "•••" }
                    if open() {
                        div { class: "buttons", role: "group", aria_label: "{actions}",
                            if c.can.post {
                                for e in QUICK { button { key: "{e}", aria_label: tv("msg.react", &[("emoji", &e)]), onclick: { let mine = has(e); move |_| react(e.into(), mine) }, "{e}" } }
                                button { aria_label: t("emoji.more"), title: t("emoji.more"), onclick: move |_| more.set(true), "+" }
                                button { onclick: { let m = m.clone(); move |_| { open.set(false); on.reply.call(m.clone()) } }, {t("msg.reply")} }
                                if m.mine { button { onclick: { let m = m.clone(); move |_| { open.set(false); on.edit.call(m.clone()) } }, {t("msg.edit")} } }
                            }
                            if let (Some(show), Some(first)) = (on.thread, m.thread) { button { onclick: move |_| { open.set(false); show.call(first) }, {t("msg.thread")} } }
                            if m.mine || c.can.moderate {
                                button { onclick: move |_| ask(t("msg.delete_ask"), t("msg.delete"), move |()| task.run(async move { client()?.delete(channel, id).await?; refresh().await; Ok(()) })), {t("msg.delete")} }
                            }
                            if !m.mine { button { onclick: move |_| report.set(true), {t("msg.report")} } }
                        }
                    }
                }
            }
            Problem { text: (task.error)() }
            if more() {
                EmojiPicker { onclose: move |()| more.set(false), onpick: { let r = m.reactions.clone(); move |e: String| { more.set(false); let mine = r.iter().any(|r| r.emoji == e && r.mine); react(e, mine) } } }
            }
            if report() { Report { channel, id, secret: c.info.level != SecurityLevel::Open, onclose: move |()| report.set(false) } }
        }
    }
}

#[component]
fn Report(channel: ChannelId, id: EventId, secret: bool, onclose: EventHandler<()>) -> Element {
    let reason = use_signal(String::new);
    let mut share = use_signal(|| false);
    let mut done = use_signal(|| false);
    let task = use_task();
    rsx! {
        Dialog { title: t("msg.report_title"), onclose,
            if done() { p { role: "status", {t("msg.reported")} } } else {
                Form { task, submit: t("msg.report"),
                    onsubmit: move |()| task.run(async move { client()?.report(channel, id, &val(reason), val(share) || !secret).await?; done.set(true); Ok(()) }),
                    Field { label: t("msg.report_reason"), value: reason, required: true, focus: true }
                    if secret { Check { label: t("msg.report_text"), hint: t("msg.report_hint"), checked: share(), onchange: move |v| share.set(v) } }
                }
            }
        }
    }
}

#[component]
pub fn Conversation() -> Element {
    let mut details = use_signal(|| false);
    // With the channel, so that they never reach the message box of another one.
    let mut reply = use_signal(|| None::<(ChannelId, MessageView)>);
    let mut edit = use_signal(|| None::<(ChannelId, MessageView)>);
    let mut person = use_signal(|| None::<Someone>);
    let mut thread = use_signal(|| None::<(ChannelId, EventId)>);
    let mut adding = use_signal(|| false);
    let added = use_later(move |()| adding.set(false));
    let leave = use_later(move |()| person.set(None));
    let mut large = use_signal(|| None::<(String, u64)>);
    let mut at_end = use_signal(|| true);
    let mut known = use_signal(|| None::<EventId>);
    let older = use_task();
    let access = use_task();
    // The conversation that has found its first place on screen.
    let mut placed = use_signal(|| None::<ChannelId>);
    let id = CURRENT();
    // A new conversation is on screen only once the snapshot knows it.
    let shown = use_memo(|| CURRENT().filter(|id| SNAPSHOT.read().as_ref().is_some_and(|s| s.channels.iter().any(|c| c.id == *id))));
    // Another conversation starts at its end, with an empty reply line.
    use_effect(move || {
        if shown().is_some() {
            large.set(None); thread.set(None); adding.set(false); reply.set(None); edit.set(None); known.set(None); placed.set(None); at_end.set(true);
            dom::relay_focus("chat-title");
        }
    });
    use_effect(move || {
        let t = TIMELINE.read();
        PENDING.read();
        let Some(ch) = CURRENT() else { return };
        if t.is_none() { return }
        if placed() != Some(ch) {
            // Many new messages: begin with the first of them, not at the end.
            dom::relay_begin("chat-list", "new-mark");
            // By then the page has told where it really is.
            go(async move { platform::sleep(150).await; if *CURRENT.peek() == Some(ch) { placed.set(Some(ch)) } });
        } else if at_end() { dom::relay_end("chat-list"); }
        let Some(last) = t.as_ref().and_then(|t| t.messages.last()) else { return };
        let before = *known.peek();
        if before != Some(last.id) { known.set(Some(last.id)); }
        if before.is_some_and(|k| k != last.id) && !last.mine && last.state == MessageState::Ok && last.system.is_none() {
            let text = if last.body.is_empty() { crate::texts::t("msg.file") } else { last.body.clone() };
            announce(tv("msg.new_from", &[("name", last.via.as_ref().unwrap_or(&last.sender_name)), ("text", &text)]));
        }
        let caught = at_end() && placed() == Some(ch) && *WINDOW.read() != "hidden";
        let mark = *MARK.peek();
        if let Some(m) = mark.filter(|m| m.channel == ch) && m.look(last.seq, caught) != m { *MARK.write() = Some(m.look(last.seq, caught)); }
        if caught { go(async move { if let Ok(c) = client() && c.mark_read(ch).await.is_ok() { refresh().await } }); }
    });
    let on = Actions {
        reply: use_callback(move |m| { edit.set(None); reply.set(CURRENT().map(|c| (c, m))); }), edit: use_later(move |m| { reply.set(None); edit.set(CURRENT().map(|c| (c, m))); }), person: use_callback(move |p| person.set(Some(p))),
        // The number makes a second click on the same picture count as a new wish.
        media: use_callback(move |key| large.set(Some((key, number())))),
        thread: Some(use_callback(move |m| { details.set(false); thread.set(CURRENT().map(|c| (c, m))); })),
    };
    let Some(c) = id.and_then(channel) else {
        return rsx! { main { id: "main", class: "chat none", tabindex: "-1", h1 { {t("chat.pick")} } } };
    };
    let ch = c.id;
    let here = |m: Option<(ChannelId, MessageView)>| m.filter(|m| m.0 == ch).map(|m| m.1);
    let level = word(c.info.level);
    let star = SNAPSHOT.read().as_ref().is_some_and(|s| s.prefs.favourites.contains(&ch));
    let timeline = TIMELINE.read();
    let messages = timeline.as_ref().map(|t| t.messages.as_slice()).unwrap_or_default();
    let pending: Vec<_> = PENDING.read().iter().filter(|p| p.channel == ch).cloned().collect();
    let media: Vec<Item> = if large.read().is_some() { gather(messages) } else { vec![] };
    let start = large().filter(|s| media.iter().any(|x| x.key == s.0));
    let named = |u: &UserAddr| c.info.members.iter().find(|m| m.user == *u).map_or_else(|| u.to_string(), |m| m.display_name.clone());
    let locked: Vec<_> = c.info.members.iter().filter(|m| !c.can_read.contains(&m.user)).map(|m| m.display_name.as_str()).collect();
    let names = locked.join(", ");
    let listed = |users: &[UserAddr]| users.iter().map(|u| c.info.members.iter().find(|m| m.user == *u).map_or_else(|| u.to_string(), |m| format!("{} ({u})", m.display_name))).collect::<Vec<_>>().join(", ");
    let unlisted: Vec<UserAddr> = c.unlisted.iter().filter(|u| !c.strangers.contains(u)).cloned().collect();
    let mark = MARK().filter(|m| m.channel == ch);
    let is_new = |m: &MessageView| mark.is_some_and(|k| k.has(m.seq)) && !m.mine && m.system.is_none() && m.state != MessageState::Deleted;
    let first_new = messages.iter().find(|m| is_new(m)).map(|m| m.id);
    let rows = messages.iter().enumerate().map(|(i, m)| {
        let p = i.checked_sub(1).and_then(|i| messages.get(i));
        let new_day = p.is_none_or(|p| local_day(p.at) != local_day(m.at));
        let begin = first_new == Some(m.id);
        let head = new_day || begin || m.reply_to.is_some() || p.is_none_or(|p| p.system.is_some() || p.sender != m.sender || p.via != m.via || (m.at - p.at).num_minutes() >= 5);
        let answer = m.reply_to.and_then(|r| messages.iter().find(|x| x.id == r)).map(|a| (a.sender_name.clone(), a.body.clone()));
        rsx! {
            Fragment { key: "{m.id}",
                if new_day { li { class: "day", h2 { {day(m.at)} } } }
                if begin { li { id: "new-mark", class: "new-mark", h2 { {t("chat.new")} } } }
                Row { c: c.clone(), m: m.clone(), head, fresh: is_new(m), answer, on }
            }
        }
    });
    rsx! {
        main { id: "main", class: "chat", tabindex: "-1",
            header {
                button { class: "plain only-small", onclick: move |_| go(open(None)), {t("common.back")} }
                div { class: "grow",
                    h1 { id: "chat-title", tabindex: "-1", "{c.title}" }
                    if !c.info.topic.is_empty() { p { class: "quiet small", "{c.info.topic}" } }
                }
                if !c.info.archived { IconButton { icon: "star", pressed: star, label: tv(if star { "place.favourite_on" } else { "place.favourite_off" }, &[("name", &c.title)]), onclick: move |()| access.run(prefer(Change::Favourite { channel: ch, on: !star })) } }
                if c.can.add { IconButton { icon: "add", label: t("add.title"), onclick: move |()| adding.set(true) } }
                button { class: "lvl", aria_expanded: "{details}", onclick: move |_| { thread.set(None); details.toggle() },
                    LevelIcon { level: level.clone() } span { {t(&format!("level.{level}"))} } span { class: "sr", ", " {t("chat.details")} }
                }
            }
            if c.community { for ch in [ch] { Community { key: "{ch}", onperson: on.person } } }
            if !c.community { div { id: "chat-list", class: "scroll", role: "region", aria_label: tv("chat.messages", &[("name", &c.title)]), tabindex: "0",
                onscroll: move |e| { let end = f64::from(e.scroll_height()) - e.scroll_top() - f64::from(e.client_height()) < 60.0; if end != *at_end.peek() { at_end.set(end) } },
                if timeline.as_ref().is_some_and(|t| t.has_older) {
                    button { aria_disabled: "{older.busy}",
                        onclick: move |_| older.run(async move { at_end.set(false); dom::relay_keep("chat-list"); client()?.load_older(ch).await?; refresh().await; Ok(()) }),
                        if (older.busy)() { {t("common.working")} } else { {t("chat.older")} }
                    }
                }
                if timeline.is_some() && messages.is_empty() && pending.is_empty() { p { class: "quiet", {t("chat.empty")} } }
                ol {
                    {rows}
                    for p in pending { Pending { key: "p{p.id}", p } }
                }
            } }
            if !at_end() && !c.community { button { class: "to-end", onclick: move |_| at_end.set(true), {t("chat.to_end")} } }
            for u in c.new_keys.clone() {
                div { key: "{u}", class: "note warning",
                    p { {tv("chat.new_keys", &[("name", &named(&u))])} }
                    if c.can.readmit {
                        button { aria_disabled: "{access.busy}", onclick: { let u = u.clone(); move |_| { let u = u.clone(); access.run(async move { client()?.readmit(ch, &u).await?; refresh().await; Ok(()) }) } }, {tv("chat.readmit", &[("name", &named(&u))])} }
                    }
                }
            }
            if !c.doubts.is_empty() {
                div { class: "note warning",
                    div { for (i, d) in c.doubts.iter().enumerate() { p { key: "{i}", {doubt(d)} "." } } p { {t("chat.doubt_text")} } }
                    button { aria_disabled: "{access.busy}", onclick: move |_| access.run(async move { client()?.settle_doubts(ch).await?; refresh().await; Ok(()) }), {t("chat.doubt_done")} }
                }
            }
            if c.level_changed { p { class: "note warning", {t("error.level_changed")} } }
            if !c.strangers.is_empty() {
                div { class: "note warning",
                    p { {tv("chat.strangers", &[("names", &listed(&c.strangers))])} }
                    button { aria_disabled: "{access.busy}", onclick: { let users = c.strangers.clone(); move |_| { let users = users.clone(); access.run(async move { client()?.accept_readers(ch, &users).await?; refresh().await; Ok(()) }) } }, {t("chat.strangers_accept")} }
                }
            }
            if !unlisted.is_empty() { p { class: "note warning", {tv("chat.unlisted", &[("names", &listed(&unlisted))])} } }
            for u in c.changed.clone() {
                div { key: "{u}", class: "note warning",
                    p { {tv("msg.identity", &[("name", &named(&u))])} }
                    button { onclick: { let p = Someone { user: u.clone(), name: named(&u) }; move |_| on.person.call(p.clone()) }, {t("msg.check")} }
                }
            }
            if c.broken {
                div { class: "note warning",
                    p { {t("chat.broken")} }
                    if c.can.renew { button { aria_disabled: "{access.busy}", onclick: move |_| access.run(async move { client()?.renew_encryption(ch).await?; refresh().await; Ok(()) }), {t("chat.renew")} } }
                }
            }
            for (i, h) in c.hints.iter().enumerate() { p { key: "{i}", class: "note warning", {hint_text(h)} } }
            if c.blocked {
                div { class: "note",
                    p { {tv("block.now", &[("name", &c.title)])} }
                    button { aria_disabled: "{access.busy}", onclick: { let users: Vec<_> = c.info.members.iter().map(|m| m.user.clone()).collect(); move |_| { let users = users.clone(); access.run(async move {
                        // Also lifts the block of a whole server, if that is what stops the conversation.
                        let list = SNAPSHOT.peek().as_ref().map(|s| s.blocked.clone()).unwrap_or_default();
                        for b in list.iter().filter(|b| users.iter().any(|u| **b == u.to_string() || *b == u.server())) { unblock(b).await?; }
                        Ok(())
                    }) } }, {t("block.undo")} }
                }
            }
            if !c.info.invited.is_empty() { p { class: "note", {tv("req.invited", &[("names", &c.info.invited.iter().map(|i| i.display_name.as_str()).collect::<Vec<_>>().join(", "))])} } }
            Problem { text: (access.error)() }
            if c.waiting { p { class: "note", {t("chat.waiting")} } }
            else if !locked.is_empty() {
                details { class: "note", summary { {tn("chat.no_access", locked.len(), &[("names", &names)])} } p { {t("chat.no_access_text")} } }
            }
            p { class: "typing quiet small", if !c.typing.is_empty() { {tn("chat.typing", c.typing.len(), &[("names", &c.typing.join(", "))])} } }
            // Keys only count in loops. Without one, text and files would move to the next conversation.
            if !c.community { for ch in [ch] { Composer { key: "{ch}", c: c.clone(), field: "chat-text", reply: here(reply()), edit: here(edit()), ondone: move |()| { reply.set(None); edit.set(None); }, onedit: on.edit } } }
        }
        if details() { for ch in [ch] { Details { key: "{ch}", c: c.clone(), onclose: move |()| { details.set(false); dom::relay_focus("chat-title"); }, onperson: on.person } } }
        for (_, id) in thread().filter(|t| t.0 == ch) { Thread { key: "{id}", c: c.clone(), id, onclose: move |()| { thread.set(None); dom::relay_focus("chat-title"); }, main: on } }
        if adding() { AddPeople { c: c.clone(), onclose: added } }
        if let Some(start) = start { Viewer { channel: ch, items: media, start, onclose: move |()| large.set(None) } }
        for who in person() { PersonDialog { key: "{who.user}", who, onclose: leave } }
    }
}

/// A message with everything that was answered to it, also to the answers.
#[component]
fn Thread(c: ChannelView, id: EventId, onclose: EventHandler<()>, main: Actions) -> Element {
    let ch = c.id;
    let mut reply = use_signal(|| None::<MessageView>);
    let mut edit = use_signal(|| None::<MessageView>);
    let task = use_task();
    // Earlier answers may not be on this device yet.
    use_hook(move || task.run(async move { client()?.load_thread(ch, id).await?; refresh().await; Ok(()) }));
    let on = Actions {
        reply: use_callback(move |m| { edit.set(None); reply.set(Some(m)) }), edit: use_later(move |m| { reply.set(None); edit.set(Some(m)) }), thread: None, ..main
    };
    let last = use_memo(move || TIMELINE.read().as_ref().and_then(|t| t.messages.iter().rfind(|m| m.id == id || m.thread == Some(id)).map(|m| m.id)));
    use_effect(move || if last().is_some() { dom::relay_end("thread-list") });
    let timeline = TIMELINE.read();
    let all: Vec<_> = timeline.iter().flat_map(|t| &t.messages).filter(|m| m.id == id || m.thread == Some(id)).cloned().collect();
    let busy = (task.busy)();
    let gone = timeline.is_some() && !busy && !all.iter().any(|m| m.id == id);
    let answers: Vec<_> = all.iter().map(|m| m.reply_to.filter(|r| *r != id).and_then(|r| all.iter().find(|x| x.id == r)).map(|a| (a.sender_name.clone(), a.body.clone()))).collect();
    rsx! {
        aside { class: "details thread", aria_label: t("thread.title"), onkeydown: move |e| if e.key() == Key::Escape { onclose.call(()) },
            header {
                h2 { id: "thread-title", tabindex: "-1", class: "grow", onmounted: move |_| dom::relay_focus("thread-title"), {t("thread.title")} }
                CloseButton { onclick: move |()| onclose.call(()) }
            }
            div { id: "thread-list", class: "scroll", role: "region", aria_label: t("thread.label"), tabindex: "0",
                if busy { p { class: "hint", {t("common.working")} } }
                if gone { p { class: "quiet", {t("thread.gone")} } }
                ol { for (m, answer) in all.into_iter().zip(answers) { Row { key: "{m.id}", c: c.clone(), m, head: true, fresh: false, answer, on } } }
                Problem { text: (task.error)() }
            }
            Composer { c, field: "thread-text", thread: id, reply: reply(), edit: edit(), ondone: move |()| { reply.set(None); edit.set(None); }, onedit: on.edit }
        }
    }
}

#[component]
fn Pending(p: Outgoing) -> Element {
    let id = p.id;
    rsx! {
        li { class: "message head",
            div { class: "body", "{p.text}" for a in p.files.iter() { div { {a.file.name()} } } }
            match &p.error {
                None => rsx! { span { class: "quiet small", {p.uploading.as_ref().map_or_else(|| t("msg.sending"), |n| tv("write.uploading", &[("name", n)]))} } },
                Some(e) => rsx! {
                    div { role: "alert",
                        p { class: "problem", {t("msg.not_sent")} " {e}" }
                        div { class: "buttons",
                            button { onclick: { let p = p.clone(); move |_| post(p.clone()) }, {t("msg.retry")} }
                            button { onclick: move |_| discard(id), {t("msg.discard")} }
                        }
                    }
                },
            }
        }
    }
}

/// What stands before the cursor of a field, see `write.js`.
#[component]
fn Cursor(field: &'static str, mut before: Signal<String>) -> Element {
    rsx! { input { r#type: "hidden", id: "{field}-before", oninput: move |e| before.set(e.value()) } }
}

/// Whether one of the names of somebody begins like this. `w` is in small letters.
fn called(name: &str, w: &str) -> bool {
    let name = name.to_lowercase();
    name.match_indices(w).any(|(i, _)| !name[..i].ends_with(char::is_alphanumeric))
}
/// The last word if it starts a mention or an emoji, or a command at the very beginning.
fn token(text: &str) -> Option<(char, &str)> {
    let word = text.rsplit(char::is_whitespace).next()?;
    match word.chars().next()? {
        '@' => Some(('@', &word[1..])),
        ':' if word[1..].starts_with(char::is_alphabetic) && word[1..].chars().count() > 1 && word[1..].chars().all(|c| c.is_alphanumeric() || c == '-') => Some((':', &word[1..])),
        '/' if word.len() == text.len() && !word[1..].contains('/') => Some(('/', &word[1..])),
        _ => None,
    }
}

/// By channel, or by the message that is answered in a thread.
static DRAFTS: GlobalSignal<std::collections::HashMap<String, String>> = Signal::global(Default::default);

#[component]
fn Composer(c: ChannelView, field: &'static str, #[props(default)] thread: Option<EventId>, reply: Option<MessageView>, edit: Option<MessageView>, ondone: EventHandler<()>, onedit: Later<MessageView>) -> Element {
    let ch = c.id;
    let draft = use_hook(|| CopyValue::new(thread.map_or_else(|| ch.to_string(), |t| t.to_string())));
    let mut text = use_signal(|| DRAFTS.peek().get(&*draft.peek()).cloned().unwrap_or_default());
    let cursor = use_signal(String::new);
    let mut files = use_signal(Vec::<Added>::new);
    // Tells before sending what stays in the file.
    let mut add = move |new: Vec<FileData>| {
        for f in new {
            files.write().push(Added { file: f.clone(), alt: String::new(), original: false, found: None });
            if SNAPSHOT.peek().as_ref().is_some_and(|s| s.prefs.strip == Some(false)) { continue }
            go(async move {
                let Ok(data) = f.read_bytes().await else { return };
                let found = clean(&mut data.to_vec());
                if let Ok(mut all) = files.try_write() { for x in all.iter_mut().filter(|x| x.file == f) { x.found = Some(found); } }
            });
        }
    };
    let mut task = use_task();
    let mut emoji = use_signal(|| false);
    let mut help = use_signal(|| false);
    let mut last_typing = use_signal(|| None::<chrono::DateTime<chrono::Utc>>);
    let is_open = c.info.level == SecurityLevel::Open;
    let commands = use_resource(move || async move { if is_open { get::<Vec<Command>>(&format!("/v1/commands?channel={ch}")).await.unwrap_or_default().into_iter().filter(|c| c.name != "help").collect() } else { vec![] } });
    // Large channels: this device does not know everybody, so ask.
    let large = c.info.is_partial();
    // After sending, the page has not said yet that the cursor moved.
    let before = use_memo(move || { let b = cursor(); if text.read().starts_with(&b) { b } else { String::new() } });
    let part = use_memo(use_reactive!(|(large,)| match token(&before.read()) { Some(('@', w)) if large => Some(w.to_lowercase()), _ => None }));
    let found = use_resource(move || async move {
        let Some(w) = part() else { return vec![] };
        platform::sleep(150).await;
        get::<Page<Member>>(&format!("/v1/channels/{ch}/members?q={}&limit=6", relay_client::http::escape(&w))).await.map(|p| p.items).unwrap_or_default()
    });
    let now = (edit.as_ref().map(|m| (m.id, m.body.clone())), reply.as_ref().map(|m| m.id));
    let target = use_memo(use_reactive!(|(now,)| now));
    use_effect(move || {
        let (e, r) = target();
        if let Some((_, body)) = &e { text.set(body.clone()); }
        if e.is_some() || r.is_some() { dom::relay_focus(field); }
    });
    use_drop(move || { if target.peek().0.is_none() { DRAFTS.write().insert(draft.peek().clone(), text.peek().clone()); } });

    let mut typed = use_typed(use_signal(|| field.into()), text);

    if c.info.archived { return rsx! { p { class: "composer quiet", {t("chat.archived")} } } }
    if !c.can.post { return rsx! { p { class: "composer quiet", {t("chat.read_only")} } } }

    let level = word(c.info.level);
    let label = if thread.is_some() { t("thread.write") } else { tv("write.label", &[("name", &c.title)]) };
    let known = if large { found.read().clone().unwrap_or_default() } else { c.info.members.clone() };
    let options: Vec<(String, String, Option<Member>)> = match token(&before.read()) {
        Some(('@', w)) => { let w = w.to_lowercase(); known.iter().filter(|m| called(m.user.name(), &w) || called(&m.display_name, &w)).take(6).map(|m| (short(&m.user), m.display_name.clone(), Some(m.clone()))).collect() }
        Some((':', w)) => search(w).into_iter().take(8).map(|e| (e.0.to_owned(), e.name().to_owned(), None)).collect(),
        Some(('/', w)) => [("/help".to_owned(), t("write.help"))].into_iter().chain(commands.read().iter().flatten().map(|x| (format!("/{}", x.name), x.help.clone()))).filter(|(v, _)| v[1..].starts_with(w)).take(6).map(|(v, l)| (v, l, None)).collect(),
        _ => vec![],
    };
    let complete = move |v: &str| dom::relay_complete(field, v);
    let first = options.first().map(|o| o.0.clone()).filter(|v| token(&before.read()).is_some_and(|(s, w)| !w.is_empty() && *v != format!("{s}{w}")));
    let members = c.info.members.clone();
    let editing = edit.clone();
    let answer = reply.as_ref().map(|r| r.id).or(thread);
    let mut cancel = { let e = edit.is_some(); move || { if e { text.set(String::new()) } ondone.call(()) } };
    let mut cancel_key = cancel;
    let send = move |e: FormEvent| {
        e.prevent_default();
        let body = text.peek().trim().to_owned();
        if body.is_empty() && files.peek().is_empty() { return }
        text.set(String::new());
        if body == "/help" && editing.is_none() { return help.set(true) }
        task.error.set(None);
        dom::relay_focus(field);
        ondone.call(());
        let Some(m) = editing.clone() else {
            let own = SNAPSHOT.peek().as_ref().map(|s| s.server.server.clone()).unwrap_or_default();
            let mut m = Outgoing { id: number(), channel: ch, mentions: vec![], text: body, reply_to: answer, files: files.take(), uploading: None, error: None };
            if large {
                go(async move { m.mentions = mentions_in(ch, &m.text, &own).await; post(m) });
            } else {
                m.mentions = mentions(&m.text, &members, &own);
                post(m);
            }
            return;
        };
        go(async move {
            let r = async { client()?.send(ch, Content::Edit { target: m.id, body: body.clone() }).await?; refresh().await; Ok::<_, Error>(()) }.await;
            if let Err(e) = r {
                onedit.call(MessageView { body, ..m });
                task.error.set(Some(crate::texts::error(&e)));
            }
        });
    };
    rsx! {
        form { class: "composer {level}", onsubmit: send,
            if edit.is_some() || reply.is_some() {
                p { class: "context",
                    {match &reply { Some(r) => tv("msg.reply_to", &[("name", &r.sender_name)]), None => t("write.editing") }} " "
                    button { r#type: "button", class: "link", onclick: move |_| cancel(), {t("common.cancel")} }
                }
            }
            Problem { text: (task.error)() }
            if !files.read().is_empty() {
                ul { class: "plain-list files",
                    for (i, a) in files().into_iter().enumerate() {
                        for f in [a.file.clone()] { li { key: "{i}{f.name()}",
                            if ["image/", "video/", "audio/"].iter().any(|k| platform::mime(&f).starts_with(k)) { Alt { label: tv("write.alt", &[("name", &f.name())]), onchange: move |v| if let Some(x) = files.write().get_mut(i) { x.alt = v } } }
                            else { span { {f.name()} } }
                            if a.found == Some(Done::Kept) { p { class: "hint", {t("write.kept")} } }
                            if a.found == Some(Done::Clean) { div { class: "full", Check { label: tv("write.original", &[("name", &f.name())]), hint: t("write.cleaned"), checked: a.original, onchange: move |v| if let Some(x) = files.write().get_mut(i) { x.original = v } } } }
                            button { r#type: "button", class: "plain", onclick: move |_| { files.write().remove(i); }, {tv("write.remove_file", &[("name", &f.name())])} }
                        } }
                    }
                }
            }
            if !options.is_empty() {
                ul { class: "suggest", aria_label: t("write.suggest"),
                    for (v, l, who) in options { li { key: "{v}", button { r#type: "button", onclick: { let v = v.clone(); move |_| complete(&v) }, if let Some(m) = who { Face { user: m.user.to_string(), name: m.display_name, avatar: m.avatar, size: "small" } " " } strong { "{v}" } " {l}" } } }
                }
            }
            label { class: "sr", r#for: field, "{label}" }
            textarea { id: field, rows: "1", initial_value: "{typed.first}", placeholder: "{label}", aria_describedby: "{field}-keys",
                oninput: move |e| {
                    typed.typed(e.value(), false);
                    let now = chrono::Utc::now();
                    if !e.value().is_empty() && last_typing.peek().is_none_or(|l| (now - l).num_seconds() >= 4) {
                        last_typing.set(Some(now));
                        go(async move { if let Ok(c) = client() { let _ = c.typing(ch).await; } });
                    }
                },
                onkeydown: move |e| match e.key() {
                    Key::Tab if !e.modifiers().shift() => if let Some(v) = &first { e.prevent_default(); complete(v) },
                    Key::Escape => cancel_key(),
                    _ => {}
                },
            }
            Cursor { field, before: cursor }
            Toolbar { field, onemoji: move |()| emoji.set(true), onhelp: move |()| help.set(true) }
            div { class: "bar",
                span { class: "quiet small level-note {level}", {t(&format!("level.{level}"))} ": " {t(&format!("level.{level}_short"))} }
                if edit.is_none() {
                    label { class: "button", {t("write.attach")}
                        input { class: "sr", r#type: "file", name: "files", multiple: true, onchange: move |e| add(e.files()) }
                    }
                }
                button { class: "primary", if edit.is_some() { {t("common.save")} } else { {t("write.send")} } }
            }
            p { id: "{field}-keys", class: "sr", {t("write.keys")} }
        }
        if emoji() { EmojiPicker { onclose: move |()| emoji.set(false), onpick: move |e: String| { emoji.set(false); dom::relay_write(field, "insert", &e) } } }
        if help() { Help { postcard: is_open, bot: c.bot, commands: commands.read().clone().unwrap_or_default(), onclose: move |()| help.set(false) } }
    }
}
#[component]
fn Alt(label: String, onchange: EventHandler<String>) -> Element {
    let v = use_signal(String::new);
    use_effect(move || onchange.call(v()));
    rsx! { Field { label, value: v, optional: true } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn suggestions_while_writing() {
        for w in ["", "a", "anna", "anna.h", "hub"] { assert!(called("anna.huber", w), "{w}") }
        assert!(called("Anna Müller-Lüdenscheidt", "lüd") && called("Anna Huber", "hub") && !called("Anna Huber", "nna") && !called("Anna Huber", "b"));
        assert_eq!(token("Hallo @an"), Some(('@', "an")));
        assert_eq!(token("/umf"), Some(('/', "umf")));
        assert_eq!(token("Gut :dau"), Some((':', "dau")));
        assert_eq!(token("um 10:30"), None);
        assert_eq!(token("also :d"), None);
        assert_eq!(token(":-)"), None);
        assert_eq!(token("a /b"), None);
        assert_eq!(token("mail@an"), None);
        assert_eq!(token("é@"), None);
    }
    #[test]
    fn message_text_is_never_markup() {
        let html = dioxus_ssr::render_element(rsx! { Text { blocks: relay_client::format::blocks("# <b>\n- <i>\n```<u>```<img src=x onerror=alert(1)> **fett** https://a.org/\"><script>") } });
        assert!(!html.contains("<img") && !html.contains("<script") && html.contains("<strong") && html.contains("<h3") && html.contains("<li") && !["<b>", "<i>", "<u>"].iter().any(|x| html.contains(x)), "{html}");
    }
}
