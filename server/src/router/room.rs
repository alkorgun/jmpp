//! Rooms: membership, moderation and fan-out (JEP-080000).

use std::sync::Arc;

use serde_json::{Value, json};

use super::{
    Sender, is_set,
    message::{Recorded, Trust, classify, record, remove_files},
};
use crate::{
    address::Address,
    app::App,
    error::{Error, Result},
    stanza::{Kind, Stanza, format_time, now_ms, parse_time},
    store::{
        Tx, accounts, contacts,
        log::{self, Event},
        outbox,
        rooms::{self, Member, Role, Room},
    },
};

const MAX_NAME: usize = 100;
const MAX_TOPIC: usize = 1000;
const MAX_NICK: usize = 64;

/// The structure of notifications about membership and settings.
const NOTICE: &str = "jmpp:notify:room";
const INVITE: &str = "jmpp:notify:invite";

// ---- The room's side ----------------------------------------------------------------------------

fn ensure_member(tx: &Tx, room: &Address, address: &Address) -> Result<Member> {
    rooms::member(tx, room, address)?
        .filter(|member| member.role > Role::Banned)
        .ok_or_else(|| Error::forbidden(format!("you are not in {room}")))
}

/// Somebody says something in a room of this server.
pub fn post(
    tx: &mut Tx,
    room: &Address,
    author: &Address,
    event: Event,
    mut stanza: Stanza,
) -> Result<Stanza> {
    rooms::get(tx, room)?;
    let member = ensure_member(tx, room, author)?;
    if member.role < Role::Member {
        return Err(Error::forbidden("visitors cannot write in this room"));
    }
    if event == Event::Read {
        return Err(Error::bad_request("rooms do not track reading"));
    }
    let time = now_ms();
    let id = stanza.id.clone();
    stanza.source = Some(room.clone());
    stanza.target = None;
    stanza.time = Some(format_time(time));
    stanza.data.insert("author".into(), author.as_str().into());
    stanza.data.insert("nick".into(), member.nick.into());

    let trust = if event == Event::Retract && may_retract(tx, room, member.role, &stanza)? {
        remove_files(tx, author, room, &stanza)?;
        Trust::Room
    } else {
        Trust::Author
    };
    // The seq is that of the room's log and means nothing to the sender.
    let time = match record(tx, room, room, event, &stanza, time, trust)? {
        Recorded::New { time, .. } => {
            fan_out(tx, room, event, &stanza, time)?;
            time
        }
        Recorded::Known { time, .. } => time,
        Recorded::Ignored => time,
    };
    Ok(Stanza::ack(&id, 0, time))
}

/// Authors take back their own messages, admins those of anybody below them.
fn may_retract(tx: &Tx, room: &Address, role: Role, stanza: &Stanza) -> Result<bool> {
    let Some((entry, _)) = log::message(tx, room, room, stanza.require("ref")?)? else {
        return Err(Error::not_found("data.ref names an unknown message"));
    };
    if stanza.str("author") == Some(entry.author.as_str()) {
        return Ok(true);
    }
    let theirs = rooms::member(tx, room, &entry.author)?.map_or(Role::Banned, |m| m.role);
    Ok(role >= Role::Admin && role > theirs)
}

/// Hands a stanza from the log of the room to every member.
fn fan_out(tx: &mut Tx, room: &Address, event: Event, stanza: &Stanza, time: i64) -> Result<()> {
    for member in rooms::members(tx, room)? {
        deliver(tx, &member.address, event, stanza, time)?;
    }
    Ok(())
}

fn deliver(tx: &mut Tx, member: &Address, event: Event, stanza: &Stanza, time: i64) -> Result<()> {
    let stanza = stanza.clone().to(member);
    if !tx.is_local(member) {
        return outbox::push(tx, member, &stanza);
    }
    match to_member(tx, member, event, &stanza, time) {
        Err(error) if error.code != 500 => {
            tracing::debug!(%member, error = error.text, "a member has not got a stanza");
            Ok(())
        }
        result => result,
    }
}

/// Tells the room what has happened; `extra` gets it even if not a member any more.
fn announce(tx: &mut Tx, room: &Address, data: Value, extra: Option<&Address>) -> Result<()> {
    let time = now_ms();
    let mut stanza = Stanza::new(Kind::Notification, NOTICE, data).from(room);
    stanza.time = Some(format_time(time));
    if let Some(who) = stanza.str("who") {
        // The one who has done it, or else the one it has happened to.
        let author = stanza.str("by").unwrap_or(who).to_owned();
        stanza.data.insert("author".into(), author.into());
    } else if let Some(by) = stanza.str("by").map(str::to_owned) {
        stanza.data.insert("author".into(), by.into());
    }
    log::append(tx, room, room, Event::Notice, &stanza, time)?;
    fan_out(tx, room, Event::Notice, &stanza, time)?;
    if let Some(extra) = extra {
        deliver(tx, extra, Event::Notice, &stanza, time)?;
    }
    Ok(())
}

/// Removes a member whose server does not know about the membership.
pub fn drop_member(tx: &mut Tx, room: &Address, address: &Address) -> Result<()> {
    let Some(member) = rooms::member(tx, room, address)? else {
        return Ok(());
    };
    rooms::remove_member(tx, room, address)?;
    announce(tx, room, json!({ "type": "left", "who": address, "nick": member.nick }), None)
}

pub fn typing(tx: &mut Tx, room: &Address, author: &Address, mut stanza: Stanza) -> Result<()> {
    let member = ensure_member(tx, room, author)?;
    if member.role < Role::Member {
        return Ok(());
    }
    stanza.source = Some(room.clone());
    stanza.data.insert("author".into(), author.as_str().into());
    stanza.data.insert("nick".into(), member.nick.into());
    for member in rooms::members(tx, room)? {
        if member.address != *author {
            let stanza = stanza.clone().to(&member.address);
            tx.effects.live.push((member.address, stanza));
        }
    }
    Ok(())
}

// ---- Requests to a room of this server ----------------------------------------------------------

pub async fn answer(app: &Arc<App>, sender: &Sender, stanza: Stanza) -> Result<Stanza> {
    let room = stanza.target.clone().filter(Address::is_room);
    let room = room.ok_or_else(|| Error::bad_request("target must be a room"))?;
    let action = stanza.schema.strip_prefix("jmpp:room#").unwrap_or_default().to_owned();
    let set = is_set(&stanza)?;
    if set == (action == "members") {
        return Err(Error::bad_request("wrong data.type for this request"));
    }
    if action == "create" {
        sender.local()?;
    }
    let who = sender.address.clone();
    let limit = app.config.limits.room_members;
    app.write(move |tx| {
        let this = match action.as_str() {
            "create" => create(tx, &room, &who, &stanza)?,
            "join" => join(tx, &room, &who, &stanza, limit)?,
            "leave" => leave(tx, &room, &who)?,
            "members" => members(tx, &room, &who)?,
            "config" => configure(tx, &room, &who, &stanza)?,
            "role" => set_role(tx, &room, &who, &stanza)?,
            "invite" => invite(tx, &room, &who, &stanza)?,
            "destroy" => destroy(tx, &room, &who)?,
            _ => return Err(Error::unsupported("unknown request to a room")),
        };
        Ok(stanza.result(this))
    })
    .await
}

fn merge(room: &mut Room, stanza: &Stanza) -> Result<()> {
    if let Some(name) = stanza.text("name", MAX_NAME)? {
        name.trim().clone_into(&mut room.name);
    }
    if let Some(topic) = stanza.text("topic", MAX_TOPIC)? {
        topic.trim().clone_into(&mut room.topic);
    }
    match stanza.str("access") {
        None => {}
        Some("open") => room.invite_only = false,
        Some("invite") => room.invite_only = true,
        Some(_) => return Err(Error::bad_request("data.access must be open or invite")),
    }
    if let Some(listed) = stanza.data.get("listed") {
        room.listed =
            listed.as_bool().ok_or_else(|| Error::bad_request("data.listed must be a boolean"))?;
    }
    if room.name.is_empty() {
        return Err(Error::bad_request("the room needs a name"));
    }
    Ok(())
}

fn create(tx: &mut Tx, address: &Address, who: &Address, stanza: &Stanza) -> Result<Value> {
    let mut room = Room {
        name: address.local().to_owned(),
        topic: String::new(),
        invite_only: true,
        listed: false,
    };
    merge(&mut room, stanza)?;
    rooms::create(tx, address, &room)?;
    let nick = accounts::nick(tx, who)?;
    rooms::set_member(
        tx,
        address,
        &Member { address: who.clone(), nick: nick.clone(), role: Role::Owner },
    )?;
    log::set_joined(tx, who, address, true)?;
    announce(tx, address, json!({ "type": "created", "who": who, "nick": nick }), None)?;
    let mut this = rooms::describe(tx, address, &room)?;
    this["role"] = Role::Owner.as_str().into();
    Ok(this)
}

fn join(
    tx: &mut Tx,
    address: &Address,
    who: &Address,
    stanza: &Stanza,
    limit: u32,
) -> Result<Value> {
    let room = rooms::get(tx, address)?;
    let nick = match stanza.text("nick", MAX_NICK)?.map(str::trim) {
        Some(nick) if !nick.is_empty() => nick.to_owned(),
        _ if tx.is_local(who) => accounts::nick(tx, who)?,
        _ => who.local().to_owned(),
    };
    let known = rooms::member(tx, address, who)?;
    let role = match &known {
        Some(member) if member.role == Role::Banned => {
            return Err(Error::forbidden("you are banned from this room"));
        }
        Some(member) => member.role,
        None => {
            let invited = rooms::take_invite(tx, address, who)?;
            if room.invite_only && !invited {
                return Err(Error::forbidden("this room is by invitation only"));
            }
            if rooms::count(tx, address)? >= limit {
                return Err(Error::forbidden("the room is full"));
            }
            Role::Member
        }
    };
    rooms::set_member(tx, address, &Member { address: who.clone(), nick: nick.clone(), role })?;
    if tx.is_local(who) {
        log::set_joined(tx, who, address, true)?;
    }
    if known.is_none() {
        announce(tx, address, json!({ "type": "joined", "who": who, "nick": nick }), None)?;
    }
    let mut this = rooms::describe(tx, address, &room)?;
    this["role"] = role.as_str().into();
    Ok(this)
}

fn leave(tx: &mut Tx, address: &Address, who: &Address) -> Result<Value> {
    let member = ensure_member(tx, address, who)?;
    if member.role == Role::Owner && rooms::count_owners(tx, address)? == 1 {
        return Err(Error::conflict("the last owner must pass the room on or destroy it"));
    }
    rooms::remove_member(tx, address, who)?;
    announce(tx, address, json!({ "type": "left", "who": who, "nick": member.nick }), Some(who))?;
    Ok(Value::Null)
}

fn members(tx: &mut Tx, address: &Address, who: &Address) -> Result<Value> {
    rooms::get(tx, address)?;
    let me = ensure_member(tx, address, who)?;
    let mut list = rooms::members(tx, address)?;
    if me.role >= Role::Admin {
        list.extend(rooms::banned(tx, address)?);
    }
    let list = list
        .into_iter()
        .map(|m| json!({ "address": m.address, "nick": m.nick, "role": m.role.as_str() }));
    Ok(list.collect())
}

fn configure(tx: &mut Tx, address: &Address, who: &Address, stanza: &Stanza) -> Result<Value> {
    let mut room = rooms::get(tx, address)?;
    let me = ensure_member(tx, address, who)?;
    if me.role < Role::Admin {
        return Err(Error::forbidden("only admins may change the settings"));
    }
    merge(&mut room, stanza)?;
    rooms::update(tx, address, &room)?;
    let this = rooms::describe(tx, address, &room)?;
    announce(
        tx,
        address,
        json!({ "type": "config", "by": who, "nick": me.nick, "this": this }),
        None,
    )?;
    Ok(this)
}

fn set_role(tx: &mut Tx, address: &Address, who: &Address, stanza: &Stanza) -> Result<Value> {
    rooms::get(tx, address)?;
    let me = ensure_member(tx, address, who)?;
    let whom = stanza.address("this")?;
    if !whom.is_user() {
        return Err(Error::bad_request("data.this must be an account"));
    }
    let reason = stanza.text("reason", MAX_TOPIC)?.map(str::to_owned);
    let known = rooms::member(tx, address, &whom)?;
    let old = known.as_ref().map(|m| m.role);
    // `none` removes a member or lifts a ban.
    let new = match stanza.require("role")? {
        "none" => None,
        role => Some(Role::parse(role)?),
    };
    if me.role < Role::Admin || whom == *who {
        return Err(Error::forbidden("you may not change this role"));
    }
    if me.role < Role::Owner && (old >= Some(me.role) || new >= Some(me.role)) {
        return Err(Error::forbidden("you may only manage those below you"));
    }
    let present = old > Some(Role::Banned);
    if !present && new > Some(Role::Banned) {
        return Err(Error::not_found(format!("{whom} is not in the room")));
    }
    if old == new {
        return Ok(Value::Null);
    }
    let nick = known.map_or_else(|| whom.local().to_owned(), |m| m.nick);
    let what = match new {
        None => {
            rooms::remove_member(tx, address, &whom)?;
            if present { "kicked" } else { "unbanned" }
        }
        Some(role) => {
            rooms::set_member(
                tx,
                address,
                &Member { address: whom.clone(), nick: nick.clone(), role },
            )?;
            rooms::take_invite(tx, address, &whom)?;
            if role == Role::Banned { "banned" } else { "role" }
        }
    };
    let notice = json!({
        "type": what,
        "who": whom,
        "nick": nick,
        "by": who,
        "role": new.map(Role::as_str),
        "reason": reason,
    });
    let gone = present && matches!(what, "kicked" | "banned");
    announce(tx, address, notice, gone.then_some(&whom))?;
    Ok(Value::Null)
}

fn invite(tx: &mut Tx, address: &Address, who: &Address, stanza: &Stanza) -> Result<Value> {
    let room = rooms::get(tx, address)?;
    let me = ensure_member(tx, address, who)?;
    let whom = stanza.address("this")?;
    if !whom.is_user() {
        return Err(Error::bad_request("data.this must be an account"));
    }
    if me.role < if room.invite_only { Role::Admin } else { Role::Member } {
        return Err(Error::forbidden("you may not invite to this room"));
    }
    match rooms::member(tx, address, &whom)?.map(|m| m.role) {
        Some(Role::Banned) => return Err(Error::forbidden(format!("{whom} is banned"))),
        Some(_) => return Err(Error::conflict(format!("{whom} is in the room already"))),
        None => {}
    }
    if tx.is_local(&whom) {
        accounts::ensure(tx, &whom)?;
    }
    rooms::invite(tx, address, &whom)?;
    let time = now_ms();
    let data = json!({
        "author": who,
        "nick": me.nick,
        "name": room.name,
        "topic": room.topic,
        "this": stanza.text("note", MAX_TOPIC)?,
    });
    let mut notification = Stanza::new(Kind::Notification, INVITE, data).from(address);
    notification.time = Some(format_time(time));
    deliver(tx, &whom, Event::Invite, &notification, time)?;
    Ok(Value::Null)
}

fn destroy(tx: &mut Tx, address: &Address, who: &Address) -> Result<Value> {
    rooms::get(tx, address)?;
    let me = ensure_member(tx, address, who)?;
    if me.role < Role::Owner {
        return Err(Error::forbidden("only an owner may destroy the room"));
    }
    announce(tx, address, json!({ "type": "destroyed", "by": who, "nick": me.nick }), None)?;
    rooms::destroy(tx, address)?;
    Ok(Value::Null)
}

// ---- The member's side --------------------------------------------------------------------------

/// A stanza from a room of another server to an account of this one.
pub async fn receive(app: &Arc<App>, target: &Address, mut stanza: Stanza) -> Result<Stanza> {
    let event = match (stanza.kind, stanza.schema.as_str()) {
        (Kind::Message, "jmpp:message#typing") => {
            let (account, room) = (target.clone(), stanza.source.clone());
            let joined = app
                .store
                .read(move |conn| match room {
                    Some(room) => log::is_joined(conn, &account, &room),
                    None => Ok(false),
                })
                .await?;
            let ack = Stanza::ack(&stanza.id, 0, now_ms());
            if joined {
                app.hub.push(target, stanza);
            }
            return Ok(ack);
        }
        (Kind::Message, _) => classify(&stanza)?,
        (Kind::Notification, NOTICE) => Event::Notice,
        (Kind::Notification, INVITE) => Event::Invite,
        _ => return Err(Error::unsupported("rooms do not send this")),
    };
    let time = stanza.time.as_deref().and_then(parse_time).unwrap_or(i64::MAX).min(now_ms());
    stanza.time = Some(format_time(time));
    let target = target.clone();
    app.write(move |tx| {
        accounts::ensure(tx, &target)?;
        to_member(tx, &target, event, &stanza, time)?;
        Ok(Stanza::ack(&stanza.id, 0, time))
    })
    .await
}

fn to_member(
    tx: &mut Tx,
    account: &Address,
    event: Event,
    stanza: &Stanza,
    time: i64,
) -> Result<()> {
    let room = stanza.source.clone().ok_or_else(|| Error::bad_request("source is missing"))?;
    let joined = log::is_joined(tx, account, &room)?;
    if event == Event::Invite {
        let author = stanza.author().unwrap_or_else(|| room.clone());
        if joined {
            return Ok(());
        }
        if contacts::is_blocked(tx, account, &author)? || contacts::is_blocked(tx, account, &room)?
        {
            return Err(Error::forbidden(format!("{account} does not accept your invitations")));
        }
    } else if !joined {
        return Err(Error::forbidden(format!("{account} is not in the room")));
    }
    record(tx, account, &room, event, stanza, time, Trust::Room)?;
    if event == Event::Notice {
        let about_me = stanza.str("who") == Some(account.as_str());
        match stanza.str("type") {
            Some("left") if about_me => {
                log::set_joined(tx, account, &room, false)?;
                log::hide(tx, account, &room)?;
            }
            Some("kicked" | "banned") if about_me => log::set_joined(tx, account, &room, false)?,
            Some("destroyed") => log::set_joined(tx, account, &room, false)?,
            _ => {}
        }
    }
    Ok(())
}

/// Asks a room of another server on behalf of a local account.
pub async fn forward(app: &Arc<App>, sender: &Sender, mut stanza: Stanza) -> Result<Stanza> {
    sender.local()?;
    let room = stanza.target.clone().ok_or_else(|| Error::bad_request("target is missing"))?;
    let account = sender.address.clone();
    if stanza.schema != "jmpp:room#join" {
        return app.federation.ask(stanza).await;
    }
    // Remember the membership first: what is said in the room may outrun the answer.
    let (who, whither) = (account.clone(), room.clone());
    let (before, nick) = app
        .write(move |tx| {
            let before = log::is_joined(tx, &who, &whither)?;
            log::set_joined(tx, &who, &whither, true)?;
            Ok((before, accounts::nick(tx, &who)?))
        })
        .await?;
    stanza.data.entry("nick").or_insert_with(|| nick.into());
    let answer = app.federation.ask(stanza).await;
    if answer.is_err() && !before {
        app.write(move |tx| {
            log::set_joined(tx, &account, &room, false)?;
            log::hide(tx, &account, &room)
        })
        .await?;
    }
    answer
}
