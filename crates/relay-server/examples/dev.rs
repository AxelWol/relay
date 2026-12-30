//! A throw-away server for trying things out and for browser tests:
//! `cargo run -p relay-server --features testing --example dev`. Needs PostgreSQL, see
//! `RELAY_TEST_DATABASE_URL`.
//!
//! `RELAY_DEV_PEOPLE=5000` fills it with accounts that nobody can sign in to. `RELAY_DEV_DIR` is a
//! folder for the invitation of an administrator (`invite`) and for e-mails (`1.txt`, `2.txt`, …).

use relay_server::testing::{Mailbox, TestServer};
use std::path::PathBuf;

#[tokio::main]
async fn main() {
    let post = Mailbox::open().await;
    let s = TestServer::with("relay.test", |c| {
        c.listen = std::env::var("RELAY_LISTEN").unwrap_or_else(|_| "127.0.0.1:8080".into());
        c.display_name = "Relay Test".into();
        c.sign_ups_per_hour = 1e6;
        c.mail = post.settings();
        if let Some(p) = std::env::var("RELAY_CRYPTO_PROFILE").ok().and_then(|p| p.parse().ok()) {
            c.profile = p;
        }
    }).await;
    if let Some(n) = std::env::var("RELAY_DEV_PEOPLE").ok().and_then(|n| n.parse().ok()) {
        s.app.store.fill(n).await;
    }
    let (token, _) = s.app.store.create_invite("dev", relay_proto::ServerRole::Admin, None, None, 100, 1).await.unwrap();
    println!("Relay at {}  invitation for administrators: {token}", s.url);
    let dir = std::env::var_os("RELAY_DEV_DIR").map(PathBuf::from);
    if let Some(d) = &dir {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("invite"), token).unwrap();
    }
    let mut seen = 0;
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => {}
        }
        let all = post.all();
        for (i, letter) in all.iter().enumerate().skip(seen) {
            match &dir {
                Some(d) => std::fs::write(d.join(format!("{}.txt", i + 1)), letter).unwrap(),
                None => println!("{letter}"),
            }
        }
        seen = all.len();
    }
    s.stop().await;
}
