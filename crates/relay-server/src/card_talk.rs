//! How the welcome bot helps with cards: it explains them, shows the own one, changes it line by
//! line and finds those of others. People write the names of the lines in any of our languages.

use crate::{Shared, cards::may_browse, texts::{every, text}};
use relay_proto::*;
use relay_store::{Result, StoreError, User};
use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Line { Headline, Pronouns, Position, Unit, Organization, City, Country, Languages, Skills, Interests, OpenTo, About, Email, Phone, Web }
/// In the order in which they are shown.
const LINES: [(Line, &str); 15] = [
    (Line::Headline, "card.f_headline"), (Line::Pronouns, "card.f_pronouns"), (Line::Position, "card.f_position"), (Line::Unit, "card.f_unit"), (Line::Organization, "card.f_organization"),
    (Line::City, "card.f_city"), (Line::Country, "card.f_country"), (Line::Languages, "card.f_languages"), (Line::Skills, "card.f_skills"), (Line::Interests, "card.f_interests"),
    (Line::OpenTo, "card.f_open_to"), (Line::Email, "card.f_email"), (Line::Phone, "card.f_phone"), (Line::Web, "card.f_web"), (Line::About, "card.f_about"),
];

/// Finds what somebody means by a word: first in their own language, then in every other.
fn meant<T: Copy>(l: &str, word: &str, all: impl Iterator<Item = (T, String)> + Clone) -> Option<T> {
    let word = word.trim().to_lowercase();
    all.clone().find(|(_, k)| text(l, k, &[]).to_lowercase() == word).or_else(|| all.clone().find(|(_, k)| every(k).any(|t| t.to_lowercase() == word))).map(|x| x.0)
}
fn line(l: &str, word: &str) -> Option<Line> { meant(l, word, LINES.iter().map(|(x, k)| (*x, (*k).to_owned()))) }
fn language(l: &str, word: &str) -> Option<&'static str> {
    CARD_LANGUAGES.into_iter().find(|c| c.eq_ignore_ascii_case(word.trim())).or_else(|| meant(l, word, CARD_LANGUAGES.into_iter().map(|c| (c, format!("lang.{c}")))))
}
fn open_to(l: &str, word: &str) -> Option<OpenTo> {
    word.trim().to_lowercase().parse().ok().or_else(|| meant(l, word, OpenTo::ALL.iter().map(|o| (*o, format!("card.open_{}", o.as_str())))))
}

fn problem(l: &str, code: &str, entry: &str) -> String {
    format!("{} {}", text(l, &format!("error.{code}"), &[("message", entry)]), text(l, "bot.card_nothing", &[]))
}

/// Changes a card with lines such as `City: Berlin`. The error is the answer for the person.
fn change(l: &str, card: &Card, lines: &str) -> std::result::Result<Card, String> {
    let mut c = card.clone();
    let unknown = |w: &str| text(l, "bot.card_unknown", &[("line", &w.trim().chars().take(60).collect::<String>())]);
    let mut about: Option<Vec<&str>> = None;
    for raw in lines.lines() {
        // The bot shows cards as lists. Lines copied from there work as they are.
        let plain = raw.trim().trim_start_matches(['-', '*', '•']).trim_start();
        let found = plain.split_once(':').and_then(|(k, v)| Some((line(l, k.trim().trim_matches('*'))?, v.trim_start_matches('*').trim())));
        let Some((what, v)) = found else {
            match &mut about {
                Some(a) => a.push(raw.trim()),
                None if plain.is_empty() => {}
                None => return Err(unknown(plain)),
            }
            continue;
        };
        if what == Line::About { about = Some(vec![v]); continue; }
        if let Some(a) = about.take() { c.about = a.join("\n"); }
        let parts = || v.split([',', ';']).map(str::trim).filter(|s| !s.is_empty());
        let mut contacts = |kind: ContactKind| {
            c.contacts.retain(|x| x.kind != kind);
            for p in parts() {
                let private = p.strip_suffix(')').and_then(|p| p.rsplit_once('(')).filter(|(_, w)| every("card.private").any(|t| t.to_lowercase() == w.trim().to_lowercase()));
                c.contacts.push(Contact { kind, private: private.is_some(), value: private.map_or(p, |x| x.0).trim().to_owned() });
            }
        };
        match what {
            Line::Headline => c.headline = v.into(),
            Line::Pronouns => c.pronouns = v.into(),
            Line::Position => c.position = v.into(),
            Line::Unit => c.unit = v.into(),
            Line::Organization => c.organization = v.into(),
            Line::City => c.city = v.into(),
            Line::Country => c.country = v.into(),
            Line::Skills => c.skills = parts().map(str::to_owned).collect(),
            Line::Interests => c.interests = parts().map(str::to_owned).collect(),
            Line::Languages => c.languages = parts().map(|p| language(l, p).map(str::to_owned).ok_or_else(|| problem(l, "card_language", p))).collect::<std::result::Result<_, _>>()?,
            Line::OpenTo => c.open_to = parts().map(|p| open_to(l, p).ok_or_else(|| unknown(p))).collect::<std::result::Result<_, _>>()?,
            Line::Email => contacts(ContactKind::Email),
            Line::Phone => contacts(ContactKind::Phone),
            Line::Web => contacts(ContactKind::Web),
            Line::About => {}
        }
    }
    if let Some(a) = about { c.about = a.join("\n"); }
    c.tidy().map_err(|CardProblem(code, v)| problem(l, code, &v))
}

/// A card as lines that [`change`] understands.
fn show(l: &str, c: &Card) -> String {
    let t = |k: &str| text(l, k, &[]);
    let contacts = |kind: ContactKind| c.contacts.iter().filter(|x| x.kind == kind).map(|x| if x.private { format!("{} ({})", x.value, t("card.private")) } else { x.value.clone() }).collect::<Vec<_>>().join(", ");
    let mut out = String::new();
    for (what, key) in LINES {
        let v = match what {
            Line::Headline => c.headline.clone(),
            Line::Pronouns => c.pronouns.clone(),
            Line::Position => c.position.clone(),
            Line::Unit => c.unit.clone(),
            Line::Organization => c.organization.clone(),
            Line::City => c.city.clone(),
            Line::Country => c.country.clone(),
            Line::Languages => c.languages.iter().map(|x| t(&format!("lang.{x}"))).collect::<Vec<_>>().join(", "),
            Line::Skills => c.skills.join(", "),
            Line::Interests => c.interests.join(", "),
            Line::OpenTo => c.open_to.iter().map(|o| t(&format!("card.open_{}", o.as_str()))).collect::<Vec<_>>().join(", "),
            Line::Email => contacts(ContactKind::Email),
            Line::Phone => contacts(ContactKind::Phone),
            Line::Web => contacts(ContactKind::Web),
            // Last, because it may have several lines.
            Line::About => c.about.clone(),
        };
        if !v.is_empty() { let _ = writeln!(out, "- **{}**: {v}", t(key)); }
    }
    out.trim_end().to_owned()
}

fn help(l: &str) -> String {
    let t = |k: &str| text(l, k, &[]);
    let example = format!("```\n/card\n{}: {}\n{}: +49 30 23125000\n{}: anna@example.org ({})\n```", t("card.f_interests"), t("bot.card_example"), t("card.f_phone"), t("card.f_email"), t("card.private"));
    let fields = LINES.iter().map(|(_, k)| t(k)).collect::<Vec<_>>().join(", ");
    let fields = text(l, "bot.card_fields", &[("fields", &fields), ("where", &format!("*{} → {}*", t("side.settings"), t("set.card")))]);
    format!("# {}\n\n{}\n\n{}\n\n{example}\n\n{fields}\n\n{}", t("set.card"), t("bot.card_about"), t("bot.card_write"), t("bot.card_next"))
}
fn whole(l: &str, m: Option<&MyCard>) -> String {
    let t = |k: &str| text(l, k, &[]);
    match m {
        None => format!("{}\n\n{}", t("card.is_none"), help(l)),
        Some(m) => format!("# {}\n\n{}\n\n{}\n\n{}", t("set.card"), t(if m.published { "card.is_public" } else { "card.is_draft" }), show(l, &m.card), t("bot.card_next")),
    }
}

/// `/card`, alone or with something to do.
pub async fn own(app: &Shared, u: &User, l: &str, rest: &str) -> Result<String> {
    let t = |k: &str| text(l, k, &[]);
    let mine = match app.store.my_card(u.id).await {
        Err(StoreError::NotFound) => return Ok(t("bot.cards_off")),
        m => m?,
    };
    let word = rest.trim().to_lowercase();
    let is = |name: &str, key: &str| word == name || word == t(key).to_lowercase();
    if word.is_empty() { return Ok(whole(l, mine.as_ref())); }
    if word == "help" || word == "?" { return Ok(help(l)); }
    if is("publish", "card.publish") || is("hide", "card.hide") {
        let on = is("publish", "card.publish");
        let Some(m) = mine else { return Ok(whole(l, None)) };
        if on && m.card.is_empty() { return Ok(t("error.card_empty")); }
        let m = app.store.save_card(u, &m.card, on).await?;
        return Ok(whole(l, Some(&m)));
    }
    if word == "delete yes" {
        return Ok(if app.store.delete_card(u.id).await? { t("bot.card_deleted") } else { t("card.is_none") });
    }
    if is("delete", "card.delete") { return Ok(if mine.is_some() { t("bot.card_delete") } else { t("card.is_none") }); }
    let (old, published) = mine.map_or_else(Default::default, |m| (m.card, m.published));
    let new = match change(l, &old, rest) {
        Err(why) => return Ok(format!("{why}\n\n{}", text(l, "bot.card_fields", &[("fields", &LINES.iter().map(|(_, k)| t(k)).collect::<Vec<_>>().join(", ")), ("where", &format!("*{} → {}*", t("side.settings"), t("set.card")))]))),
        Ok(c) => c,
    };
    if published && new.is_empty() { return Ok(format!("{} {}", t("error.card_empty"), t("bot.card_nothing"))); }
    let m = app.store.save_card(u, &new, published).await?;
    Ok(format!("{}\n\n{}", t("bot.card_saved"), whole(l, Some(&m))))
}

/// `/cards` and words to look for.
pub async fn others(app: &Shared, u: &User, l: &str, words: &str) -> Result<String> {
    const SHOWN: i64 = 10;
    let t = |k: &str| text(l, k, &[]);
    if app.effective().cards != Some(true) { return Ok(t("bot.cards_off")); }
    if !may_browse(u) { return Ok(t("bot.cards_closed")); }
    if words.trim().is_empty() { return Ok(format!("{}\n\n{}", t("bot.cards_how"), t("bot.cards_rest"))); }
    let found = app.store.cards(&CardFilter { q: words.into(), ..Default::default() }, 0, SHOWN).await?;
    let name = |e: &CardEntry| format!("{} ({})", e.display_name.replace(['*', '`', '#'], ""), e.user);
    Ok(match found.items.as_slice() {
        [] => t("card.nothing"),
        [e] => format!("# {}\n\n{}", name(e), show(l, &e.card)),
        many => {
            let lines: Vec<String> = many.iter().map(|e| {
                let about: Vec<String> = [e.card.headline.clone(), e.card.work(), e.card.place()].into_iter().filter(|s| !s.is_empty()).collect();
                format!("- **{}**{}{}", name(e), if about.is_empty() { "" } else { ": " }, about.join("; "))
            }).collect();
            format!("{}\n\n{}\n\n{}", text(l, "bot.cards_found", &[("n", &found.total.to_string())]), lines.join("\n"), t("bot.cards_rest"))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: [&str; 9] = ["da", "de", "en", "es", "fr", "it", "nl", "pl", "pt"];

    fn full() -> Card {
        Card {
            headline: "Builds: bridges".into(), pronouns: "they/them".into(), about: "First line\n\nhttps://example.org: more".into(), organization: "City".into(), unit: "IT".into(), position: "Engineer".into(),
            city: "Köln".into(), country: "Germany".into(), skills: vec!["Rust".into(), "Go".into()], interests: vec!["Chess".into()], languages: CARD_LANGUAGES.iter().map(|s| (*s).into()).collect(), open_to: OpenTo::ALL.to_vec(),
            contacts: vec![Contact { kind: ContactKind::Email, private: true, value: "a@example.org".into() }, Contact { kind: ContactKind::Phone, private: false, value: "+49 30 1".into() }, Contact { kind: ContactKind::Phone, private: true, value: "110".into() }, Contact { kind: ContactKind::Web, private: false, value: "https://example.org".into() }],
        }.tidy().unwrap()
    }

    /// Whatever the bot shows can be sent back to it, in every language and into every other.
    #[test]
    fn a_shown_card_can_be_read_again() {
        for l in ALL {
            let shown = show(l, &full());
            assert!(!shown.contains("card.") && !shown.contains("lang."), "{l}: {shown}");
            for reader in ALL { assert_eq!(change(reader, &Card::default(), &shown), Ok(full()), "{l} → {reader}"); }
            let h = help(l);
            assert!(!h.contains(['{', '}']) && !h.contains("bot.") && !h.contains(" card."), "{l}: {h}");
            let example = h.split("```").nth(1).unwrap().trim().strip_prefix("/card\n").unwrap();
            let c = change(l, &Card::default(), example).unwrap();
            assert!(c.interests.len() == 2 && c.contacts.len() == 2 && c.contacts.iter().filter(|c| c.private).count() == 1, "{l}: {c:?}");
        }
    }
    #[test]
    fn single_lines_change_or_empty_one_thing() {
        let c = change("de", &full(), "ort : Bonn").unwrap();
        assert_eq!(c, Card { city: "Bonn".into(), ..full() });
        let c = change("en", &full(), "Phone:\nAbout me: New\nCity: Berlin").unwrap();
        assert!(c.contacts.len() == 2 && c.about == "New" && c.city == "Berlin");
        for (bad, says) in [("Shoe size: 43", "Shoe size: 43"), ("hello", "hello"), ("Languages: English, Klingon", "Klingon"), ("Open to: marriage", "marriage"), ("Phone: call me", "call me"), ("Website: javascript:alert(1)", "javascript")] {
            let e = change("en", &full(), bad).unwrap_err();
            assert!(e.contains(says) && e.contains("Nothing was changed"), "{bad}: {e}");
        }
    }
}
