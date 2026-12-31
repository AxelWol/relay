//! Turns message text into styled pieces. The result is data, never HTML, so a message cannot
//! inject anything into a user interface. Links always show their real address.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Style { Text, Code, Link, Mention }

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Span {
    pub style: Style,
    pub bold: bool,
    pub italic: bool,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Block {
    Text { spans: Vec<Span> },
    /// `size` is what was written, 1 to 3. `depth` leaves no gaps inside a message, because people
    /// who listen to it move from heading to heading.
    Heading { size: u8, depth: u8, spans: Vec<Span> },
    /// Numbered if it has a `start`.
    List { start: Option<u32>, items: Vec<Vec<Span>> },
    Code { text: String },
}

/// How far a closing mark may be away. Keeps odd texts from costing much time.
const REACH: usize = 4000;

pub fn blocks(body: &str) -> Vec<Block> {
    let mut parts: Vec<String> = body.split("```").map(Into::into).collect();
    // A code block that was never closed is ordinary text.
    if parts.len().is_multiple_of(2) && let Some(last) = parts.pop() && let Some(before) = parts.last_mut() {
        *before += "```";
        *before += &last;
    }
    let mut out = vec![];
    for (i, part) in parts.iter().enumerate() {
        if i % 2 == 1 {
            let t = part.strip_prefix('\n').unwrap_or(part);
            let text = t.strip_suffix('\n').unwrap_or(t);
            if !text.is_empty() { out.push(Block::Code { text: text.into() }); }
        } else {
            lines(part, &mut out);
        }
    }
    let mut sizes: Vec<u8> = out.iter().filter_map(|b| if let Block::Heading { size, .. } = b { Some(*size) } else { None }).collect();
    sizes.sort_unstable();
    sizes.dedup();
    for b in &mut out {
        if let Block::Heading { size, depth, .. } = b { *depth = 1 + sizes.iter().position(|s| s == size).unwrap_or(0) as u8; }
    }
    out
}

enum Line<'a> { Text, Heading(u8, &'a str), Bullet(&'a str), Number(u32, &'a str) }
fn line(l: &str) -> Line<'_> {
    let Some((mark, rest)) = l.split_once(' ').map(|(m, r)| (m, r.trim())).filter(|(_, r)| !r.is_empty()) else { return Line::Text };
    match mark {
        "#" | "##" | "###" => Line::Heading(mark.len() as u8, rest),
        "-" | "*" => Line::Bullet(rest),
        _ => match mark.strip_suffix('.').filter(|n| n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse().ok()) {
            Some(n) => Line::Number(n, rest),
            None => Line::Text,
        },
    }
}

fn lines(s: &str, out: &mut Vec<Block>) {
    fn flush(text: &mut Vec<&str>, out: &mut Vec<Block>) {
        let t = text.join("\n");
        text.clear();
        let t = t.trim_matches('\n');
        if !t.is_empty() { out.push(Block::Text { spans: spans(t) }); }
    }
    let mut text: Vec<&str> = vec![];
    for l in s.split('\n') {
        let kind = line(l);
        if matches!(kind, Line::Text) { text.push(l); continue }
        // A list goes on only without a line in between.
        let joined = text.is_empty();
        flush(&mut text, out);
        let last = out.last_mut().filter(|_| joined);
        match kind {
            Line::Text => {}
            Line::Heading(size, t) => out.push(Block::Heading { size, depth: 1, spans: spans(t) }),
            Line::Bullet(t) => match last {
                Some(Block::List { start: None, items }) => items.push(spans(t)),
                _ => out.push(Block::List { start: None, items: vec![spans(t)] }),
            },
            // What people wrote stays: 3. after 1. begins a list of its own. Only 1. 1. 1. counts on.
            Line::Number(n, t) => match last {
                Some(Block::List { start: Some(first), items }) if n == *first + items.len() as u32 || (n == 1 && *first == 1) => items.push(spans(t)),
                _ => out.push(Block::List { start: Some(n), items: vec![spans(t)] }),
            },
        }
    }
    flush(&mut text, out);
}

fn spans(s: &str) -> Vec<Span> {
    let mut out = vec![];
    inline(s, false, false, &mut out);
    out
}
fn push(out: &mut Vec<Span>, style: Style, bold: bool, italic: bool, text: &str) {
    if text.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(l) if style == Style::Text && (l.style, l.bold, l.italic) == (style, bold, italic) => l.text += text,
        _ => out.push(Span { style, bold, italic, text: text.into() }),
    }
}

fn inline(s: &str, bold: bool, italic: bool, out: &mut Vec<Span>) {
    let mut start = 0; // plain text not written yet
    let mut i = 0;
    let mut before = ' ';
    while i < s.len() {
        let rest = &s[i..];
        let mut len = 0;
        if !before.is_alphanumeric() {
            if let Some(t) = code(rest) {
                push(out, Style::Text, bold, italic, &s[start..i]);
                push(out, Style::Code, bold, italic, t);
                len = t.len() + 2;
            } else if let Some((t, b)) = (!bold && before != '*').then(|| wrapped(rest, '*', 2)).flatten().map(|t| (t, true))
                .or_else(|| ['*', '_'].into_iter().filter(|m| !italic && before != *m).find_map(|m| wrapped(rest, m, 1)).map(|t| (t, false)))
            {
                push(out, Style::Text, bold, italic, &s[start..i]);
                inline(t, bold || b, italic || !b, out);
                len = t.len() + if b { 4 } else { 2 };
            } else if let Some((style, t)) = link(rest).map(|t| (Style::Link, t)).or_else(|| mention(rest).map(|t| (Style::Mention, t))) {
                push(out, Style::Text, bold, italic, &s[start..i]);
                push(out, style, bold, italic, t);
                len = t.len();
            }
        }
        if len > 0 {
            i += len;
            start = i;
            before = 'x';
        } else {
            before = rest.chars().next().unwrap_or(' ');
            i += before.len_utf8();
        }
    }
    push(out, Style::Text, bold, italic, &s[start..]);
}

fn code(s: &str) -> Option<&str> {
    let r = s.strip_prefix('`')?;
    let t = &r[..r.find('`')?];
    let after = r[t.len() + 1..].chars().next();
    (!t.trim().is_empty() && !t.contains('\n') && !after.is_some_and(char::is_alphanumeric)).then_some(t)
}
/// The text between `n` marks at the beginning and the next `n` marks that can close it.
fn wrapped(s: &str, mark: char, n: usize) -> Option<&str> {
    let run = s.len() - s.trim_start_matches(mark).len();
    // `***` opens both. Any other number of marks is a drawing or a name like __init__.
    if run != n && run != 3 { return None }
    let r = &s[n..];
    let mut i = run - n;
    let mut before = mark;
    while let Some(c) = r[i..].chars().next() {
        if c == '\n' || i > REACH { return None }
        if c != mark {
            before = c;
            i += c.len_utf8();
            continue;
        }
        let run = r[i..].len() - r[i..].trim_start_matches(mark).len();
        let after = r[i + run..].chars().next();
        if (run == n || run == 3) && !before.is_whitespace() && !after.is_some_and(char::is_alphanumeric) {
            let t = &r[..i + run - n];
            return (!t.starts_with(char::is_whitespace)).then_some(t);
        }
        i += run;
        before = mark;
    }
    None
}
fn link(s: &str) -> Option<&str> {
    let scheme = ["https://", "http://"].iter().find(|p| s.starts_with(**p))?;
    let end = s.find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"')).unwrap_or(s.len());
    let mut t = s[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', '\'']);
    while t.ends_with(')') && t.matches(')').count() > t.matches('(').count() {
        t = &t[..t.len() - 1];
    }
    (t.len() > scheme.len()).then_some(t)
}
fn mention(s: &str) -> Option<&str> {
    let r = s.strip_prefix('@')?;
    let end = r.find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_' | ':'))).unwrap_or(r.len());
    let t = r[..end].trim_end_matches(['.', ':', '-']);
    (t.len() >= 2).then(|| &s[..=t.len()])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn flat(s: &[Span]) -> String {
        s.iter().map(|x| {
            let mut names: Vec<String> = vec![];
            if x.bold { names.push("Bold".into()); }
            if x.italic { names.push("Italic".into()); }
            if x.style != Style::Text { names.push(format!("{:?}", x.style)); }
            if names.is_empty() { x.text.clone() } else { format!("[{} {}]", names.join("+"), x.text) }
        }).collect()
    }
    fn show(s: &str) -> String {
        blocks(s).iter().map(|b| match b {
            Block::Text { spans } => flat(spans),
            Block::Heading { size, depth, spans } => format!("<h{size}/{depth} {}>", flat(spans)),
            Block::List { start, items } => format!("<{} {}>", start.map_or("-".into(), |n| n.to_string()), items.iter().map(|i| flat(i)).collect::<Vec<_>>().join("|")),
            Block::Code { text } => format!("<code {text}>"),
        }).collect::<Vec<_>>().join("~")
    }
    #[test]
    fn formatting() {
        assert_eq!(show("Hallo **Welt**, *kurz* und `x*y*z`"), "Hallo [Bold Welt], [Italic kurz] und [Code x*y*z]");
        assert_eq!(show("snake_case_name 2*3*4 ** nichts ** __init__"), "snake_case_name 2*3*4 ** nichts ** __init__");
        assert_eq!(show("siehe (https://a.org/x_(y)?q=1). Ok"), "siehe ([Link https://a.org/x_(y)?q=1]). Ok");
        assert_eq!(show("@anna:a.org. mail an x@anna"), "[Mention @anna:a.org]. mail an x@anna");
    }
    #[test]
    fn styles_inside_each_other() {
        assert_eq!(show("***beides*** **fett *und* mehr** *a **b***"), "[Bold+Italic beides] [Bold fett ][Bold+Italic und][Bold  mehr] [Italic a ][Bold+Italic b]");
        assert_eq!(show("**@anna https://a.org**, _x_"), "[Bold+Mention @anna][Bold  ][Bold+Link https://a.org], [Italic x]");
        assert_eq!(show("**offen *und* so"), "**offen [Italic und] so");
        assert_eq!(show("**eins\nzwei**"), "**eins\nzwei**");
    }
    #[test]
    fn headings_and_lists() {
        assert_eq!(show("# Plan\nHeute:\n- Beete\n* **Teich**\n\nDann\n1. eins\n2. zwei"), "<h1/1 Plan>~Heute:~<- Beete|[Bold Teich]>~Dann~<1 eins|zwei>");
        assert_eq!(show("## a\n### b\n## c"), "<h2/1 a>~<h3/2 b>~<h2/1 c>");
        // Numbers are never changed, except that 1. 1. 1. counts on.
        assert_eq!(show("1. a\n1. b\n1. c"), "<1 a|b|c>");
        assert_eq!(show("3. Anna\n1. Ben"), "<3 Anna>~<1 Ben>");
        assert_eq!(show("30. Dezember\n2026. Ende"), "<30 Dezember>~2026. Ende");
        assert_eq!(show("#thema -5 Grad\n-\n# \n#### x\n1.5 kg"), "#thema -5 Grad\n-\n# \n#### x\n1.5 kg");
    }
    #[test]
    fn code_blocks() {
        assert_eq!(show("vor\n```\nlet a = **1**;\n- x\n```\nnach"), "vor~<code let a = **1**;\n- x>~nach");
        assert_eq!(show("offen ``` bleibt **fett**"), "offen ``` bleibt [Bold fett]");
    }
    #[test]
    fn nothing_dangerous_becomes_a_link() {
        for s in ["javascript:alert(1)", "data:text/html,x", "https://", "<a href=x>"] {
            assert_eq!(show(s), s);
        }
        assert_eq!(show("ä**ö** 🎉**ok**"), "ä**ö** 🎉[Bold ok]");
    }
    /// Whoever writes something odd must not keep the devices of the others busy.
    #[test]
    fn odd_texts_are_quick() {
        let start = std::time::Instant::now();
        for s in ["*a ", "**a ", "_a *b **c ", "***", "`a ", "- ", "1. *a\n", "@a", "https://("] {
            let long = s.repeat(relay_proto::MAX_BODY_BYTES / s.len());
            assert!(!blocks(&long).is_empty());
        }
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
