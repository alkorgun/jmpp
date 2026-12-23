//! Requests that are answered on the spot (JEP-060000).

use std::sync::Arc;

use serde_json::{Value, json};

use super::{Sender, contacts as handshake, is_set, room};
use crate::{
    address::Address,
    app::App,
    auth,
    error::{Error, Result},
    stanza::{Kind, Stanza},
    store::{
        Tx, accounts, contacts, files, log,
        rooms::{self, Role},
    },
};

const MAX_NAME: usize = 64;
const MAX_BIO: usize = 500;
const MAX_PAGE: u64 = 100;

/// Structures that this server understands, as told by `jmpp:info`.
const FEATURES: &[&str] = &[
    "jmpp:account",
    "jmpp:archive",
    "jmpp:bin:request",
    "jmpp:bin:send",
    "jmpp:block",
    "jmpp:inbox",
    "jmpp:info",
    "jmpp:message",
    "jmpp:ping",
    "jmpp:presence",
    "jmpp:profile",
    "jmpp:room",
    "jmpp:roster",
    "jmpp:session",
];

pub async fn handle(app: &Arc<App>, sender: &Sender, stanza: Stanza) -> Result<Stanza> {
    let set = is_set(&stanza)?;
    if stanza.target.as_ref().is_some_and(|target| !app.config.is_local(target)) {
        return match stanza.schema.as_str() {
            schema if schema.starts_with("jmpp:room#") => room::forward(app, sender, stanza).await,
            "jmpp:ping" | "jmpp:info" | "jmpp:profile" | "jmpp:archive" if !set => {
                sender.local()?;
                app.federation.ask(stanza).await
            }
            _ => Err(Error::bad_request("this request cannot be sent to another server")),
        };
    }

    let this = match (stanza.schema.as_str(), set) {
        ("jmpp:ping", false) => Value::Null,
        ("jmpp:info", false) => info(app, sender, &stanza).await?,
        ("jmpp:room#list", false) => app.store.read(rooms::listed).await?.into(),
        ("jmpp:profile", false) => {
            let who = stanza.target.clone().filter(Address::is_user);
            let who = who.unwrap_or_else(|| sender.address.clone());
            app.store.read(move |conn| accounts::profile(conn, &who)).await?
        }
        ("jmpp:archive", false) => archive(app, sender, &stanza).await?,
        (schema, _) if schema.starts_with("jmpp:room#") => {
            return room::answer(app, sender, stanza).await;
        }
        _ => own(app, sender, &stanza, set).await?,
    };
    Ok(stanza.result(this))
}

/// Requests about the account of the sender.
async fn own(app: &Arc<App>, sender: &Sender, stanza: &Stanza, set: bool) -> Result<Value> {
    let session = sender.local()?.to_owned();
    let who = sender.address.clone();
    if stanza.target.as_ref().is_some_and(|target| *target != who && !target.is_server()) {
        return Err(Error::forbidden("this is not your account"));
    }
    let store = &app.store;
    match (stanza.schema.as_str(), set) {
        ("jmpp:roster", false) => {
            Ok(store.read(move |conn| contacts::list(conn, &who)).await?.into())
        }
        ("jmpp:roster", true) => {
            let contact = stanza.address("contact")?;
            let name = stanza.text("name", MAX_NAME)?.map(str::trim).filter(|n| !n.is_empty());
            let name = name.map(str::to_owned);
            app.write(move |tx| {
                if !contacts::rename(tx, &who, &contact, name.as_deref())? {
                    return Err(Error::not_found(format!("{contact} is not in your contact list")));
                }
                handshake::announce(tx, &who, &contact, Some("renamed"));
                Ok(Value::Null)
            })
            .await
        }
        ("jmpp:block", false) => {
            Ok(store.read(move |conn| contacts::blocked(conn, &who)).await?.into())
        }
        ("jmpp:block#add", true) => {
            let whom = stanza.address("this")?;
            if whom == who {
                return Err(Error::bad_request("you cannot block yourself"));
            }
            app.write(move |tx| {
                if whom.is_user() {
                    handshake::take(tx, &who, &whom, handshake::Step::Unsubscribed, None)?;
                }
                contacts::block(tx, &who, &whom)?;
                Ok(Value::Null)
            })
            .await
        }
        ("jmpp:block#remove", true) => {
            let whom = stanza.address("this")?;
            app.write(move |tx| contacts::unblock(tx, &who, &whom)).await?;
            Ok(Value::Null)
        }
        ("jmpp:inbox", false) => Ok(store.read(move |conn| log::inbox(conn, &who)).await?.into()),
        ("jmpp:inbox#close", true) => {
            let with = stanza.address("with")?;
            app.write(move |tx| log::hide(tx, &who, &with)).await?;
            Ok(Value::Null)
        }
        ("jmpp:profile", true) => set_profile(app, who, stanza).await,
        ("jmpp:session", false) => {
            Ok(store.read(move |conn| accounts::sessions(conn, &who, &session)).await?.into())
        }
        ("jmpp:session#close", true) => {
            let id = stanza.require("this")?.to_owned();
            let (account, victim) = (who.clone(), id.clone());
            if !app.write(move |tx| accounts::close_session(tx, &account, &victim)).await? {
                return Err(Error::not_found("there is no such session"));
            }
            app.hub.close(&who, &id);
            Ok(Value::Null)
        }
        ("jmpp:account#password", true) => change_password(app, who, session, stanza).await,
        _ => Err(Error::unsupported(format!("unknown request: {}", stanza.schema))),
    }
}

async fn info(app: &Arc<App>, sender: &Sender, stanza: &Stanza) -> Result<Value> {
    let target = stanza.target.clone().unwrap_or_else(|| app.config.server_address());
    if target.is_server() {
        return Ok(json!({
            "kind": "server",
            "name": "jmppd",
            "version": env!("CARGO_PKG_VERSION"),
            "features": FEATURES,
        }));
    }
    let who = sender.address.clone();
    app.store
        .read(move |conn| {
            if target.is_user() {
                accounts::ensure(conn, &target)?;
                return Ok(json!({ "kind": "account" }));
            }
            let room = rooms::get(conn, &target)?;
            let role = rooms::member(conn, &target, &who)?.map(|m| m.role);
            if room.invite_only && !room.listed && role.is_none_or(|role| role == Role::Banned) {
                // Do not tell outsiders that a private room exists.
                return Err(Error::not_found(format!("there is no {target}")));
            }
            let mut this = rooms::describe(conn, &target, &room)?;
            this["kind"] = "room".into();
            this["role"] = role.map(Role::as_str).into();
            Ok(this)
        })
        .await
}

/// A page of history: of a room if the request is addressed to one, else of one's own log.
async fn archive(app: &Arc<App>, sender: &Sender, stanza: &Stanza) -> Result<Value> {
    let before = stanza.text("before", crate::stanza::MAX_ID)?.map(str::to_owned);
    let limit = stanza.data.get("limit").and_then(Value::as_u64).unwrap_or(50);
    let limit = limit.clamp(1, MAX_PAGE) as usize;
    let who = sender.address.clone();
    let room = stanza.target.clone().filter(Address::is_room);
    let with = match room {
        Some(_) => None,
        None => {
            sender.local()?;
            Some(stanza.address("with")?)
        }
    };
    app.store
        .read(move |conn| {
            let (page, more) = match (&room, &with) {
                (Some(room), _) => {
                    rooms::get(conn, room)?;
                    rooms::member(conn, room, &who)?
                        .filter(|member| member.role > Role::Banned)
                        .ok_or_else(|| Error::forbidden(format!("you are not in {room}")))?;
                    let (mut page, more) =
                        log::history(conn, room, room, before.as_deref(), limit)?;
                    // Positions in the log of the room mean nothing to its members.
                    page.iter_mut().for_each(|stanza| stanza.seq = None);
                    (page, more)
                }
                (None, Some(with)) => log::history(conn, &who, with, before.as_deref(), limit)?,
                (None, None) => return Err(Error::bad_request("data.with is missing")),
            };
            Ok(json!({ "stanzas": page, "more": more }))
        })
        .await
}

async fn set_profile(app: &Arc<App>, who: Address, stanza: &Stanza) -> Result<Value> {
    let mut changes = Vec::new();
    for (field, max) in [("name", MAX_NAME), ("bio", MAX_BIO), ("avatar", 2048)] {
        if stanza.data.contains_key(field) {
            let value = stanza.text(field, max)?.map(str::trim).filter(|value| !value.is_empty());
            changes.push((field, value.map(str::to_owned)));
        }
    }
    app.write(move |tx| {
        for (field, value) in changes {
            if field == "avatar" {
                replace_avatar(tx, &who, value.as_deref())?;
            }
            accounts::set_profile(tx, &who, field, value.as_deref())?;
        }
        let profile = accounts::profile(tx, &who)?;
        let changed =
            Stanza::new(Kind::Notification, "jmpp:notify:profile", json!({ "this": profile }));
        let changed = changed.from(&who);
        let contacts = contacts::mutual(tx, &who)?;
        for target in contacts.iter().filter(|c| c.domain() == who.domain()).chain([&who]) {
            tx.effects.live.push((target.clone(), changed.clone().to(target)));
        }
        Ok(profile)
    })
    .await
}

/// Avatars must be uploaded here: a foreign URL would let its owner watch who looks.
fn replace_avatar(tx: &mut Tx, who: &Address, new: Option<&str>) -> Result<()> {
    if let Some(url) = new {
        let file = match files::id_from_url(tx.site, url) {
            Some(id) => files::get(tx, id)?,
            None => None,
        };
        let ok = file.is_some_and(|(file, _, _)| {
            file.owner == *who && file.purpose == "avatar" && file.hash.is_some()
        });
        if !ok {
            return Err(Error::bad_request(
                "data.avatar must be the URL of an avatar you have uploaded",
            ));
        }
    }
    let old = accounts::profile(tx, who)?;
    match old["avatar"].as_str() {
        Some(url) if Some(url) != new => files::remove_by_url(tx, who, url),
        _ => Ok(()),
    }
}

async fn change_password(
    app: &Arc<App>,
    who: Address,
    session: String,
    stanza: &Stanza,
) -> Result<Value> {
    app.logins.check(&format!("account {who}"))?;
    let (old, new) = (stanza.require("old")?.to_owned(), stanza.require("new")?.to_owned());
    auth::check_password(&new)?;
    let account = who.clone();
    let hash = app.store.read(move |conn| accounts::password(conn, &account)).await?;
    if !app.verify_password(old, hash).await? {
        return Err(Error::forbidden("the old password is wrong"));
    }
    let new_hash = app.hash_password(new).await?;
    let account = who.clone();
    let closed = app
        .write(move |tx| {
            accounts::set_password(tx, &account, &new_hash)?;
            accounts::close_others(tx, &account, &session)
        })
        .await?;
    for id in closed {
        app.hub.close(&who, &id);
    }
    Ok(Value::Null)
}
