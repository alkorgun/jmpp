//! The HTTP surface of the protocol.

mod federation;
mod files;
mod sessions;
mod stream;

use std::{net::SocketAddr, sync::Arc};

use axum::{
    Json, Router,
    extract::{ConnectInfo, DefaultBodyLimit, FromRequestParts, Request, State},
    http::{HeaderMap, HeaderValue, header, request::Parts},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use tower_http::{cors::CorsLayer, trace::TraceLayer};

use crate::{
    app::App,
    auth,
    error::{Error, Result, stanza_response},
    router as stanzas,
    stanza::Stanza,
    store::accounts::{self, Session},
};

pub fn router(app: Arc<App>) -> Router {
    let limit = app.config.limits.stanza_bytes;
    let api = Router::new()
        .route("/accounts", post(sessions::register))
        .route("/sessions", post(sessions::login))
        .route("/sessions/current", delete(sessions::logout))
        .route("/stanzas", post(submit))
        .route("/stream", get(stream::stream))
        .route("/files/{id}/{name}", get(files::download).put(files::upload))
        .layer(DefaultBodyLimit::max(limit))
        .route(
            "/federation",
            post(federation::receive)
                .layer(DefaultBodyLimit::max((limit + 4096) * crate::federation::BATCH)),
        );
    Router::new()
        .route("/.well-known/jmpp", get(well_known))
        .route("/healthz", get(async || "ok"))
        .nest("/jmpp/v1", api)
        .fallback(async || Error::not_found("there is nothing here"))
        // Access takes a bearer token, which browsers never add on their own. Hence web clients
        // from any origin are welcome.
        .layer(CorsLayer::permissive())
        .layer(middleware::from_fn(harden))
        .layer(TraceLayer::new_for_http())
        .with_state(app)
}

async fn harden(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    response
}

async fn well_known(State(app): State<Arc<App>>) -> Response {
    let headers = [(header::CACHE_CONTROL, "public, max-age=300")];
    (headers, Json(crate::federation::well_known(&app))).into_response()
}

async fn submit(State(app): State<Arc<App>>, session: Authorized, body: Body<Stanza>) -> Response {
    if let Err(error) = app.stanzas.check(&session.0.id) {
        return stanza_response(error.into_stanza(&body.0.id, None));
    }
    stanza_response(stanzas::submit(&app, &session.0, body.0).await)
}

/// A JSON body whose errors have the shape of the protocol.
struct Body<T>(T);

impl<T: serde::de::DeserializeOwned> axum::extract::FromRequest<Arc<App>> for Body<T> {
    type Rejection = Error;

    async fn from_request(request: Request, state: &Arc<App>) -> Result<Self> {
        let bytes = axum::body::Bytes::from_request(request, state)
            .await
            .map_err(|rejection| Error::too_large(rejection.body_text()))?;
        serde_json::from_slice(&bytes)
            .map(Self)
            .map_err(|error| Error::bad_request(format!("malformed JSON: {error}")))
    }
}

/// The session behind the bearer token.
struct Authorized(Session);

impl FromRequestParts<Arc<App>> for Authorized {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or_else(|| Error::unauthorized("a bearer token is required"))?;
        let (hash, ttl) = (auth::digest(token), app.session_ttl_ms());
        let found = app.store.read(move |conn| accounts::session(conn, &hash, ttl)).await?;
        let (session, stale) = found.ok_or_else(|| Error::unauthorized("the session is over"))?;
        if stale {
            let id = session.id.clone();
            app.write(move |tx| accounts::touch_session(tx, &id)).await?;
        }
        Ok(Self(session))
    }
}

/// The address of the client, as far as the trusted proxies tell it.
fn client_ip(app: &App, peer: SocketAddr, headers: &HeaderMap) -> String {
    let trusted = |ip| app.config.trusted_proxies.iter().any(|network| network.contains(ip));
    let mut ip = peer.ip().to_canonical();
    if trusted(ip) {
        let hops: Vec<&str> = headers
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .collect();
        // The nearest hop comes last. Whatever is before the first untrusted one may be a lie.
        for hop in hops.iter().rev() {
            let Ok(hop) = hop.trim().parse::<std::net::IpAddr>() else { break };
            ip = hop.to_canonical();
            if !trusted(ip) {
                break;
            }
        }
    }
    ip.to_string()
}

type Peer = ConnectInfo<SocketAddr>;
