//! Pictures next to names. Without a picture, the initials stand there.

use crate::{platform, store::*, texts::{t, tv}, ui::*};
use dioxus::prelude::*;
use relay_client::avatar::{initials, tone};
use relay_proto::{Avatar, B64, EventId, ServerInfo, SetAvatar, UserAddr};
use std::collections::{HashMap, HashSet};

/// One address per picture for as long as the app is open: people have the same one everywhere.
static LOADED: GlobalSignal<HashMap<String, String>> = Signal::global(HashMap::new);
static ASKED: GlobalSignal<HashSet<String>> = Signal::global(HashSet::new);

fn want(user: &str, a: &Avatar) {
    let key = a.to_string();
    let Ok(user) = user.parse::<UserAddr>() else { return };
    if !ASKED.write().insert(key.clone()) { return }
    let a = a.clone();
    go(async move {
        let r = async { client()?.picture(&user, &a).await }.await;
        if let Ok((mime, data)) = r { LOADED.write().insert(key, platform::media(&data, mime)); return }
        // The other server may be away.
        platform::sleep(30_000).await;
        ASKED.write().remove(&key);
    });
}

/// Decoration: the name is always written next to it.
#[component]
pub fn Face(user: String, name: String, avatar: Option<Avatar>, #[props(default)] size: &'static str) -> Element {
    let now = avatar.map(|a| (user.clone(), a));
    let wanted = use_memo(use_reactive!(|(now,)| now));
    use_effect(move || if let Some((user, a)) = &*wanted.read() { want(user, a) });
    let src = use_memo(move || wanted.read().as_ref().and_then(|(_, a)| LOADED.read().get(&a.to_string()).cloned()));
    rsx! {
        span { class: "face tone{tone(&user)} {size}", aria_hidden: "true",
            if let Some(u) = src() { img { src: "{u}", alt: "" } } else { {initials(&name)} }
        }
    }
}

/// The logo of the organisation, or that of Relay. `base` is only needed before signing in.
#[component]
pub fn Logo(server: Option<ServerInfo>, base: Option<String>, size: &'static str) -> Element {
    let hash = server.and_then(|s| s.logo);
    let wanted = use_memo(use_reactive!(|(hash, base)| hash.map(|h| (h, base))));
    use_effect(move || if let Some((hash, base)) = wanted() {
        if !ASKED.write().insert(hash.clone()) { return }
        go(async move {
            let r = match base { Some(b) => relay_client::client::logo(&b, &hash).await, None => async { client()?.logo(&hash).await }.await };
            if let Ok((mime, data)) = r { LOADED.write().insert(hash, platform::media(&data, mime)); return }
            platform::sleep(30_000).await;
            ASKED.write().remove(&hash);
        });
    });
    let src = use_memo(move || wanted().and_then(|(h, _)| LOADED.read().get(&h).cloned()));
    match src() {
        Some(u) => rsx! { img { class: "logo", src: "{u}", alt: "" } },
        None => rsx! { img { src: crate::ICON, alt: "", width: size, height: size } },
    }
}

/// Twelve new faces to choose from.
fn seeds() -> Vec<String> {
    // The end of an identifier is random.
    (0..12).map(|_| { let s = EventId::new().to_string().replace('-', ""); s[s.len() - 10..].to_owned() }).collect()
}

#[component]
pub fn FaceSettings() -> Element {
    let mut faces = use_signal(|| None::<Vec<String>>);
    let mut done = use_signal(|| false);
    let task = use_task();
    let Some(me) = SNAPSHOT.read().as_ref().map(|s| s.me.clone()) else { return rsx! {} };
    let save = move |a: SetAvatar| task.run(async move {
        done.set(false);
        client()?.set_avatar(a).await?;
        refresh().await;
        done.set(true);
        Ok(())
    });
    let photo = move |e: FormEvent| {
        let Some(f) = e.files().into_iter().next() else { return };
        task.run(async move {
            done.set(false);
            let no = || relay_client::Error::Invalid("picture", "this picture cannot be used");
            let data = f.read_bytes().await.map_err(|_| no())?;
            let small = platform::shrink(&data, "face").await.ok_or_else(no)?;
            client()?.set_avatar(SetAvatar::Image { data: B64(small) }).await?;
            refresh().await;
            done.set(true);
            Ok(())
        });
    };
    let (user, name) = (me.user.to_string(), me.display_name.clone());
    rsx! {
        div {
            strong { {t("face.title")} }
            div { class: "with-face",
                Face { user: user.clone(), name: name.clone(), avatar: me.avatar.clone(), size: "large" }
                div { class: "buttons",
                    label { class: "button", {t("face.upload")} input { class: "sr", r#type: "file", accept: "image/*", onchange: photo } }
                    button { aria_expanded: "{faces.read().is_some()}", onclick: move |_| { let v = if faces.peek().is_some() { None } else { Some(seeds()) }; faces.set(v) }, {t("face.draw")} }
                    if me.avatar.is_some() { button { onclick: move |_| save(SetAvatar::None), {t("face.remove")} } }
                }
            }
            if let Some(list) = faces() {
                ul { class: "faces",
                    for (i, s) in list.into_iter().enumerate() {
                        li { key: "{s}",
                            button { aria_label: tv("face.pick", &[("n", &(i + 1))]), aria_pressed: "{me.avatar == Some(Avatar::Drawn(s.clone()))}",
                                onclick: { let s = s.clone(); move |_| save(SetAvatar::Drawn { seed: s.clone() }) },
                                Face { user: user.clone(), name: name.clone(), avatar: Some(Avatar::Drawn(s.clone())) }
                            }
                        }
                    }
                }
                button { class: "link", onclick: move |_| faces.set(Some(seeds())), {t("face.more")} }
            }
            p { role: "status", class: "done", if done() { {t("face.saved")} } }
            p { class: "hint", {t("face.text")} }
            Problem { text: (task.error)() }
        }
    }
}
