//! Faces for people without a photo, drawn from a few letters.
//!
//! Every app draws the same face from the same seed, so only the seed has to be stored and sent.

use std::fmt::Write;

/// Paper, creature. Taken from the colours of the apps.
const PAPER: [&str; 8] = ["#cfe5e9", "#fbe7a8", "#f3cfd5", "#d5dde6", "#d9e8cf", "#e3d8ee", "#f6dcc4", "#cddcf5"];
const SKIN: [&str; 8] = ["#0b5c6b", "#f2b705", "#a3243b", "#4d6a9a", "#4f7d4a", "#7a5a9e", "#c8652d", "#2f8f8a"];
const INK: &str = "#14213a";

/// Small, quick and the same everywhere. Nothing secret depends on it.
struct Dice(u64);
impl Dice {
    fn new(seed: &str) -> Self {
        Self(seed.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)))
    }
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % sides as u64) as usize
    }
}

/// An SVG picture of 80 by 80. It contains nothing of the seed itself.
pub fn draw(seed: &str) -> String {
    let mut d = Dice::new(seed);
    let paper = d.roll(8);
    // Never the same hue in front and behind.
    let skin = SKIN[(paper + 1 + d.roll(7)) % 8];
    let line = format!("fill='none' stroke='{INK}' stroke-width='3' stroke-linecap='round' stroke-linejoin='round'");
    let mut s = format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 80 80' width='160' height='160'><rect width='80' height='80' fill='{}'/>", PAPER[paper]);
    // Body and ears are behind the head.
    let _ = write!(s, "<path d='M14 84c0-16 12-22 26-22s26 6 26 22z' fill='{INK}'/>");
    s += &match d.roll(6) {
        0 => format!("<circle cx='20' cy='24' r='8' fill='{skin}'/><circle cx='60' cy='24' r='8' fill='{skin}'/>"),
        1 => format!("<path d='M18 34 20 11 36 22zM62 34 60 11 44 22z' fill='{skin}'/>"),
        2 => format!("<path d='M40 20V9' {line}/><circle cx='40' cy='8' r='4' fill='{INK}'/>"),
        3 => format!("<ellipse cx='29' cy='16' rx='6' ry='13' fill='{skin}'/><ellipse cx='51' cy='16' rx='6' ry='13' fill='{skin}'/>"),
        4 => format!("<path d='M17 32c-2-16 12-22 23-22s25 6 23 22z' fill='{INK}'/>"),
        _ => format!("<circle cx='15' cy='42' r='5' fill='{skin}'/><circle cx='65' cy='42' r='5' fill='{skin}'/>"),
    };
    s += &match d.roll(4) {
        0 => format!("<circle cx='40' cy='41' r='25' fill='{skin}'/>"),
        1 => format!("<rect x='16' y='18' width='48' height='47' rx='14' fill='{skin}'/>"),
        2 => format!("<ellipse cx='40' cy='41' rx='22' ry='27' fill='{skin}'/>"),
        _ => format!("<path d='M40 15c18 0 26 11 25 25-1 15-11 27-25 27S16 55 15 40c-1-14 7-25 25-25z' fill='{skin}'/>"),
    };
    let white = |r: usize| format!("<circle cx='31' cy='38' r='{r}' fill='#fff'/><circle cx='49' cy='38' r='{r}' fill='#fff'/>");
    let look = [0, 2, -2][d.roll(3)];
    let dots = |r: usize, by: i32| format!("<circle cx='{}' cy='38' r='{r}' fill='{INK}'/><circle cx='{}' cy='38' r='{r}' fill='{INK}'/>", 31 + by, 49 + by);
    s += &match d.roll(6) {
        0 => white(6) + &dots(3, look),
        1 => white(8) + &dots(4, look),
        2 => white(7) + &format!("<path d='M26 39q5-6 10 0M44 39q5-6 10 0' {line}/>"),
        3 => white(7) + &dots(3, 0) + &format!("<g {line}><circle cx='31' cy='38' r='8.5'/><circle cx='49' cy='38' r='8.5'/></g>"),
        4 => white(6) + &format!("<circle cx='31' cy='38' r='3' fill='{INK}'/><path d='M44 38h10' {line}/>"),
        _ => "<rect x='22' y='31' width='36' height='14' rx='7' fill='#fff'/>".to_owned() + &dots(4, look),
    };
    s += &match d.roll(6) {
        0 => format!("<path d='M32 52q8 7 16 0' {line}/>"),
        1 => format!("<path d='M31 51h18q-1 9-9 9t-9-9z' fill='{INK}'/>"),
        2 => format!("<path d='M34 54h12' {line}/>"),
        3 => format!("<circle cx='40' cy='54' r='4' fill='{INK}'/>"),
        4 => format!("<path d='M32 51h16v6H32z' fill='#fff'/><path d='M32 51h16v6H32zM40 51v6' {line}/>"),
        _ => format!("<path d='M35 54q7 3 12-3' {line}/>"),
    };
    if d.roll(3) == 0 {
        s += "<circle cx='23' cy='48' r='3.5' fill='#fff' fill-opacity='.45'/><circle cx='57' cy='48' r='3.5' fill='#fff' fill-opacity='.45'/>";
    }
    s + "</svg>"
}

/// Up to two letters that stand for a name.
pub fn initials(name: &str) -> String {
    let words: Vec<_> = name.split(|c: char| c.is_whitespace() || matches!(c, '.' | '_' | '-' | '@' | ':')).filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).collect();
    let both = match words.as_slice() { [] => return "?".into(), [a] => vec![*a], [a, .., b] => vec![*a, *b] };
    both.into_iter().flat_map(char::to_uppercase).collect()
}
/// One of eight background colours, always the same for one person.
pub fn tone(user: &str) -> usize {
    (user.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b.into())) % 8) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn faces() {
        assert_eq!(draw("k7"), draw("k7"));
        let all: HashSet<_> = (0..500).map(|i| draw(&format!("seed{i}"))).collect();
        assert!(all.len() > 490, "{}", all.len());
        assert!(!draw("<script>").contains("script"));
        assert!(all.iter().all(|s| s.matches('<').count() == s.matches('>').count() && s.len() < 3000));
    }
    /// The web app has the same rules; `parts.test.tsx` checks the same names.
    #[test]
    fn letters_for_names() {
        for (name, want) in [("Anna Berger", "AB"), ("anna", "A"), ("Dr. Jörg von Öhm", "DÖ"), ("@kim.lee:b.org", "KO"), ("李 小龙", "李小"), ("…", "?"), ("", "?")] {
            assert_eq!(initials(name), want, "{name}");
        }
        assert_eq!(tone("@anna:a.test"), 0);
    }
}
