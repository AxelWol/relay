//! Pages of a PDF file as pictures and as text.
//!
//! A PDF from a chat is untrusted input. The parser is Rust without `unsafe`, scripts and links in
//! the file are ignored, and nothing is ever loaded from outside. Sizes are limited here; the time
//! has to be limited by the caller (browsers: a worker of its own, which holds no keys and can be
//! stopped; apps: a thread nobody waits for longer than a few seconds).


use hayro::{
    PixmapSettings, RenderCache, RenderSettings,
    hayro_interpret::{
        BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask,
        font::GlyphRun, hayro_cmap::BfString, hayro_syntax::Pdf, interpret_page, util::TransformExt,
    },
    kurbo::{Affine, BezPath, Point, Rect},
    render,
    vello_cpu::color::palette::css::WHITE,
};

/// More pages than anybody scrolls through in a preview.
pub const MAX_PAGES: usize = 500;
const MAX_SIDE: f32 = 4096.0;
const MAX_TEXT: usize = 100_000;

pub struct Document(Pdf);

impl Document {
    /// `None` for anything that is not a readable PDF, including files with a password.
    pub fn open(bytes: Vec<u8>) -> Option<Self> {
        let pdf = Pdf::new(bytes).ok()?;
        (!pdf.pages().is_empty()).then_some(Self(pdf))
    }
    pub fn pages(&self) -> usize { self.0.pages().len().min(MAX_PAGES) }
    /// Width divided by height.
    pub fn ratio(&self, page: usize) -> f32 {
        let (w, h) = self.0.pages().get(page).map_or((1.0, 1.0), |p| p.render_dimensions());
        if w > 0.0 && h > 0.0 { w / h } else { 1.0 }
    }
    /// The page as a PNG, about `width` pixels wide.
    pub fn png(&self, page: usize, width: u32) -> Option<Vec<u8>> {
        let page = self.0.pages().get(page)?;
        let (w, h) = page.render_dimensions();
        if !(w > 0.0 && h > 0.0) { return None }
        let scale = (width.max(16) as f32 / w).min(MAX_SIDE / w).min(MAX_SIDE / h);
        // A page a thousand times as long as wide would otherwise have no pixels at all.
        if w * scale < 1.0 || h * scale < 1.0 { return None }
        let look = PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
        let map = render(page, &RenderCache::new(), &InterpreterSettings::default(), &RenderSettings::default(), &look);
        let (w, h) = (map.width(), map.height());
        // The background is white and solid, so there is no transparency left to undo.
        let rgb: Vec<u8> = map.data().iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, w.into(), h.into());
        e.set_color(png::ColorType::Rgb);
        e.set_compression(png::Compression::Fast);
        let mut e = e.write_header().ok()?;
        e.write_image_data(&rgb).ok()?;
        e.finish().ok()?;
        Some(out)
    }
    /// What the page says, for people who hear it instead of seeing it. Empty for scanned pages.
    pub fn text(&self, page: usize) -> String {
        let Some(page) = self.0.pages().get(page) else { return String::new() };
        let cache = InterpreterCache::new();
        let start = page.initial_transform(true).to_kurbo();
        let mut c = Context::new(start, Rect::new(0.0, 0.0, 1e6, 1e6), &cache, page.xref(), InterpreterSettings::default());
        let mut r = Reader::default();
        interpret_page(page, &mut c, &mut r);
        r.text.trim().to_owned()
    }
}

/// Listens to what would be painted and keeps the letters.
#[derive(Default)]
struct Reader { text: String, last: Option<(Point, f64)> }

impl Reader {
    fn glyph(&mut self, letters: &str, at: Affine) {
        if self.text.len() > MAX_TEXT || letters.is_empty() { return }
        let p = at * Point::ZERO;
        // Height of a letter on the page: a glyph is 1000 units high.
        let [a, b, c, d, ..] = at.as_coeffs();
        let em = (c.hypot(d).max(a.hypot(b)) * 1000.0).clamp(1.0, 200.0);
        if let Some((q, before)) = self.last {
            let em = em.max(before);
            let (dx, dy) = (p.x - q.x, (p.y - q.y).abs());
            let open = !self.text.ends_with(char::is_whitespace) && !letters.starts_with(char::is_whitespace);
            if dy > em * 1.8 { self.text.push_str("\n\n") }
            else if dy > em * 0.6 { self.text.push('\n') }
            // Many files leave out the spaces and just move on.
            else if open && (dx > em * 1.05 || dx < -em * 0.5) { self.text.push(' ') }
        }
        self.text.push_str(letters);
        self.last = Some((p, em));
    }
}
impl<'a> Device<'a> for Reader {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        for g in run.glyphs() {
            let at = props.transform * g.transform();
            match g.as_unicode() {
                Some(BfString::Char(c)) => self.glyph(c.encode_utf8(&mut [0; 4]), at),
                Some(BfString::String(s)) => self.glyph(&s, at),
                None => {}
            }
        }
    }
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::prelude::*;

    /// For the worker in `clients/web/public/pdf/worker.js`.
    #[wasm_bindgen]
    pub struct PdfFile(super::Document);

    #[wasm_bindgen]
    impl PdfFile {
        #[wasm_bindgen(constructor)]
        pub fn new(bytes: Vec<u8>) -> Result<PdfFile, JsValue> { super::Document::open(bytes).map(Self).ok_or_else(|| "unreadable".into()) }
        /// Width divided by height of every page.
        pub fn ratios(&self) -> Vec<f32> { (0..self.0.pages()).map(|i| self.0.ratio(i)).collect() }
        pub fn png(&self, page: usize, width: u32) -> Option<Vec<u8>> { self.0.png(page, width) }
        pub fn text(&self, page: usize) -> String { self.0.text(page) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small PDF: one page per entry, each a list of (x, y, text), on 200 by 400 points.
    fn pdf(pages: &[&[(i32, i32, &str)]]) -> Vec<u8> {
        let mut objects = vec!["<</Type/Catalog/Pages 2 0 R>>".to_owned()];
        let kids: Vec<_> = (0..pages.len()).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
        objects.push(format!("<</Type/Pages/Count {}/Kids[{}]>>", pages.len(), kids.join(" ")));
        objects.push("<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".into());
        for (i, page) in pages.iter().enumerate() {
            let body: String = page.iter().map(|(x, y, s)| format!("BT /F 12 Tf {x} {y} Td ({s}) Tj ET\n")).collect();
            objects.push(format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 400]/Resources<</Font<</F 3 0 R>>>>/Contents {} 0 R>>", 5 + 2 * i));
            objects.push(format!("<</Length {}>>stream\n{body}endstream", body.len()));
        }
        let mut out = "%PDF-1.7\n".to_owned();
        let mut at = vec![];
        for (i, o) in objects.iter().enumerate() { at.push(out.len()); out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1); }
        let x = out.len();
        out += &format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1);
        for a in &at { out += &format!("{a:010} 00000 n \n"); }
        out += &format!("trailer<</Size {}/Root 1 0 R>>\nstartxref\n{x}\n%%EOF", at.len() + 1);
        out.into_bytes()
    }

    #[test]
    fn pages_become_pictures() {
        let d = Document::open(pdf(&[&[(20, 350, "Hallo")], &[]])).unwrap();
        assert_eq!(d.pages(), 2);
        assert!((d.ratio(0) - 0.5).abs() < 0.01);
        let size = |b: Vec<u8>| { let mut r = png::Decoder::new(std::io::Cursor::new(b)).read_info().unwrap(); let mut v = vec![0; r.output_buffer_size().unwrap()]; let i = r.next_frame(&mut v).unwrap(); (i.width, i.height, v.iter().filter(|x| **x < 128).count()) };
        let (w, h, dark) = size(d.png(0, 300).unwrap());
        assert_eq!((w, h), (300, 600));
        assert!(dark > 50, "no letters: {dark}");
        assert_eq!(size(d.png(1, 300).unwrap()).2, 0, "the second page is empty");
        // Never larger than the limit, whatever is asked for.
        assert_eq!(size(d.png(0, 1_000_000).unwrap()).1, 4096);
        assert!(d.png(2, 300).is_none());
    }
    #[test]
    fn pages_can_be_read_out() {
        let d = Document::open(pdf(&[&[(20, 350, "Guten Tag"), (100, 350, "Welt"), (20, 335, "zweite Zeile"), (20, 200, "Absatz")]])).unwrap();
        assert_eq!(d.text(0), "Guten Tag Welt\nzweite Zeile\n\nAbsatz");
        assert_eq!(d.text(7), "");
    }
    #[test]
    fn rubbish_is_refused() {
        assert!(Document::open(vec![]).is_none());
        assert!(Document::open(b"<html>".to_vec()).is_none());
        // Cut off anywhere: a message or a picture, but never a crash.
        let whole = pdf(&[&[(20, 350, "Hallo")]]);
        for n in (0..whole.len()).step_by(7) {
            if let Some(d) = Document::open(whole[..n].to_vec()) { let _ = (d.png(0, 50), d.text(0)); }
        }
    }
}
