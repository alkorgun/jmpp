//! SQLite storage. One writer, several readers, WAL in between.

pub mod accounts;
pub mod contacts;
pub mod files;
pub mod log;
pub mod outbox;
pub mod rooms;

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::{address::Address, error::Error, error::Result, stanza::Stanza};

const SCHEMA_VERSION: i64 = 1;
const IDLE_READERS: usize = 8;

#[derive(Clone)]
pub struct Store {
    inner: Arc<Inner>,
}

struct Inner {
    path: PathBuf,
    site: Site,
    writer: Mutex<Connection>,
    readers: Mutex<Vec<Connection>>,
}

/// What transactions need to know about the server they run in.
#[derive(Clone, Debug)]
pub struct Site {
    pub domain: String,
    /// Base URL of the API.
    pub api: String,
    pub files: PathBuf,
}

/// A write transaction plus what has to happen once it is committed.
pub struct Tx<'a> {
    conn: Transaction<'a>,
    pub site: &'a Site,
    pub effects: Effects,
}

impl Tx<'_> {
    pub fn is_local(&self, address: &Address) -> bool {
        address.domain() == self.site.domain
    }
}

#[derive(Default)]
pub struct Effects {
    /// Logs that have grown.
    pub grown: BTreeSet<Address>,
    /// Domains with new stanzas in the outbox.
    pub outbound: BTreeSet<String>,
    /// Stanzas to push to whoever is online and to forget otherwise.
    pub live: Vec<(Address, Stanza)>,
    /// Pairs of a local account and somebody who has just become its contact.
    pub befriended: Vec<(Address, Address)>,
    /// Files that nothing refers to any more.
    pub unlinked: Vec<PathBuf>,
}

impl std::ops::Deref for Tx<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        &self.conn
    }
}

fn open(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(10))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    // An acknowledgement is a promise, so commits have to survive a power failure.
    conn.pragma_update(None, "synchronous", "FULL")?;
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.set_prepared_statement_cache_capacity(128);
    Ok(conn)
}

impl Store {
    pub fn open(path: &Path, site: Site) -> anyhow::Result<Self> {
        let mut conn = open(path)?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        match version {
            0 => {
                let tx = conn.transaction()?;
                tx.execute_batch(include_str!("schema.sql"))?;
                tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
                tx.commit()?;
            }
            SCHEMA_VERSION => {}
            newer => anyhow::bail!(
                "the database has schema version {newer}, this build knows {SCHEMA_VERSION}"
            ),
        }
        // Addresses are stored with the domain, so it must not change under them.
        let domain = meta(&conn, "domain").map_err(|e| anyhow::anyhow!(e.text))?;
        match domain {
            None => set_meta(&conn, "domain", site.domain.as_bytes())
                .map_err(|e| anyhow::anyhow!(e.text))?,
            Some(domain) => anyhow::ensure!(
                domain == site.domain.as_bytes(),
                "{} belongs to the domain {}, not {}",
                path.display(),
                String::from_utf8_lossy(&domain),
                site.domain
            ),
        }
        Ok(Self {
            inner: Arc::new(Inner {
                path: path.to_owned(),
                site,
                writer: Mutex::new(conn),
                readers: Mutex::default(),
            }),
        })
    }

    pub async fn read<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> Result<T> + Send + 'static,
    {
        let inner = self.inner.clone();
        blocking(move || {
            let idle = lock(&inner.readers).pop();
            let conn = match idle {
                Some(conn) => conn,
                None => open(&inner.path)?,
            };
            let result = f(&conn);
            let mut readers = lock(&inner.readers);
            if readers.len() < IDLE_READERS {
                readers.push(conn);
            }
            result
        })
        .await
    }

    /// Runs `f` in a transaction that is committed only if `f` succeeds.
    ///
    /// Use `App::write`, which also carries out the effects.
    pub async fn write<T, F>(&self, f: F) -> Result<(T, Effects)>
    where
        T: Send + 'static,
        F: FnOnce(&mut Tx) -> Result<T> + Send + 'static,
    {
        let inner = self.inner.clone();
        blocking(move || {
            let mut conn = lock(&inner.writer);
            let mut tx = Tx {
                conn: conn.transaction_with_behavior(TransactionBehavior::Immediate)?,
                site: &inner.site,
                effects: Effects::default(),
            };
            let value = f(&mut tx)?;
            tx.conn.commit()?;
            Ok((value, tx.effects))
        })
        .await
    }
}

async fn blocking<T, F>(f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    tokio::task::spawn_blocking(f).await.map_err(Error::internal)?
}

/// A panic while holding the lock rolls the transaction back, so the data is still sound.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn meta(conn: &Connection, key: &str) -> Result<Option<Vec<u8>>> {
    Ok(conn
        .prepare_cached("SELECT value FROM meta WHERE key = ?")?
        .query_row([key], |row| row.get(0))
        .optional()?)
}

pub fn set_meta(conn: &Connection, key: &str, value: &[u8]) -> Result<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?, ?) ON CONFLICT DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// Reads a column that holds an address written by this server.
fn address(row: &rusqlite::Row, column: usize) -> rusqlite::Result<Address> {
    let raw: String = row.get(column)?;
    raw.parse().map_err(|e: Error| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            e.text.into(),
        )
    })
}
