//! What happens to a stanza once it is known who has sent it.

pub mod bin;
pub mod contacts;
pub mod iq;
pub mod message;
pub mod presence;
pub mod room;

use std::sync::Arc;

use serde_json::Value;

use crate::{
    address::Address,
    app::App,
    error::{Error, Result},
    stanza::{Kind, Stanza, parse_time},
    store::{Tx, accounts::Session, contacts as roster, log, rooms},
};

/// The authenticated origin of a stanza.
#[derive(Clone, Debug)]
pub struct Sender {
    pub address: Address,
    /// `None` if the stanza has come from another server.
    pub session: Option<String>,
}

impl Sender {
    /// Fails for remote senders: some requests are about one's own account only.
    pub fn local(&self) -> Result<&str> {
        self.session.as_deref().ok_or_else(|| Error::forbidden("not available to other servers"))
    }
}

/// Handles a stanza from a client and returns the answer.
pub async fn submit(app: &Arc<App>, session: &Session, mut stanza: Stanza) -> Stanza {
    let id = stanza.id.clone();
    let target = stanza.target.clone();
    stanza.sanitize();
    stanza.source = Some(session.account.clone());
    let sender = Sender { address: session.account.clone(), session: Some(session.id.clone()) };
    let result = match stanza.check_id() {
        Ok(()) => dispatch(app, &sender, stanza).await,
        Err(error) => Err(error),
    };
    result.unwrap_or_else(|error| {
        let source = target.unwrap_or_else(|| app.config.server_address());
        error.into_stanza(&id, Some(&source)).to(&session.account)
    })
}

async fn dispatch(app: &Arc<App>, sender: &Sender, stanza: Stanza) -> Result<Stanza> {
    match stanza.kind {
        Kind::Message => message::send(app, sender, stanza).await,
        Kind::Presence => presence::handle(app, sender, stanza).await,
        Kind::Iq => iq::handle(app, sender, stanza).await,
        Kind::Bin => bin::handle(app, sender, stanza).await,
        Kind::Service | Kind::Notification | Kind::Error => {
            Err(Error::bad_request("only servers send stanzas of this type"))
        }
    }
}

/// Handles a stanza from another server, which has proven to be `origin`.
pub async fn inbound(app: &Arc<App>, origin: &str, stanza: Stanza) -> Stanza {
    let id = stanza.id.clone();
    let (source, target) = (stanza.source.clone(), stanza.target.clone());
    let answer = receive(app, origin, stanza).await;
    let mut answer = answer.unwrap_or_else(|error| error.into_stanza(&id, None));
    answer.source = target;
    answer.target = source;
    answer
}

async fn receive(app: &Arc<App>, origin: &str, mut stanza: Stanza) -> Result<Stanza> {
    stanza.check_id()?;
    let source = stanza.source.clone().ok_or_else(|| Error::bad_request("source is missing"))?;
    let target = stanza.target.clone().ok_or_else(|| Error::bad_request("target is missing"))?;
    if source.domain() != origin {
        return Err(Error::forbidden("a server may only speak for its own addresses"));
    }
    if !app.config.is_local(&target) {
        return Err(Error::not_found("this server does not relay"));
    }
    stanza.seq = None;
    stanza.state = None;
    if source.is_room() {
        return room::receive(app, &target, stanza).await;
    }
    stanza.time = stanza.time.take().filter(|time| parse_time(time).is_some());
    if stanza.kind == Kind::Message {
        stanza.data.remove("author");
        stanza.data.remove("nick");
    }
    let sender = Sender { address: source, session: None };
    dispatch(app, &sender, stanza).await
}

/// Another server will never accept this stanza, or has not for days.
pub fn undeliverable(tx: &mut Tx, stanza: &Stanza, error: &Error) -> Result<()> {
    let (Some(source), Some(target)) = (&stanza.source, &stanza.target) else {
        return Ok(());
    };
    tracing::debug!(%source, %target, reason = %error.reason, "undeliverable stanza");
    if source.is_room() {
        // The account is gone or has left while its server could not tell us.
        if matches!(error.code, 403 | 404) && rooms::member(tx, source, target)?.is_some() {
            room::drop_member(tx, source, target)?;
        }
        return Ok(());
    }
    match stanza.kind {
        Kind::Message if stanza.schema == "jmpp:message" => {
            log::bounce(tx, source, target, &stanza.id, error)
        }
        Kind::Presence if stanza.str("type") == Some("subscribe") => {
            if roster::state(tx, source, target)? == Some(roster::State::Outgoing) {
                roster::remove(tx, source, target)?;
                contacts::announce(tx, source, target, None);
            }
            let stanza = error.clone().into_stanza(&stanza.id, Some(target)).to(source);
            tx.effects.live.push((source.clone(), stanza));
            Ok(())
        }
        _ => Ok(()),
    }
}

/// `data.type` of an iq.
fn is_set(stanza: &Stanza) -> Result<bool> {
    match stanza.data.get("type").and_then(Value::as_str) {
        Some("get") => Ok(false),
        Some("set") => Ok(true),
        _ => Err(Error::bad_request("data.type of an iq must be get or set")),
    }
}
