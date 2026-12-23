//! Talking to other servers: discovery, signed requests and the delivery queue.

pub mod resolver;
pub mod signature;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use axum::http::HeaderMap;
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use ed25519_dalek::{SigningKey, VerifyingKey};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::{
    app::App,
    auth,
    config::{Config, Federation as Settings},
    error::{Error, Result},
    router,
    stanza::{Stanza, now_ms},
    store::{self, Store, outbox},
};

pub const PATH: &str = "/jmpp/v1/federation";
/// Stanzas in one request.
pub const BATCH: usize = 50;
const KEY_ID: &str = "ed25519-1";
const DISCOVERY_TTL: Duration = Duration::from_secs(3600);
const DISCOVERY_RETRY: Duration = Duration::from_secs(30);
const MAX_RESPONSE: usize = 8 * 1024 * 1024;
const MAX_BACKOFF: Duration = Duration::from_secs(1800);

/// The document at `/.well-known/jmpp`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WellKnown {
    pub domain: String,
    /// Base URL of the API, `/jmpp/v1` included.
    pub api: String,
    #[serde(default)]
    pub versions: Vec<String>,
    #[serde(default)]
    pub keys: Vec<PublicKey>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PublicKey {
    pub id: String,
    pub alg: String,
    pub key: String,
}

#[derive(Serialize, Deserialize)]
pub struct Batch {
    pub stanzas: Vec<Stanza>,
}

struct Discovered {
    at: Instant,
    result: Result<Arc<WellKnown>>,
}

pub struct Federation {
    domain: String,
    settings: Settings,
    key: SigningKey,
    /// For the open internet: public addresses only.
    guarded: reqwest::Client,
    /// For the peers named in the configuration.
    direct: reqwest::Client,
    discovered: Mutex<HashMap<String, Discovered>>,
    nonces: Mutex<HashMap<String, Instant>>,
    queues: Mutex<HashMap<String, Arc<Notify>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Federation {
    pub async fn new(config: &Config, store: &Store) -> anyhow::Result<Self> {
        let (key, _) = store
            .write(|tx| {
                if let Some(key) = store::meta(tx, "signing_key")? {
                    return <[u8; 32]>::try_from(key)
                        .map_err(|_| Error::internal("broken signing key"));
                }
                let key = auth::random::<32>();
                store::set_meta(tx, "signing_key", &key)?;
                Ok(key)
            })
            .await
            .map_err(|e| anyhow::anyhow!(e.text))?;
        let client = || {
            reqwest::Client::builder()
                .user_agent(concat!("jmppd/", env!("CARGO_PKG_VERSION")))
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(30))
        };
        Ok(Self {
            domain: config.domain.clone(),
            settings: config.federation.clone(),
            key: SigningKey::from_bytes(&key),
            guarded: client().https_only(true).dns_resolver(resolver::PublicOnly).build()?,
            direct: client().build()?,
            discovered: Mutex::default(),
            nonces: Mutex::default(),
            queues: Mutex::default(),
        })
    }

    pub fn public_keys(&self) -> Vec<PublicKey> {
        vec![PublicKey {
            id: KEY_ID.into(),
            alg: "ed25519".into(),
            key: BASE64.encode(self.key.verifying_key().as_bytes()),
        }]
    }

    /// Whether this server is willing to talk to the domain at all.
    pub fn check(&self, domain: &str) -> Result<()> {
        let listed = |list: &[String]| list.iter().any(|entry| entry.eq_ignore_ascii_case(domain));
        if !self.settings.enabled {
            return Err(Error::forbidden("this server does not federate"));
        }
        if listed(&self.settings.deny)
            || (!self.settings.allow.is_empty() && !listed(&self.settings.allow))
        {
            return Err(Error::forbidden(format!("this server does not talk to {domain}")));
        }
        Ok(())
    }

    fn client(&self, domain: &str) -> &reqwest::Client {
        if self.settings.peers.contains_key(domain) { &self.direct } else { &self.guarded }
    }

    /// Finds out where the API of a domain is and which keys it signs with.
    async fn discover(&self, domain: &str, fresh: bool) -> Result<Arc<WellKnown>> {
        self.check(domain)?;
        if let Some(known) = lock(&self.discovered).get(domain) {
            let ttl = if known.result.is_ok() && !fresh { DISCOVERY_TTL } else { DISCOVERY_RETRY };
            if known.at.elapsed() < ttl {
                return known.result.clone();
            }
        }
        let result = self.fetch_well_known(domain).await.map(Arc::new);
        let mut discovered = lock(&self.discovered);
        if discovered.len() > 10_000 {
            discovered.retain(|_, known| known.at.elapsed() < DISCOVERY_RETRY);
        }
        discovered
            .insert(domain.to_owned(), Discovered { at: Instant::now(), result: result.clone() });
        result
    }

    async fn fetch_well_known(&self, domain: &str) -> Result<WellKnown> {
        let fixed = self.settings.peers.get(domain).map(|url| url.trim_end_matches('/').to_owned());
        let base = fixed.clone().unwrap_or_else(|| format!("https://{domain}"));
        let request = self.client(domain).get(format!("{base}/.well-known/jmpp"));
        let (status, body) = fetch(request, 64 * 1024).await?;
        let unusable = |what: &str| Error::remote_unavailable(format!("{domain}: {what}"));
        if status != 200 {
            return Err(unusable("there is no JMPP server"));
        }
        let mut known: WellKnown =
            serde_json::from_slice(&body).map_err(|_| unusable("malformed discovery document"))?;
        if known.domain != domain {
            return Err(unusable("the discovery document is about another domain"));
        }
        if let Some(base) = fixed {
            known.api = format!("{base}/jmpp/v1");
        }
        let api = url::Url::parse(&known.api).map_err(|_| unusable("malformed API address"))?;
        // Literal IP addresses would bypass the resolver.
        if !self.settings.peers.contains_key(domain)
            && !matches!(api.host(), Some(url::Host::Domain(_)))
        {
            return Err(unusable("the API address must have a host name"));
        }
        Ok(known)
    }

    /// Sends stanzas and returns the answers in the same order.
    pub async fn send(&self, domain: &str, stanzas: Vec<Stanza>) -> Result<Vec<Stanza>> {
        let known = self.discover(domain, false).await?;
        let count = stanzas.len();
        let body = serde_json::to_vec(&Batch { stanzas })?;
        let url = format!("{}/federation", known.api);
        let path = url::Url::parse(&url).map_err(Error::internal)?.path().to_owned();
        let headers =
            signature::sign(&self.key, KEY_ID, &path, &self.domain, domain, &body, now_ms() / 1000);
        let mut request =
            self.client(domain).post(url).header("content-type", "application/json").body(body);
        for (name, value) in headers {
            request = request.header(name, value);
        }
        let (status, body) = fetch(request, MAX_RESPONSE).await?;
        if status != 200 {
            // The server refused the request as a whole; its reason is worth a log line only.
            let told = serde_json::from_slice::<Stanza>(&body).ok();
            let text = told.map(|stanza| Error::from_stanza(&stanza).text).unwrap_or_default();
            tracing::warn!(domain, status, text, "federated request refused");
            return Err(Error::remote_unavailable(format!("{domain} refused the request")));
        }
        let answers: Batch = serde_json::from_slice(&body)
            .map_err(|_| Error::remote_unavailable(format!("{domain} sent a malformed answer")))?;
        if answers.stanzas.len() != count {
            return Err(Error::remote_unavailable(format!("{domain} sent a malformed answer")));
        }
        Ok(answers.stanzas)
    }

    /// Asks a remote address and waits for the answer.
    pub async fn ask(&self, stanza: Stanza) -> Result<Stanza> {
        let domain = stanza.target.as_ref().map(|t| t.domain().to_owned()).unwrap_or_default();
        let answer = self.send(&domain, vec![stanza]).await?.pop();
        let answer = answer.ok_or_else(|| Error::remote_unavailable("no answer"))?;
        if answer.is_error() { Err(Error::from_stanza(&answer)) } else { Ok(answer) }
    }

    /// Checks who has signed an incoming request and returns the domain.
    pub async fn authenticate(
        &self,
        headers: &HeaderMap,
        path: &str,
        body: &[u8],
    ) -> Result<String> {
        let claim = signature::Claim::read(headers, path, &self.domain, body, now_ms() / 1000)?;
        let origin = crate::address::Address::server(&claim.origin)?;
        if origin.as_str() != claim.origin || claim.origin == self.domain {
            return Err(Error::unauthorized("invalid origin"));
        }
        let mut key = find_key(&*self.discover(&claim.origin, false).await?, &claim.key_id);
        if key.is_none() {
            // The key may have been rotated.
            key = find_key(&*self.discover(&claim.origin, true).await?, &claim.key_id);
        }
        claim.verify(&key.ok_or_else(|| Error::unauthorized("unknown key"))?)?;

        let window = Duration::from_secs(2 * signature::MAX_SKEW as u64);
        let mut nonces = lock(&self.nonces);
        nonces.retain(|_, at| at.elapsed() < window);
        let nonce = format!("{} {}", claim.origin, claim.nonce);
        if nonces.insert(nonce, Instant::now()).is_some() {
            return Err(Error::unauthorized("the request has been seen before"));
        }
        Ok(claim.origin)
    }

    /// Makes sure that somebody delivers the outbox of the domain.
    pub fn kick(&self, app: &Arc<App>, domain: &str) {
        let mut queues = lock(&self.queues);
        if let Some(queue) = queues.get(domain) {
            queue.notify_one();
            return;
        }
        let notify = Arc::new(Notify::new());
        queues.insert(domain.to_owned(), notify.clone());
        tokio::spawn(deliver(app.clone(), domain.to_owned(), notify));
    }

    /// Sends stanzas that are worth nothing later. Failures are ignored.
    pub fn send_and_forget(&self, app: &Arc<App>, domain: &str, stanzas: Vec<Stanza>) {
        if self.check(domain).is_err() {
            return;
        }
        let (app, domain) = (app.clone(), domain.to_owned());
        tokio::spawn(async move {
            for batch in stanzas.chunks(BATCH) {
                if let Err(error) = app.federation.send(&domain, batch.to_vec()).await {
                    tracing::debug!(domain, error = error.text, "ephemeral stanzas are lost");
                    return;
                }
            }
        });
    }
}

fn find_key(known: &WellKnown, id: &str) -> Option<VerifyingKey> {
    let key = known.keys.iter().find(|key| key.id == id && key.alg == "ed25519")?;
    let bytes: [u8; 32] = BASE64.decode(&key.key).ok()?.try_into().ok()?;
    VerifyingKey::from_bytes(&bytes).ok()
}

async fn fetch(request: reqwest::RequestBuilder, limit: usize) -> Result<(u16, Vec<u8>)> {
    let failed = |error: reqwest::Error| {
        tracing::debug!(%error, "request to a remote server failed");
        if error.is_timeout() {
            Error::remote_timeout("the remote server did not answer in time")
        } else {
            Error::remote_unavailable("the remote server cannot be reached")
        }
    };
    let response = request.send().await.map_err(failed)?;
    let status = response.status().as_u16();
    let mut body = Vec::new();
    let mut chunks = response.bytes_stream();
    while let Some(chunk) = chunks.next().await {
        body.extend_from_slice(&chunk.map_err(failed)?);
        if body.len() > limit {
            return Err(Error::remote_unavailable("the remote server sent too much"));
        }
    }
    Ok((status, body))
}

/// Delivers the outbox of one domain, in order, for as long as the process lives.
async fn deliver(app: Arc<App>, domain: String, notify: Arc<Notify>) {
    let mut failures = 0u32;
    loop {
        match deliver_batch(&app, &domain).await {
            Ok(true) => failures = 0,
            Ok(false) => {
                failures = 0;
                notify.notified().await;
            }
            Err(error) => {
                failures += 1;
                let delay = Duration::from_secs(2 << failures.min(10)).min(MAX_BACKOFF);
                tracing::info!(domain, error = error.text, ?delay, "delivery postponed");
                tokio::time::sleep(delay).await;
            }
        }
    }
}

/// Returns whether there may be more.
async fn deliver_batch(app: &Arc<App>, domain: &str) -> Result<bool> {
    let name = domain.to_owned();
    let pending = app.store.read(move |conn| outbox::pending(conn, &name, BATCH)).await?;
    if pending.is_empty() {
        return Ok(false);
    }
    let deadline = now_ms() - i64::from(app.config.federation.give_up_hours) * 3_600_000;
    let stanzas: Vec<_> = pending.iter().map(|item| item.stanza.clone()).collect();
    let refused = app.federation.check(domain).err();
    let outcome = match &refused {
        Some(error) => Err(error.clone()),
        None => app.federation.send(domain, stanzas).await,
    };

    // For every stanza: delivered, or failed for good, or to be tried again.
    let mut verdicts = Vec::new();
    for (index, item) in pending.into_iter().enumerate() {
        let error = match &outcome {
            Ok(answers) if answers[index].is_error() => Some(Error::from_stanza(&answers[index])),
            Ok(_) => None,
            Err(error) => Some(error.clone()),
        };
        match error {
            Some(error) if error.is_transient() && item.created > deadline => {}
            error => verdicts.push((item.id, item.stanza, error)),
        }
    }
    let progress = !verdicts.is_empty();
    app.write(move |tx| {
        for (id, stanza, error) in verdicts {
            outbox::delete(tx, id)?;
            if let Some(error) = error {
                router::undeliverable(tx, &stanza, &error)?;
            }
        }
        Ok(())
    })
    .await?;
    match outcome {
        Err(error) if refused.is_none() => Err(error),
        _ if !progress => Err(Error::remote_unavailable("the remote server is having trouble")),
        _ => Ok(true),
    }
}

/// The discovery document of this server.
pub fn well_known(app: &App) -> Value {
    json!({
        "domain": app.config.domain,
        "api": app.config.api(),
        "versions": ["1"],
        "server": { "name": "jmppd", "version": env!("CARGO_PKG_VERSION") },
        "registration": app.config.registration == crate::config::Registration::Open,
        "limits": {
            "stanza": app.config.limits.stanza_bytes,
            "file": app.config.limits.file_bytes,
        },
        "keys": app.federation.public_keys(),
    })
}
