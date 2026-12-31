//! The look of an organisation: one colour and a logo. Apps get finished shades, so that text stays
//! readable whatever somebody chose (WCAG 1.4.3 and 1.4.11).

use serde::{Deserialize, Serialize};

/// Two shades of the chosen colour, for light and for dark surroundings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Colors {
    pub light: String,
    pub dark: String,
}

type Rgb = [f64; 3];
/// The darkest light surface and the lightest dark one (`--fold` in design/relay.css). What can be
/// read there can be read everywhere, and white or ink on the colour can be read as well.
const LIGHT: Rgb = [0xd5 as f64, 0xdd as f64, 0xe6 as f64];
const DARK: Rgb = [0x22 as f64, 0x30 as f64, 0x49 as f64];
const ENOUGH: f64 = 4.5;

fn parse(s: &str) -> Option<Rgb> {
    let h = s.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let part = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(f64::from);
    Some([part(0)?, part(2)?, part(4)?])
}
fn contrast(a: Rgb, b: Rgb) -> f64 {
    let light = |c: Rgb| {
        let [r, g, b] = c.map(|v| { let v = v / 255.0; if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
/// As close to the wish as possible, moved towards `end` until it can be read on `ground`.
fn readable(wish: Rgb, ground: Rgb, end: f64) -> String {
    let mix = |k: u32| wish.map(|v| (v + (end - v) * f64::from(k) / 100.0).round());
    let c = (0..=100).map(mix).find(|c| contrast(*c, ground) >= ENOUGH).unwrap_or([end; 3]);
    format!("#{:02x}{:02x}{:02x}", c[0] as u8, c[1] as u8, c[2] as u8)
}

impl Colors {
    /// `None` if this is not a colour such as `#0b5c6b`.
    pub fn from(wish: &str) -> Option<Self> {
        let c = parse(wish)?;
        Some(Self { light: readable(c, LIGHT, 0.0), dark: readable(c, DARK, 255.0) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_becomes_readable() {
        for wish in ["#000000", "#ffffff", "#ffff00", "#ff0000", "#00ff00", "#0000ff", "#808080", "#f2b705", "#0b5c6b", "#e30613"] {
            let c = Colors::from(wish).unwrap();
            let (l, d) = (parse(&c.light).unwrap(), parse(&c.dark).unwrap());
            for (a, b) in [(l, LIGHT), (l, [255.0; 3]), (d, DARK), (d, parse("#0b121e").unwrap())] {
                assert!(contrast(a, b) >= ENOUGH, "{wish}: {c:?}");
            }
        }
    }
    #[test]
    fn a_good_colour_stays() {
        assert_eq!(Colors::from("#0b5c6b").unwrap().light, "#0b5c6b");
        assert_eq!(Colors::from("#7FD0DE").unwrap().dark, "#7fd0de");
    }
    #[test]
    fn other_texts_are_no_colours() {
        for bad in ["", "red", "#fff", "#12345g", "0b5c6b", "#0b5c6b;}", "#ääääää"] { assert_eq!(Colors::from(bad), None, "{bad}"); }
    }
}
