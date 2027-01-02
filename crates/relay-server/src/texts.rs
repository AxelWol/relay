//! What the server itself writes to people, in e-mails and as the welcome bot. The texts come from
//! the same language files as those of the clients.

use std::{collections::HashMap, sync::LazyLock};

static TEXTS: LazyLock<HashMap<&str, HashMap<String, String>>> = LazyLock::new(|| {
    let read = |s: &str| serde_json::from_str(s).expect("checked by a test");
    macro_rules! all { ($($l:literal)*) => { [$(($l, read(include_str!(concat!("../../../locales/", $l, ".json"))))),*].into() } }
    all!("da" "de" "en" "es" "fr" "it" "nl" "pl" "pt")
});

/// Text in the person's language, or in English.
pub fn text(language: &str, key: &str, values: &[(&str, &str)]) -> String {
    let l = TEXTS.get(language.split('-').next().unwrap_or("en")).unwrap_or(&TEXTS["en"]);
    let s = l.get(key).or_else(|| TEXTS["en"].get(key)).map_or(key, String::as_str);
    fill(s, values)
}
/// The text in every language.
pub fn every(key: &str) -> impl Iterator<Item = &'static str> {
    TEXTS.values().filter_map(move |t| t.get(key)).map(String::as_str)
}
/// Puts values where their names stand in braces. What a value contains stays as it is, even if it
/// looks like another name.
pub fn fill(s: &str, values: &[(&str, &str)]) -> String {
    let (mut out, mut rest) = (String::new(), s);
    while let Some(i) = rest.find('{') {
        out += &rest[..i];
        rest = &rest[i..];
        match values.iter().find_map(|(k, v)| Some((v, rest[1..].strip_prefix(k)?.strip_prefix('}')?))) {
            Some((v, after)) => { out += v; rest = after; }
            None => { out.push('{'); rest = &rest[1..]; }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_exists_in_all_languages() {
        let files = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../locales")).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap());
        let languages: Vec<_> = files.filter_map(|f| f.strip_suffix(".json").filter(|l| l.len() == 2).map(str::to_owned)).collect();
        assert_eq!(languages.len(), TEXTS.len());
        let used: Vec<&str> = [include_str!("mail.rs"), include_str!("welcome.rs"), include_str!("card_talk.rs")].into_iter().flat_map(|s| s.split('"')).filter(|s| ["bot.", "mail.", "card.", "set."].iter().any(|p| s.starts_with(p)) && !s.contains('{') && !s.ends_with('.')).collect();
        assert!(used.len() > 15, "{used:?}");
        let made = ["mail.address", "mail.address_subject", "mail.password", "mail.password_subject"];
        for l in languages.iter().map(String::as_str) {
            for k in used.iter().chain(&made) { assert!(TEXTS[l].contains_key(*k), "{l}: {k}"); }
            for k in relay_proto::NoteKind::ALL { assert!(TEXTS[l].contains_key(&format!("note.{}", k.as_str())), "{l}: {}", k.as_str()); }
        }
        assert_eq!(text("fr-CA", "mail.hello", &[("name", "Zoé")]), "Bonjour Zoé,");
        assert_eq!(text("ja", "mail.hello", &[("name", "Zoé")]), text("en", "mail.hello", &[("name", "Zoé")]));
    }
    #[test]
    fn values_stay_as_they_are() {
        assert_eq!(fill("{name}, {server}: {x} {", &[("name", "{server}"), ("server", "A")]), "{server}, A: {x} {");
    }
}
