//! Messages and everything that refers to them (JEP-040000).

use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::{Sender, room};
use crate::{
    address::Address,
    app::App,
    error::{Error, Result},
    stanza::{MAX_ID, Stanza, format_time, now_ms, parse_time},
    store::{
        Tx, accounts, contacts, files,
        log::{self, Event},
        outbox,
    },
};

const MAX_FILES: usize = 10;
const MAX_REACTIONS: usize = 5;
const MAX_REACTION: usize = 32;

/// What recording a stanza in a log has come to.
pub enum Recorded {
    New {
        seq: u64,
        time: i64,
    },
    /// The very same stanza has been recorded before.
    Known {
        seq: u64,
        time: i64,
    },
    /// Nothing worth recording, like marking read what is read already.
    Ignored,
}

/// How much the log believes the stanza.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    /// From the author; what it refers to must exist.
    Author,
    /// From the author, but this log may miss what it refers to.
    Relayed,
    /// The room has checked permissions already.
    Room,
}

pub fn classify(stanza: &Stanza) -> Result<Event> {
    Ok(match stanza.schema.as_str() {
        "jmpp:message" => Event::Message,
        "jmpp:message#edit" => Event::Edit,
        "jmpp:message#retract" => Event::Retract,
        "jmpp:message#react" => Event::React,
        "jmpp:message#read" => Event::Read,
        schema if schema.starts_with("jmpp:") || !schema.contains(':') || schema.len() > 128 => {
            return Err(Error::unsupported(format!("unknown structure of a message: {schema}")));
        }
        _ => Event::Other,
    })
}

pub async fn send(app: &Arc<App>, sender: &Sender, mut stanza: Stanza) -> Result<Stanza> {
    let target = stanza.target.clone().ok_or_else(|| Error::bad_request("target is missing"))?;
    if target.is_server() {
        return Err(Error::bad_request("messages go to accounts and rooms"));
    }
    if stanza.schema == "jmpp:message#typing" {
        return typing(app, sender, target, stanza).await;
    }
    let event = classify(&stanza)?;
    validate(event, &mut stanza, target.is_room())?;

    // Reading is nobody's business in a room.
    let private = event == Event::Read && target.is_room();
    if target.is_room() && !private {
        if app.config.is_local(&target) {
            let author = sender.address.clone();
            return app.write(move |tx| room::post(tx, &target, &author, event, stanza)).await;
        }
        let (account, room) = (sender.address.clone(), target.clone());
        let joined = app.store.read(move |conn| log::is_joined(conn, &account, &room)).await?;
        if !joined {
            return Err(Error::forbidden(format!("you are not in {target}")));
        }
        return app.federation.ask(stanza).await;
    }

    let sender = sender.clone();
    app.write(move |tx| {
        let id = stanza.id.clone();
        let recorded = if sender.session.is_some() {
            from_local(tx, &sender.address, &target, event, stanza, private)?
        } else {
            let time = stanza.time.as_deref().and_then(parse_time).unwrap_or(i64::MAX);
            let time = time.min(now_ms());
            stanza.time = Some(format_time(time));
            to_local(tx, &sender.address, &target, event, &stanza, time)?
        };
        Ok(match recorded {
            Recorded::New { seq, time } | Recorded::Known { seq, time } => {
                Stanza::ack(&id, seq, time)
            }
            Recorded::Ignored => Stanza::ack(&id, 0, now_ms()),
        })
    })
    .await
}

fn from_local(
    tx: &mut Tx,
    source: &Address,
    target: &Address,
    event: Event,
    mut stanza: Stanza,
    private: bool,
) -> Result<Recorded> {
    let time = now_ms();
    stanza.time = Some(format_time(time));
    if contacts::is_blocked(tx, source, target)? {
        return Err(Error::forbidden(format!("you have blocked {target}")));
    }
    if tx.is_local(target) && !private {
        accounts::ensure(tx, target)?;
    }
    if event == Event::Retract {
        remove_files(tx, source, target, &stanza)?;
    }
    let recorded = record(tx, source, target, event, &stanza, time, Trust::Author)?;
    if matches!(recorded, Recorded::New { .. }) && source != target && !private {
        if tx.is_local(target) {
            to_local(tx, source, target, event, &stanza, time)?;
        } else {
            outbox::push(tx, target, &stanza)?;
        }
    }
    Ok(recorded)
}

fn to_local(
    tx: &mut Tx,
    source: &Address,
    target: &Address,
    event: Event,
    stanza: &Stanza,
    time: i64,
) -> Result<Recorded> {
    accounts::ensure(tx, target)?;
    if contacts::is_blocked(tx, target, source)? {
        return Err(Error::forbidden(format!("{target} does not accept your messages")));
    }
    record(tx, target, source, event, stanza, time, Trust::Relayed)
}

/// Writes a stanza into one log and applies it to the message it refers to.
pub fn record(
    tx: &mut Tx,
    owner: &Address,
    peer: &Address,
    event: Event,
    stanza: &Stanza,
    time: i64,
    trust: Trust,
) -> Result<Recorded> {
    let author = stanza.author().ok_or_else(|| Error::bad_request("the author is unknown"))?;
    if let Some(entry) = log::find(tx, owner, peer, &stanza.id)? {
        if entry.author != author {
            return Err(Error::conflict("this id is taken in the conversation"));
        }
        return Ok(Recorded::Known { seq: entry.seq, time: entry.time });
    }
    if event == Event::Read {
        // Anything in the history can be read, notices and invitations included.
        let reference = stanza.require("ref")?;
        let Some(entry) = log::find(tx, owner, peer, reference)? else {
            if trust == Trust::Author {
                return Err(Error::not_found("data.ref names an unknown stanza"));
            }
            return Ok(Recorded::Ignored);
        };
        if !log::mark_read(tx, owner, peer, author == *owner, entry.seq, reference)? {
            return Ok(Recorded::Ignored);
        }
        log::forget_reads(tx, owner, peer, &author)?;
    }
    if matches!(event, Event::Edit | Event::Retract | Event::React) {
        let reference = stanza.require("ref")?;
        let Some((entry, mut original)) = log::message(tx, owner, peer, reference)? else {
            if trust == Trust::Author {
                return Err(Error::not_found("data.ref names an unknown message"));
            }
            return Ok(Recorded::Ignored);
        };
        let state = original.state.get_or_insert_default();
        let retracted = state.contains_key("retracted");
        if retracted && matches!(event, Event::Edit | Event::React) {
            return Err(Error::gone("the message has been retracted"));
        }
        let own = entry.author == author;
        match event {
            Event::Edit => {
                if !own {
                    return Err(Error::forbidden("only the author may edit a message"));
                }
                state.insert("edited".into(), format_time(time).into());
                for key in ["this", "mime"] {
                    if let Some(value) = stanza.data.get(key) {
                        original.data.insert(key.into(), value.clone());
                    }
                }
                log::rewrite(tx, owner, entry.seq, &original)?;
                log::supersede(tx, owner, peer, Event::Edit, reference, None)?;
            }
            Event::Retract => {
                if !own && trust != Trust::Room {
                    return Err(Error::forbidden("only the author may retract a message"));
                }
                if retracted {
                    return Ok(Recorded::Ignored);
                }
                state.clear();
                state.insert("retracted".into(), format_time(time).into());
                original.data.retain(|key, _| matches!(key.as_str(), "type" | "author" | "nick"));
                log::rewrite(tx, owner, entry.seq, &original)?;
                log::supersede(tx, owner, peer, Event::Edit, reference, None)?;
                log::supersede(tx, owner, peer, Event::React, reference, None)?;
            }
            Event::React => {
                react(state, &author, stanza);
                log::rewrite(tx, owner, entry.seq, &original)?;
                log::supersede(tx, owner, peer, Event::React, reference, Some(&author))?;
            }
            _ => {}
        }
    }
    let seq = log::append(tx, owner, peer, event, stanza, time)?;
    Ok(Recorded::New { seq, time })
}

/// Replaces the reactions of one author: `{"👍": ["alice@example.org"]}`.
fn react(state: &mut Map<String, Value>, author: &Address, stanza: &Stanza) {
    let mut reactions = match state.remove("reactions") {
        Some(Value::Object(reactions)) => reactions,
        _ => Map::new(),
    };
    for authors in reactions.values_mut().filter_map(Value::as_array_mut) {
        authors.retain(|value| value.as_str() != Some(author.as_str()));
    }
    let chosen = stanza.data.get("this").and_then(Value::as_array).into_iter().flatten();
    for reaction in chosen.filter_map(Value::as_str) {
        let authors = reactions.entry(reaction).or_insert_with(|| json!([]));
        if let Some(authors) = authors.as_array_mut() {
            authors.push(author.as_str().into());
        }
    }
    reactions.retain(|_, authors| authors.as_array().is_some_and(|list| !list.is_empty()));
    if !reactions.is_empty() {
        state.insert("reactions".into(), reactions.into());
    }
}

/// Taking a message back takes the attachments back, too.
pub fn remove_files(tx: &mut Tx, author: &Address, peer: &Address, stanza: &Stanza) -> Result<()> {
    let owner = if tx.is_local(peer) && peer.is_room() { peer } else { author };
    let Some((entry, original)) = log::message(tx, owner, peer, stanza.require("ref")?)? else {
        return Ok(());
    };
    let attached = original.data.get("files").and_then(Value::as_array).into_iter().flatten();
    for url in attached.filter_map(|file| file.get("url")?.as_str()) {
        files::remove_by_url(tx, &entry.author, url)?;
    }
    Ok(())
}

fn validate(event: Event, stanza: &mut Stanza, to_room: bool) -> Result<()> {
    match event {
        Event::Message => {
            let has_text = stanza.str("this").is_some_and(|text| !text.trim().is_empty());
            let has_files = validate_files(stanza)?;
            if !has_text && !has_files {
                return Err(Error::bad_request("the message is empty"));
            }
            check_mime(stanza)?;
            if stanza.text("reply", MAX_ID)?.is_some_and(str::is_empty) {
                return Err(Error::bad_request("data.reply is empty"));
            }
            let kind = match stanza.str("type") {
                _ if to_room => "groupchat",
                Some("normal") => "normal",
                None | Some("chat") => "chat",
                _ => return Err(Error::bad_request("data.type must be chat, groupchat or normal")),
            };
            stanza.data.insert("type".into(), kind.into());
        }
        Event::Edit => {
            stanza.require("ref")?;
            stanza.require("this")?;
            check_mime(stanza)?;
        }
        Event::Retract | Event::Read => {
            stanza.require("ref")?;
        }
        Event::React => {
            stanza.require("ref")?;
            let valid = |value: &Value| {
                value.as_str().is_some_and(|text| {
                    !text.is_empty()
                        && text.len() <= MAX_REACTION
                        && !text.chars().any(|c| c.is_control() || c.is_whitespace())
                })
            };
            let ok = stanza
                .data
                .get("this")
                .and_then(Value::as_array)
                .is_some_and(|list| list.len() <= MAX_REACTIONS && list.iter().all(valid));
            if !ok {
                return Err(Error::bad_request(format!(
                    "data.this must be a list of at most {MAX_REACTIONS} reactions"
                )));
            }
        }
        _ => {}
    }
    Ok(())
}

fn check_mime(stanza: &Stanza) -> Result<()> {
    match stanza.data.get("mime").map(Value::as_str) {
        None | Some(Some("text/plain" | "text/markdown")) => Ok(()),
        _ => Err(Error::bad_request("data.mime must be text/plain or text/markdown")),
    }
}

fn validate_files(stanza: &Stanza) -> Result<bool> {
    let Some(files) = stanza.data.get("files") else {
        return Ok(false);
    };
    let valid = |file: &Value| {
        let text = |key: &str, max: usize| {
            file.get(key)
                .and_then(Value::as_str)
                .is_some_and(|text| !text.is_empty() && text.len() <= max)
        };
        let web = file.get("url").and_then(Value::as_str).is_some_and(|url| {
            url::Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
        });
        web && text("url", 2048)
            && text("name", 255)
            && text("mime", 127)
            && file.get("size").is_some_and(Value::is_u64)
    };
    match files.as_array() {
        Some(list) if list.len() <= MAX_FILES && list.iter().all(valid) => Ok(!list.is_empty()),
        _ => Err(Error::bad_request(format!(
            "data.files must be a list of at most {MAX_FILES} objects with url, name, mime and size"
        ))),
    }
}

/// Passes a typing notification on to whoever is online.
async fn typing(
    app: &Arc<App>,
    sender: &Sender,
    target: Address,
    stanza: Stanza,
) -> Result<Stanza> {
    if !matches!(stanza.str("this"), Some("composing" | "paused")) {
        return Err(Error::bad_request("data.this must be composing or paused"));
    }
    let author = sender.address.clone();
    app.write(move |tx| {
        let ack = Stanza::ack(&stanza.id, 0, now_ms());
        if tx.is_local(&target) && target.is_room() {
            room::typing(tx, &target, &author, stanza)?;
        } else if target != author
            && !contacts::is_blocked(tx, &target, &author)?
            && !contacts::is_blocked(tx, &author, &target)?
        {
            tx.effects.live.push((target, stanza));
        }
        Ok(ack)
    })
    .await
}
