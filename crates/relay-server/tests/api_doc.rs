//! `docs/api.md` promises to be complete. These tests notice when it is not any more.

use relay_proto::*;
use relay_server::testing::TestServer;
use std::collections::BTreeSet;

const DOC: &str = include_str!("../../../docs/api.md");

/// Method, address and whether it works without a session, from the last table of the document.
fn documented() -> BTreeSet<(String, String, bool)> {
    let table = DOC.split("\n## All requests\n").nth(1).expect("the section 'All requests'");
    table.lines().filter(|l| l.starts_with("| `")).map(|l| {
        let c: Vec<&str> = l.split('|').map(str::trim).collect();
        (c[1].trim_matches('`').into(), c[2].trim_matches('`').into(), c[3] == "○")
    }).collect()
}

/// Method and address of every route, from the source text: axum cannot list them.
fn routes() -> BTreeSet<(String, String)> {
    let mut all = BTreeSet::new();
    for source in [include_str!("../src/routes.rs"), include_str!("../src/admin.rs")] {
        for l in source.lines().filter_map(|l| l.trim().strip_prefix(".route(\"")) {
            let (path, handlers) = l.split_once('"').unwrap();
            if path.starts_with("/fed/") { continue; }
            let before = all.len();
            for m in ["get", "post", "put", "patch", "delete"] {
                if handlers.contains(&format!(" {m}(")) || handlers.contains(&format!(").{m}(")) { all.insert((m.to_uppercase(), path.to_owned())); }
            }
            assert!(all.len() > before, "no method found: {l}");
        }
    }
    all
}

#[test]
fn every_request_is_documented() {
    let doc: BTreeSet<_> = documented().into_iter().map(|(m, p, _)| (m, p)).collect();
    let code = routes();
    assert!(code.len() > 80, "the routes were not found");
    assert_eq!(code.difference(&doc).collect::<Vec<_>>(), Vec::<&(String, String)>::new(), "missing in docs/api.md");
    assert_eq!(doc.difference(&code).collect::<Vec<_>>(), Vec::<&(String, String)>::new(), "docs/api.md describes what does not exist");
}

#[tokio::test]
async fn the_document_says_what_needs_a_session() {
    let s = TestServer::start("a.test").await;
    let http = reqwest::Client::new();
    for (method, path, open) in documented() {
        let path = path.replace("{user}", "@anna:a.test").replace("{hash}", "00").replace("{token}", "x").replace("{label}", "x");
        let path = path.split('/').map(|p| if p.starts_with('{') { ChannelId::new().to_string() } else { p.into() }).collect::<Vec<_>>().join("/");
        let r = http.request(method.parse().unwrap(), format!("{}{path}", s.url)).send().await.unwrap();
        assert_eq!(r.status() != 401, open, "{method} {path}: {}", r.status());
    }
    s.stop().await;
}

/// `pub` names in a source text that are written to the network: fields and, as snake_case, variants.
fn names(source: &str) -> BTreeSet<String> {
    let source = source.split("#[cfg(test)]").next().unwrap();
    source.lines().filter_map(|l| l.trim().strip_prefix("pub ")?.split_once(": ").map(|(n, _)| n.to_owned()))
        .filter(|n| n.chars().all(|c| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit())).collect()
}

#[test]
fn every_field_and_value_is_documented() {
    let has = |w: &str| DOC.match_indices(w).any(|(i, _)| {
        let edge = |c: Option<char>| !c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        edge(DOC[..i].chars().next_back()) && edge(DOC[i + w.len()..].chars().next())
    });
    let mut missing: Vec<String> = [include_str!("../../relay-proto/src/api.rs"), include_str!("../../relay-proto/src/model.rs"), include_str!("../../relay-proto/src/content.rs"), include_str!("../../relay-proto/src/card.rs")]
        .into_iter().flat_map(names).filter(|n| !has(n)).collect();
    // `snake = "text"` in text_enum!, and the codes of errors and actions.
    for l in include_str!("../../relay-proto/src/model.rs").lines().filter(|l| !l.contains("#[") && !l.contains("macro") && l.contains(" = \"")) {
        missing.extend(l.split('"').skip(1).step_by(2).filter(|v| !has(v)).map(str::to_owned));
    }
    let api = include_str!("../../relay-proto/src/api.rs");
    for name in ["ErrorCode", "AccountAction"] {
        let body = api.split(&format!("pub enum {name} {{")).nth(1).unwrap().split("\n}").next().unwrap();
        for v in body.lines().map(str::trim).filter(|l| l.starts_with(|c: char| c.is_ascii_uppercase())) {
            let v: String = v.chars().take_while(char::is_ascii_alphanumeric).collect();
            let snake = v.char_indices().fold(String::new(), |s, (i, c)| if i > 0 && c.is_uppercase() { s + "_" + &c.to_lowercase().to_string() } else { s + &c.to_lowercase().to_string() });
            if !has(&snake) { missing.push(snake); }
        }
    }
    missing.sort();
    missing.dedup();
    assert_eq!(missing, Vec::<String>::new(), "not mentioned in docs/api.md");
}
