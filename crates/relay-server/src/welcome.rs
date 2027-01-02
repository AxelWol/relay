//! The welcome bot: greets new people and answers from the user manual. It follows fixed rules and
//! asks nobody else.

use crate::{Shared, card_talk, error::{Answer, fail}, manual, texts::{fill, text}};
use relay_proto::*;
use relay_store::User;
use serde_json::{Value, json};

/// Those about cards are left out on servers without cards.
fn names(cards: bool) -> impl Iterator<Item = &'static str> {
    ["start", "guide", "ask", "card", "cards", "welcome"].into_iter().filter(move |c| cards || !c.starts_with("card"))
}

/// What the bot understands, like the commands of plugins.
pub fn commands(language: &str, cards: bool) -> Vec<Value> {
    names(cards).map(|c| json!({ "name": c, "help": text(language, &format!("bot.c_{c}"), &[]).replace('`', ""), "plugin": WELCOME_BOT })).collect()
}

/// The conversation of a person with the bot. A new one begins with the welcome message; `again`
/// repeats it in one that exists.
pub async fn open(app: &Shared, user: &User, again: bool) -> Answer<ChannelId> {
    if app.effective().welcome_bot != Some(true) {
        return Err(fail(ErrorCode::NotFound, "this server has no welcome bot"));
    }
    if user.info.role == ServerRole::Bot {
        return Err(fail(ErrorCode::Forbidden, "the welcome bot talks with people only"));
    }
    let l = app.store.language(user.id).await?;
    let (id, new) = app.store.welcome_channel(user, &text(&l, "bot.name", &[])).await?;
    if new || again { greet(app, user, &l, id).await?; }
    Ok(id)
}
async fn greet(app: &Shared, user: &User, language: &str, id: ChannelId) -> relay_store::Result<()> {
    let names = [("name", user.info.display_name.as_str()), ("server", &app.name())];
    let first = match app.effective().welcome_message {
        Some(m) => fill(&m, &names),
        None => text(language, "bot.hello", &names),
    };
    app.store.post_as_bot(id, &first).await?;
    app.store.post_as_bot(id, &format!("{}\n\n{}", text(language, "bot.intro", &[]), list(language, app.effective().cards == Some(true)))).await?;
    Ok(())
}

/// Answers a message in the conversation with the bot. Runs after the message was stored.
pub fn answer(app: &Shared, id: ChannelId, from: &UserAddr, content: &Content) {
    let Content::Text { body, .. } = content else { return };
    let (app, from, body) = (app.clone(), from.clone(), body.clone());
    tokio::spawn(async move {
        let r = async {
            let user = app.store.user(from.name()).await?;
            let l = app.store.language(user.id).await?;
            if app.effective().welcome_bot != Some(true) {
                return app.store.post_as_bot(id, &text(&l, "bot.off", &[])).await.map(|_| ());
            }
            let (command, rest) = command(&body);
            let answer = match command.as_deref() {
                Some("card") => Some(card_talk::own(&app, &user, &l, rest).await?),
                Some("cards") => Some(card_talk::others(&app, &user, &l, rest).await?),
                _ => reply(&l, user.info.role, app.effective().cards == Some(true), &body),
            };
            match answer {
                Some(t) => app.store.post_as_bot(id, &t).await.map(|_| ()),
                None => greet(&app, &user, &l, id).await,
            }
        };
        if let Err(e) = r.await { tracing::warn!(error = %e, "the welcome bot could not answer"); }
    });
}

/// The command at the beginning of a message, in small letters, and what follows.
fn command(body: &str) -> (Option<String>, &str) {
    let body = body.trim();
    let Some(command) = body.strip_prefix('/') else { return (None, body) };
    let (name, rest) = command.split_once(char::is_whitespace).unwrap_or((command, ""));
    (Some(name.to_lowercase()), rest.trim())
}

/// `None` stands for the welcome message.
fn reply(l: &str, role: ServerRole, cards: bool, body: &str) -> Option<String> {
    let (name, rest) = command(body);
    Some(match name.as_deref() {
        None => question(l, rest, cards),
        Some("welcome") => return None,
        Some("start") => start(l, role, cards),
        Some("guide") => guide(l, rest),
        Some("ask") => question(l, rest, cards),
        Some(name) => format!("{}\n\n{}", text(l, "bot.unknown", &[("command", &format!("`/{}`", name.replace('`', "")))]), list(l, cards)),
    })
}

fn list(l: &str, cards: bool) -> String {
    let all: Vec<String> = names(cards).map(|c| format!("- `/{c}`: {}", text(l, &format!("bot.c_{c}"), &[]))).collect();
    all.join("\n")
}
fn topics(m: &manual::Manual) -> String {
    m.chapters().enumerate().map(|(i, t)| format!("{}. {}", i + 1, t.title)).collect::<Vec<_>>().join("\n")
}

fn guide(l: &str, wanted: &str) -> String {
    let m = manual::of(l);
    if wanted.is_empty() {
        return format!("# {}\n\n{}\n\n{}", text(l, "bot.topics", &[]), topics(m), text(l, "bot.topics_how", &[]));
    }
    let number = wanted.parse::<usize>().ok().and_then(|n| m.chapters().nth(n.checked_sub(1)?));
    let named = || m.chapters().find(|t| t.title.to_lowercase() == wanted.to_lowercase());
    match number.or_else(named).or_else(|| m.find(wanted).first().copied()) {
        Some(t) => format!("# {}\n\n{}", t.title, t.whole()),
        None => nothing(l),
    }
}
fn question(l: &str, asked: &str, cards: bool) -> String {
    let m = manual::of(l);
    if manual::is_empty(asked) { return format!("{}\n\n{}", text(l, "bot.how", &[]), list(l, cards)); }
    let found = m.find(asked);
    let Some(best) = found.first() else { return nothing(l) };
    let (part, cut) = best.about(asked);
    let number = |t: &manual::Topic| m.chapters().position(|c| c.title == t.title).map(|i| format!("`/guide {}`", i + 1));
    let mut out = format!("# {}\n\n{part}", best.title);
    if cut && let Some(n) = number(best) { out += &format!("\n\n{}", text(l, "bot.part", &[("command", &n)])); }
    let more: Vec<String> = found[1..].iter().filter_map(|t| Some(format!("- {}: {}", t.title, number(t)?))).take(3).collect();
    if !more.is_empty() { out += &format!("\n\n{}\n\n{}", text(l, "bot.more", &[]), more.join("\n")); }
    out
}
fn nothing(l: &str) -> String {
    format!("{}\n\n{}", text(l, "bot.none", &[("command", "`/guide`")]), text(l, "bot.admin", &[]))
}

/// The first steps. Names of buttons are those that the person sees.
fn start(l: &str, role: ServerRole, cards: bool) -> String {
    let t = |k: &str| text(l, k, &[]);
    let at = |k: &str| format!("*{} → {}*", t("side.settings"), t(k));
    let limited = matches!(role, ServerRole::Guest | ServerRole::Newcomer);
    let steps = [
        Some(text(l, "bot.start_code", &[("where", &at("set.security"))])),
        Some(text(l, "bot.start_profile", &[("where", &at("set.profile"))])),
        cards.then(|| text(l, "bot.start_card", &[("where", &at("set.card"))])),
        (role != ServerRole::Guest).then(|| text(l, "bot.start_channel", &[("button", &format!("*{}*", t("side.discover")))])),
        (!limited).then(|| text(l, "bot.start_write", &[("button", &format!("*{}*", t("side.new_message")))])),
        Some(text(l, "bot.start_signs", &[("open", &format!("*{}*", t("level.open"))), ("letter", &format!("*{}*", t("level.protected"))), ("sealed", &format!("*{}*", t("level.confidential")))])),
        Some(text(l, "bot.start_scam", &[("command", &format!("`/guide {}`", text(l, "scam.title", &[]).to_lowercase()))])),
        Some(text(l, "bot.start_notices", &[("where", &at("set.notices"))])),
        Some(t("bot.start_device")),
    ];
    let steps: Vec<String> = steps.into_iter().flatten().enumerate().map(|(i, s)| format!("{}. {s}", i + 1)).collect();
    format!("# {}\n\n{}\n\n{}", t("bot.start"), steps.join("\n"), t("bot.how"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use relay_client::format::{Block, blocks};
    const ALL: [&str; 9] = ["da", "de", "en", "es", "fr", "it", "nl", "pl", "pt"];
    fn reply(l: &str, role: ServerRole, q: &str) -> Option<String> { super::reply(l, role, true, q) }

    #[test]
    fn everybody_gets_an_answer_in_their_language() {
        for l in ALL {
            for (role, steps) in [(ServerRole::Member, 9), (ServerRole::Newcomer, 8), (ServerRole::Guest, 7)] {
                let s = reply(l, role, "/start").unwrap();
                let n = blocks(&s).into_iter().find_map(|b| if let Block::List { start: Some(1), items } = b { Some(items.len()) } else { None });
                assert_eq!(n, Some(steps), "{l}: {s}");
                assert!(!s.contains(['{', '}']) && !s.contains("bot.") && !s.contains("side.") && !s.contains("set."), "{l}: {s}");
            }
            for q in ["/guide", "/guide 1", "/GUIDE 99", "/ask", "", "/ask password", "/what", "xyzzy", "password"] {
                let s = reply(l, ServerRole::Member, q).unwrap();
                assert!(s.len() > 40 && !s.contains("bot.") && Content::text(&s).validate().is_ok(), "{l} {q}: {s}");
            }
        }
        for (l, hello) in [("en", "Hello!"), ("de", "Guten Morgen"), ("da", "Tak"), ("en", "Who are you?"), ("en", "👋"), ("en", "/ask")] {
            assert!(reply(l, ServerRole::Member, hello).unwrap().starts_with(&text(l, "bot.how", &[])), "{hello}");
        }
        // The example in the help works in every language.
        for l in ALL {
            let help = text(l, "bot.c_ask", &[]);
            let s = reply(l, ServerRole::Member, help.split('`').nth(1).unwrap()).unwrap();
            assert!(s.to_uppercase().contains("USB"), "{l}: {s}");
        }
        assert_eq!(reply("en", ServerRole::Member, "/welcome"), None);
        let s = reply("en", ServerRole::Member, "I forgot my password").unwrap();
        assert!(s.starts_with("# Never lose access\n") && s.contains("- **Recovery code**: On paper"), "{s}");
        let s = reply("en", ServerRole::Member, "/ask what does the yellow number in my list mean").unwrap();
        assert!(s.contains("**The yellow number**") && s.contains("`/guide 10`"), "{s}");
        assert!(reply("en", ServerRole::Member, "/guide never lose access").unwrap().contains("**If all of them are lost**"));
        assert!(reply("de", ServerRole::Member, "/guide 2").unwrap().starts_with("# Anmelden\n"));
        // Without cards, the bot does not speak of them.
        for q in ["/start", "/ask", "/nothing"] {
            assert!(super::reply("en", ServerRole::Member, true, q).unwrap().contains("`/card`") && !super::reply("en", ServerRole::Member, false, q).unwrap().contains("/card"), "{q}");
        }
        assert!(reply("en", ServerRole::Member, "/``` x").unwrap().contains("`/`"));
    }

    /// Every chapter looks like a message: what the format does not know would show its signs.
    #[test]
    fn every_chapter_is_shown_in_the_format_of_messages() {
        for l in ALL {
            for i in 1..=manual::of(l).chapters().count() {
                let s = reply(l, ServerRole::Member, &format!("/guide {i}")).unwrap();
                for b in blocks(&s) {
                    let all = match b { Block::Text { spans } | Block::Heading { spans, .. } => vec![spans], Block::List { items, .. } => items, Block::Code { text } => panic!("{l} {i}: {text}") };
                    for s in all.iter().flatten().filter(|s| s.style == relay_client::format::Style::Text) { assert!(!s.text.contains("**") && !s.text.contains("]("), "{l} {i}: {}", s.text); }
                }
            }
        }
    }
}
