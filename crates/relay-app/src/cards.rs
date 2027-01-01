//! The cards that people write about themselves: one card, the channel with all of them, and the form.

use crate::{face::Face, lists::{query, use_pages}, platform::{self, Saved}, settings::Settings, store::*, texts::{t, tn, tv}, ui::*};
use dioxus::prelude::*;
use relay_proto::*;
use serde_json::Value;

fn joined(parts: &[&str]) -> String { parts.iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(", ") }
fn work(c: &Card) -> String { joined(&[&c.position, &c.unit, &c.organization]) }
fn place(c: &Card) -> String { joined(&[&c.city, &c.country]) }
fn link(c: &Contact) -> String {
    match c.kind {
        ContactKind::Email => format!("mailto:{}", c.value),
        ContactKind::Phone => format!("tel:{}", c.value.chars().filter(|x| x.is_ascii_digit() || *x == '+').collect::<String>()),
        ContactKind::Web => c.value.clone(),
    }
}
fn language(code: &str) -> String { t(&format!("lang.{code}")) }
fn open_to(o: &str) -> String { t(&format!("card.open_{o}")) }

#[component]
fn Tags(list: Vec<String>) -> Element {
    rsx! { span { class: "tags", for x in list { span { key: "{x}", class: "tag", "{x}" } } } }
}

/// Everything on a card. The name and the picture are beside it.
#[component]
fn Whole(c: Card) -> Element {
    let spoken = c.languages.iter().map(|l| language(l)).collect::<Vec<_>>().join(", ");
    let open = c.open_to.iter().map(|o| open_to(o.as_str())).collect::<Vec<_>>().join(", ");
    rsx! {
        div {
            if !c.headline.is_empty() { p { strong { "{c.headline}" } } }
            if !c.about.is_empty() { p { class: "lines", "{c.about}" } }
            dl { class: "facts",
                for (k, v) in [("card.f_pronouns", c.pronouns.clone()), ("card.g_work", work(&c)), ("card.f_place", place(&c)), ("card.f_languages", spoken)] {
                    if !v.is_empty() { div { key: "{k}", dt { {t(k)} } dd { "{v}" } } }
                }
                for (k, v) in [("card.f_skills", c.skills.clone()), ("card.f_interests", c.interests.clone())] {
                    if !v.is_empty() { div { key: "{k}", dt { {t(k)} } dd { Tags { list: v } } } }
                }
                if !open.is_empty() { div { dt { {t("card.f_open_to")} } dd { "{open}" } } }
                for x in c.contacts {
                    div { key: "{x.kind.as_str()}{x.value}",
                        dt { {t(&format!("card.f_{}", x.kind.as_str()))} }
                        dd {
                            // The phone apps can only open web pages.
                            if platform::PHONE && x.kind != ContactKind::Web { "{x.value} " CopyButton { text: x.value.clone() } }
                            else { a { href: link(&x), target: if x.kind == ContactKind::Web { "_blank" }, rel: if x.kind == ContactKind::Web { "noopener noreferrer nofollow" }, "{x.value}" } }
                            if x.private { span { class: "quiet", " (" {t("card.private")} ")" } }
                        }
                    }
                }
            }
        }
    }
}

/// The card of a person, where others look at them. Nothing if there is none.
#[component]
pub fn CardOf(user: UserAddr, name: String) -> Element {
    let mut card = use_signal(|| None::<CardEntry>);
    let mut edit = use_signal(|| false);
    let mut saved = use_signal(String::new);
    let task = use_task();
    let who = use_signal(|| user.clone());
    use_effect(move || if !edit() { task.after(async move { card.set(client()?.card_of(&who.peek().clone()).await?); Ok(()) }) });
    let Some((own, on, admin)) = SNAPSHOT.read().as_ref().map(|s| (s.me.user == user, s.server.cards, s.me.role == ServerRole::Admin)) else { return rsx! {} };
    let error = (task.error)();
    if !on || (card.read().is_none() && !own && error.is_none()) { return rsx! {} }
    let save = move |_| task.run(async move {
        let Some(c) = val(card) else { return Ok(()) };
        let at = platform::save(&c.file_name(), c.to_vcard().into_bytes()).await?;
        saved.set(if let Saved::At(p) = at { tv("file.saved", &[("path", &p)]) } else { String::new() });
        Ok(())
    });
    let withdraw = move |_| ask(tv("card.withdraw_ask", &[("name", &name)]), t("card.withdraw"), move |()| task.run(async move {
        api("DELETE", &format!("/v1/cards/{}", relay_client::http::escape(&who.peek().to_string())), Value::Null).await?;
        refresh().await;
        card.set(None);
        Ok(())
    }));
    rsx! {
        Group { top: true, title: t("card.title"),
            if let Some(c) = card() { Whole { c: c.card } }
            div { class: "buttons",
                if card.read().is_some() { button { onclick: save, {t("card.vcard")} } }
                if own { button { onclick: move |_| edit.set(true), {t("set.card")} } }
                if card.read().is_some() && !own && admin { button { onclick: withdraw, {t("card.withdraw")} } }
            }
            if !saved.read().is_empty() { p { role: "status", class: "hint", "{saved}" } }
            Problem { text: error }
            if edit() { Settings { at: "card", onclose: move |()| edit.set(false) } }
        }
    }
}

/// A picture to click. The name beside it does the same and is what keyboards and screen readers find.
#[component]
pub fn FaceButton(onclick: EventHandler<()>, children: Element) -> Element {
    rsx! { button { r#type: "button", class: "face-button", tabindex: "-1", aria_hidden: "true", onmousedown: move |e| e.prevent_default(), onclick: move |_| onclick.call(()), {children} } }
}

/// `list` with the number of cards behind each name. What was chosen stays, even if its last card is gone.
fn choices(now: &str, list: &[Count], name: fn(&str) -> String) -> Vec<(String, String)> {
    let mut all = vec![(String::new(), t("card.all"))];
    all.extend(list.iter().map(|x| (x.value.clone(), format!("{} ({})", name(&x.value), x.count))));
    if !all.iter().any(|x| x.0 == now) { all.push((now.to_owned(), name(now))); }
    all
}

/// The channel "Community" shows its messages as cards that can be searched and filtered.
#[component]
pub fn Community(onperson: EventHandler<crate::people::Someone>) -> Element {
    let q = use_signal(String::new);
    let mut f = use_signal(CardFilter::default);
    let mut all = use_signal(CardFilters::default);
    let mut edit = use_signal(|| false);
    let list = use_pages::<CardEntry>(move || {
        let f = f.read();
        Some(query("/v1/cards", &[("q", q.read().trim()), ("organization", &f.organization), ("place", &f.place), ("skill", &f.skill), ("language", &f.language), ("open_to", &f.open_to)]))
    });
    // Somebody has changed, published or withdrawn a card.
    let state = use_memo(|| TIMELINE.read().as_ref().map(|t| t.messages.iter().map(|m| (m.seq, m.state, m.edited, m.body.clone())).collect::<Vec<_>>()));
    use_effect(move || {
        state.read();
        go(async move {
            list.reload().await;
            if let Ok(c) = client() && let Ok(x) = c.card_filters().await && let Ok(mut a) = all.try_write() { *a = x; }
        });
    });
    let now = f();
    let narrow = !q.read().trim().is_empty() || now != CardFilter::default();
    let (shown, total) = (list.items.read().len(), (list.total)());
    let plain = |v: &str| v.to_owned();
    let selects = {
        let a = all.read();
        [("card.f_organization", now.organization.clone(), choices(&now.organization, &a.organizations, plain)), ("card.f_place", now.place.clone(), choices(&now.place, &a.places, plain)),
            ("card.f_skill", now.skill.clone(), choices(&now.skill, &a.skills, plain)), ("card.f_language", now.language.clone(), choices(&now.language, &a.languages, language)), ("card.f_open_to", now.open_to.clone(), choices(&now.open_to, &a.open_to, open_to))]
    };
    let mut choose = move |k: &str, v: String| {
        let mut f = f.write();
        *match k { "card.f_organization" => &mut f.organization, "card.f_place" => &mut f.place, "card.f_skill" => &mut f.skill, "card.f_language" => &mut f.language, _ => &mut f.open_to } = v;
    };
    rsx! {
        div { class: "scroll community",
            div { class: "more-row", p { class: "grow quiet", {t("card.intro")} } button { onclick: move |_| edit.set(true), {t("set.card")} } }
            div { role: "search",
                Field { label: t("card.search"), kind: "search", value: q }
                div { class: "filters", role: "group", aria_label: t("card.filter"),
                    for (k, value, options) in selects { Select { key: "{k}", label: t(k), value, options, onchange: move |v| choose(k, v) } }
                }
            }
            Problem { text: (list.error)() }
            div { class: "more-row",
                p { role: "status", class: "hint", if (list.loaded)() { if total > 0 { {tn("card.found", total, &[])} } else { {t(if narrow { "card.nothing" } else { "card.nobody" })} } } }
                if narrow { button { onclick: move |_| { let mut q = q; q.set(String::new()); f.set(CardFilter::default()); }, {t("card.reset")} } }
            }
            ul { class: "cards",
                for e in list.items.read().iter().cloned() {
                    Entry { key: "{e.user}", e, onperson }
                }
            }
            if shown < total { button { onclick: move |_| list.more(), {t("card.more")} } }
            if edit() { Settings { at: "card", onclose: move |()| { edit.set(false); go(list.reload()); } } }
        }
    }
}

#[component]
fn Entry(e: CardEntry, onperson: EventHandler<crate::people::Someone>) -> Element {
    let who = crate::people::Someone { user: e.user.clone(), name: e.display_name.clone() };
    let (w, p) = (work(&e.card), place(&e.card));
    let tags: Vec<_> = e.card.skills.iter().take(6).cloned().collect();
    rsx! {
        li {
            div { class: "with-face",
                FaceButton { onclick: { let w = who.clone(); move |()| onperson.call(w.clone()) }, Face { user: e.user.to_string(), name: e.display_name.clone(), avatar: e.avatar.clone() } }
                h2 { class: "grow", button { class: "link", onclick: move |_| onperson.call(who.clone()), "{e.display_name}" } }
            }
            if !e.card.headline.is_empty() { p { "{e.card.headline}" } }
            if !w.is_empty() { p { class: "quiet small", "{w}" } }
            if !p.is_empty() { p { class: "quiet small", "{p}" } }
            if !tags.is_empty() { p { Tags { list: tags } } }
        }
    }
}

/// A line for one contact. The number tells lines apart while they are edited.
#[derive(Clone, PartialEq)]
struct Row { n: u64, fresh: bool, contact: Contact }

/// The texts of the form. Lists are written with commas.
#[derive(Clone, Copy, PartialEq)]
struct Texts { headline: Signal<String>, pronouns: Signal<String>, about: Signal<String>, position: Signal<String>, unit: Signal<String>, organization: Signal<String>, city: Signal<String>, country: Signal<String>, skills: Signal<String>, interests: Signal<String> }

fn split(s: Signal<String>) -> Vec<String> { s.peek().split([',', ';']).map(|x| x.trim().to_owned()).filter(|x| !x.is_empty()).collect() }

/// The own card, in the settings.
#[component]
pub fn MyCardForm() -> Element {
    // `None`: not known yet. Until then, nothing is shown.
    let mut mine = use_signal(|| None::<Option<MyCard>>);
    let x = Texts { headline: use_signal(String::new), pronouns: use_signal(String::new), about: use_signal(String::new), position: use_signal(String::new), unit: use_signal(String::new), organization: use_signal(String::new), city: use_signal(String::new), country: use_signal(String::new), skills: use_signal(String::new), interests: use_signal(String::new) };
    let mut spoken = use_signal(Vec::<String>::new);
    let mut tongue = use_signal(String::new);
    let mut open = use_signal(Vec::<OpenTo>::new);
    let mut rows = use_signal(Vec::<Row>::new);
    let mut saved = use_signal(|| false);
    let task = use_task();
    let (more, adder) = (use_id(), use_id());
    let mut show = move |m: Option<MyCard>| {
        let c = m.as_ref().map(|m| m.card.clone()).unwrap_or_default();
        for (mut s, v) in [(x.headline, c.headline), (x.pronouns, c.pronouns), (x.about, c.about), (x.position, c.position), (x.unit, c.unit), (x.organization, c.organization), (x.city, c.city), (x.country, c.country), (x.skills, c.skills.join(", ")), (x.interests, c.interests.join(", "))] { s.set(v); }
        spoken.set(c.languages);
        open.set(c.open_to);
        rows.set(c.contacts.into_iter().map(|contact| Row { n: number(), fresh: false, contact }).collect());
        mine.set(Some(m));
    };
    use_hook(move || task.run(async move { show(client()?.my_card().await?); Ok(()) }));
    let Some(now) = mine() else { return rsx! { Problem { text: (task.error)() } } };
    let save = move |published: bool| task.run(async move {
        saved.set(false);
        let card = Card {
            headline: val(x.headline), pronouns: val(x.pronouns), about: val(x.about), organization: val(x.organization), unit: val(x.unit), position: val(x.position), city: val(x.city), country: val(x.country),
            skills: split(x.skills), interests: split(x.interests), languages: val(spoken), open_to: val(open), contacts: rows.peek().iter().map(|r| r.contact.clone()).collect(),
        };
        show(Some(client()?.save_card(&card, published).await?));
        refresh().await;
        saved.set(true);
        Ok(())
    });
    let remove = move |_| ask(t("card.delete_ask"), t("card.delete"), move |()| task.run(async move { client()?.delete_card().await?; refresh().await; show(None); saved.set(false); Ok(()) }));
    let public = now.as_ref().is_some_and(|m| m.published);
    let busy = (task.busy)();
    let mut names: Vec<(String, String)> = CARD_LANGUAGES.iter().filter(|l| !spoken.read().iter().any(|s| s == *l)).map(|l| ((*l).to_owned(), language(l))).collect();
    names.sort_by_key(|n| n.1.to_lowercase());
    names.insert(0, (String::new(), String::new()));
    let drop_row = move |n: u64| { rows.write().retain(|r| r.n != n); saved.set(false); crate::dom::relay_focus(&adder.peek()) };
    rsx! {
        p { class: "hint", {t("card.text")} }
        Group { Line { title: t(match (&now, public) { (None, _) => "card.is_none", (_, true) => "card.is_public", _ => "card.is_draft" }), action: rsx! { if now.is_some() { button { onclick: remove, {t("card.delete")} } } } } }
        // Whatever is changed, "Saved" is no longer true.
        div { oninput: move |_| if *saved.peek() { saved.set(false) },
            Form { look: "stick", task, submit: t(if public { "common.save" } else { "card.publish" }), saved: saved(), onsubmit: move |()| save(true),
                extra: rsx! { button { r#type: "button", aria_disabled: "{busy}", onclick: move |_| save(false), {t(if public { "card.hide" } else { "card.save_draft" })} } },
                Group { title: t("card.g_about"), div {
                    Field { label: t("card.f_headline"), hint: t("card.h_headline"), value: x.headline }
                    Field { label: t("card.f_pronouns"), value: x.pronouns }
                    LongField { label: t("card.f_about"), value: x.about, max: 1000, optional: false }
                } }
                Group { title: t("card.g_work"), div {
                    for (k, value) in [("card.f_position", x.position), ("card.f_unit", x.unit), ("card.f_organization", x.organization), ("card.f_city", x.city), ("card.f_country", x.country)] { Field { key: "{k}", label: t(k), value } }
                } }
                Group { title: t("card.g_skills"),
                    div {
                        Field { label: t("card.f_skills"), hint: t("card.h_list"), value: x.skills }
                        Field { label: t("card.f_interests"), hint: t("card.h_list"), value: x.interests }
                    }
                    div {
                        div { class: "pick",
                            Select { label: t("card.f_languages"), value: tongue(), options: names, onchange: move |l| tongue.set(l) }
                            button { id: "{more}", r#type: "button", class: "with-icon", onclick: move |_| { let l = tongue.take(); if !l.is_empty() { saved.set(false); announce(language(&l)); spoken.write().push(l); } }, Icon { name: "plus" } {t("card.add_language")} }
                        }
                        if !spoken.read().is_empty() {
                            ul { class: "plain-list chosen", aria_label: t("card.f_languages"),
                                for l in spoken() { li { key: "{l}", {language(&l)} " " IconButton { icon: "close", label: tv("card.remove", &[("name", &language(&l))]), onclick: move |()| { spoken.write().retain(|x| *x != l); saved.set(false); crate::dom::relay_focus(&more.peek()) } } } }
                            }
                        }
                    }
                    div { fieldset { class: "choice",
                        legend { {t("card.f_open_to")} }
                        for o in OpenTo::ALL.iter().copied() { Check { key: "{o.as_str()}", label: open_to(o.as_str()), checked: open.read().contains(&o), onchange: move |on| { let mut v = open.write(); v.retain(|x| *x != o); if on { v.push(o) } } } }
                    } }
                }
                Group { title: t("card.g_contact"), div {
                    for (i, r) in rows().into_iter().enumerate() { ContactRow { key: "{r.n}", i, r, rows, ondrop: drop_row } }
                    if rows.read().len() < 10 { button { id: "{adder}", r#type: "button", class: "with-icon", onclick: move |_| rows.write().push(Row { n: number(), fresh: true, contact: Contact { kind: ContactKind::Email, private: false, value: String::new() } }), Icon { name: "plus" } {t("card.add_contact")} } }
                } }
            }
        }
    }
}

#[component]
fn ContactRow(i: usize, r: Row, rows: Signal<Vec<Row>>, ondrop: EventHandler<u64>) -> Element {
    let n = r.n;
    let mut rows = rows;
    let value = use_signal(|| r.contact.value.clone());
    let mut change = move |f: &dyn Fn(&mut Contact)| if let Some(r) = rows.write().iter_mut().find(|r| r.n == n) { f(&mut r.contact) };
    use_effect(move || {
        let v = value();
        if rows.peek().iter().any(|r| r.n == n && r.contact.value != v) { change(&|c| c.value.clone_from(&v)); }
    });
    let kind = |k: ContactKind| t(&format!("card.f_{}", k.as_str()));
    let named = if value.read().is_empty() { kind(r.contact.kind) } else { value() };
    rsx! {
        div { class: "contact", role: "group", aria_label: "{t(\"card.g_contact\")} {i + 1}",
            Select { label: t("card.kind"), value: r.contact.kind.as_str(), focus: r.fresh, options: ContactKind::ALL.iter().map(|k| (k.as_str().to_owned(), kind(*k))).collect::<Vec<_>>(), onchange: move |v: String| if let Ok(k) = v.parse() { change(&|c| c.kind = k) } }
            Field { label: t("card.value"), value }
            Check { label: t("card.private"), checked: r.contact.private, onchange: move |on| change(&|c| c.private = on) }
            IconButton { icon: "bin", label: tv("card.remove", &[("name", &named)]), onclick: move |()| ondrop.call(n) }
        }
    }
}
