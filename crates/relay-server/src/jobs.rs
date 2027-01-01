use crate::{App, Change, Shared};
use relay_store::{NOTIFY, StoreError, sqlx::postgres::PgListener};
use std::{sync::Arc, time::Duration};

/// Starts everything that runs in the background.
pub async fn spawn(app: &Shared) -> Result<(), StoreError> {
    // Listen before serving requests, so that no change gets lost in between.
    let mut listener = PgListener::connect_with(&app.store.pool).await?;
    listener.listen(NOTIFY).await?;
    let a = app.clone();
    until_stop(app, async move {
        loop {
            match listener.try_recv().await {
                // The connection was lost and is back. What happened meanwhile is unknown.
                Ok(None) => {
                    tracing::warn!("connection for change notices was lost");
                    if let Err(e) = a.store.reload_settings().await {
                        tracing::error!(error = %e, "settings not reloaded");
                    }
                    if let Err(e) = a.plugins.reload(&a.store).await {
                        tracing::error!(error = %e, "plugins not reloaded");
                    }
                    let _ = a.changes.send(Change::All);
                }
                Ok(Some(n)) if n.payload() == "plugins" => {
                    if let Err(e) = a.plugins.reload(&a.store).await {
                        tracing::error!(error = %e, "plugins not reloaded");
                    }
                }
                Ok(Some(n)) if n.payload() == "settings" => {
                    if let Err(e) = a.store.reload_settings().await {
                        tracing::error!(error = %e, "settings not reloaded");
                    }
                    let _ = a.changes.send(Change::All);
                }
                Ok(Some(n)) => if let Some(c) = change(&a, n.payload()).await {
                    // Nobody listening is fine.
                    let _ = a.changes.send(c);
                },
                // The listener reconnects by itself on the next call.
                Err(e) => {
                    tracing::warn!(error = %e, "lost the connection for change notices");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    });
    until_stop(app, crate::federation::deliver(app.clone()));
    let a = app.clone();
    until_stop(app, async move {
        loop {
            clean(&a).await;
            tokio::time::sleep(Duration::from_secs(600)).await;
        }
    });
    let a = app.clone();
    until_stop(app, async move {
        loop {
            tokio::time::sleep(Duration::from_secs(30)).await;
            crate::mail::send_notices(&a).await;
        }
    });
    Ok(())
}

/// What a notice from the database means.
async fn change(app: &App, notice: &str) -> Option<Change> {
    if notice == "people" {
        return Some(Change::All);
    }
    if let Some(hash) = notice.strip_prefix('-') {
        return Some(Change::SignedOut(hash.to_owned()));
    }
    if notice.starts_with('@') {
        return notice.parse().ok().map(Change::Person);
    }
    let Some(id) = notice.strip_prefix('*') else { return notice.parse().ok().map(Change::News) };
    let channel = id.parse().ok()?;
    Some(app.store.local_members(channel).await.map_or(Change::All, |m| Change::Access(channel, Arc::new(m.into_iter().collect()))))
}

/// Runs a job until the server stops, so that it gives back its database connection.
fn until_stop(app: &Shared, job: impl Future<Output = ()> + Send + 'static) {
    let mut stopping = app.stopping.subscribe();
    tokio::spawn(async move {
        tokio::select! { _ = job => {}, _ = stopping.wait_for(|s| *s) => {} }
    });
}

/// Removes expired content and the files of deleted messages.
pub async fn clean(app: &Shared) {
    match app.store.promote_newcomers().await {
        Ok(0) => {}
        Ok(n) => tracing::info!(count = n, "newcomers became members"),
        Err(e) => tracing::error!(error = %e, "newcomers not promoted"),
    }
    match app.store.cleanup(app.cfg.audit_days).await {
        Ok(c) => tracing::debug!(?c, "cleanup"),
        Err(e) => tracing::error!(error = %e, "cleanup failed"),
    }
    match app.store.nameless().await {
        Ok(v) => for u in v { crate::federation::learn_name(app, &u).await },
        Err(e) => tracing::error!(error = %e, "missing names not found"),
    }
    match app.store.blob_trash().await {
        Ok(ids) => for id in ids {
            match tokio::fs::remove_file(app.blob_path(id)).await {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => tracing::error!(error = %e, %id, "file not deleted; will retry"),
                _ => if let Err(e) = app.store.trash_emptied(id).await { tracing::error!(error = %e, "cleanup failed") },
            }
        },
        Err(e) => tracing::error!(error = %e, "cleanup failed"),
    }
}
