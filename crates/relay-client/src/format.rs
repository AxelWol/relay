//! Turns message text into styled pieces. The result is data, never HTML, so a message cannot
//! inject anything into a user interface. Links always show their real address.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Style { Text, Bold, Italic, Code, CodeBlock, Link, Mention }

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Span {
    pub style: Style,
    pub text: String,
}

pub fn spans(body: &str) -> Vec<Span> {
    let mut out: Vec<Span> = vec![];
    for (i, part) in body.split("```").enumerate() {
        // An odd piece is inside a code block, unless it was never closed.
        if i % 2 == 1 && body.matches("```").count() > i {
            let t = part.strip_prefix('\n').unwrap_or(part);
            push(&mut out, Style::CodeBlock, t.strip_suffix('\n').unwrap_or(t));
        } else if i % 2 == 1 {
            push(&mut out, Style::Text, "```");
            inline(part, &mut out);
        } else {
            inline(part, &mut out);
        }
    }
    out
}

fn push(out: &mut Vec<Span>, style: Style, text: &str) {
    if text.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(l) if l.style == Style::Text && style == Style::Text => l.text += text,
        _ => out.push(Span { style, text: text.into() }),
    }
}

fn inline(s: &str, out: &mut Vec<Span>) {
    let mut start = 0; // plain text not written yet
    let mut i = 0;
    let mut before = ' ';
    while i < s.len() {
        let rest = &s[i..];
        let edge = !before.is_alphanumeric();
        let found = [("**", Style::Bold), ("`", Style::Code), ("*", Style::Italic), ("_", Style::Italic)].iter()
            .find_map(|(m, style)| wrapped(rest, m).filter(|_| edge && !m.starts_with(before)).map(|t| (*style, t, t.len() + 2 * m.len())))
            .or_else(|| link(rest).filter(|_| edge).map(|t| (Style::Link, t, t.len())))
            .or_else(|| mention(rest).filter(|_| edge).map(|t| (Style::Mention, t, t.len())));
        if let Some((style, text, len)) = found {
            push(out, Style::Text, &s[start..i]);
            push(out, style, text);
            i += len;
            start = i;
            before = 'x';
        } else {
            before = rest.chars().next().unwrap_or(' ');
            i += before.len_utf8();
        }
    }
    push(out, Style::Text, &s[start..]);
}

fn wrapped<'a>(s: &'a str, mark: &str) -> Option<&'a str> {
    let r = s.strip_prefix(mark)?;
    let end = r.find(mark)?;
    let t = &r[..end];
    let after = r[end + mark.len()..].chars().next();
    (!t.is_empty() && !t.starts_with(char::is_whitespace) && !t.ends_with(char::is_whitespace) && !t.contains('\n') && !after.is_some_and(char::is_alphanumeric)).then_some(t)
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
    fn show(s: &str) -> String {
        spans(s).iter().map(|x| if x.style == Style::Text { x.text.clone() } else { format!("[{:?} {}]", x.style, x.text) }).collect()
    }
    #[test]
    fn formatting() {
        assert_eq!(show("Hallo **Welt**, *kurz* und `x*y*z`"), "Hallo [Bold Welt], [Italic kurz] und [Code x*y*z]");
        assert_eq!(show("snake_case_name 2*3*4 ** nichts **"), "snake_case_name 2*3*4 ** nichts **");
        assert_eq!(show("siehe (https://a.org/x_(y)?q=1). Ok"), "siehe ([Link https://a.org/x_(y)?q=1]). Ok");
        assert_eq!(show("vor\n```\nlet a = **1**;\n```\nnach"), "vor\n[CodeBlock let a = **1**;]\nnach");
        assert_eq!(show("offen ``` bleibt **fett**"), "offen ``` bleibt [Bold fett]");
        assert_eq!(show("@anna:a.org. mail an x@anna"), "[Mention @anna:a.org]. mail an x@anna");
    }
    #[test]
    fn nothing_dangerous_becomes_a_link() {
        for s in ["javascript:alert(1)", "data:text/html,x", "https://", "<a href=x>"] {
            assert!(spans(s).iter().all(|x| x.style == Style::Text), "{s}");
        }
        assert_eq!(show("ä**ö** 🎉**ok**"), "ä**ö** 🎉[Bold ok]");
    }
}
