//! Contact lists and block lists.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::{address::Address, error::Result, stanza::format_time, stanza::now_ms};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The owner has asked.
    Outgoing,
    /// The owner has been asked.
    Incoming,
    Mutual,
}

impl State {
    fn as_str(self) -> &'static str {
        match self {
            Self::Outgoing => "outgoing",
            Self::Incoming => "incoming",
            Self::Mutual => "mutual",
        }
    }
}

pub fn state(conn: &Connection, owner: &Address, contact: &Address) -> Result<Option<State>> {
    let raw: Option<String> = conn
        .prepare_cached("SELECT state FROM contacts WHERE owner = ? AND contact = ?")?
        .query_row([owner.as_str(), contact.as_str()], |row| row.get(0))
        .optional()?;
    Ok(raw.map(|raw| match raw.as_str() {
        "outgoing" => State::Outgoing,
        "incoming" => State::Incoming,
        _ => State::Mutual,
    }))
}

pub fn set_state(
    conn: &Connection,
    owner: &Address,
    contact: &Address,
    state: State,
    note: Option<&str>,
) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO contacts (owner, contact, state, note, since) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT DO UPDATE SET state = excluded.state, note = excluded.note, since = excluded.since",
    )?
    .execute(params![owner.as_str(), contact.as_str(), state.as_str(), note, now_ms()])?;
    Ok(())
}

pub fn remove(conn: &Connection, owner: &Address, contact: &Address) -> Result<bool> {
    let removed = conn
        .prepare_cached("DELETE FROM contacts WHERE owner = ? AND contact = ?")?
        .execute([owner.as_str(), contact.as_str()])?;
    Ok(removed > 0)
}

pub fn rename(
    conn: &Connection,
    owner: &Address,
    contact: &Address,
    name: Option<&str>,
) -> Result<bool> {
    let renamed = conn.execute(
        "UPDATE contacts SET name = ? WHERE owner = ? AND contact = ?",
        params![name, owner.as_str(), contact.as_str()],
    )?;
    Ok(renamed > 0)
}

pub fn list(conn: &Connection, owner: &Address) -> Result<Vec<Value>> {
    let mut statement = conn.prepare_cached(
        "SELECT contact, state, name, note, since FROM contacts WHERE owner = ? ORDER BY contact",
    )?;
    let rows = statement.query_map([owner.as_str()], |row| {
        Ok(json!({
            "contact": row.get::<_, String>(0)?,
            "state": row.get::<_, String>(1)?,
            "name": row.get::<_, Option<String>>(2)?,
            "note": row.get::<_, Option<String>>(3)?,
            "since": format_time(row.get(4)?),
        }))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn mutual(conn: &Connection, owner: &Address) -> Result<Vec<Address>> {
    let mut statement =
        conn.prepare_cached("SELECT contact FROM contacts WHERE owner = ? AND state = 'mutual'")?;
    let rows = statement.query_map([owner.as_str()], |row| super::address(row, 0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Whether `owner` does not want to hear from `address` or from its whole domain.
pub fn is_blocked(conn: &Connection, owner: &Address, address: &Address) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM blocks WHERE owner = ? AND address IN (?, ?)")?
        .exists([owner.as_str(), address.as_str(), address.domain()])?)
}

pub fn block(conn: &Connection, owner: &Address, address: &Address) -> Result<()> {
    conn.execute(
        "INSERT INTO blocks (owner, address) VALUES (?, ?) ON CONFLICT DO NOTHING",
        [owner.as_str(), address.as_str()],
    )?;
    Ok(())
}

pub fn unblock(conn: &Connection, owner: &Address, address: &Address) -> Result<()> {
    conn.execute(
        "DELETE FROM blocks WHERE owner = ? AND address = ?",
        [owner.as_str(), address.as_str()],
    )?;
    Ok(())
}

pub fn blocked(conn: &Connection, owner: &Address) -> Result<Vec<String>> {
    let mut statement =
        conn.prepare_cached("SELECT address FROM blocks WHERE owner = ? ORDER BY address")?;
    let rows = statement.query_map([owner.as_str()], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
