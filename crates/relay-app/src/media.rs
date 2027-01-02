//! Pictures, videos and PDF files: thumbnails in the messages, a preview window beside them.

use crate::{dom, platform::{self, Pdf}, store::*, texts::{error, size, t, tn, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::view::{MessageState, MessageView};
use relay_proto::{Attachment, ChannelId};
use std::collections::HashMap;

/// Types the page may show. Anything else, above all HTML and SVG, can only be saved.
pub const INLINE: [&str; 14] = [
    "image/png", "image/jpeg", "image/gif", "image/webp", "image/avif", "video/mp4", "video/webm", "video/ogg",
    "audio/mpeg", "audio/ogg", "audio/mp4", "audio/webm", "audio/wav", "audio/flac",
];
/// Larger files are loaded only when somebody asks for them.
const AUTO: u64 = 10_000_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Image, Video, Pdf }
impl Kind {
    pub fn of(a: &Attachment) -> Option<Self> {
        if a.mime == "application/pdf" { return Some(Self::Pdf) }
        if !INLINE.contains(&a.mime.as_str()) { return None }
        match a.mime.split('/').next() { Some("image") => Some(Self::Image), Some("video") => Some(Self::Video), _ => None }
    }
    fn word(self) -> &'static str { match self { Self::Image => "image", Self::Video => "video", Self::Pdf => "pdf" } }
}
/// Whether a file loads by itself: not too large, and from people the person trusts with that.
pub fn loads(a: &Attachment, trusted: bool) -> bool {
    let when = SNAPSHOT.read().as_ref().and_then(|s| s.prefs.media.clone());
    a.size < AUTO && match when.as_deref().unwrap_or("contacts") { "always" => true, "wifi" => platform::wifi(), "contacts" => trusted, _ => false }
}
fn describe(a: &Attachment) -> String { a.alt.clone().filter(|x| !x.is_empty()).unwrap_or_else(|| a.name.clone()) }

#[derive(Clone, PartialEq)]
enum Loaded { Url(String), Pdf(Pdf) }
#[derive(Default)]
struct Entry { data: Option<Result<Loaded, String>>, users: usize }
/// Thumbnail and preview share one decrypted copy, which goes away soon after nobody shows it.
static MEDIA: GlobalSignal<HashMap<String, Entry>> = Signal::global(HashMap::new);

async fn load(channel: ChannelId, a: Attachment) -> Result<Loaded, String> {
    let data = client().map_err(|e| error(&e))?.view(channel, &a).await.map_err(|e| error(&e))?;
    if Kind::of(&a) != Some(Kind::Pdf) { return Ok(Loaded::Url(platform::media(&data, &a.mime))) }
    platform::pdf_open(data).await.map(Loaded::Pdf).ok_or_else(|| t("media.unreadable"))
}
fn take(channel: ChannelId, a: &Attachment) {
    let key = a.blob.to_string();
    let mut all = MEDIA.write();
    let e = all.entry(key.clone()).or_default();
    e.users += 1;
    // What failed is tried again by the next one who wants it.
    if e.users > 1 || matches!(e.data, Some(Ok(_))) { return }
    e.data = None;
    let a = a.clone();
    go(async move {
        let r = load(channel, a).await;
        if let Some(e) = MEDIA.write().get_mut(&key) { e.data = Some(r); }
    });
}
fn release(key: String) {
    let left = MEDIA.write().get_mut(&key).map(|e| { e.users -= 1; e.users });
    if left != Some(0) { return }
    go(async move {
        platform::sleep(10_000).await;
        if MEDIA.peek().get(&key).is_none_or(|e| e.users > 0 || e.data.is_none()) { return }
        match MEDIA.write().remove(&key).and_then(|e| e.data) {
            Some(Ok(Loaded::Url(u))) => platform::free(&u),
            Some(Ok(Loaded::Pdf(p))) => platform::pdf_close(&p),
            _ => {}
        }
    });
}
fn use_media(channel: ChannelId, a: &Attachment, on: bool) -> Option<Result<Loaded, String>> {
    let file = use_hook(|| CopyValue::new(a.clone()));
    let mut held = use_hook(|| CopyValue::new(false));
    use_effect(use_reactive!(|(on,)| {
        if on && !*held.peek() { held.set(true); take(channel, &file.peek()); }
        if !on && *held.peek() { held.set(false); release(file.peek().blob.to_string()); }
    }));
    use_drop(move || if *held.peek() { release(file.peek().blob.to_string()) });
    let got = use_memo(move || MEDIA.read().get(&file.peek().blob.to_string()).and_then(|e| e.data.clone()));
    if on { got() } else { None }
}
/// The picture of one page. Sharper ones are made only when the window grows; the old one stays
/// until then. `Err` when the page cannot be drawn.
fn use_page(pdf: Option<Pdf>, page: usize, width: u32) -> Option<Result<String, ()>> {
    let mut url = use_signal(|| None::<Result<String, ()>>);
    use_resource(use_reactive!(|(pdf, page, width)| async move {
        let Some(pdf) = pdf.filter(|_| width > 0) else { return };
        let new = platform::pdf_page(&pdf, page, width).await.ok_or(());
        let old = url.replace(Some(new));
        if let Some(Ok(u)) = old { platform::sleep(1000).await; platform::free(&u); }
    }));
    use_drop(move || if let Some(Ok(u)) = &*url.peek() { platform::free(u) });
    url()
}

#[component]
pub fn Thumb(channel: ChannelId, a: Attachment, kind: Kind, auto: bool, onopen: EventHandler<()>) -> Element {
    // Once it was opened large, the small picture is there as well.
    let mut asked = use_signal(|| false);
    let on = auto || asked() && a.size < AUTO;
    let got = use_media(channel, &a, on);
    let pdf = match &got { Some(Ok(Loaded::Pdf(p))) => Some(p.clone()), _ => None };
    let pages = pdf.as_ref().map(|p| p.ratios.len());
    let page = use_page(pdf, 0, if kind == Kind::Pdf { 400 } else { 0 });
    let mut broken = use_signal(|| false);
    let (url, mut problem) = match (got, page) {
        (Some(Err(e)), _) => (None, Some(e)),
        (Some(Ok(Loaded::Url(u))), _) | (_, Some(Ok(u))) => (Some(u), None),
        (_, Some(Err(()))) => (None, Some(t("media.unreadable"))),
        _ => (None, None),
    };
    if broken() { problem = Some(t("media.unreadable")); }
    let url = url.filter(|_| !broken());
    let tile = problem.unwrap_or_else(|| if on { t("media.loading") } else { tv("media.wait", &[("name", &a.name), ("size", &size(a.size))]) });
    let word = kind.word();
    rsx! {
        button { class: "thumb {word}", aria_haspopup: "dialog", onclick: move |_| { asked.set(true); onopen.call(()) },
            span { class: "sr", {tv("media.open", &[("what", &t(&format!("media.{word}"))), ("name", &describe(&a))])} }
            match (url, kind) {
                (Some(u), Kind::Video) => rsx! { video { src: "{u}#t=0.1", muted: true, "playsinline": "true", preload: "metadata", tabindex: "-1", aria_hidden: "true", onerror: move |_| broken.set(true) } },
                (Some(u), _) => rsx! { img { src: "{u}", alt: "", onerror: move |_| broken.set(true) } },
                (None, _) => rsx! { span { class: "tile", " {tile}" } },
            }
            match kind {
                Kind::Image => rsx! {},
                Kind::Video => rsx! { span { class: "kind", " " span { aria_hidden: "true", "▶ " } {t("media.video")} } },
                Kind::Pdf => rsx! { span { class: "kind", " " {pages.map_or_else(|| "PDF".into(), |n| tn("media.pages", n, &[]))} } },
            }
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Item { pub key: String, a: Attachment, kind: Kind, auto: bool }
/// Everything in the conversation that can be shown large, in the order of the messages.
pub fn gather(messages: &[MessageView]) -> Vec<Item> {
    messages.iter().filter(|m| !m.hidden && matches!(m.state, MessageState::Ok | MessageState::IdentityChanged))
        .flat_map(|m| m.attachments.iter().enumerate().filter_map(|(i, a)| Some(Item { key: format!("{}/{i}", m.id), kind: Kind::of(a)?, auto: loads(a, m.trusted), a: a.clone() })))
        .collect()
}

/// Widths in which pages are drawn, so that not every pixel of resizing draws again.
fn step(width: f64) -> u32 { if width <= 0.0 { 0 } else if width <= 800.0 { 800 } else if width <= 1600.0 { 1600 } else { 3200 } }

#[component]
fn Slide(channel: ChannelId, item: Item, page: usize, near: bool, here: bool, room: (f64, f64), label: String, onpages: EventHandler<(String, usize)>) -> Element {
    let mut asked = use_signal(|| false);
    use_effect(use_reactive!(|(here,)| if here { asked.set(true) }));
    let got = use_media(channel, &item.a, near && (here || asked() || item.auto));
    let pdf = match &got { Some(Ok(Loaded::Pdf(p))) => Some(p.clone()), _ => None };
    let count = pdf.as_ref().map(|p| p.ratios.len());
    let key = use_hook(|| CopyValue::new(item.key.clone()));
    use_effect(use_reactive!(|(count,)| if let Some(n) = count { onpages.call((key.peek().clone(), n)) }));
    let ratio = pdf.as_ref().and_then(|p| p.ratios.get(page)).copied().unwrap_or(1.0);
    let pic = use_page(pdf.clone(), page, if near && item.kind == Kind::Pdf { step(room.0.min(room.1 * f64::from(ratio)) * 2.0) } else { 0 });
    let text = use_resource(use_reactive!(|(here, pdf, page)| async move { match pdf { Some(p) if here => platform::pdf_text(&p, page).await, _ => None } }));
    let mut broken = use_signal(|| false);
    let (url, problem) = match (got, pic) {
        (Some(Err(e)), _) => (None, Some(e)),
        _ if broken() => (None, Some(t("media.unreadable"))),
        (Some(Ok(Loaded::Url(u))), _) | (_, Some(Ok(u))) => (Some(u), None),
        (_, Some(Err(()))) => (None, Some(t("media.unreadable"))),
        _ => (None, None),
    };
    let alt = match item.kind { Kind::Pdf => label.clone(), Kind::Video => describe(&item.a), Kind::Image => item.a.alt.clone().unwrap_or_else(|| tv("file.no_alt", &[("name", &item.a.name)])) };
    rsx! {
        section { class: "slide", aria_label: "{label}",
            if near {
                match (url, item.kind) {
                    (Some(u), Kind::Video) => rsx! { video { src: "{u}", controls: true, "playsinline": "true", aria_label: "{alt}", onerror: move |_| broken.set(true) } },
                    (Some(u), _) => rsx! { img { src: "{u}", alt: "{alt}", onerror: move |_| broken.set(true) } },
                    (None, _) => rsx! { p { role: if here { if problem.is_some() { "alert" } else { "status" } }, {problem.clone().unwrap_or_else(|| t("media.loading"))} } },
                }
            }
            if here { if let Some(Some(x)) = text() { p { class: "sr", if x.is_empty() { {t("media.no_text")} } else { "{x}" } } } }
        }
    }
}

#[component]
pub fn Viewer(channel: ChannelId, items: Vec<Item>, start: (String, u64), onclose: EventHandler<()>) -> Element {
    let id = use_id();
    let mut pages = use_signal(HashMap::<String, usize>::new);
    let mut at = use_signal(|| (start.0.clone(), 0));
    let mut full = use_signal(|| false);
    let mut room = use_signal(|| (0.0, 0.0));
    let saving = use_task();
    use_effect(use_reactive!(|(start,)| at.set((start.0, 0))));
    use_drop(move || dom::relay_viewer_closed(&id.peek()));

    let list: Vec<(usize, usize)> = items.iter().enumerate().flat_map(|(i, x)| (0..pages.read().get(&x.key).copied().unwrap_or(1)).map(move |p| (i, p))).collect();
    let index = list.iter().position(|(i, p)| (&items[*i].key, p) == (&at.read().0, &at.read().1)).unwrap_or(0);
    let total = list.len();
    // A file that turns out to have pages, new messages or another size: stay at what is shown.
    let size = room();
    use_effect(use_reactive!(|(index, total, size)| { let _ = (total, size); dom::relay_viewer_go(&id.peek(), &index.to_string()); }));
    let Some(&(file, _)) = list.get(index) else { return rsx! {} };

    let place = |n: usize| {
        let (i, p) = list[n];
        let x = &items[i];
        let of = pages.read().get(&x.key).copied().unwrap_or(1);
        if x.kind == Kind::Pdf && of > 1 { format!("{}, {}", describe(&x.a), tv("media.page", &[("n", &(p + 1)), ("total", &of)])) } else { describe(&x.a) }
    };
    let keys: Vec<(String, usize)> = list.iter().map(|(i, p)| (items[*i].key.clone(), *p)).collect();
    let mut show = move |n: usize| if let Some(k) = keys.get(n) { at.set(k.clone()) };
    let (mut before, mut after) = (show.clone(), show.clone());
    let now = items[file].a.clone();
    let tool = |what: &'static str, sign: &'static str| {
        let label = t(&format!("media.{what}"));
        rsx! { button { class: "plain", "data-do": what, aria_label: "{label}", title: "{label}", onclick: move |_| dom::relay_viewer_do(&id.peek(), what), span { aria_hidden: "true", "{sign}" } } }
    };
    rsx! {
        dialog { id: "{id}", class: "viewer", aria_label: t("media.viewer"), "data-full": if full() { "" }, onmounted: move |_| dom::relay_viewer_open(&id.peek()),
            header {
                p { role: "status", class: "grow", strong { {place(index)} } " " span { class: "quiet", {tv("media.where", &[("n", &(file + 1)), ("total", &items.len())])} } }
                div { class: "tools",
                    button { class: "plain", "data-do": "prev", aria_label: t("media.prev"), title: t("media.prev"), aria_disabled: if index == 0 { "true" }, onclick: move |_| before(index.wrapping_sub(1)), span { aria_hidden: "true", "↑" } }
                    button { class: "plain", "data-do": "next", aria_label: t("media.next"), title: t("media.next"), aria_disabled: if index + 1 == total { "true" }, onclick: move |_| after(index + 1), span { aria_hidden: "true", "↓" } }
                    span { class: "sizes",
                        if !full() { {tool("smaller", "−")} {tool("larger", "+")} {tool("side", "⇄")} }
                        button { class: "plain", "data-do": "full", aria_label: t("media.full"), title: t("media.full"), aria_pressed: "{full}", onclick: move |_| full.toggle(), span { aria_hidden: "true", "⤢" } }
                    }
                    button { class: "plain", onclick: move |_| { let a = now.clone(); saving.run(async move { platform::save(&a.name, client()?.download(channel, &a).await?).await.map(drop) }) }, {t("common.save")} }
                    button { class: "plain", "data-do": "close", onclick: move |_| onclose.call(()), {t("common.close")} }
                }
                Problem { text: (saving.error)() }
            }
            div { class: "slides", role: "region", aria_label: t("media.viewer"), tabindex: "0",
                onresize: move |e| if let Ok(s) = e.get_content_box_size() { room.set((s.width, s.height)) },
                onscroll: move |e| {
                    let h = f64::from(e.client_height());
                    if h <= 0.0 { return }
                    let n = (e.scroll_top() / h).round();
                    // Between two slides, or while the size changes, the place means nothing.
                    if (h - room.peek().1).abs() < 1.0 && (e.scroll_top() - n * h).abs() < 2.0 && n as usize != index { show(n as usize) }
                },
                for (n, (i, p)) in list.iter().copied().enumerate() {
                    Slide { key: "{items[i].key}#{p}", channel, item: items[i].clone(), page: p, near: n.abs_diff(index) <= 1, here: n == index, room: room(), label: place(n), onpages: move |(k, n)| { if pages.peek().get(&k) != Some(&n) { pages.write().insert(k, n); } } }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_harmless_types_are_shown() {
        let a = |mime: &str| Kind::of(&serde_json::from_value(serde_json::json!({ "blob": uuid::Uuid::nil(), "server": "a.org", "name": "x", "mime": mime, "size": 1 })).unwrap());
        assert_eq!(a("image/png"), Some(Kind::Image));
        assert_eq!(a("application/pdf"), Some(Kind::Pdf));
        assert_eq!((a("image/svg+xml"), a("text/html"), a("audio/ogg")), (None, None, None));
    }
    #[test]
    fn few_different_widths() {
        assert_eq!([0.0, 10.0, 801.0, 5000.0].map(step), [0, 800, 1600, 3200]);
    }
}
