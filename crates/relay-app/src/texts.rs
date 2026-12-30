//! German and English texts, dates and sizes. The texts are the same files the React client uses.

use chrono::{DateTime, Datelike, Local, NaiveDate, Utc};
use dioxus::prelude::*;
use std::{collections::HashMap, fmt::Display, sync::LazyLock};

type Texts = HashMap<String, String>;
fn parse(s: &str) -> Texts { serde_json::from_str(s).expect("texts are checked by a test") }
static DE: LazyLock<Texts> = LazyLock::new(|| parse(include_str!("../../../locales/de.json")));
static EN: LazyLock<Texts> = LazyLock::new(|| parse(include_str!("../../../locales/en.json")));

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang { De, En }
impl Lang {
    pub fn code(self) -> &'static str { if self == Self::De { "de" } else { "en" } }
    pub fn from(code: &str) -> Self { if code.starts_with("de") { Self::De } else { Self::En } }
}
pub static LANG: GlobalSignal<Lang> = Signal::global(|| Lang::from(&crate::platform::setting("lang").unwrap_or_else(crate::platform::language)));

fn find(lang: Lang, key: &str) -> Option<&'static str> {
    (if lang == Lang::De { &*DE } else { &*EN }).get(key).map(String::as_str)
}
fn fill(text: &str, vars: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    // One pass, so that braces in a name are not filled in again.
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((name, tail)) = after.split_once('}') else { out.push('{'); rest = after; continue };
        if let Some((_, v)) = vars.iter().find(|(k, _)| *k == name) { out.push_str(&v.to_string()); }
        rest = tail;
    }
    out + rest
}
pub fn t(key: &str) -> String { tv(key, &[]) }
/// With gaps to fill.
pub fn tv(key: &str, vars: &[(&str, &dyn Display)]) -> String { fill(find(LANG(), key).unwrap_or(key), vars) }
/// With a number `n`, which decides between singular and plural.
pub fn tn(key: &str, n: usize, vars: &[(&str, &dyn Display)]) -> String {
    let form = format!("{key}_{}", if n == 1 { "one" } else { "other" });
    let all: Vec<_> = vars.iter().copied().chain([("n", &n as &dyn Display)]).collect();
    tv(if find(Lang::En, &form).is_some() { &form } else { key }, &all)
}
pub fn error(e: &relay_client::Error) -> String {
    let code = e.code();
    let key = format!("error.{}", if code == "insecure_server" { "insecure" } else { &code });
    if find(Lang::En, &key).is_some() { t(&key) } else { tv("error.unknown", &[("message", e)]) }
}

const MONTHS: [[&str; 12]; 2] = [
    ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"],
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
];
const DAYS: [[&str; 7]; 2] = [
    ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"],
    ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
];
fn date(lang: Lang, d: NaiveDate) -> String {
    let month = MONTHS[lang as usize][d.month0() as usize];
    format!("{}{} {month} {}", d.day(), if lang == Lang::De { "." } else { "" }, d.year())
}
pub fn time(d: DateTime<Utc>) -> String { d.with_timezone(&Local).format("%H:%M").to_string() }
pub fn date_time(d: DateTime<Utc>) -> String { format!("{}, {}", date(LANG(), d.with_timezone(&Local).date_naive()), time(d)) }
pub fn local_day(d: DateTime<Utc>) -> NaiveDate { d.with_timezone(&Local).date_naive() }
pub fn day(d: DateTime<Utc>) -> String {
    let d = local_day(d);
    match (Local::now().date_naive() - d).num_days() {
        0 => t("chat.today"),
        1 => t("chat.yesterday"),
        _ => format!("{}, {}", DAYS[LANG() as usize][d.weekday().num_days_from_monday() as usize], date(LANG(), d)),
    }
}
pub fn size(bytes: u64) -> String { size_in(LANG(), bytes) }
fn size_in(lang: Lang, bytes: u64) -> String {
    let b = bytes as f64;
    let (v, unit) = match bytes { 0..1000 => return format!("{bytes} byte"), 1000..1_000_000 => (b / 1e3, "kB"), 1_000_000..1_000_000_000 => (b / 1e6, "MB"), _ => (b / 1e9, "GB") };
    let s = if v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") };
    format!("{} {unit}", if lang == Lang::De { s.replace('.', ",") } else { s })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fills_gaps_once() {
        assert_eq!(fill("{a} und {b}", &[("a", &"{b}"), ("b", &"x")]), "{b} und x");
        assert_eq!(fill("offen { bleibt", &[]), "offen { bleibt");
    }
    #[test]
    fn dates_and_sizes() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        assert_eq!((date(Lang::De, d).as_str(), date(Lang::En, d).as_str()), ("30. Dezember 2026", "30 December 2026"));
        assert_eq!((size_in(Lang::De, 2_500_000).as_str(), size_in(Lang::En, 999).as_str()), ("2,5 MB", "999 byte"));
    }
    /// Every text that is asked for with a fixed name exists in both languages.
    #[test]
    fn all_texts_exist() {
        for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let f = f.unwrap().path();
            if f.extension().is_none_or(|e| e != "rs") || f.ends_with("texts.rs") { continue }
            let s = std::fs::read_to_string(&f).unwrap();
            for start in [" t(\"", "(t(\"", "tv(\"", "tn(\"", "{t(\""] {
                for part in s.split(start).skip(1) {
                    let key = part.split('"').next().unwrap();
                    if key.contains('{') { continue }
                    for l in [Lang::De, Lang::En] {
                        assert!(find(l, key).is_some() || find(l, &format!("{key}_one")).is_some(), "{key} in {f:?}");
                    }
                }
            }
        }
    }
}
