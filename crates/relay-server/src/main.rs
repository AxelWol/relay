use relay_server::{App, router};
use relay_store::Config;
use std::{net::SocketAddr, process::ExitCode};
use tokio::net::TcpListener;
use std::io::IsTerminal;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        return healthcheck().await;
    }
    tracing_subscriber::fmt().with_ansi(std::io::stdout().is_terminal()).with_env_filter(EnvFilter::try_from_env("RELAY_LOG").unwrap_or_else(|_| "info,sqlx=warn".into())).init();
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    allow_many_connections();
    let cfg = Config::from_env()?;
    let listener = TcpListener::bind(&cfg.listen).await?;
    tracing::info!(server = cfg.server, listen = cfg.listen, profile = cfg.profile.as_str(), "Relay {} starts", env!("CARGO_PKG_VERSION"));
    let app = App::start(cfg).await?;
    let stopping = app.stopping.clone();
    axum::serve(listener, router(app).into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(async move {
            stop_signal().await;
            // Waiting clients get their answer now, so that the server can stop quickly.
            let _ = stopping.send(true);
        })
        .await?;
    Ok(())
}

/// Linux gives a program 1024 open files unless it asks for more. Every connected client needs one,
/// so without this about a thousand people would be the end.
fn allow_many_connections() {
    #[cfg(unix)]
    {
        use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
        let l = getrlimit(Resource::Nofile);
        let r = setrlimit(Resource::Nofile, Rlimit { current: l.maximum, maximum: l.maximum });
        let now = getrlimit(Resource::Nofile).current;
        if r.is_err() || now.is_some_and(|n| n < 10_000) {
            tracing::warn!(open_files = now, "the system allows only few connections at the same time; raise the limit of open files (nofile)");
        }
    }
}

async fn stop_signal() {
    let ctrl_c = async { let _ = tokio::signal::ctrl_c().await; };
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut t) => tokio::select! { _ = ctrl_c => {}, _ = t.recv() => {} },
            Err(_) => ctrl_c.await,
        }
    }
    #[cfg(not(unix))]
    ctrl_c.await;
}

/// `relay-server healthcheck`: the container image has no shell and no curl.
async fn healthcheck() -> ExitCode {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let port = std::env::var("RELAY_LISTEN").ok().and_then(|l| l.rsplit(':').next().map(str::to_owned)).unwrap_or_else(|| "8080".into());
    let check = async {
        let mut s = tokio::net::TcpStream::connect(format!("127.0.0.1:{port}")).await.ok()?;
        s.write_all(b"GET /healthz HTTP/1.0\r\nHost: localhost\r\n\r\n").await.ok()?;
        let mut b = String::new();
        s.read_to_string(&mut b).await.ok()?;
        b.split(' ').nth(1).filter(|c| *c == "200").map(|_| ())
    };
    match tokio::time::timeout(std::time::Duration::from_secs(4), check).await {
        Ok(Some(())) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}
