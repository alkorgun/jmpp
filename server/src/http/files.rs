//! Upload and download of files.

use std::{path::Path as FsPath, sync::Arc};

use axum::{
    Json,
    body::Body,
    extract::{Path, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tower_http::services::ServeFile;

use crate::{
    app::{App, SLOT_TTL_MS},
    auth,
    error::{Error, Result},
    router::bin::{self, AVATAR_TYPES},
    stanza::now_ms,
    store::files::{self, File},
};

/// What browsers may show in place; everything else is offered for download.
const INLINE: &[&str] = &["audio/mpeg", "audio/ogg", "video/mp4", "video/webm"];

async fn find(app: &App, id: &str) -> Result<(File, Vec<u8>, i64)> {
    let missing = || Error::not_found("there is no such file");
    if !files::is_id(id) {
        return Err(missing());
    }
    let id = id.to_owned();
    app.store.read(move |conn| files::get(conn, &id)).await?.ok_or_else(missing)
}

/// Whoever knows the URL may read: it holds 256 random bits and travels in messages only.
pub async fn download(
    State(app): State<Arc<App>>,
    Path((id, _name)): Path<(String, String)>,
    request: Request,
) -> Result<Response> {
    let (file, _, _) = find(&app, &id).await?;
    if file.hash.is_none() {
        return Err(Error::not_found("there is no such file"));
    }
    let path = files::path(&app.config.data_dir.join("files"), &id);
    let mut response =
        ServeFile::new(path).try_call(request).await.map_err(Error::internal)?.map(Body::new);
    let inline = AVATAR_TYPES.contains(&file.mime.as_str()) || INLINE.contains(&file.mime.as_str());
    let headers = response.headers_mut();
    let mime = HeaderValue::from_str(&file.mime).map_err(Error::internal)?;
    headers.insert(header::CONTENT_TYPE, mime);
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static(if inline { "inline" } else { "attachment" }),
    );
    // Even if a browser is talked into rendering it, nothing in it runs.
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=31536000, immutable"),
    );
    Ok(response)
}

pub async fn upload(
    State(app): State<Arc<App>>,
    Path((id, _name)): Path<(String, String)>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response> {
    let (file, token, created) = find(&app, &id).await?;
    let given = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    if given.map(auth::digest) != Some(token) {
        return Err(Error::unauthorized("the upload token is wrong"));
    }
    if file.hash.is_some() {
        return Err(Error::conflict("the file has been uploaded already"));
    }
    if now_ms() - created > SLOT_TTL_MS {
        return Err(Error::gone("the upload slot has expired"));
    }

    let path = files::path(&app.config.data_dir.join("files"), &id);
    let partial = path.with_extension(format!("{}.part", crate::stanza::new_id()));
    if let Some(directory) = path.parent() {
        tokio::fs::create_dir_all(directory).await?;
    }
    let result = receive(body, &partial, file.size).await;
    let hash = match result {
        Ok(hash) => hash,
        Err(error) => {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(error);
        }
    };
    tokio::fs::rename(&partial, &path).await?;
    let (slot, digest) = (id.clone(), hash.clone());
    if !app.write(move |tx| files::complete(tx, &slot, &digest)).await? {
        return Err(Error::conflict("the file has been uploaded already"));
    }
    let answer = json!({
        "url": bin::url(&app, &file.id, &file.name),
        "name": file.name,
        "mime": file.mime,
        "size": file.size,
        "hash": hash,
    });
    Ok((StatusCode::CREATED, Json(answer)).into_response())
}

/// Writes exactly `size` bytes and returns their SHA-256.
async fn receive(body: Body, path: &FsPath, size: u64) -> Result<String> {
    let mut output = tokio::fs::File::create(path).await?;
    let mut hash = Sha256::new();
    let mut received = 0;
    let mut chunks = body.into_data_stream();
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk.map_err(|_| Error::bad_request("the upload was interrupted"))?;
        received += chunk.len() as u64;
        if received > size {
            break;
        }
        hash.update(&chunk);
        output.write_all(&chunk).await?;
    }
    if received != size {
        return Err(Error::bad_request(format!("expected exactly {size} bytes")));
    }
    output.sync_all().await?;
    let hex: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("sha-256:{hex}"))
}
