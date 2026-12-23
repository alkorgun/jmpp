//! Accounts, their profiles and their sessions.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::{
    address::Address,
    error::{Error, Result},
    stanza::{format_time, now_ms},
};

#[derive(Clone, Debug)]
pub struct Session {
    pub id: String,
    pub account: Address,
}

pub fn create(conn: &Connection, account: &Address, password_hash: &str) -> Result<()> {
    let created = conn.execute(
        "INSERT INTO accounts (address, password, created) VALUES (?, ?, ?) ON CONFLICT DO NOTHING",
        params![account.as_str(), password_hash, now_ms()],
    )?;
    if created == 0 {
        return Err(Error::conflict(format!("{account} already exists")));
    }
    Ok(())
}

pub fn exists(conn: &Connection, account: &Address) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM accounts WHERE address = ?")?
        .exists([account.as_str()])?)
}

/// Fails with `not-found` unless there is such an account.
pub fn ensure(conn: &Connection, account: &Address) -> Result<()> {
    if exists(conn, account)? {
        return Ok(());
    }
    Err(Error::not_found(format!("there is no {account}")))
}

pub fn password(conn: &Connection, account: &Address) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT password FROM accounts WHERE address = ?")?
        .query_row([account.as_str()], |row| row.get(0))
        .optional()?)
}

pub fn set_password(conn: &Connection, account: &Address, hash: &str) -> Result<()> {
    conn.execute("UPDATE accounts SET password = ? WHERE address = ?", [hash, account.as_str()])?;
    Ok(())
}

pub fn list(conn: &Connection) -> Result<Vec<String>> {
    let mut statement = conn.prepare("SELECT address FROM accounts ORDER BY address")?;
    let rows = statement.query_map([], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn profile(conn: &Connection, account: &Address) -> Result<Value> {
    conn.prepare_cached("SELECT name, bio, avatar FROM accounts WHERE address = ?")?
        .query_row([account.as_str()], |row| {
            Ok(json!({
                "name": row.get::<_, Option<String>>(0)?,
                "bio": row.get::<_, Option<String>>(1)?,
                "avatar": row.get::<_, Option<String>>(2)?,
            }))
        })
        .optional()?
        .ok_or_else(|| Error::not_found(format!("there is no {account}")))
}

/// The name to show in rooms: the one from the profile or the local part of the address.
pub fn nick(conn: &Connection, account: &Address) -> Result<String> {
    let name: Option<String> = conn
        .prepare_cached("SELECT name FROM accounts WHERE address = ?")?
        .query_row([account.as_str()], |row| row.get(0))
        .optional()?
        .flatten();
    Ok(name.unwrap_or_else(|| account.local().to_owned()))
}

/// Sets one of `name`, `bio` and `avatar`.
pub fn set_profile(
    conn: &Connection,
    account: &Address,
    field: &str,
    value: Option<&str>,
) -> Result<()> {
    let sql = match field {
        "name" => "UPDATE accounts SET name = ? WHERE address = ?",
        "bio" => "UPDATE accounts SET bio = ? WHERE address = ?",
        "avatar" => "UPDATE accounts SET avatar = ? WHERE address = ?",
        _ => return Err(Error::bad_request(format!("unknown profile field: {field}"))),
    };
    conn.execute(sql, params![value, account.as_str()])?;
    Ok(())
}

pub fn last_seen(conn: &Connection, account: &Address) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached("SELECT last_seen FROM accounts WHERE address = ?")?
        .query_row([account.as_str()], |row| row.get(0))
        .optional()?
        .flatten())
}

pub fn touch(conn: &Connection, account: &Address) -> Result<()> {
    conn.prepare_cached("UPDATE accounts SET last_seen = ? WHERE address = ?")?
        .execute(params![now_ms(), account.as_str()])?;
    Ok(())
}

pub fn open_session(
    conn: &Connection,
    session: &Session,
    token_hash: &[u8],
    resource: &str,
) -> Result<()> {
    let now = now_ms();
    conn.execute(
        "INSERT INTO sessions (id, account, token, resource, created, last_seen) VALUES (?, ?, ?, ?, ?, ?)",
        params![session.id, session.account.as_str(), token_hash, resource, now, now],
    )?;
    Ok(())
}

/// Finds a live session. The second value says that `last_seen` is worth refreshing.
pub fn session(
    conn: &Connection,
    token_hash: &[u8],
    max_idle_ms: i64,
) -> Result<Option<(Session, bool)>> {
    let now = now_ms();
    Ok(conn
        .prepare_cached(
            "SELECT id, account, last_seen FROM sessions WHERE token = ? AND last_seen > ?",
        )?
        .query_row(params![token_hash, now - max_idle_ms], |row| {
            let session = Session { id: row.get(0)?, account: super::address(row, 1)? };
            Ok((session, now - row.get::<_, i64>(2)? > 60_000))
        })
        .optional()?)
}

pub fn touch_session(conn: &Connection, id: &str) -> Result<()> {
    conn.prepare_cached("UPDATE sessions SET last_seen = ? WHERE id = ?")?
        .execute(params![now_ms(), id])?;
    Ok(())
}

pub fn sessions(conn: &Connection, account: &Address, current: &str) -> Result<Vec<Value>> {
    let mut statement = conn.prepare_cached(
        "SELECT id, resource, created, last_seen FROM sessions WHERE account = ? ORDER BY last_seen DESC",
    )?;
    let rows = statement.query_map([account.as_str()], |row| {
        let id: String = row.get(0)?;
        Ok(json!({
            "current": id == current,
            "id": id,
            "resource": row.get::<_, String>(1)?,
            "created": format_time(row.get(2)?),
            "last_seen": format_time(row.get(3)?),
        }))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn close_session(conn: &Connection, account: &Address, id: &str) -> Result<bool> {
    let closed =
        conn.execute("DELETE FROM sessions WHERE account = ? AND id = ?", [account.as_str(), id])?;
    Ok(closed > 0)
}

/// Closes every session but one and returns the ids of the closed ones.
pub fn close_others(conn: &Connection, account: &Address, keep: &str) -> Result<Vec<String>> {
    let mut statement =
        conn.prepare("DELETE FROM sessions WHERE account = ? AND id <> ? RETURNING id")?;
    let rows = statement.query_map([account.as_str(), keep], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn expire_sessions(conn: &Connection, max_idle_ms: i64) -> Result<()> {
    conn.execute("DELETE FROM sessions WHERE last_seen <= ?", [now_ms() - max_idle_ms])?;
    Ok(())
}
