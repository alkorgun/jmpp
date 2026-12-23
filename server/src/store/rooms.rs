//! Rooms of this server and their members, local and remote.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::{
    address::Address,
    error::{Error, Result},
    stanza::now_ms,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Banned = 0,
    /// Reads, but does not write.
    Visitor = 1,
    Member = 2,
    Admin = 3,
    Owner = 4,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Banned => "banned",
            Self::Visitor => "visitor",
            Self::Member => "member",
            Self::Admin => "admin",
            Self::Owner => "owner",
        }
    }

    pub fn parse(raw: &str) -> Result<Self> {
        Ok(match raw {
            "banned" => Self::Banned,
            "visitor" => Self::Visitor,
            "member" => Self::Member,
            "admin" => Self::Admin,
            "owner" => Self::Owner,
            _ => return Err(Error::bad_request(format!("unknown role: {raw}"))),
        })
    }

    fn from_db(raw: i64) -> Self {
        match raw {
            4 => Self::Owner,
            3 => Self::Admin,
            2 => Self::Member,
            1 => Self::Visitor,
            _ => Self::Banned,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Room {
    pub name: String,
    pub topic: String,
    pub invite_only: bool,
    pub listed: bool,
}

#[derive(Clone, Debug)]
pub struct Member {
    pub address: Address,
    pub nick: String,
    pub role: Role,
}

pub fn create(conn: &Connection, address: &Address, room: &Room) -> Result<()> {
    let created = conn.execute(
        "INSERT INTO rooms (address, name, topic, access, listed, created) VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT DO NOTHING",
        params![address.as_str(), room.name, room.topic, access(room), room.listed, now_ms()],
    )?;
    if created == 0 {
        return Err(Error::conflict(format!("{address} already exists")));
    }
    Ok(())
}

fn access(room: &Room) -> &'static str {
    if room.invite_only { "invite" } else { "open" }
}

pub fn update(conn: &Connection, address: &Address, room: &Room) -> Result<()> {
    conn.execute(
        "UPDATE rooms SET name = ?, topic = ?, access = ?, listed = ? WHERE address = ?",
        params![room.name, room.topic, access(room), room.listed, address.as_str()],
    )?;
    Ok(())
}

/// Removes the room with its log. The seq counter stays, so a namesake never reuses numbers.
pub fn destroy(conn: &Connection, address: &Address) -> Result<()> {
    conn.execute("DELETE FROM rooms WHERE address = ?", [address.as_str()])?;
    conn.execute("DELETE FROM events WHERE owner = ?", [address.as_str()])?;
    Ok(())
}

pub fn get(conn: &Connection, address: &Address) -> Result<Room> {
    conn.prepare_cached("SELECT name, topic, access, listed FROM rooms WHERE address = ?")?
        .query_row([address.as_str()], |row| {
            Ok(Room {
                name: row.get(0)?,
                topic: row.get(1)?,
                invite_only: row.get::<_, String>(2)? == "invite",
                listed: row.get(3)?,
            })
        })
        .optional()?
        .ok_or_else(|| Error::not_found(format!("there is no {address}")))
}

pub fn describe(conn: &Connection, address: &Address, room: &Room) -> Result<Value> {
    Ok(json!({
        "address": address,
        "name": room.name,
        "topic": room.topic,
        "access": access(room),
        "listed": room.listed,
        "members": count(conn, address)?,
    }))
}

pub fn listed(conn: &Connection) -> Result<Vec<Value>> {
    let mut statement = conn.prepare_cached(
        "SELECT r.address, r.name, r.topic, r.access,
                (SELECT COUNT(*) FROM members m WHERE m.room = r.address AND m.role > 0) AS size
         FROM rooms r WHERE r.listed ORDER BY size DESC, r.address LIMIT 500",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(json!({
            "address": row.get::<_, String>(0)?,
            "name": row.get::<_, String>(1)?,
            "topic": row.get::<_, String>(2)?,
            "access": row.get::<_, String>(3)?,
            "listed": true,
            "members": row.get::<_, u32>(4)?,
        }))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn count(conn: &Connection, room: &Address) -> Result<u32> {
    Ok(conn
        .prepare_cached("SELECT COUNT(*) FROM members WHERE room = ? AND role > 0")?
        .query_row([room.as_str()], |row| row.get(0))?)
}

pub fn count_owners(conn: &Connection, room: &Address) -> Result<u32> {
    Ok(conn
        .prepare_cached("SELECT COUNT(*) FROM members WHERE room = ? AND role = 4")?
        .query_row([room.as_str()], |row| row.get(0))?)
}

pub fn member(conn: &Connection, room: &Address, address: &Address) -> Result<Option<Member>> {
    Ok(conn
        .prepare_cached("SELECT member, nick, role FROM members WHERE room = ? AND member = ?")?
        .query_row([room.as_str(), address.as_str()], read_member)
        .optional()?)
}

/// Everybody who gets what is said in the room.
pub fn members(conn: &Connection, room: &Address) -> Result<Vec<Member>> {
    select_members(
        conn,
        room,
        "SELECT member, nick, role FROM members WHERE room = ? AND role > 0 ORDER BY role DESC, nick",
    )
}

pub fn banned(conn: &Connection, room: &Address) -> Result<Vec<Member>> {
    select_members(
        conn,
        room,
        "SELECT member, nick, role FROM members WHERE room = ? AND role = 0 ORDER BY member",
    )
}

fn select_members(conn: &Connection, room: &Address, sql: &str) -> Result<Vec<Member>> {
    let mut statement = conn.prepare_cached(sql)?;
    let rows = statement.query_map([room.as_str()], read_member)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn read_member(row: &rusqlite::Row) -> rusqlite::Result<Member> {
    Ok(Member {
        address: super::address(row, 0)?,
        nick: row.get(1)?,
        role: Role::from_db(row.get(2)?),
    })
}

pub fn set_member(conn: &Connection, room: &Address, member: &Member) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO members (room, member, nick, role, since) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT DO UPDATE SET nick = excluded.nick, role = excluded.role",
    )?
    .execute(params![
        room.as_str(),
        member.address.as_str(),
        member.nick,
        member.role as i64,
        now_ms()
    ])?;
    Ok(())
}

pub fn remove_member(conn: &Connection, room: &Address, member: &Address) -> Result<bool> {
    let removed = conn
        .prepare_cached("DELETE FROM members WHERE room = ? AND member = ?")?
        .execute([room.as_str(), member.as_str()])?;
    Ok(removed > 0)
}

pub fn invite(conn: &Connection, room: &Address, invitee: &Address) -> Result<()> {
    conn.execute(
        "INSERT INTO invites (room, invitee) VALUES (?, ?) ON CONFLICT DO NOTHING",
        [room.as_str(), invitee.as_str()],
    )?;
    Ok(())
}

/// Uses an invitation up. Returns whether there was one.
pub fn take_invite(conn: &Connection, room: &Address, invitee: &Address) -> Result<bool> {
    let taken = conn.execute(
        "DELETE FROM invites WHERE room = ? AND invitee = ?",
        [room.as_str(), invitee.as_str()],
    )?;
    Ok(taken > 0)
}
