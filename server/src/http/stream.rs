//! Stanzas on their way to the client: Server-Sent Events or long polling.

use std::{convert::Infallible, sync::Arc, time::Duration};

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;

use super::Authorized;
use crate::{
    app::App,
    error::{Error, Result},
    hub::{Push, Subscription},
    router::presence::{self, Guard},
    stanza::{Kind, Stanza},
    store::{accounts::Session, log},
};

const PAGE: usize = 200;
/// A client further behind is told to start afresh instead of getting everything.
const MAX_BACKLOG: u64 = 5000;
const MAX_WAIT: u64 = 60;

#[derive(Deserialize)]
pub struct Params {
    /// The last seq the client has seen.
    after: Option<u64>,
    /// Long polling: how many seconds to wait for news.
    wait: Option<u64>,
}

#[derive(Serialize)]
struct Polled {
    stanzas: Vec<Stanza>,
    /// What to pass as `after` next time.
    seq: u64,
}

pub async fn stream(
    State(app): State<Arc<App>>,
    session: Authorized,
    Query(params): Query<Params>,
    headers: HeaderMap,
) -> Result<Response> {
    app.stanzas.check(&session.0.id)?;
    let header = |name| headers.get(name).and_then(|value: &HeaderValue| value.to_str().ok());
    // A reconnecting EventSource repeats the URL, so the header is the fresher of the two.
    let after = match header(header::HeaderName::from_static("last-event-id")) {
        Some(id) if !id.is_empty() => {
            Some(id.parse().map_err(|_| Error::bad_request("malformed Last-Event-ID"))?)
        }
        _ => params.after,
    };
    if header(header::ACCEPT).is_some_and(|accept| accept.contains("application/json")) {
        return poll(app, session.0, after, params.wait.unwrap_or(0)).await;
    }

    let feed = Feed::open(app, session.0, after).await?;
    let events = async_stream::stream! {
        let mut feed = feed;
        while let Some(stanzas) = feed.next().await {
            for stanza in stanzas {
                let mut event = Event::default().event("stanza");
                if let Some(seq) = stanza.seq {
                    event = event.id(seq.to_string());
                }
                match event.json_data(&stanza) {
                    Ok(event) => yield Ok::<_, Infallible>(event),
                    Err(error) => tracing::error!(%error, "cannot serialise a stanza"),
                }
            }
        }
    };
    let keep_alive = KeepAlive::new().interval(Duration::from_secs(20));
    let mut response = Sse::new(events).keep_alive(keep_alive).into_response();
    // Tells nginx not to hold the events back.
    response.headers_mut().insert("x-accel-buffering", HeaderValue::from_static("no"));
    Ok(response)
}

async fn poll(app: Arc<App>, session: Session, after: Option<u64>, wait: u64) -> Result<Response> {
    let mut feed = Feed::open(app, session, after).await?;
    let greeted = after.is_some();
    let mut stanzas = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(wait.min(MAX_WAIT));
    // The greeting and the snapshot come at once; only real news end the waiting.
    while let Ok(next) = tokio::time::timeout_at(deadline, feed.next()).await {
        let Some(next) = next else {
            return Err(Error::unauthorized("the session is over"));
        };
        let news = next.iter().any(|stanza| stanza.seq.is_some() && !is_ready(stanza)) || feed.live;
        stanzas.extend(next);
        if news || !greeted {
            break;
        }
    }
    Ok(Json(Polled { stanzas, seq: feed.after }).into_response())
}

fn is_ready(stanza: &Stanza) -> bool {
    stanza.kind == Kind::Service
}

/// The stanzas of one account from a given position on.
struct Feed {
    app: Arc<App>,
    session: Session,
    subscription: Subscription,
    after: u64,
    greeting: Vec<Stanza>,
    /// There may be more in the log than has been read.
    behind: bool,
    /// The last batch was a push and not part of the greeting.
    live: bool,
    _guard: Guard,
}

impl Feed {
    async fn open(app: Arc<App>, session: Session, after: Option<u64>) -> Result<Self> {
        // Subscribe before reading the log, so that nothing falls in between.
        let (subscription, came) = app.hub.attach(&session.account, &session.id);
        let guard = Guard::new(app.clone(), session.account.clone(), session.id.clone());
        let who = session.account.clone();
        let tip = app.store.read(move |conn| log::tip(conn, &who)).await?;
        let resumed = after.filter(|after| *after <= tip && tip - after <= MAX_BACKLOG);

        let mut ready = Stanza::new(
            Kind::Service,
            "jmpp:service#ready",
            json!({ "resumed": resumed.is_some(), "session": session.id }),
        )
        .from(&app.config.server_address())
        .to(&session.account);
        ready.seq = resumed.or(Some(tip));
        let mut greeting = vec![ready];
        greeting.extend(presence::snapshot(&app, &session.account).await?);
        if came {
            presence::broadcast(&app, &session.account, app.hub.presence(&session.account)).await?;
        }
        Ok(Self {
            app,
            session,
            subscription,
            after: resumed.unwrap_or(tip),
            greeting,
            behind: true,
            live: false,
            _guard: guard,
        })
    }

    /// The next stanzas, or `None` once the session is over.
    async fn next(&mut self) -> Option<Vec<Stanza>> {
        self.live = false;
        if !self.greeting.is_empty() {
            return Some(std::mem::take(&mut self.greeting));
        }
        loop {
            if self.behind {
                let (who, after) = (self.session.account.clone(), self.after);
                let page =
                    self.app.store.read(move |conn| log::after(conn, &who, after, PAGE)).await;
                let Ok(page) = page else { return None };
                self.behind = page.len() == PAGE;
                if let Some(last) = page.last() {
                    self.after = last.seq.unwrap_or(self.after);
                    return Some(page);
                }
            }
            // Both branches are cancel-safe, as polling drops this future on timeout.
            tokio::select! {
                changed = self.subscription.grown.changed() => {
                    changed.ok()?;
                    self.behind = true;
                }
                push = self.subscription.push.recv() => match push {
                    Ok(Push::Stanza(stanza)) => {
                        self.live = true;
                        return Some(vec![(*stanza).clone()]);
                    }
                    Ok(Push::Close(id)) if id == self.session.id => return None,
                    Ok(Push::Close(_)) => {}
                    // Lost presence or typing is not worth a word.
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return None,
                },
            }
        }
    }
}
