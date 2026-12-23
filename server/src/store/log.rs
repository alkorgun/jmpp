//! Per-owner event logs and the conversations derived from them.
//!
//! Left to itself, SQLite likes to walk the primary key, which means the whole log of the owner.
//! `INDEXED BY` keeps it to one conversation, and makes the statement fail if the index is gone.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::Tx;
use crate::{
    address::Address,
    error::{Error, Result},
    stanza::{self, Stanza},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Message,
    Edit,
    Retract,
    React,
    Read,
    /// Something happened in a room.
    Notice,
    Invite,
    Error,
    /// A structure this server knows nothing about.
    Other,
}

impl Event {
    fn as_str(self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::Edit => "edit",
            Self::Retract => "retract",
            Self::React => "react",
            Self::Read => "read",
            Self::Notice => "notice",
            Self::Invite => "invite",
            Self::Error => "error",
            Self::Other => "other",
        }
    }
}

pub struct Entry {
    pub seq: u64,
    pub time: i64,
    pub author: Address,
}

/// The seq of the newest event, 0 for an empty log.
pub fn tip(conn: &Connection, owner: &Address) -> Result<u64> {
    let tip = conn
        .prepare_cached("SELECT seq FROM logs WHERE owner = ?")?
        .query_row([owner.as_str()], |row| row.get(0))
        .optional()?;
    Ok(tip.unwrap_or(0))
}

pub fn find(conn: &Connection, owner: &Address, peer: &Address, id: &str) -> Result<Option<Entry>> {
    Ok(conn
        .prepare_cached(
            "SELECT seq, time, author FROM events
             WHERE owner = ? AND peer = ? AND id = ? AND kind <> 'error'",
        )?
        .query_row([owner.as_str(), peer.as_str(), id], |row| {
            Ok(Entry { seq: row.get(0)?, time: row.get(1)?, author: super::address(row, 2)? })
        })
        .optional()?)
}

pub fn message(
    conn: &Connection,
    owner: &Address,
    peer: &Address,
    id: &str,
) -> Result<Option<(Entry, Stanza)>> {
    let row = conn
        .prepare_cached(
            "SELECT seq, time, author, stanza FROM events
             WHERE owner = ? AND peer = ? AND id = ? AND kind = 'message'",
        )?
        .query_row([owner.as_str(), peer.as_str(), id], |row| {
            let entry =
                Entry { seq: row.get(0)?, time: row.get(1)?, author: super::address(row, 2)? };
            Ok((entry, row.get::<_, String>(3)?))
        })
        .optional()?;
    row.map(|(entry, raw)| Ok((entry, serde_json::from_str(&raw)?))).transpose()
}

pub fn append(
    tx: &mut Tx,
    owner: &Address,
    peer: &Address,
    event: Event,
    stanza: &Stanza,
    time: i64,
) -> Result<u64> {
    let author = stanza.author().unwrap_or_else(|| peer.clone());
    let seq: u64 = tx
        .prepare_cached(
            "INSERT INTO logs (owner, seq) VALUES (?, 1)
             ON CONFLICT DO UPDATE SET seq = seq + 1 RETURNING seq",
        )?
        .query_row([owner.as_str()], |row| row.get(0))?;
    tx.prepare_cached(
        "INSERT INTO events (owner, seq, peer, id, kind, author, ref, time, stanza)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )?
    .execute(params![
        owner.as_str(),
        seq,
        peer.as_str(),
        stanza.id,
        event.as_str(),
        author.as_str(),
        stanza.str("ref"),
        time,
        serde_json::to_string(stanza)?,
    ])?;
    if matches!(event, Event::Message | Event::Notice | Event::Invite) && owner != peer
        || (event == Event::Message && !owner.is_room())
    {
        // Whoever writes has read what is above.
        let read = if author == *owner { seq } else { 0 };
        tx.prepare_cached(
            "INSERT INTO conversations (owner, peer, last_seq, read_seq) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT DO UPDATE SET
                 last_seq = ?3, read_seq = MAX(read_seq, ?4),
                 hidden = CASE WHEN ?5 THEN 0 ELSE hidden END",
        )?
        .execute(params![
            owner.as_str(),
            peer.as_str(),
            seq,
            read,
            event != Event::Notice
        ])?;
    }
    tx.effects.grown.insert(owner.clone());
    Ok(seq)
}

pub fn rewrite(conn: &Connection, owner: &Address, seq: u64, stanza: &Stanza) -> Result<()> {
    conn.prepare_cached("UPDATE events SET stanza = ? WHERE owner = ? AND seq = ?")?
        .execute(params![serde_json::to_string(stanza)?, owner.as_str(), seq])?;
    Ok(())
}

/// Forgets events of one kind about a message, because a newer one says it all.
pub fn supersede(
    conn: &Connection,
    owner: &Address,
    peer: &Address,
    event: Event,
    reference: &str,
    author: Option<&Address>,
) -> Result<()> {
    conn.prepare_cached(
        "DELETE FROM events INDEXED BY events_ref
         WHERE owner = ?1 AND peer = ?2 AND ref = ?3 AND kind = ?4
         AND (?5 IS NULL OR author = ?5)",
    )?
    .execute(params![
        owner.as_str(),
        peer.as_str(),
        reference,
        event.as_str(),
        author.map(Address::as_str)
    ])?;
    Ok(())
}

/// Moves the reading position of one side forward. Returns whether it moved.
pub fn mark_read(
    conn: &Connection,
    owner: &Address,
    peer: &Address,
    by_owner: bool,
    seq: u64,
    id: &str,
) -> Result<bool> {
    let sql = if by_owner {
        "UPDATE conversations SET read_seq = ?3, read_id = ?4
         WHERE owner = ?1 AND peer = ?2 AND read_seq < ?3"
    } else {
        "UPDATE conversations SET peer_seq = ?3, peer_read = ?4
         WHERE owner = ?1 AND peer = ?2 AND peer_seq < ?3"
    };
    let moved =
        conn.prepare_cached(sql)?.execute(params![owner.as_str(), peer.as_str(), seq, id])?;
    Ok(moved > 0)
}

/// Drops earlier `read` events of the author: only the last position matters.
pub fn forget_reads(
    conn: &Connection,
    owner: &Address,
    peer: &Address,
    author: &Address,
) -> Result<()> {
    conn.prepare_cached(
        "DELETE FROM events INDEXED BY events_read
         WHERE owner = ? AND peer = ? AND author = ? AND kind = 'read'",
    )?
    .execute([owner.as_str(), peer.as_str(), author.as_str()])?;
    Ok(())
}

/// Events after `seq`, oldest first.
pub fn after(conn: &Connection, owner: &Address, seq: u64, limit: usize) -> Result<Vec<Stanza>> {
    let mut statement = conn.prepare_cached(
        "SELECT seq, stanza FROM events WHERE owner = ? AND seq > ? ORDER BY seq LIMIT ?",
    )?;
    let rows = statement.query_map(params![owner.as_str(), seq, limit], |row| {
        Ok((row.get::<_, u64>(0)?, row.get::<_, String>(1)?))
    })?;
    collect(rows)
}

/// One page of history ending right before the event with the id `before`, oldest first.
pub fn history(
    conn: &Connection,
    owner: &Address,
    peer: &Address,
    before: Option<&str>,
    limit: usize,
) -> Result<(Vec<Stanza>, bool)> {
    let before = match before {
        Some(id) => {
            find(conn, owner, peer, id)?
                .ok_or_else(|| Error::not_found("data.before names an unknown stanza"))?
                .seq
        }
        None => i64::MAX as u64,
    };
    let mut statement = conn.prepare_cached(
        "SELECT seq, stanza FROM events INDEXED BY events_history
         WHERE owner = ? AND peer = ? AND seq < ? AND kind IN ('message', 'notice', 'invite')
         ORDER BY seq DESC LIMIT ?",
    )?;
    let rows = statement
        .query_map(params![owner.as_str(), peer.as_str(), before, limit + 1], |row| {
            Ok((row.get::<_, u64>(0)?, row.get::<_, String>(1)?))
        })?;
    let mut page = collect(rows)?;
    let more = page.len() > limit;
    page.truncate(limit);
    page.reverse();
    Ok((page, more))
}

fn collect(rows: impl Iterator<Item = rusqlite::Result<(u64, String)>>) -> Result<Vec<Stanza>> {
    rows.map(|row| {
        let (seq, raw) = row?;
        let mut stanza: Stanza = serde_json::from_str(&raw)?;
        stanza.seq = Some(seq);
        Ok(stanza)
    })
    .collect()
}

pub fn set_joined(conn: &Connection, owner: &Address, room: &Address, joined: bool) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO conversations (owner, peer, joined) VALUES (?1, ?2, ?3)
         ON CONFLICT DO UPDATE SET joined = ?3, hidden = CASE WHEN ?3 THEN 0 ELSE hidden END",
    )?
    .execute(params![owner.as_str(), room.as_str(), joined])?;
    Ok(())
}

pub fn is_joined(conn: &Connection, owner: &Address, room: &Address) -> Result<bool> {
    let joined = conn
        .prepare_cached("SELECT joined FROM conversations WHERE owner = ? AND peer = ?")?
        .query_row([owner.as_str(), room.as_str()], |row| row.get(0))
        .optional()?;
    Ok(joined.unwrap_or(false))
}

pub fn hide(conn: &Connection, owner: &Address, peer: &Address) -> Result<()> {
    conn.prepare_cached("UPDATE conversations SET hidden = 1 WHERE owner = ? AND peer = ?")?
        .execute([owner.as_str(), peer.as_str()])?;
    Ok(())
}

/// The conversations of an account, the most recent first.
pub fn inbox(conn: &Connection, owner: &Address) -> Result<Vec<Value>> {
    let mut statement = conn.prepare_cached(
        "SELECT c.peer, c.joined, c.read_id, c.peer_read,
                (SELECT COUNT(*) FROM events e INDEXED BY events_history
                 WHERE e.owner = c.owner AND e.peer = c.peer AND e.seq > c.read_seq
                   AND e.kind IN ('message', 'notice', 'invite') AND e.kind <> 'notice'
                   AND e.author <> c.owner),
                (SELECT e.stanza FROM events e INDEXED BY events_history
                 WHERE e.owner = c.owner AND e.peer = c.peer
                   AND e.kind IN ('message', 'notice', 'invite')
                 ORDER BY e.seq DESC LIMIT 1)
         FROM conversations c WHERE c.owner = ? AND NOT c.hidden ORDER BY c.last_seq DESC",
    )?;
    let rows = statement.query_map([owner.as_str()], |row| {
        Ok((
            super::address(row, 0)?,
            row.get::<_, bool>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, u64>(4)?,
            row.get::<_, Option<String>>(5)?,
        ))
    })?;
    rows.map(|row| {
        let (peer, joined, read, peer_read, unread, last) = row?;
        let last = last.map(|raw| serde_json::from_str::<Value>(&raw)).transpose()?;
        let mut item = json!({ "with": peer, "unread": unread, "last": last, "read": read });
        if peer.is_room() {
            item["joined"] = joined.into();
        } else {
            item["peer_read"] = peer_read.into();
        }
        Ok(item)
    })
    .collect()
}

/// Tells the sender that a stanza accepted earlier could not be delivered after all.
pub fn bounce(tx: &mut Tx, owner: &Address, peer: &Address, id: &str, error: &Error) -> Result<()> {
    if let Some((entry, mut original)) = message(tx, owner, peer, id)? {
        let failed = json!({ "code": error.code, "reason": error.reason, "text": error.text });
        original.state.get_or_insert_default().insert("failed".into(), failed);
        rewrite(tx, owner, entry.seq, &original)?;
    }
    let mut stanza = error.clone().into_stanza(id, Some(peer)).to(owner);
    let now = stanza::now_ms();
    stanza.time = Some(stanza::format_time(now));
    append(tx, owner, peer, Event::Error, &stanza, now)?;
    Ok(())
}
