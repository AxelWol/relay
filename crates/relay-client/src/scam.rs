//! Notices what tricksters typically do: names that only look like a known one, and messages that
//! ask for money or codes. Everything happens on this device, and nothing is blocked: people decide.

use relay_proto::Attachment;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Warning {
    /// Asks for money, gift cards or coins.
    Money,
    /// Asks for a password or a code.
    Code,
    /// A link that hides where it leads.
    Link,
    /// Bank details, or a file that may contain new ones.
    Bank,
    /// A file that can start a program.
    Program,
}

/// Letters that look alike become the same. Good enough to compare names, not to show them.
pub fn skeleton(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        let s = match c {
            'а' | 'à' | 'á' | 'â' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' | 'α' | 'ä' => "a",
            'в' | 'β' | 'ß' => "b",
            'с' | 'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' | 'ϲ' => "c",
            'ԁ' | 'ď' | 'đ' | 'ð' => "d",
            'е' | 'ё' | 'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' | 'ε' | 'є' | '3' => "e",
            'ğ' | 'ĝ' | 'ġ' | 'ģ' | 'ɡ' => "g",
            'һ' | 'ĥ' | 'ħ' | 'н' => "h",
            'і' | 'ї' | 'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ĭ' | 'į' | 'ı' | 'ι' | 'l' | 'ł' | 'ĺ' | 'ľ' | 'ļ' | '1' | '|' | '!' | 'ӏ' => "i",
            'ј' | 'ĵ' => "j",
            'к' | 'κ' | 'ķ' => "k",
            'м' | 'μ' => "m",
            'ñ' | 'ń' | 'ň' | 'ņ' | 'η' | 'п' => "n",
            'о' | 'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ο' | 'σ' | '0' => "o",
            'р' | 'ρ' => "p",
            'ԛ' => "q",
            'ŕ' | 'ř' | 'ŗ' | 'г' => "r",
            'ѕ' | 'ś' | 'š' | 'ş' | 'ŝ' | 'ș' | '5' | '$' => "s",
            'т' | 'ť' | 'ţ' | 'ț' | 'τ' => "t",
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'υ' => "u",
            'ν' | 'ѵ' => "v",
            'ԝ' | 'ŵ' | 'ω' => "w",
            'х' | 'χ' => "x",
            'у' | 'ý' | 'ÿ' | 'ŷ' | 'γ' => "y",
            'ź' | 'ž' | 'ż' | 'ζ' => "z",
            'æ' | 'ӕ' => "ae",
            'œ' => "oe",
            'þ' => "th",
            c if c.is_alphanumeric() => { out.push(c); continue }
            _ => continue,
        };
        out += s;
    }
    // Pairs of letters that look like one.
    out.replace("rn", "m").replace("vv", "w").replace("ci", "d")
}

/// Somebody else with a name that looks the same.
pub fn same_name<'a>(name: &str, others: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let s = skeleton(name);
    if s.chars().count() < 3 { return None }
    others.into_iter().find(|o| skeleton(o) == s)
}

/// Beginnings of words or whole phrases, in all languages of the apps.
const MONEY: &[&str] = &[
    "gift card", "giftcard", "wire transfer", "western union", "moneygram", "bitcoin", "usdt", "crypto wallet", "send me money", "send money", "lend me", "transfer the money", "paysafe", "investment opportunity", "guaranteed profit",
    "gutscheinkarte", "geschenkkarte", "gutscheincode", "guthabenkarte", "überweise", "überweisung", "geld leihen", "geld schicken", "geld senden", "geldanlage", "kryptowährung",
    "carte cadeau", "cartes cadeaux", "virement", "envoyer de l'argent", "envoie-moi de l'argent", "prêter de l'argent", "cryptomonnaie",
    "tarjeta regalo", "tarjetas regalo", "transferencia bancaria", "enviar dinero", "envíame dinero", "prestarme", "criptomoneda",
    "carta regalo", "carte regalo", "bonifico", "inviare denaro", "mandami dei soldi", "prestarmi", "criptovalut",
    "cadeaukaart", "cadeaubon", "geld overmaken", "overmaken naar", "geld lenen", "geld sturen", "cryptovaluta",
    "gavekort", "overføre penge", "overfør penge", "låne penge", "sende penge", "kryptovaluta",
    "karta podarunkowa", "karty podarunkowe", "kartę podarunkową", "przelew", "pożyczyć pieniądze", "wyślij pieniądze", "kryptowalut",
    "cartão-presente", "cartão presente", "cartões presente", "vale-presente", "transferência bancária", "enviar dinheiro", "emprestar dinheiro", "criptomoeda",
];
const CODE: &[&str] = &[
    "verification code", "security code", "recovery code", "one-time code", "send me the code", "the code you", "your password", "your pin", "seed phrase",
    "bestätigungscode", "sicherheitscode", "wiederherstellungscode", "schick mir den code", "schicken sie mir den code", "den code, den", "dein passwort", "ihr passwort", "deine pin", "ihre pin", "tan-nummer",
    "code de vérification", "code de sécurité", "code de récupération", "envoie-moi le code", "envoyez-moi le code", "ton mot de passe", "votre mot de passe",
    "código de verificación", "código de seguridad", "código de recuperación", "envíame el código", "tu contraseña", "su contraseña",
    "codice di verifica", "codice di sicurezza", "codice di recupero", "mandami il codice", "inviami il codice", "la tua password", "la sua password",
    "verificatiecode", "beveiligingscode", "herstelcode", "stuur me de code", "je wachtwoord", "uw wachtwoord",
    "bekræftelseskode", "sikkerhedskode", "gendannelseskode", "send mig koden", "din adgangskode",
    "kod weryfikacyjny", "kod bezpieczeństwa", "kod odzyskiwania", "wyślij mi kod", "twoje hasło",
    "código de verificação", "código de segurança", "código de recuperação", "envie-me o código", "me envie o código", "sua senha", "a sua palavra-passe",
];
const BANK: &[&str] = &[
    "new bank details", "changed bank details", "new bank account", "new account number", "neue bankverbindung", "geänderte bankverbindung", "neue kontonummer", "neues konto",
    "nouvelles coordonnées bancaires", "nouveau rib", "nuevos datos bancarios", "nueva cuenta bancaria", "nuove coordinate bancarie", "nuovo iban", "nieuwe bankgegevens", "nieuw rekeningnummer",
    "nye bankoplysninger", "nyt kontonummer", "nowe dane bankowe", "nowy numer konta", "novos dados bancários", "nova conta bancária",
];
const BILL: &[&str] = &["invoice", "rechnung", "facture", "factura", "fattura", "factuur", "faktura", "fatura", "bank", "iban", "payment", "zahlung"];
const SHORT: &[&str] = &[
    "bit.ly", "tinyurl.com", "t.co", "goo.gl", "is.gd", "ow.ly", "buff.ly", "cutt.ly", "rebrand.ly", "shorturl.at", "rb.gy", "t.ly", "tiny.cc", "s.id", "v.gd", "qr.ae", "lnkd.in", "bl.ink", "short.io", "soo.gd",
];
const PROGRAMS: &[&str] = &[
    "exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "lnk", "jar", "apk", "app", "dmg", "pkg", "deb", "rpm", "appimage", "sh", "reg", "iso", "img", "docm", "xlsm", "pptm", "xll", "chm", "cpl", "msix", "html", "htm", "svg",
];

fn says(text: &str, what: &[&str]) -> bool {
    what.iter().any(|w| text.match_indices(w).any(|(i, _)| text[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric())))
}
/// An account number that is right by its check digits. Other numbers are not.
fn has_iban(text: &str) -> bool {
    let b: Vec<char> = text.chars().collect();
    (0..b.len()).filter(|i| *i == 0 || !b[i - 1].is_alphanumeric()).any(|i| {
        let mut s = String::new();
        for c in &b[i..] {
            if c.is_ascii_alphanumeric() { s.push(c.to_ascii_uppercase()) } else if *c != ' ' { break }
            if s.len() > 34 { break }
            if s.len() >= 15 && s.is_ascii() && s[..2].bytes().all(|c| c.is_ascii_uppercase()) && s[2..4].bytes().all(|c| c.is_ascii_digit()) && mod97(&s) == 1 { return true }
        }
        false
    })
}
fn mod97(iban: &str) -> u32 {
    let (head, tail) = iban.split_at(4);
    tail.chars().chain(head.chars()).fold(0, |r, c| {
        let n = c.to_digit(36).unwrap_or(0);
        (if n > 9 { r * 100 + n } else { r * 10 + n }) % 97
    })
}
/// Hosts of all links and of what looks like one.
fn hosts(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || "()[]<>\"'".contains(c)).filter(|w| w.contains('.')).map(|w| {
        let w = w.split_once("://").map_or(w, |(_, r)| r);
        let w = w.split(['/', '?', '#']).next().unwrap_or("");
        w.rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("").trim_start_matches("www.").trim_end_matches(['.', ',', ';', '!'])
    })
}

/// What deserves a second look in a message of somebody who is not known well.
pub fn warnings(text: &str, files: &[Attachment]) -> Vec<Warning> {
    let t = text.to_lowercase().replace('’', "'");
    let mut out = vec![];
    if says(&t, MONEY) { out.push(Warning::Money) }
    if says(&t, CODE) { out.push(Warning::Code) }
    // A host with letters from other scripts, or only numbers, hides where a link leads as well.
    if hosts(&t).any(|h| SHORT.contains(&h) || h.starts_with("xn--") || h.contains(".xn--") || (t.contains("://") && h.parse::<std::net::Ipv4Addr>().is_ok())) { out.push(Warning::Link) }
    let names: Vec<String> = files.iter().map(|f| f.name.to_lowercase()).collect();
    if says(&t, BANK) || has_iban(text) || names.iter().any(|n| says(n, BILL)) { out.push(Warning::Bank) }
    if names.iter().any(|n| n.rsplit_once('.').is_some_and(|(_, e)| PROGRAMS.contains(&e))) { out.push(Warning::Program) }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use relay_proto::BlobId;

    fn file(name: &str) -> Attachment {
        Attachment { blob: BlobId::new(), server: "a.org".into(), name: name.into(), mime: "application/pdf".into(), size: 1, key: None, sha256: None, alt: None }
    }

    #[test]
    fn names_that_look_alike() {
        let all = ["Anna Berger", "Ben Ölmann"];
        for n in ["Аnna Bеrger", "anna berger", "Anna  Berger.", "Anna Вerger", "Arma Berger", "ANNA-BERGER", "Anna\u{200B} Berger"] {
            let hit = same_name(n, all.into_iter());
            assert_eq!(hit.is_some(), n != "Arma Berger", "{n}");
        }
        assert_eq!(same_name("Ben Olmann", all.into_iter()), Some("Ben Ölmann"));
        assert_eq!(same_name("Bem 0lmarn", ["Bem Olmam"].into_iter()), Some("Bem Olmam"));
        assert_eq!(same_name("Anne Berger", all.into_iter()), None);
        assert_eq!(same_name("A", ["a"].into_iter()), None, "too short to say anything");
    }
    #[test]
    fn typical_tricks_are_noticed() {
        for (text, w) in [
            ("Kannst du mir Gutscheinkarten für 200 Euro kaufen?", Warning::Money), ("Please buy a GIFT CARD for the boss", Warning::Money), ("Peux-tu faire un virement aujourd’hui ?", Warning::Money),
            ("Schick mir den Code, der gerade kam", Warning::Code), ("What is your password?", Warning::Code), ("Wyślij mi kod", Warning::Code),
            ("Look: https://bit.ly/3abc", Warning::Link), ("see tinyurl.com/xy.", Warning::Link), ("http://192.0.2.7/login", Warning::Link), ("https://xn--pple-43d.com", Warning::Link),
            ("Neue Bankverbindung: DE89 3704 0044 0532 0130 00", Warning::Bank), ("gb82west12345698765432", Warning::Bank),
        ] { assert_eq!(warnings(text, &[]), [w], "{text}"); }
        assert_eq!(warnings("", &[file("Rechnung_2026.pdf")]), [Warning::Bank]);
        assert_eq!(warnings("", &[file("photo.jpg.exe")]), [Warning::Program]);
    }
    #[test]
    fn everyday_messages_are_left_alone() {
        for text in ["Hast du Geld für den Bus?", "The code review is done", "Ich lerne Kryptographie", "version 1.2.3.4 is out", "Call me at 0301234567", "https://example.org/bit.ly", "DE89 3704 0044 0532 0130 01 is not an account", "My pincode game", "Meet at 10.30", "habit.ly"] {
            assert_eq!(warnings(text, &[file("holiday.jpg")]), [], "{text}");
        }
    }
}
