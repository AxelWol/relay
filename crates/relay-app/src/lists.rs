//! Long lists: the server searches and sends them in parts, so that they also work with many
//! thousand people.

use crate::{platform, store::{self, client, get, go}, texts::{error, t, tn, tv}, ui::*};
use dioxus::prelude::*;
use relay_proto::*;
use serde::de::DeserializeOwned;
use serde_json::json;

pub struct Pages<T: 'static> {
    pub items: Signal<Vec<T>>,
    pub total: Signal<usize>,
    pub error: Signal<Option<String>>,
    pub loaded: Signal<bool>,
    path: Memo<Option<String>>,
    /// Number of the newest question. Answers to older ones are ignored.
    turn: Signal<u64>,
}
impl<T> Clone for Pages<T> { fn clone(&self) -> Self { *self } }
impl<T> Copy for Pages<T> {}

/// The list may be gone when its answer arrives.
fn put<T: 'static>(mut s: Signal<T>, v: T) { if let Ok(mut w) = s.try_write() { *w = v } }

impl<T: DeserializeOwned + 'static> Pages<T> {
    fn next(self) -> u64 {
        let n = self.turn.try_peek().map_or(0, |n| *n + 1);
        put(self.turn, n);
        n
    }
    fn is_newest(self, n: u64) -> bool { self.turn.try_peek().is_ok_and(|t| *t == n) }
    async fn load(self, offset: usize, limit: usize) {
        let n = self.next();
        let Some(path) = self.path.try_peek().ok().and_then(|p| p.clone()) else { return };
        let r = get::<Page<T>>(&format!("{path}&offset={offset}&limit={limit}")).await;
        if !self.is_newest(n) { return }
        match r {
            Ok(p) => {
                put(self.error, None);
                let mut items = self.items;
                if let Ok(mut i) = items.try_write() {
                    i.truncate(offset);
                    i.extend(p.items);
                }
                put(self.total, usize::try_from(p.total).unwrap_or(0));
                put(self.loaded, true);
            }
            Err(e) => put(self.error, Some(error(&e))),
        }
    }
    fn shown(self) -> usize { self.items.try_peek().map_or(0, |i| i.len()) }
    pub fn more(self) { go(self.load(self.shown(), 50)); }
    pub async fn reload(self) { self.load(0, self.shown().clamp(50, 200)).await; }
}

/// `path` without a value: nothing is loaded.
pub fn use_pages<T: DeserializeOwned + 'static>(path: impl FnMut() -> Option<String> + 'static) -> Pages<T> {
    let p = Pages { items: use_signal(Vec::new), total: use_signal(|| 0), error: use_signal(|| None), loaded: use_signal(|| false), path: use_memo(path), turn: use_signal(|| 0) };
    let mut first = use_signal(|| true);
    use_effect(move || {
        let wanted = (p.path)().is_some();
        put(p.loaded, false);
        let n = p.next();
        let pause = if first.replace(false) { 0 } else { 250 };
        if !wanted {
            put(p.items, vec![]);
            put(p.total, 0);
            return;
        }
        // Ask once the person stops typing.
        go(async move {
            if pause > 0 { platform::sleep(pause).await; }
            if p.is_newest(n) { p.load(0, 50).await; }
        });
    });
    p
}
/// Leaves out what is empty.
pub fn query(path: &str, q: &[(&str, &str)]) -> String {
    let q: Vec<_> = q.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k}={}", relay_client::http::escape(v))).collect();
    format!("{path}?{}", q.join("&"))
}

/// How much of the list is visible, and a button for the next part.
#[component]
pub fn More(shown: usize, total: usize, loaded: bool, onmore: EventHandler<()>) -> Element {
    rsx! {
        div { class: "more-row",
            p { role: "status", class: "hint", if loaded { if total > 0 { {tv("list.count", &[("shown", &shown), ("total", &total)])} } else { {t("common.none")} } } }
            if shown < total { button { r#type: "button", onclick: move |_| onmore.call(()), {t("list.more")} } }
        }
    }
}

#[component]
pub fn GroupPicker(label: String, exclude: Vec<GroupId>, onpick: EventHandler<GroupInfo>) -> Element {
    let mut q = use_signal(String::new);
    let list = use_pages::<GroupInfo>(move || Some(q().trim().to_owned()).filter(|q| !q.is_empty()).map(|q| query("/v1/groups", &[("q", &q)])));
    let items: Vec<_> = if q.read().trim().is_empty() { vec![] } else { list.items.read().iter().filter(|g| !exclude.contains(&g.id)).take(8).cloned().collect() };
    rsx! {
        div {
            Field { label, value: q }
            Problem { text: (list.error)() }
            p { role: "status", class: "hint", if (list.loaded)() && items.is_empty() { {t("common.none")} } }
            ul { class: "plain-list",
                for g in items {
                    li { key: "{g.id}",
                        button { r#type: "button", class: "row", onclick: { let g = g.clone(); move |_| { q.set(String::new()); onpick.call(g.clone()) } },
                            strong { "{g.name}" } " " span { class: "quiet", {people(g.members)} }
                        }
                    }
                }
            }
        }
    }
}
pub fn people(n: i64) -> String { tn("details.group_people", usize::try_from(n).unwrap_or(0), &[]) }

pub type Chosen = Option<(GroupId, String)>;
/// At most one group: a filter, or the group for an invitation.
#[component]
pub fn GroupChoice(label: String, value: Signal<Chosen>) -> Element {
    let mut value = value;
    let now = value();
    rsx! {
        match now {
            None => rsx! { GroupPicker { label, exclude: vec![], onpick: move |g: GroupInfo| value.set(Some((g.id, g.name))) } },
            Some((_, name)) => rsx! {
                p { class: "row",
                    span { class: "grow", "{label}: " strong { "{name}" } }
                    button { r#type: "button", class: "plain", aria_label: tv("details.remove", &[("name", &name)]), onclick: move |_| value.set(None), {t("common.remove")} }
                }
            },
        }
    }
}

/// Which groups have access to a team or channel, and as what.
#[component]
pub fn GroupAccess(kind: &'static str, id: String, admin: bool, onchange: EventHandler<()>) -> Element {
    let mut links = use_signal(Vec::<GroupLink>::new);
    let task = use_task();
    let id = use_signal(|| id);
    let load = move || async move { links.set(get(&format!("/v1/{kind}/{}/groups", val(id))).await?); relay_client::Result::Ok(()) };
    use_hook(move || task.run(load()));
    let link = move |group: GroupId, role: Option<String>| task.after(async move {
        store::api("PUT", &format!("/v1/{kind}/{}/groups", val(id)), json!({ "group": group, "role": role })).await?;
        load().await?;
        onchange.call(());
        Ok(())
    });
    let let_in = move |l: GroupLink| {
        let some = l.missing.iter().take(20).map(ToString::to_string).collect::<Vec<_>>().join(", ");
        let names = if l.missing.len() > 20 { format!("{some} …") } else { some };
        ask(tv("details.group_let_in_ask", &[("names", &names)]), t("details.group_let_in"), move |()| {
            let l = l.clone();
            task.run(async move {
                if let Ok(ch) = id.peek().parse() { client()?.add_members(ch, &l.missing, l.role).await?; }
                store::refresh().await;
                load().await
            })
        });
    };
    if links.read().is_empty() && !admin { return rsx! {} }
    rsx! {
        section { class: "groups",
            h4 { {t("details.groups")} }
            p { class: "hint", {t("details.groups_text")} }
            Problem { text: (task.error)() }
            ul { class: "plain-list",
                for l in links() {
                    li { key: "{l.group}", class: "row",
                        span { class: "grow", "{l.name} " span { class: "quiet small", {people(l.members)} } }
                        if admin {
                            Select { hide_label: true, label: tv("details.group_role", &[("name", &l.name)]), value: word(l.role), options: roles(&["reader", "member", "admin"]), onchange: move |r| link(l.group, Some(r)) }
                            button { class: "plain", aria_label: tv("details.remove", &[("name", &l.name)]),
                                onclick: { let name = l.name.clone(); move |_| ask(tv("details.group_remove_ask", &[("name", &name)]), t("common.remove"), move |()| link(l.group, None)) }, {t("common.remove")} }
                        } else { {t(&format!("role.{}", word(l.role)))} }
                        if admin && !l.missing.is_empty() {
                            div { class: "warning full",
                                p { {tn("details.group_missing", l.missing.len(), &[("name", &l.name)])} }
                                button { aria_disabled: "{task.busy}", onclick: { let l = l.clone(); move |_| if !*task.busy.peek() { let_in(l.clone()) } }, {t("details.group_let_in")} }
                            }
                        }
                    }
                }
            }
            if admin { GroupPicker { label: t("details.group_add"), exclude: links.read().iter().map(|l| l.group).collect::<Vec<_>>(), onpick: move |g: GroupInfo| link(g.id, Some("member".into())) } }
            p { role: "status", class: "hint", if (task.busy)() { {t("common.working")} } }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn questions_to_the_server() {
        assert_eq!(super::query("/v1/groups", &[("q", "a&b ü"), ("role", "")]), "/v1/groups?q=a%26b%20%C3%BC");
        assert_eq!(super::query("/v1/groups", &[]), "/v1/groups?");
    }
}
