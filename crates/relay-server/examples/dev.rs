//! A throw-away server for trying things out and for browser tests:
//! `cargo run -p relay-server --example dev`. Needs PostgreSQL, see `RELAY_TEST_DATABASE_URL`.

use relay_server::testing::TestServer;

#[tokio::main]
async fn main() {
    let s = TestServer::with("relay.test", |c| {
        c.listen = std::env::var("RELAY_LISTEN").unwrap_or_else(|_| "127.0.0.1:8080".into());
        c.display_name = "Relay Test".into();
        c.sign_ups_per_hour = 1e6;
        if let Some(p) = std::env::var("RELAY_CRYPTO_PROFILE").ok().and_then(|p| p.parse().ok()) {
            c.profile = p;
        }
    }).await;
    let (token, _) = s.app.store.create_invite("dev", relay_proto::ServerRole::Admin, None, 100, 1).await.unwrap();
    println!("Relay at {}  invitation for administrators: {token}", s.url);
    if let Ok(f) = std::env::var("RELAY_INVITE_FILE") {
        std::fs::write(f, token).unwrap();
    }
    let _ = tokio::signal::ctrl_c().await;
    s.stop().await;
}
