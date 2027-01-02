//! A conversation as a file that everybody can open without Relay: a ZIP with a page to read, the
//! same as data, and the attachments.

use crate::{Client, Error, Result, format::{Block, Span, Style}, view::{self, MessageState, MessageView}, zip::Zip};
use chrono::Utc;
use relay_proto::*;
use serde::Serialize;
use std::fmt::Write;

/// The file is put together in memory.
const MAX_FILES: u64 = 1 << 30;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Backup {
    pub name: String,
    #[serde(skip)]
    pub data: Vec<u8>,
    pub messages: usize,
    pub files: usize,
    /// Attachments that could not be loaded any more.
    pub missing: usize,
}

fn html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
fn spans(v: &[Span]) -> String {
    v.iter().map(|s| {
        let t = html(&s.text);
        let t = match s.style { Style::Code => format!("<code>{t}</code>"), Style::Link => format!("<a href=\"{t}\" rel=\"noreferrer\">{t}</a>"), Style::Mention => format!("<b>{t}</b>"), Style::Text => t };
        let t = if s.italic { format!("<i>{t}</i>") } else { t };
        if s.bold { format!("<b>{t}</b>") } else { t }
    }).collect()
}
fn body(blocks: &[Block]) -> String {
    blocks.iter().map(|b| match b {
        Block::Text { spans: s } => format!("<p>{}</p>", spans(s)),
        Block::Heading { spans: s, .. } => format!("<h3>{}</h3>", spans(s)),
        Block::Code { text } => format!("<pre>{}</pre>", html(text)),
        Block::List { start, items } => {
            let items: String = items.iter().map(|i| format!("<li>{}</li>", spans(i))).collect();
            start.map_or_else(|| format!("<ul>{items}</ul>"), |n| format!("<ol start=\"{n}\">{items}</ol>"))
        }
    }).collect()
}
/// A name that is allowed on every system.
fn file_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).take(80).collect();
    let s = s.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if s.is_empty() { "relay".into() } else { s.into() }
}

/// Name of an attachment and where it is in the file, unless it is missing.
type Saved = (String, Option<String>);

fn page(title: &str, topic: &str, messages: &[(MessageView, Vec<Saved>)]) -> String {
    // The page loads nothing from anywhere, whatever a message contains.
    let mut out = format!("<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\">\
        <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src 'self' file:\"><title>{0}</title>\
        <style>body{{font:1rem/1.5 system-ui,sans-serif;max-width:50rem;margin:2rem auto;padding:0 1rem;color:#14213a;background:#fff}}article{{margin:1rem 0}}time{{color:#4d5b73;font-size:.85rem}}p{{margin:.1rem 0;white-space:pre-wrap;overflow-wrap:anywhere}}img{{max-width:20rem;max-height:20rem;display:block}}pre{{background:#e9eef3;padding:.7rem;overflow:auto}}blockquote{{margin:0;padding-left:.7rem;border-left:3px solid #6b7890;color:#4d5b73}}</style></head><body><h1>{0}</h1><p>{1}</p>", html(title), html(topic));
    for (m, files) in messages {
        let _ = write!(out, "<article id=\"{}\"><strong>{}</strong> <time datetime=\"{}\">{}</time>", m.id, html(m.via.as_ref().unwrap_or(&m.sender_name)), m.at.to_rfc3339(), m.at.format("%Y-%m-%d %H:%M UTC"));
        if let Some(q) = m.reply_to.and_then(|r| messages.iter().find(|(x, _)| x.id == r)) {
            let _ = write!(out, "<blockquote><a href=\"#{}\">{}</a> {}</blockquote>", q.0.id, html(&q.0.sender_name), html(&q.0.body.chars().take(120).collect::<String>()));
        }
        out += &body(&m.blocks);
        for (name, path) in files {
            let _ = match path {
                Some(p) if ["png", "jpg", "jpeg", "gif", "webp"].iter().any(|e| p.to_lowercase().ends_with(&format!(".{e}"))) => write!(out, "<p><a href=\"{0}\"><img src=\"{0}\" alt=\"{1}\">{1}</a></p>", html(p), html(name)),
                Some(p) => write!(out, "<p><a href=\"{}\">{}</a></p>", html(p), html(name)),
                None => write!(out, "<p>[{}]</p>", html(name)),
            };
        }
        if !m.reactions.is_empty() {
            let _ = write!(out, "<p>{}</p>", m.reactions.iter().map(|r| format!("{} {}", html(&r.emoji), r.users.len())).collect::<Vec<_>>().join("  "));
        }
        out += "</article>";
    }
    out + "</body></html>"
}

impl Client {
    /// Everything this person can read in a conversation. The file is not encrypted.
    pub async fn backup(&self, id: ChannelId, with_files: bool) -> Result<Backup> {
        { let st = &mut *self.st.lock().await; self.catch_up(st, id).await?; }
        while { let st = &mut *self.st.lock().await; self.older(st, id, 500).await? } {}
        self.look_back(&mut *self.st.lock().await, id);
        let (info, title, all) = {
            let st = self.st.lock().await;
            let ch = st.chans.get(&id).ok_or(Error::Invalid("not_member", "you are not in this conversation"))?;
            let v = view::channel(&st, id, ch).ok_or(Error::Waiting)?;
            (v.info, v.title, view::timeline(&st, ch).messages)
        };
        let readable = |m: &MessageView| m.system.is_none() && matches!(m.state, MessageState::Ok | MessageState::IdentityChanged);
        if with_files && all.iter().filter(|m| readable(m)).flat_map(|m| &m.attachments).map(|a| a.size).sum::<u64>() > MAX_FILES {
            return Err(Error::Invalid("backup_too_large", "the attachments are too large for one file"));
        }
        let now = Utc::now();
        let mut zip = Zip::new(now);
        let (mut files, mut missing, mut n) = (0, 0, 0);
        let mut shown = vec![];
        for m in &all {
            if !readable(m) { continue }
            let mut mine = vec![];
            for a in &m.attachments {
                n += 1;
                let path = format!("files/{n:04} {}", file_name(&a.name));
                let data = if with_files { Some(self.download(id, a).await) } else { None };
                mine.push((a.name.clone(), match data {
                    Some(Ok(d)) => { zip.add(&path, &d); files += 1; Some(path) }
                    Some(Err(Error::Offline(e))) => return Err(Error::Offline(e)),
                    Some(Err(_)) => { missing += 1; None }
                    None => None,
                }));
            }
            shown.push((m.clone(), mine));
        }
        let data = serde_json::json!({
            "format": "relay-conversation-1", "saved_at": now, "title": title, "conversation": info,
            // Without the keys of the attachments, which would open the copies on the server.
            "messages": all.iter().map(|m| { let mut m = m.clone(); m.attachments.iter_mut().for_each(|a| a.key = None); m }).collect::<Vec<_>>(),
        });
        zip.add("conversation.json", &serde_json::to_vec_pretty(&data).map_err(|e| Error::Storage(e.to_string()))?);
        zip.add("conversation.html", page(&title, &info.topic, &shown).as_bytes());
        Ok(Backup { name: format!("{} {}.zip", file_name(&title), now.format("%Y-%m-%d")), data: zip.finish(), messages: shown.len(), files, missing })
    }
}
