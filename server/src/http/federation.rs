//! The entrance for other servers.

use std::sync::Arc;

use axum::{
    Json,
    body::Bytes,
    extract::{OriginalUri, State},
    http::HeaderMap,
};

use super::{Peer, client_ip};
use crate::{
    app::App,
    error::{Error, Result},
    federation::{BATCH, Batch},
    router,
};

pub async fn receive(
    State(app): State<Arc<App>>,
    peer: Peer,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Batch>> {
    // Checking a signature may take a request to the alleged origin, so strangers are limited, too.
    app.federated.check(&client_ip(&app, peer.0, &headers))?;
    let origin = app.federation.authenticate(&headers, uri.path(), &body).await?;
    let batch: Batch = serde_json::from_slice(&body)
        .map_err(|error| Error::bad_request(format!("malformed JSON: {error}")))?;
    if batch.stanzas.len() > BATCH {
        return Err(Error::too_large(format!("at most {BATCH} stanzas fit in one request")));
    }
    app.federated.check_many(&origin, batch.stanzas.len())?;
    // One after another: the order within a batch is the order of delivery.
    let mut answers = Vec::with_capacity(batch.stanzas.len());
    for stanza in batch.stanzas {
        answers.push(router::inbound(&app, &origin, stanza).await);
    }
    Ok(Json(Batch { stanzas: answers }))
}
