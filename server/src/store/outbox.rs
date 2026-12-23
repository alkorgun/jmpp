//! The transactional outbox of the federation.

use rusqlite::{Connection, params};

use super::Tx;
use crate::{address::Address, error::Error, error::Result, stanza::Stanza, stanza::now_ms};

pub struct Pending {
    pub id: i64,
    pub created: i64,
    pub stanza: Stanza,
}

pub fn push(tx: &mut Tx, target: &Address, stanza: &Stanza) -> Result<()> {
    let mut stanza = stanza.clone();
    stanza.target = Some(target.clone());
    stanza.seq = None;
    tx.prepare_cached("INSERT INTO outbox (domain, stanza, created) VALUES (?, ?, ?)")?
        .execute(params![target.domain(), serde_json::to_string(&stanza)?, now_ms()])?;
    tx.effects.outbound.insert(target.domain().to_owned());
    Ok(())
}

pub fn domains(conn: &Connection) -> Result<Vec<String>> {
    let mut statement = conn.prepare("SELECT DISTINCT domain FROM outbox")?;
    let rows = statement.query_map([], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn pending(conn: &Connection, domain: &str, limit: usize) -> Result<Vec<Pending>> {
    let mut statement = conn.prepare_cached(
        "SELECT id, created, stanza FROM outbox WHERE domain = ? ORDER BY id LIMIT ?",
    )?;
    let rows = statement.query_map(params![domain, limit], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get::<_, String>(2)?))
    })?;
    rows.map(|row| {
        let (id, created, raw) = row?;
        let stanza = serde_json::from_str(&raw).map_err(Error::internal)?;
        Ok(Pending { id, created, stanza })
    })
    .collect()
}

pub fn delete(conn: &Connection, id: i64) -> Result<()> {
    conn.prepare_cached("DELETE FROM outbox WHERE id = ?")?.execute([id])?;
    Ok(())
}
