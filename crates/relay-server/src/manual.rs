//! Finds answers in the user manual by comparing words. Nothing is made up: what people read is the
//! text of the manual, and nothing leaves this server.

use std::{collections::HashMap, sync::LazyLock};

/// The manuals, each read when somebody asks for the first time. English is the first.
static MANUALS: [(&str, LazyLock<Manual>); 9] = [
    ("en", LazyLock::new(|| Manual::read(include_str!("../../../docs/user-guide.md")))),
    ("da", LazyLock::new(|| Manual::read(include_str!("../../../docs/da/user-guide.md")))),
    ("de", LazyLock::new(|| Manual::read(include_str!("../../../docs/de/benutzerhandbuch.md")))),
    ("es", LazyLock::new(|| Manual::read(include_str!("../../../docs/es/user-guide.md")))),
    ("fr", LazyLock::new(|| Manual::read(include_str!("../../../docs/fr/user-guide.md")))),
    ("it", LazyLock::new(|| Manual::read(include_str!("../../../docs/it/user-guide.md")))),
    ("nl", LazyLock::new(|| Manual::read(include_str!("../../../docs/nl/user-guide.md")))),
    ("pl", LazyLock::new(|| Manual::read(include_str!("../../../docs/pl/user-guide.md")))),
    ("pt", LazyLock::new(|| Manual::read(include_str!("../../../docs/pt/user-guide.md")))),
];
/// More words that people use, in all languages, for each topic in the order of the manual.
const WORDS: &str = include_str!("manual-words.txt");

/// A chapter longer than this is not shown whole, unless somebody asks for it by name …
const LONG: usize = 1800;
/// … but only the parts that fit the question, up to this length.
const SHORT: usize = 900;

pub struct Manual {
    topics: Vec<Topic>,
}
pub struct Topic {
    pub title: String,
    parts: Vec<Part>,
    /// How much each word says about this topic.
    words: HashMap<String, f32>,
    /// A chapter of the manual. Everything else is one line of the help table.
    chapter: bool,
}
struct Part { item: bool, text: String }

/// The manual in a language, or in English if we do not have that language.
pub fn of(language: &str) -> &'static Manual {
    let l = language.split('-').next();
    &MANUALS.iter().find(|m| Some(m.0) == l).unwrap_or(&MANUALS[0]).1
}

impl Manual {
    fn read(source: &str) -> Self {
        let source = format!("\n{}", source.replace("\r\n", "\n"));
        let mut topics: Vec<Topic> = vec![];
        let mut help = vec![];
        let mut more = WORDS.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).map(|l| l.split_once(':').map_or(l, |x| x.1));
        for chapter in source.split("\n## ").skip(1).flat_map(|c| c.split("\n### ")) {
            let (title, body) = chapter.split_once('\n').unwrap_or((chapter, ""));
            let table: Vec<Vec<&str>> = rows(body);
            let parts = parts(body);
            topics.push(Topic::new(title, parts, more.next().unwrap_or(""), true));
            // The table with problems: two columns, and a link to another chapter in one of them.
            if table.iter().any(|r| r.len() == 2 && r[1].starts_with("[") && r[1].contains("](#")) { help = table; }
        }
        for r in help.iter().skip(1) {
            match r[1].strip_prefix('[').and_then(|l| l.split_once("](#")) {
                // Leads to a chapter, so its words lead there as well.
                Some((to, _)) => if let Some(t) = topics.iter_mut().find(|t| t.title == to) { for w in words(r[0]) { t.words.insert(w, TITLE); } },
                None => topics.push(Topic::new(&plain(r[0]), vec![Part { item: false, text: inline(r[1]) }], "", false)),
            }
        }
        Self { topics }
    }

    pub fn chapters(&self) -> impl Iterator<Item = &Topic> {
        self.topics.iter().filter(|t| t.chapter)
    }
    /// What fits a question, best first. Empty if nothing really does.
    pub fn find(&self, question: &str) -> Vec<&Topic> {
        let asked = words(question);
        let hits: Vec<Vec<f32>> = self.topics.iter().map(|t| asked.iter().map(|q| t.hit(q)).collect()).collect();
        // A word that is everywhere says little.
        let worth: Vec<f32> = (0..asked.len()).map(|i| (1.0 + self.topics.len() as f32 / hits.iter().filter(|h| h[i] > 0.0).count().max(1) as f32).ln()).collect();
        let mut found: Vec<(f32, &Topic)> = self.topics.iter().zip(&hits)
            .filter(|(_, h)| h.iter().any(|x| *x >= TITLE / 2.0) || h.iter().filter(|x| **x > 0.0).count() * 2 > h.len())
            .map(|(t, h)| (h.iter().zip(&worth).map(|(x, w)| x * w).sum::<f32>() * t.meant(&asked), t)).collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        let best = found.first().map_or(0.0, |f| f.0);
        found.into_iter().filter(|(s, _)| *s > 0.0 && *s >= best / 2.0).map(|(_, t)| t).collect()
    }
}

/// What a word in a title counts. In the text it is 1, and a little more if it comes often.
const TITLE: f32 = 3.0;

impl Topic {
    fn new(title: &str, parts: Vec<Part>, more: &str, chapter: bool) -> Self {
        let mut words_ = HashMap::new();
        for p in &parts {
            for w in words(&p.text) { words_.entry(w).and_modify(|n| *n = f32::min(*n + 0.25, 2.0)).or_insert(1.0); }
        }
        for w in words(title).into_iter().chain(words(more)) { words_.insert(w, TITLE); }
        Self { title: title.trim().into(), parts, words: words_, chapter }
    }
    fn hit(&self, q: &str) -> f32 {
        self.words.iter().map(|(w, n)| alike(q, w) * n).fold(0.0, f32::max)
    }
    /// A line of the help table is about one problem. Who asks for less of it means a chapter.
    fn meant(&self, asked: &[String]) -> f32 {
        if self.chapter { return 1.0; }
        let title = words(&self.title);
        title.iter().filter(|w| asked.iter().any(|q| alike(q, w) > 0.0)).count() as f32 / title.len().max(1) as f32
    }
    pub fn whole(&self) -> String {
        join(self.parts.iter())
    }
    /// The parts that fit the question, and whether anything is missing.
    pub fn about(&self, question: &str) -> (String, bool) {
        let whole = self.whole();
        if whole.chars().count() <= LONG { return (whole, false); }
        let asked = words(question);
        let mut order: Vec<(f32, usize)> = self.parts.iter().enumerate().map(|(i, p)| {
            let have = words(&p.text);
            (asked.iter().map(|q| have.iter().map(|w| alike(q, w)).fold(0.0, f32::max)).sum(), i)
        }).collect();
        order.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let some = order[0].0 > 0.0;
        let (mut chosen, mut size) = (vec![], 0);
        for (score, i) in order {
            size += self.parts[i].text.chars().count();
            if !chosen.is_empty() && (size > SHORT || (some && score == 0.0)) { break; }
            chosen.push(i);
        }
        chosen.sort_unstable();
        (join(chosen.iter().map(|i| &self.parts[*i])), chosen.len() < self.parts.len())
    }
}

fn join<'a>(parts: impl Iterator<Item = &'a Part>) -> String {
    let (mut out, mut before) = (String::new(), false);
    for p in parts {
        if !out.is_empty() { out += if p.item && before { "\n" } else { "\n\n" }; }
        out += &p.text;
        before = p.item;
    }
    out
}

fn rows(body: &str) -> Vec<Vec<&str>> {
    body.lines().filter(|l| l.starts_with('|') && !l.starts_with("|---")).map(|l| l.trim().trim_matches('|').split('|').map(str::trim).collect()).collect()
}
/// Paragraphs and entries of lists, in the form that messages have. Messages have no tables, so a
/// line of a table becomes an entry.
fn parts(body: &str) -> Vec<Part> {
    let mut out: Vec<Part> = vec![];
    let mut head: Option<Vec<&str>> = None;
    let mut open = false;
    for l in body.lines() {
        let l = l.trim();
        if l.is_empty() { (open, head) = (false, None); continue; }
        if l.starts_with('|') {
            let r = rows(l).pop();
            match (&head, r) {
                (None, r) => head = r,
                (Some(h), Some(r)) => {
                    let more: Vec<String> = r.iter().zip(h).enumerate().skip(1).filter(|(_, (c, _))| !c.is_empty())
                        .map(|(i, (c, h))| if i == 1 { inline(c) } else { format!("{}: {}", small(h), inline(c)) }).collect();
                    out.push(Part { item: true, text: format!("- **{}**: {}", plain(r[0]), more.join("; ")) });
                }
                _ => {}
            }
            continue;
        }
        let bullet = l.strip_prefix("* ").or_else(|| l.strip_prefix("- "));
        let number = l.split_once(". ").is_some_and(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        match (bullet, out.last_mut()) {
            (Some(b), _) => out.push(Part { item: true, text: format!("- {}", inline(b)) }),
            (None, Some(p)) if open && !number => { p.text.push(' '); p.text += &inline(l); }
            _ => out.push(Part { item: number, text: inline(l) }),
        }
        open = true;
    }
    out
}
/// Links become plain words: in a message, only whole addresses are links.
fn inline(s: &str) -> String {
    let (mut out, mut rest) = (String::new(), s);
    while let Some((before, (text, (to, after)))) = rest.split_once('[').and_then(|(b, r)| Some((b, r.split_once("](").and_then(|(t, r)| Some((t, r.split_once(')')?)))?))) {
        out += before;
        out += &if to.starts_with('#') { format!("*{text}*") } else { text.into() };
        rest = after;
    }
    (out + rest).replace("`` ` ``", "`")
}
/// The name of a column in the middle of a sentence.
fn small(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_lowercase().chain(c).collect())
}
fn plain(s: &str) -> String {
    inline(s).replace('*', "")
}

/// Words that stand in every question.
const COMMON: &str = "a about an and are as at be but by can cannot could do does for from get had has have how if in into is it its may me my no not of on or our please so some somebody that the their them then there these they this to us use want was we what when where which who why will with would you your \
    aber als am an auf aus bei bin bis da das dass dem den der des die dies diese dieser doch du durch ein eine einem einen einer er es etwas fur geht gibt habe haben hat ich ihr ihre im in ist ja jemand kann kein keine konnen kann's man mein meine meinem meinen meiner mich mir mit muss nach nicht noch nur ob oder sein sich sie sind so uber um und uns vom von vor wann warum was wenn wer werden wie wieder will wir wird wo zu zum zur \
    comment je mon ma mes le la les un une des est que qui pour dans sur avec puis ce ces cette vous votre vos nous ne pas se son sa ses au aux du il elle faire quand quel quelle peut peux dois quelqu \
    como mi mis el los las una por para con puedo su sus tu tus te al lo es hay hacer cual cuando quien donde puede alguien \
    come posso il gli mio mia miei mie che di della del dei delle nel nella per si se ti tuo tua sono chi dove quando fare qualcuno cosa \
    hoe ik mijn het een van kan je jij er op met voor wat wie waar niet iets iemand dat deze zijn naar \
    jak moge moj moja moje sie na do co czy ja mnie nie jest od dla kto gdzie kiedy moich ktos zrobic \
    eu meu minha meus minhas os um uma no nos nas ao posso fazer seu sua quem onde quando alguem \
    hvordan jeg min mit mine et til du din dit det den der er som kan med hvad hvem hvor ikke nogen";
static IGNORED: LazyLock<std::collections::HashSet<&str>> = LazyLock::new(|| COMMON.split_whitespace().collect());

/// The words of a text that mean something, without capitals and accents.
/// People greet programs, too. That is no question.
const GREETINGS: [&str; 34] = ["hello", "hi", "hey", "thanks", "thank", "hallo", "moin", "servus", "danke", "dankeschon", "bonjour", "salut", "merci", "hola", "gracias", "ciao", "salve", "grazie", "hoi", "dank", "bedankt", "czesc", "dziekuje", "ola", "obrigado", "obrigada", "hej", "tak", "good", "guten", "morning", "morgen", "tag", "abend"];
/// Nothing to look up: a greeting, or only words that are in every question.
pub fn is_empty(question: &str) -> bool {
    words(question).iter().all(|w| GREETINGS.contains(&w.as_str()))
}

fn words(s: &str) -> Vec<String> {
    let mut out: Vec<String> = fold(s).split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 1 && !IGNORED.contains(w)).map(Into::into).collect();
    let mut seen = std::collections::HashSet::new();
    out.retain(|w| seen.insert(w.clone()));
    out
}
fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.to_lowercase().chars() {
        match c {
            'à'..='å' | 'ą' => out.push('a'),
            'è'..='ë' | 'ę' => out.push('e'),
            'ì'..='ï' => out.push('i'),
            'ò'..='ö' | 'ø' => out.push('o'),
            'ù'..='ü' => out.push('u'),
            'ç' | 'ć' => out.push('c'),
            'ñ' | 'ń' => out.push('n'),
            'ś' => out.push('s'),
            'ź' | 'ż' => out.push('z'),
            'ł' => out.push('l'),
            'ß' => out += "ss",
            'æ' => out += "ae",
            c => out.push(c),
        }
    }
    out
}
/// How much two words have in common: 1 for the same word, less for other endings, parts of long
/// German words and one wrong letter.
fn alike(a: &str, b: &str) -> f32 {
    if a == b { return 1.0; }
    let (s, l) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let same = s.bytes().zip(l.bytes()).take_while(|(x, y)| x == y).count();
    if s.len() >= 4 && same == s.len() { return if l.len() <= s.len() * 2 { 0.8 } else { 0.5 }; }
    if same >= 5 && same * 10 >= s.len() * 7 { return 0.6; }
    if (s.len() >= 5 || (s.len() == 4 && l.len() == 5)) && l.contains(s) { return 0.5; }
    if s.len() >= 5 && one_apart(s.as_bytes(), l.as_bytes()) { 0.6 } else { 0.0 }
}
/// One letter more, less or different, or two that changed places. `l` is not the shorter one.
fn one_apart(s: &[u8], l: &[u8]) -> bool {
    let from = s.iter().zip(l).take_while(|(x, y)| x == y).count();
    let (s, l) = (&s[from..], &l[from..]);
    match l.len() - s.len() {
        0 => s.get(1..) == l.get(1..) || (s.len() > 1 && s[0] == l[1] && s[1] == l[0] && s[2..] == l[2..]),
        1 => s == &l[1..],
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_manuals_have_the_same_chapters() {
        let extra = WORDS.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).collect::<Vec<_>>();
        let english = of("en");
        let titles: Vec<_> = english.chapters().map(|t| t.title.as_str()).collect();
        assert_eq!(extra.iter().map(|l| l.split_once(':').unwrap().0).collect::<Vec<_>>(), titles, "manual-words.txt follows the manual");
        for (l, m) in &MANUALS {
            assert_eq!(m.chapters().count(), titles.len(), "{l}");
            assert_eq!(m.topics.len(), english.topics.len(), "{l}: the help tables have the same lines");
            for (t, e) in m.topics.iter().zip(&english.topics) {
                let (w, e) = (t.whole(), e.whole());
                assert!(!w.is_empty() && !w.contains("](") && !w.contains("\n|") && !w.contains("``") && w.len() < 8000, "{l} {}: {w}", t.title);
                // A translation that lost a line or a button would show here.
                if *l != "de" { assert_eq!((t.parts.len(), w.matches('`').count(), w.matches("**").count()), (english.topics.iter().find(|x| x.whole() == e).unwrap().parts.len(), e.matches('`').count(), e.matches("**").count()), "{l} {}", t.title); }
                assert!(*l == "en" || w != e, "{l} {} is not translated", t.title);
            }
        }
    }

    /// What people ask, and the chapter of the English manual that answers it.
    #[test]
    fn questions_find_their_chapter() {
        for (q, title) in [("wie lade ich jemanden ein", "Weitere Personen"), ("Handy verloren", "Ein weiteres Gerät"), ("Name ändern", "Einstellungen")] {
            assert!(of("de").find(q).iter().any(|t| t.title == title), "{q}");
        }
        let first = |l: &str, q: &str| {
            let m = of(l);
            m.find(q).first().map(|t| of("en").topics[m.topics.iter().position(|x| std::ptr::eq(x, *t)).unwrap()].title.as_str()).unwrap_or_default()
        };
        for (l, questions) in [
            ("en", &[
                ("I forgot my password", "Never lose access"), ("recovery code", "Never lose access"), ("how do I change the language?", "Language and colours"), ("dark mode", "Language and colours"),
                ("who can read my messages?", "Who can read this?"), ("what is a postcard", "Who can read this?"), ("how can I write in bold", "Format, emojis, mentions and commands"), ("emoji", "Format, emojis, mentions and commands"),
                ("upload a pdf", "Pictures, videos and PDF files"), ("change my profile picture", "Your picture"), ("avatar", "Your picture"), ("create a channel", "Channels and teams"), ("add someone to a chat", "More people"),
                ("get an email for new messages", "Notifications"), ("notifcations", "Notifications"), ("install on my phone", "Another device"), ("second factor", "More security"), ("2fa", "More security"), ("passkey", "More security"),
                ("screen reader", "Accessibility"), ("delete my account", "Your data"), ("export", "Your data"), ("archive a conversation", "Your list"), ("favourites", "Your list"), ("find an old message", "Search"),
                ("I lost the phone with the second factor", "Phone with the second factor lost"), ("open in another tab", "Relay is open in another tab"), ("answer in a thread", "Threads"), ("how to start a conversation", "Write"), ("edit a message", "Write"),
                ("vcard", "Your card"), ("introduce myself", "Your card"), ("delete my card", "Your card"), ("community", "Community"), ("find somebody with a skill", "Community"),
                ("block somebody", "People you do not know"), ("somebody unknown writes to me", "People you do not know"), ("is this a scam", "Recognise scams"), ("fraud", "Recognise scams"), ("somebody asks for money", "Recognise scams"),
            ] as &[(&str, &str)]),
            ("de", &[
                ("Ich habe mein Passwort vergessen", "Never lose access"), ("Wie ändere ich die Spracheinstellung?", "Language and colours"), ("dunkler Modus", "Language and colours"), ("Wer kann mitlesen?", "Who can read this?"),
                ("Postkarte", "Who can read this?"), ("fett schreiben", "Format, emojis, mentions and commands"), ("Profilbild", "Your picture"), ("Kanal anlegen", "Channels and teams"), ("Benachrichtigungen per E-Mail", "Notifications"),
                ("zweites Gerät", "Another device"), ("Konto löschen", "Your data"), ("Nachricht bearbeiten", "Write"), ("Bilder verschicken", "Pictures, videos and PDF files"), ("Einstelungen", "Settings"), ("Visitenkarte", "Your card"), ("jemanden blockieren", "People you do not know"), ("Betrug", "Recognise scams"), ("Karte löschen", "Your card"),
            ]),
            ("fr", &[("j'ai oublié mon mot de passe", "Never lose access"), ("changer la langue", "Language and colours"), ("qui peut lire mes messages ?", "Who can read this?"), ("photo de profil", "Your picture"), ("créer un canal", "Channels and teams"), ("écrire en gras", "Format, emojis, mentions and commands"), ("notifications par e-mail", "Notifications"), ("supprimer mon compte", "Your data"), ("carte de visite", "Your card"), ("lecteur d'écran", "Accessibility")]),
            ("es", &[("he olvidado mi contraseña", "Never lose access"), ("¿Cómo cambio el idioma?", "Language and colours"), ("¿quién puede leer mis mensajes?", "Who can read this?"), ("foto de perfil", "Your picture"), ("crear un canal", "Channels and teams"), ("negrita", "Format, emojis, mentions and commands"), ("notificaciones por correo", "Notifications"), ("borrar mi cuenta", "Your data"), ("presentarse con una tarjeta", "Your card"), ("lector de pantalla", "Accessibility")]),
            ("it", &[("ho dimenticato la password", "Never lose access"), ("cambiare lingua", "Language and colours"), ("chi può leggere i miei messaggi?", "Who can read this?"), ("foto del profilo", "Your picture"), ("creare un canale", "Channels and teams"), ("grassetto", "Format, emojis, mentions and commands"), ("notifiche per e-mail", "Notifications"), ("cancellare il mio account", "Your data"), ("presentarsi con una scheda", "Your card"), ("lettore di schermo", "Accessibility")]),
            ("nl", &[("wachtwoord vergeten", "Never lose access"), ("taal wijzigen", "Language and colours"), ("wie kan mijn berichten lezen?", "Who can read this?"), ("profielfoto", "Your picture"), ("kanaal aanmaken", "Channels and teams"), ("vet schrijven", "Format, emojis, mentions and commands"), ("meldingen per e-mail", "Notifications"), ("mijn account wissen", "Your data"), ("visitekaartje", "Your card"), ("schermlezer", "Accessibility")]),
            ("pl", &[("zapomniałem hasła", "Never lose access"), ("zmienić język", "Language and colours"), ("kto może czytać moje wiadomości?", "Who can read this?"), ("zdjęcie profilowe", "Your picture"), ("utworzyć kanał", "Channels and teams"), ("pogrubienie", "Format, emojis, mentions and commands"), ("powiadomienia e-mailem", "Notifications"), ("usunąć konto", "Your data"), ("moja wizytówka", "Your card"), ("czytnik ekranu", "Accessibility")]),
            ("pt", &[("esqueci a palavra-passe", "Never lose access"), ("mudar a língua", "Language and colours"), ("quem pode ler as minhas mensagens?", "Who can read this?"), ("fotografia de perfil", "Your picture"), ("criar um canal", "Channels and teams"), ("negrito", "Format, emojis, mentions and commands"), ("notificações por e-mail", "Notifications"), ("apagar a minha conta", "Your data"), ("apresentar-me com um cartão", "Your card"), ("leitor de ecrã", "Accessibility")]),
            ("da", &[("glemt adgangskode", "Never lose access"), ("skifte sprog", "Language and colours"), ("hvem kan læse mine beskeder?", "Who can read this?"), ("profilbillede", "Your picture"), ("hvordan opretter jeg en kanal", "Channels and teams"), ("fed skrift", "Format, emojis, mentions and commands"), ("notifikationer på e-mail", "Notifications"), ("slette min konto", "Your data"), ("visitkort", "Your card"), ("skærmlæser", "Accessibility")]),
        ] {
            let wrong: Vec<_> = questions.iter().filter(|(q, want)| first(l, q) != *want).map(|(q, want)| format!("{q}: {} instead of {want}", first(l, q))).collect();
            assert!(wrong.is_empty(), "{l}: {wrong:#?}");
        }
        for q in ["", "?", "what is the weather like tomorrow", "pizza", "how do I"] { assert!(of("en").find(q).is_empty(), "{q}: {}", first("en", q)); }
    }

    #[test]
    fn long_chapters_show_what_was_asked_for() {
        let q = "what does the yellow number in the list mean";
        let t = of("en").find(q)[0];
        let (a, cut) = t.about(q);
        assert!(cut && a.contains("**The yellow number**"), "{a}");
        assert!(a.chars().count() <= SHORT && !a.contains("ZIP"), "{a}");
        let t = of("en").find("how do I write a heading")[0];
        assert!(t.whole().contains("- **Heading, subheading**: large H, small H; or type: `# text`, `## text`"), "{}", t.whole());
        assert_eq!(t.about("heading"), (t.whole(), false));
    }
}
