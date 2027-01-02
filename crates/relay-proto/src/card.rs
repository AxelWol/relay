//! The card that people can write about themselves and publish in the channel "Community". Its
//! fields are those of a vCard, so every address book can read it.

use crate::*;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt::Write;

/// Languages people can name, as ISO 639 codes. `sgn` stands for sign language.
pub const CARD_LANGUAGES: [&str; 42] = [
    "ar", "bg", "bs", "cs", "da", "de", "el", "en", "es", "et", "fa", "fi", "fr", "ga", "he", "hi", "hr", "hu", "is", "it", "ja",
    "ko", "lt", "lv", "mk", "mt", "nb", "nl", "pl", "pt", "ro", "ru", "sgn", "sk", "sl", "sq", "sr", "sv", "tr", "uk", "ur", "zh",
];

/// What somebody publishes about themselves. Everything is optional. The name, the picture and the
/// address in Relay come from the account.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    /// One line that says who this is.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub headline: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pronouns: String,
    /// The only text with several lines.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub about: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub organization: String,
    /// Department or team in the organisation.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub position: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub city: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub country: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub interests: Vec<String>,
    /// Codes from [`CARD_LANGUAGES`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    /// What others may ask for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub open_to: Vec<OpenTo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub contacts: Vec<Contact>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contact {
    pub kind: ContactKind,
    #[serde(default)]
    pub private: bool,
    pub value: String,
}

macro_rules! names {
    ($name:ident { $($v:ident = $s:literal),+ }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($v),+ }
        impl $name {
            pub const ALL: &[Self] = &[$(Self::$v),+];
            pub fn as_str(self) -> &'static str { match self { $(Self::$v => $s),+ } }
        }
        impl std::str::FromStr for $name {
            type Err = ();
            fn from_str(s: &str) -> Result<Self, ()> { Self::ALL.iter().copied().find(|v| v.as_str() == s).ok_or(()) }
        }
    };
}
names!(ContactKind { Email = "email", Phone = "phone", Web = "web" });
names!(OpenTo { Questions = "questions", Projects = "projects", Mentoring = "mentoring", Exchange = "exchange" });

/// Somebody's card as others see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CardEntry {
    pub user: UserAddr,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<Avatar>,
    pub card: Card,
    pub updated_at: DateTime<Utc>,
}
/// The own card. Without `published`, nobody else sees it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MyCard {
    pub card: Card,
    pub published: bool,
    pub updated_at: DateTime<Utc>,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveCard {
    pub card: Card,
    pub published: bool,
}
/// Narrows the list of cards. Everything that is set must fit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CardFilter {
    /// Words that all have to be somewhere on the card or in the name.
    pub q: String,
    pub organization: String,
    /// A city or a country.
    pub place: String,
    /// A skill or an interest.
    pub skill: String,
    pub language: String,
    pub open_to: String,
}
/// What the published cards can be filtered by, most frequent first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardFilters {
    pub organizations: Vec<Count>,
    pub places: Vec<Count>,
    pub skills: Vec<Count>,
    pub languages: Vec<Count>,
    pub open_to: Vec<Count>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    pub value: String,
    pub count: i64,
}

/// What is wrong with a card, and the entry it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardProblem(pub &'static str, pub String);
impl std::fmt::Display for CardProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match self.0 {
            "card_email" => "this is not an e-mail address",
            "card_phone" => "this is not a phone number",
            "card_web" => "this is not a web address",
            "card_language" => "this language is not in the list",
            "card_long" => "this entry is too long",
            "card_many" => "there are too many entries here",
            _ => return f.write_str("a card needs at least one entry before it can be published"),
        };
        write!(f, "{what}: {}", self.1)
    }
}

/// Without characters that hide or turn text around.
fn clean(s: &str) -> String {
    s.chars().filter(|c| (*c == '\n' || !c.is_control()) && !matches!(*c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFEFF)).collect()
}
fn line(s: &str, max: usize) -> Result<String, CardProblem> {
    let s = clean(&s.replace(['\t', '\r'], " ")).split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > max { Err(CardProblem("card_long", s.chars().take(30).collect::<String>() + "…")) } else { Ok(s) }
}
fn list(v: &[String], max: usize) -> Result<Vec<String>, CardProblem> {
    let mut out: Vec<String> = vec![];
    for s in v {
        let s = line(s, 60)?;
        if !s.is_empty() && !out.iter().any(|o| o.to_lowercase() == s.to_lowercase()) { out.push(s); }
    }
    if let Some(s) = out.get(max) { return Err(CardProblem("card_many", s.clone())); }
    Ok(out)
}
fn contact(c: &Contact) -> Result<Contact, CardProblem> {
    let value = line(&c.value, 200)?;
    let odd = |v: &str| v.contains(|c: char| c.is_whitespace() || "<>\"\\".contains(c));
    let (value, code, fine) = match c.kind {
        ContactKind::Email => {
            let fine = value.split_once('@').is_some_and(|(l, d)| !l.is_empty() && d.contains('.') && !d.starts_with(['.', '-']) && !d.ends_with('.') && !d.contains('@')) && !odd(&value) && !value.contains([',', ';', ':', '(', ')', '?', '&']);
            (value, "card_email", fine)
        }
        ContactKind::Phone => {
            let digits = value.chars().filter(char::is_ascii_digit).count();
            let fine = (3..=20).contains(&digits) && value.len() <= 40 && value.chars().all(|c| c.is_ascii_digit() || " +-()/.".contains(c));
            (value, "card_phone", fine)
        }
        ContactKind::Web => {
            // Nobody types the beginning. Anything but a web page stays out: it could run a program.
            let value = if value.contains("://") { value } else { format!("https://{value}") };
            let host = value.strip_prefix("https://").or_else(|| value.strip_prefix("http://")).map(|r| r.split(['/', '?', '#']).next().unwrap_or_default());
            let fine = host.is_some_and(|h| h.contains('.') && !h.starts_with('.') && !h.ends_with('.') && !h.contains('@') && h.split_once(':').is_none_or(|(_, p)| p.parse::<u16>().is_ok())) && !odd(&value);
            (value, "card_web", fine)
        }
    };
    if fine { Ok(Contact { value, ..c.clone() }) } else { Err(CardProblem(code, c.value.clone())) }
}

impl Card {
    /// Removes what is empty, double or invisible, and refuses what does not belong there.
    pub fn tidy(&self) -> Result<Self, CardProblem> {
        let about = clean(&self.about.replace("\r\n", "\n").replace('\t', " ")).trim().to_owned();
        if about.chars().count() > 1000 { return Err(CardProblem("card_long", about.chars().take(30).collect::<String>() + "…")); }
        let mut languages: Vec<String> = vec![];
        for l in &self.languages {
            if !CARD_LANGUAGES.contains(&l.as_str()) { return Err(CardProblem("card_language", l.chars().take(30).collect())); }
            if !languages.contains(l) { languages.push(l.clone()); }
        }
        let mut contacts: Vec<Contact> = vec![];
        for c in self.contacts.iter().filter(|c| !c.value.trim().is_empty()) {
            let c = contact(c)?;
            if !contacts.iter().any(|o| o.kind == c.kind && o.value == c.value) { contacts.push(c); }
        }
        if let Some(c) = contacts.get(10) { return Err(CardProblem("card_many", c.value.clone())); }
        Ok(Self {
            headline: line(&self.headline, 120)?, pronouns: line(&self.pronouns, 40)?, about,
            organization: line(&self.organization, 120)?, unit: line(&self.unit, 120)?, position: line(&self.position, 120)?,
            city: line(&self.city, 80)?, country: line(&self.country, 80)?,
            skills: list(&self.skills, 20)?, interests: list(&self.interests, 20)?, languages,
            open_to: OpenTo::ALL.iter().copied().filter(|o| self.open_to.contains(o)).collect(), contacts,
        })
    }
    pub fn is_empty(&self) -> bool { *self == Self::default() }

    /// Position, department and organisation in one line.
    pub fn work(&self) -> String { join(&[&self.position, &self.unit, &self.organization]) }
    pub fn place(&self) -> String { join(&[&self.city, &self.country]) }

    /// The card as a message, for the search and for apps that know nothing about cards. It has no
    /// labels, because readers have different languages.
    pub fn body(&self) -> String {
        let contacts: Vec<&str> = self.contacts.iter().map(|c| c.value.as_str()).collect();
        let parts = [&self.headline, &self.pronouns, &self.work(), &self.place(), &self.skills.join(", "), &self.interests.join(", "), &self.about, &contacts.join("\n")];
        parts.into_iter().filter(|p| !p.is_empty()).map(String::as_str).collect::<Vec<_>>().join("\n")
    }
}
fn join(v: &[&String]) -> String { v.iter().filter(|s| !s.is_empty()).map(|s| s.as_str()).collect::<Vec<_>>().join(", ") }

impl CardEntry {
    /// The card as a file for address books: vCard 4.0 (RFC 6350), with the fields for skills and
    /// interests from RFC 6715 and for pronouns from RFC 9554.
    pub fn to_vcard(&self) -> String {
        let c = &self.card;
        let esc = |s: &str| s.replace('\\', "\\\\").replace(',', "\\,").replace(';', "\\;").replace('\n', "\\n");
        let mut out = String::new();
        let mut put = |name: &str, value: &str| {
            // Lines have at most 75 bytes; the rest follows after a space.
            let mut n = 0;
            // Cards come tidied from an honest server. From another one, control characters could begin a
            // line of their own.
            for ch in format!("{name}:{value}").chars().filter(|c| !c.is_control()) {
                if n + ch.len_utf8() > 75 { out += "\r\n "; n = 1; }
                out.push(ch);
                n += ch.len_utf8();
            }
            out += "\r\n";
        };
        put("BEGIN", "VCARD");
        put("VERSION", "4.0");
        put("FN", &esc(&self.display_name));
        let (first, last) = self.display_name.rsplit_once(' ').unwrap_or((&self.display_name, ""));
        put("N", &format!("{};{};;;", esc(last), esc(first)));
        let mut text = |name: &str, v: &str| if !v.is_empty() { put(name, &esc(v)); };
        text("PRONOUNS", &c.pronouns);
        text("TITLE", &c.position);
        for s in &c.skills { text("EXPERTISE", s); }
        for s in &c.interests { text("INTEREST", s); }
        for l in &c.languages { text("LANG", l); }
        text("NOTE", &[&c.headline, &c.about].into_iter().filter(|s| !s.is_empty()).map(String::as_str).collect::<Vec<_>>().join("\n\n"));
        if !c.organization.is_empty() || !c.unit.is_empty() {
            let mut v = esc(&c.organization);
            if !c.unit.is_empty() { let _ = write!(v, ";{}", esc(&c.unit)); }
            put("ORG", &v);
        }
        if !c.city.is_empty() || !c.country.is_empty() { put("ADR;TYPE=work", &format!(";;;{};;;{}", esc(&c.city), esc(&c.country))); }
        for x in &c.contacts {
            let name = match x.kind { ContactKind::Email => "EMAIL", ContactKind::Phone => "TEL", ContactKind::Web => "URL" };
            // A web address is not text, so nothing in it is marked.
            let value = if x.kind == ContactKind::Web { x.value.clone() } else { esc(&x.value) };
            put(&format!("{name};TYPE={}", if x.private { "home" } else { "work" }), &value);
        }
        put("X-RELAY-ADDRESS", &self.user.to_string());
        put("REV", &self.updated_at.format("%Y%m%dT%H%M%SZ").to_string());
        put("END", "VCARD");
        out
    }
    /// A file name without anything that means something to a system.
    pub fn file_name(&self) -> String {
        format!("{}.vcf", self.display_name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect::<String>().trim())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(kind: ContactKind, value: &str) -> Card { Card { contacts: vec![Contact { kind, private: false, value: value.into() }], ..Default::default() } }

    #[test]
    fn a_card_is_tidied() {
        let c = Card {
            headline: "  Builds\u{202E}   bridges\n".into(), about: "One\r\nTwo\u{7} ".into(), skills: vec!["Rust".into(), " ".into(), "rust".into(), "Go".into()],
            languages: vec!["de".into(), "de".into(), "sgn".into()], open_to: vec![OpenTo::Mentoring, OpenTo::Questions, OpenTo::Mentoring],
            contacts: vec![Contact { kind: ContactKind::Web, private: true, value: "example.org/a?b=1".into() }, Contact { kind: ContactKind::Phone, private: false, value: " ".into() }], ..Default::default()
        }.tidy().unwrap();
        assert_eq!((c.headline.as_str(), c.about.as_str()), ("Builds bridges", "One\nTwo"));
        assert_eq!((c.skills.join(","), c.languages.join(","), c.open_to.as_slice()), ("Rust,Go".into(), "de,sgn".into(), [OpenTo::Questions, OpenTo::Mentoring].as_slice()));
        assert_eq!(c.contacts, [Contact { kind: ContactKind::Web, private: true, value: "https://example.org/a?b=1".into() }]);
        assert_eq!(c.tidy().unwrap(), c, "a second time changes nothing");
        assert!(Card { headline: " \n".into(), ..Default::default() }.tidy().unwrap().is_empty());
    }
    #[test]
    fn what_does_not_belong_there_is_refused() {
        for (kind, good, bad) in [
            (ContactKind::Email, ["anna@example.org", "a.b+c@mail.example.org"].as_slice(), ["anna", "a@b", "a b@example.org", "a@example.org?bcc=x@y.org", "<a@example.org>"].as_slice()),
            (ContactKind::Phone, &["+49 (0)30 123-45/6", "110"], &["12", "call me", "+49 30 1234567890123456789", "123;ext=4"]),
            (ContactKind::Web, &["example.org", "http://example.org:8080/x", "https://example.org/#a"], &["javascript:alert(1)", "https://x", "ftp://example.org", "https://good.org@evil.org", "https://example.org/a b", "file:///etc.d/x"]),
        ] {
            for g in good { assert!(with(kind, g).tidy().is_ok(), "{g}"); }
            for b in bad { assert_eq!(with(kind, b).tidy().unwrap_err().1, *b); }
        }
        let many = |n| (0..n).map(|i| i.to_string()).collect::<Vec<_>>();
        assert!(Card { skills: many(20), ..Default::default() }.tidy().is_ok());
        assert_eq!(Card { skills: many(21), ..Default::default() }.tidy().unwrap_err(), CardProblem("card_many", "20".into()));
        assert_eq!(Card { headline: "x".repeat(121), ..Default::default() }.tidy().unwrap_err().0, "card_long");
        assert_eq!(Card { about: "x".repeat(1001), ..Default::default() }.tidy().unwrap_err().0, "card_long");
        assert_eq!(Card { languages: vec!["xx".into()], ..Default::default() }.tidy().unwrap_err().0, "card_language");
    }
    #[test]
    fn address_books_can_read_it() {
        let e = CardEntry {
            user: "@anna:a.test".parse().unwrap(), display_name: "Anna Maria Berger".into(), avatar: None, updated_at: "2026-03-01T10:00:00Z".parse().unwrap(),
            card: Card {
                headline: "Bridges; and more".into(), about: "A\nB, ä".repeat(20), organization: "Stadt, Land".into(), unit: "IT".into(), city: "Köln".into(), skills: vec!["Rust".into(), "Go".into()],
                languages: vec!["de".into()], contacts: vec![Contact { kind: ContactKind::Phone, private: true, value: "+49 30 1".into() }, Contact { kind: ContactKind::Web, private: false, value: "https://a.org/x,y".into() }], ..Default::default()
            },
        };
        let v = e.to_vcard();
        assert!(v.starts_with("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Anna Maria Berger\r\nN:Berger;Anna Maria;;;\r\n") && v.ends_with("\r\nEND:VCARD\r\n"), "{v}");
        assert!(v.split("\r\n").all(|l| l.len() <= 75), "{v}");
        let whole = v.replace("\r\n ", "");
        for l in ["ORG:Stadt\\, Land;IT", "ADR;TYPE=work:;;;Köln;;;", "EXPERTISE:Rust", "EXPERTISE:Go", "LANG:de", "TEL;TYPE=home:+49 30 1", "URL;TYPE=work:https://a.org/x,y", "X-RELAY-ADDRESS:@anna:a.test", "REV:20260301T100000Z"] {
            assert!(whole.split("\r\n").any(|x| x == l), "{l}: {v}");
        }
        assert!(whole.contains("NOTE:Bridges\\; and more\\n\\nA\\nB\\, ä"));
        assert_eq!(CardEntry { display_name: "../A:b".into(), ..e }.file_name(), "___A_b.vcf");
        for l in CARD_LANGUAGES.windows(2) { assert!(l[0] < l[1]); }
    }
}
