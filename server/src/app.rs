//! The parts of the server, wired together.

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use tokio::sync::Semaphore;

use crate::{
    auth,
    config::Config,
    error::{Error, Result},
    federation::Federation,
    hub::Hub,
    limits::Limiter,
    router::presence,
    store::{Site, Store, Tx, accounts, files, outbox},
};

const DAY_MS: i64 = 24 * 3600 * 1000;
/// How long an upload may take to start.
pub const SLOT_TTL_MS: i64 = 3600 * 1000;

pub struct App {
    pub config: Config,
    pub store: Store,
    pub hub: Hub,
    pub federation: Federation,
    pub stanzas: Limiter,
    pub logins: Limiter,
    pub federated: Limiter,
    /// Argon2 takes 19 MiB each time, and the pool of blocking threads is large.
    hashing: Semaphore,
}

impl App {
    pub async fn new(config: Config) -> anyhow::Result<Arc<Self>> {
        let site = Site {
            domain: config.domain.clone(),
            api: config.api(),
            files: config.data_dir.join("files"),
        };
        std::fs::create_dir_all(&site.files)?;
        let store = Store::open(&config.data_dir.join("jmpp.sqlite3"), site)?;
        let limits = &config.limits;
        Ok(Arc::new(Self {
            federation: Federation::new(&config, &store).await?,
            hub: Hub::default(),
            stanzas: Limiter::new(limits.stanzas_per_second, limits.stanzas_per_second * 10.0),
            logins: Limiter::new(limits.logins_per_minute / 60.0, limits.logins_per_minute),
            federated: Limiter::new(
                limits.federated_per_second,
                limits.federated_per_second * 10.0,
            ),
            hashing: Semaphore::new(4),
            store,
            config,
        }))
    }

    /// Starts what runs in the background: pending deliveries and housekeeping.
    pub async fn start(self: &Arc<Self>) -> Result<()> {
        for domain in self.store.read(outbox::domains).await? {
            self.federation.kick(self, &domain);
        }
        let app = self.clone();
        tokio::spawn(async move {
            let mut timer = tokio::time::interval(Duration::from_secs(3600));
            loop {
                timer.tick().await;
                let idle = app.session_ttl_ms();
                let result = app
                    .write(move |tx| {
                        accounts::expire_sessions(tx, idle)?;
                        files::expire(tx, 2 * SLOT_TTL_MS)
                    })
                    .await;
                if let Err(error) = result {
                    tracing::error!(error = error.text, "housekeeping failed");
                }
            }
        });
        Ok(())
    }

    pub async fn hash_password(&self, password: String) -> Result<String> {
        self.hashing(move || auth::hash_password(&password)).await?
    }

    pub async fn verify_password(&self, password: String, hash: Option<String>) -> Result<bool> {
        self.hashing(move || auth::verify_password(&password, hash.as_deref())).await
    }

    async fn hashing<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T> {
        let _permit = self.hashing.acquire().await.map_err(Error::internal)?;
        tokio::task::spawn_blocking(work).await.map_err(Error::internal)
    }

    pub fn session_ttl_ms(&self) -> i64 {
        i64::from(self.config.limits.session_days) * DAY_MS
    }

    /// Runs a transaction and, once it is committed, tells everybody concerned.
    pub async fn write<T, F>(self: &Arc<Self>, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Tx) -> Result<T> + Send + 'static,
    {
        let (value, effects) = self.store.write(f).await?;
        for owner in &effects.grown {
            self.hub.grown(owner);
        }
        for domain in &effects.outbound {
            self.federation.kick(self, domain);
        }
        let mut remote: BTreeMap<String, Vec<_>> = BTreeMap::new();
        for (target, stanza) in effects.live {
            if self.config.is_local(&target) {
                self.hub.push(&target, stanza);
            } else {
                remote.entry(target.domain().to_owned()).or_default().push(stanza.to(&target));
            }
        }
        for (domain, stanzas) in remote {
            self.federation.send_and_forget(self, &domain, stanzas);
        }
        for (owner, contact) in effects.befriended {
            tokio::spawn(presence::greet(self.clone(), owner, contact));
        }
        for path in effects.unlinked {
            if let Err(error) = tokio::fs::remove_file(&path).await {
                tracing::warn!(path = %path.display(), %error, "cannot remove a file");
            }
        }
        Ok(value)
    }
}
