//! Files on disk. In encrypted channels they arrive encrypted; the server cannot open them.

use crate::{App, Shared, auth::Auth, error::{Answer, fail, internal}};
use axum::{Json, body::Body, extract::{Path, Query, State}, http::{HeaderMap, HeaderValue, StatusCode, header}, response::{IntoResponse, Response}};
use futures_util::StreamExt;
use relay_federation::{AskAvatar, AskBlob};
use relay_proto::{policy::{Action, allowed}, *};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::io::ReaderStream;

#[derive(Serialize, Deserialize)]
pub struct Uploaded {
    pub blob: BlobId,
}

impl App {
    pub fn blob_path(&self, id: BlobId) -> PathBuf {
        relay_store::backup::blob_path(&self.cfg.data_dir, id)
    }
}

pub async fn upload(State(app): State<Shared>, auth: Auth, Path(channel): Path<ChannelId>, headers: HeaderMap, body: Body) -> Answer<Json<Uploaded>> {
    let a = auth.actor();
    let ch = app.store.access(channel, &a).await?;
    if !allowed(&ch, a.role, ch.role_of(&a.addr), Action::Post) {
        return Err(fail(ErrorCode::Forbidden, "you cannot post in this channel"));
    }
    let size: u64 = headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse().ok()).ok_or_else(|| fail(ErrorCode::BadRequest, "the size of the file is missing"))?;
    if size > app.max_upload() {
        return Err(fail(ErrorCode::TooLarge, format!("files can have at most {} MB", app.max_upload() / 1024 / 1024)));
    }
    if !app.limits.allow(format!("upload {}", a.addr), 60.0, 60.0) {
        return Err(fail(ErrorCode::RateLimited, "too many uploads; please wait a moment"));
    }
    let id = BlobId::new();
    let path = app.blob_path(id);
    // Row first: if the server stops now, the cleanup finds the unfinished file.
    app.store.add_blob(id, channel, &a.addr, size as i64).await?;
    let write = async {
        tokio::fs::create_dir_all(path.parent().unwrap_or(&app.cfg.data_dir)).await?;
        let mut f = tokio::fs::OpenOptions::new().write(true).create_new(true).open(&path).await?;
        let mut n = 0u64;
        let mut s = body.into_data_stream();
        while let Some(chunk) = s.next().await {
            let chunk = chunk.map_err(std::io::Error::other)?;
            n += chunk.len() as u64;
            if n > size {
                break;
            }
            f.write_all(&chunk).await?;
        }
        f.sync_all().await?;
        if n == size { Ok(()) } else { Err(std::io::Error::other("unexpected size")) }
    };
    if let Err(e) = write.await {
        tracing::info!(error = %e, "upload not completed");
        let _ = tokio::fs::remove_file(&path).await;
        app.store.drop_blob(id).await?;
        return Err(fail(ErrorCode::BadRequest, "the upload was interrupted"));
    }
    Ok(Json(Uploaded { blob: id }))
}

/// A profile picture. The address contains its fingerprint, so apps can keep it for good.
pub async fn avatar(State(app): State<Shared>, _: Auth, Path((user, hash)): Path<(UserAddr, String)>) -> Answer<Response> {
    let gone = || fail(ErrorCode::NotFound, "not found");
    let data = match app.store.avatar(&user, &hash).await? {
        Some(d) => d,
        None if app.store.local(&user).is_none() && app.store.avatar_in_use(&user, &hash).await? => {
            let peer = app.store.peer(user.server()).await?;
            let d = app.fed.avatar(&peer, &AskAvatar { user: user.clone(), hash: hash.clone() }).await?;
            app.store.keep_avatar(&user, &hash, &d).await?;
            d
        }
        None => return Err(gone()),
    };
    let mut h = file_headers();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(relay_store::avatars::image_type(&data).ok_or_else(gone)?));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=31536000, immutable"));
    Ok((h, data).into_response())
}

/// The logo of the organisation. It stands on the page where people sign in, so everybody gets it.
pub async fn logo(State(app): State<Shared>, Path(hash): Path<String>) -> Answer<Response> {
    let gone = || fail(ErrorCode::NotFound, "not found");
    let l = app.store.logo().filter(|l| l.hash == hash).ok_or_else(gone)?;
    let mut h = file_headers();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(relay_store::avatars::image_type(&l.data.0).ok_or_else(gone)?));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable"));
    Ok((h, l.data.0.clone()).into_response())
}

#[derive(Deserialize)]
pub struct Where {
    channel: ChannelId,
    server: Option<String>,
}

pub async fn download(State(app): State<Shared>, auth: Auth, Path(id): Path<BlobId>, Query(w): Query<Where>, headers: HeaderMap) -> Answer<Response> {
    let a = auth.actor();
    app.store.access(w.channel, &a).await?;
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok()).map(str::to_owned);
    match w.server.filter(|s| *s != app.cfg.server) {
        None => {
            let b = app.store.blob(id).await?;
            if b.channel != w.channel {
                return Err(fail(ErrorCode::NotFound, "not found"));
            }
            serve(&app, id, range.as_deref()).await
        }
        Some(s) => {
            // Only servers that take part in the channel; otherwise this would be an open proxy.
            if !app.store.server_in_channel(w.channel, &s).await? {
                return Err(fail(ErrorCode::NotFound, "not found"));
            }
            let peer = app.store.peer(&s).await?;
            let r = app.fed.blob(&peer, &AskBlob { blob: id, range }).await?;
            let status = if r.status().as_u16() == 206 { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK };
            let mut h = file_headers();
            for k in [header::CONTENT_LENGTH, header::CONTENT_RANGE] {
                if let Some(v) = r.headers().get(&k) {
                    h.insert(k, v.clone());
                }
            }
            Ok((status, h, Body::from_stream(r.bytes_stream())).into_response())
        }
    }
}

/// Uploaded files never run as part of the site, whatever they contain.
fn file_headers() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(header::CONTENT_TYPE, "application/octet-stream".parse().expect("valid"));
    h.insert(header::CONTENT_DISPOSITION, "attachment".parse().expect("valid"));
    h.insert(header::ACCEPT_RANGES, "bytes".parse().expect("valid"));
    h
}

fn parse_range(s: &str, size: u64) -> Option<(u64, u64)> {
    let (a, b) = s.strip_prefix("bytes=")?.split_once('-')?;
    let (start, end) = match (a.parse::<u64>().ok(), b.parse::<u64>().ok()) {
        (Some(a), Some(b)) => (a, b.min(size.checked_sub(1)?)),
        (Some(a), None) if b.is_empty() => (a, size.checked_sub(1)?),
        (None, Some(n)) if a.is_empty() && n > 0 => (size.saturating_sub(n), size.checked_sub(1)?),
        _ => return None,
    };
    (start <= end && start < size).then_some((start, end))
}

pub async fn serve(app: &App, id: BlobId, range: Option<&str>) -> Answer<Response> {
    let mut f = tokio::fs::File::open(app.blob_path(id)).await.map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => fail(ErrorCode::NotFound, "not found"),
        _ => internal(e),
    })?;
    let size = f.metadata().await.map_err(internal)?.len();
    let mut h = file_headers();
    let (status, start, len) = match range {
        None => (StatusCode::OK, 0, size),
        Some(r) => match parse_range(r, size) {
            Some((a, b)) => {
                h.insert(header::CONTENT_RANGE, format!("bytes {a}-{b}/{size}").parse().map_err(internal)?);
                (StatusCode::PARTIAL_CONTENT, a, b - a + 1)
            }
            None => return Ok((StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{size}"))]).into_response()),
        },
    };
    f.seek(std::io::SeekFrom::Start(start)).await.map_err(internal)?;
    h.insert(header::CONTENT_LENGTH, len.into());
    Ok((status, h, Body::from_stream(ReaderStream::with_capacity(f.take(len), 64 * 1024))).into_response())
}

#[cfg(test)]
mod tests {
    use super::parse_range;
    #[test]
    fn ranges() {
        for (s, want) in [("bytes=0-9", Some((0, 9))), ("bytes=90-", Some((90, 99))), ("bytes=-10", Some((90, 99))), ("bytes=50-500", Some((50, 99))), ("bytes=100-", None), ("bytes=9-3", None), ("bytes=-0", None), ("x", None), ("bytes=a-b", None)] {
            assert_eq!(parse_range(s, 100), want, "{s}");
        }
        assert_eq!(parse_range("bytes=0-", 0), None);
    }
}
