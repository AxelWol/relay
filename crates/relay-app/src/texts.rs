//! Texts, dates and sizes in all languages. The texts are the same files the React client uses.

use chrono::{DateTime, Datelike, Local, NaiveDate, Utc};
use dioxus::prelude::*;
use std::{collections::HashMap, fmt::Display, sync::LazyLock};

type Texts = HashMap<String, String>;
fn parse(s: &str) -> Texts { serde_json::from_str(s).expect("texts are checked by a test") }
/// Each language with its code, its own name, its months and its days from Monday on. Its texts are in
/// `locales/`, the names of the emojis in `locales/emoji/`.
macro_rules! languages {
    ($($id:ident $code:literal $name:literal $months:literal $days:literal;)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Lang { $($id),* }
        const ABOUT: &[(&str, &str, &str, &str)] = &[$(($code, $name, $months, $days)),*];
        static TEXTS: [LazyLock<Texts>; ABOUT.len()] = [$(LazyLock::new(|| parse(include_str!(concat!("../../../locales/", $code, ".json"))))),*];
        impl Lang {
            pub const ALL: [Self; ABOUT.len()] = [$(Self::$id),*];
            pub fn emojis(self) -> &'static str { match self { $(Self::$id => include_str!(concat!("../../../locales/emoji/", $code, ".json"))),* } }
        }
    };
}
languages! {
    Da "da" "Dansk" "januar februar marts april maj juni juli august september oktober november december" "mandag tirsdag onsdag torsdag fredag lørdag søndag";
    De "de" "Deutsch" "Januar Februar März April Mai Juni Juli August September Oktober November Dezember" "Montag Dienstag Mittwoch Donnerstag Freitag Samstag Sonntag";
    En "en" "English" "January February March April May June July August September October November December" "Monday Tuesday Wednesday Thursday Friday Saturday Sunday";
    Es "es" "Español" "enero febrero marzo abril mayo junio julio agosto septiembre octubre noviembre diciembre" "lunes martes miércoles jueves viernes sábado domingo";
    Fr "fr" "Français" "janvier février mars avril mai juin juillet août septembre octobre novembre décembre" "lundi mardi mercredi jeudi vendredi samedi dimanche";
    It "it" "Italiano" "gennaio febbraio marzo aprile maggio giugno luglio agosto settembre ottobre novembre dicembre" "lunedì martedì mercoledì giovedì venerdì sabato domenica";
    Nl "nl" "Nederlands" "januari februari maart april mei juni juli augustus september oktober november december" "maandag dinsdag woensdag donderdag vrijdag zaterdag zondag";
    Pl "pl" "Polski" "stycznia lutego marca kwietnia maja czerwca lipca sierpnia września października listopada grudnia" "poniedziałek wtorek środa czwartek piątek sobota niedziela";
    Pt "pt" "Português" "janeiro fevereiro março abril maio junho julho agosto setembro outubro novembro dezembro" "segunda-feira terça-feira quarta-feira quinta-feira sexta-feira sábado domingo";
}
impl Lang {
    pub fn code(self) -> &'static str { ABOUT[self as usize].0 }
    /// The language's name in itself.
    pub fn name(self) -> &'static str { ABOUT[self as usize].1 }
    pub fn known(code: &str) -> Option<Self> { Self::ALL.into_iter().find(|l| code.get(..2) == Some(l.code())) }
    pub fn from(code: &str) -> Self { Self::known(code).unwrap_or(Self::En) }
    /// The form that goes with a number. Only Polish has `few`; a missing form is `other`.
    fn form(self, n: usize) -> &'static str {
        match (self, n) {
            (_, 1) | (Self::Fr, 0) => "one",
            (Self::Pl, _) if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) => "few",
            _ => "other",
        }
    }
}
pub static LANG: GlobalSignal<Lang> = Signal::global(|| Lang::from(&crate::platform::setting("lang").unwrap_or_else(crate::platform::language)));

fn find(lang: Lang, key: &str) -> Option<&'static str> { TEXTS[lang as usize].get(key).map(String::as_str) }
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
/// With a number `n`, which decides on the form.
pub fn tn(key: &str, n: usize, vars: &[(&str, &dyn Display)]) -> String {
    let all: Vec<_> = vars.iter().copied().chain([("n", &n as &dyn Display)]).collect();
    fill(form_of(LANG(), key, n), &all)
}
fn form_of(l: Lang, key: &str, n: usize) -> &str {
    find(l, &format!("{key}_{}", l.form(n))).or_else(|| find(l, &format!("{key}_other"))).or_else(|| find(l, key)).unwrap_or(key)
}
pub fn error(e: &relay_client::Error) -> String { error_in(LANG(), e) }
fn error_in(l: Lang, e: &relay_client::Error) -> String {
    let code = e.code();
    let key = format!("error.{}", if code == "insecure_server" { "insecure" } else { &code });
    fill(find(l, &key).or_else(|| find(l, "error.unknown")).unwrap_or(&key), &[("message", e)])
}

fn date(lang: Lang, d: NaiveDate) -> String {
    let month = ABOUT[lang as usize].2.split(' ').nth(d.month0() as usize).unwrap_or_default();
    let (dot, of) = match lang { Lang::De | Lang::Da => (".", ""), Lang::Es | Lang::Pt => ("", "de "), _ => ("", "") };
    format!("{}{dot} {of}{month} {of}{}", d.day(), d.year())
}
fn full_date(lang: Lang, d: NaiveDate) -> String {
    let day = ABOUT[lang as usize].3.split(' ').nth(d.weekday().num_days_from_monday() as usize).unwrap_or_default();
    let and = match lang { Lang::Da => " den", Lang::Fr | Lang::It | Lang::Nl => "", _ => "," };
    format!("{day}{and} {}", date(lang, d))
}
pub fn time(d: DateTime<Utc>) -> String { d.with_timezone(&Local).format("%H:%M").to_string() }
pub fn date_time(d: DateTime<Utc>) -> String { format!("{}, {}", date(LANG(), d.with_timezone(&Local).date_naive()), time(d)) }
/// The time alone is enough for today.
pub fn when(d: DateTime<Utc>) -> String { if local_day(d) == Local::now().date_naive() { time(d) } else { date_time(d) } }
pub fn local_day(d: DateTime<Utc>) -> NaiveDate { d.with_timezone(&Local).date_naive() }
pub fn day(d: DateTime<Utc>) -> String {
    let d = local_day(d);
    match (Local::now().date_naive() - d).num_days() {
        0 => t("chat.today"),
        1 => t("chat.yesterday"),
        _ => full_date(LANG(), d),
    }
}
pub fn size(bytes: u64) -> String { size_in(LANG(), bytes) }
fn size_in(lang: Lang, bytes: u64) -> String {
    let b = bytes as f64;
    let (v, unit) = match bytes { 0..1000 => return format!("{bytes} {}", if lang == Lang::Fr { "octets" } else { "byte" }), 1000..1_000_000 => (b / 1e3, "kB"), 1_000_000..1_000_000_000 => (b / 1e6, "MB"), _ => (b / 1e9, "GB") };
    let s = if v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") };
    // French counts in octets.
    let unit = if lang == Lang::Fr { unit.replace('B', "o") } else { unit.into() };
    format!("{} {unit}", if lang == Lang::En { s } else { s.replace('.', ",") })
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
        assert_eq!(full_date(Lang::En, d), "Wednesday, 30 December 2026");
        assert_eq!(full_date(Lang::Da, d), "onsdag den 30. december 2026");
        assert_eq!(full_date(Lang::Fr, d), "mercredi 30 décembre 2026");
        assert_eq!(full_date(Lang::Pt, d), "quarta-feira, 30 de dezembro de 2026");
        assert_eq!((size_in(Lang::Fr, 2_500_000).as_str(), size_in(Lang::Pl, 2_500_000).as_str()), ("2,5 Mo", "2,5 MB"));
        assert!(ABOUT.iter().all(|(_, _, m, d)| m.split(' ').count() == 12 && d.split(' ').count() == 7));
        assert_eq!((size_in(Lang::De, 2_500_000).as_str(), size_in(Lang::En, 999).as_str()), ("2,5 MB", "999 byte"));
    }
    #[test]
    fn errors_say_what_is_wrong() {
        let of = |l, e| error_in(l, &e);
        assert_eq!(of(Lang::En, relay_client::Error::Card("card_email", "anna".into())), "This is not an e-mail address: anna");
        assert_eq!(of(Lang::En, relay_client::Error::Invalid("nobody knows this", "what happened")), "That did not work: what happened");
        for l in Lang::ALL { assert!(!of(l, relay_client::Error::Card("card_web", "x.y".into())).contains('{')); }
    }
    #[test]
    fn plural_forms() {
        let polish = |n| form_of(Lang::Pl, "side.unread", n).replace("{n}", &n.to_string());
        assert_eq!([1, 2, 5, 12, 22, 25].map(polish), ["1 nieprzeczytana wiadomość", "2 nieprzeczytane wiadomości", "5 nieprzeczytanych wiadomości", "12 nieprzeczytanych wiadomości", "22 nieprzeczytane wiadomości", "25 nieprzeczytanych wiadomości"]);
        assert_eq!([0, 1, 2].map(|n| Lang::Fr.form(n)), ["one", "one", "other"]);
        assert_eq!([0, 1, 2].map(|n| Lang::De.form(n)), ["other", "one", "other"]);
        assert_eq!((Lang::from("pt-BR"), Lang::from("pl_PL"), Lang::from("xx"), Lang::from("")), (Lang::Pt, Lang::Pl, Lang::En, Lang::En));
    }
    /// Every text that is asked for with a fixed name exists in all languages.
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
                    for l in Lang::ALL {
                        assert!(find(l, key).is_some() || find(l, &format!("{key}_one")).is_some(), "{key} in {f:?}");
                    }
                }
            }
        }
    }
}
