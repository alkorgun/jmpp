//! Metadata of uploaded files. The bytes live in the file system.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};

use super::{Site, Tx};
use crate::{address::Address, error::Result, stanza::now_ms};

#[derive(Clone, Debug)]
pub struct File {
    pub id: String,
    pub owner: Address,
    pub purpose: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub hash: Option<String>,
}

pub fn create(conn: &Connection, file: &File, token_hash: &[u8]) -> Result<()> {
    conn.execute(
        "INSERT INTO files (id, owner, purpose, name, mime, size, token, created) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            file.id, file.owner.as_str(), file.purpose, file.name, file.mime, file.size, token_hash, now_ms()
        ],
    )?;
    Ok(())
}

/// The file and the hash of the token that allows to upload it.
pub fn get(conn: &Connection, id: &str) -> Result<Option<(File, Vec<u8>, i64)>> {
    Ok(conn
        .prepare_cached(
            "SELECT id, owner, purpose, name, mime, size, hash, token, created FROM files WHERE id = ?",
        )?
        .query_row([id], |row| {
            let file = File {
                id: row.get(0)?,
                owner: super::address(row, 1)?,
                purpose: row.get(2)?,
                name: row.get(3)?,
                mime: row.get(4)?,
                size: row.get(5)?,
                hash: row.get(6)?,
            };
            Ok((file, row.get(7)?, row.get(8)?))
        })
        .optional()?)
}

/// Bytes stored and promised.
pub fn usage(conn: &Connection, owner: &Address) -> Result<u64> {
    Ok(conn
        .prepare_cached("SELECT COALESCE(SUM(size), 0) FROM files WHERE owner = ?")?
        .query_row([owner.as_str()], |row| row.get(0))?)
}

/// Returns false if somebody else has finished the upload first.
pub fn complete(conn: &Connection, id: &str, hash: &str) -> Result<bool> {
    let done =
        conn.execute("UPDATE files SET hash = ? WHERE id = ? AND hash IS NULL", [hash, id])?;
    Ok(done > 0)
}

/// Removes a file by its URL if it is on this server and belongs to `owner`.
pub fn remove_by_url(tx: &mut Tx, owner: &Address, url: &str) -> Result<()> {
    let Some(id) = id_from_url(tx.site, url) else {
        return Ok(());
    };
    let removed =
        tx.execute("DELETE FROM files WHERE id = ? AND owner = ?", [id, owner.as_str()])?;
    if removed > 0 {
        let path = path(&tx.site.files, id);
        tx.effects.unlinked.push(path);
    }
    Ok(())
}

/// The id of a file of this server, given its URL.
pub fn id_from_url<'a>(site: &Site, url: &'a str) -> Option<&'a str> {
    let rest = url.strip_prefix(&site.api)?.strip_prefix("/files/")?;
    let id = rest.split('/').next()?;
    is_id(id).then_some(id)
}

pub fn is_id(raw: &str) -> bool {
    raw.len() == 43 && raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Where the bytes are. Two-character directories keep listings short.
pub fn path(root: &Path, id: &str) -> PathBuf {
    root.join(&id[..2]).join(id)
}

/// Forgets slots that nobody has used in time.
pub fn expire(conn: &Connection, max_age_ms: i64) -> Result<()> {
    conn.execute("DELETE FROM files WHERE hash IS NULL AND created < ?", [now_ms() - max_age_ms])?;
    Ok(())
}
