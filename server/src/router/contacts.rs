//! The handshake that makes two accounts contacts of each other (JEP-050000).

use serde_json::json;

use crate::{
    address::Address,
    error::{Error, Result},
    stanza::{Kind, Stanza},
    store::{
        Tx, accounts,
        contacts::{self, State},
        outbox,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Subscribe,
    Subscribed,
    Unsubscribed,
}

impl Step {
    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw {
            "subscribe" => Self::Subscribe,
            "subscribed" => Self::Subscribed,
            "unsubscribed" => Self::Unsubscribed,
            _ => return None,
        })
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Subscribe => "subscribe",
            Self::Subscribed => "subscribed",
            Self::Unsubscribed => "unsubscribed",
        }
    }
}

/// Tells the devices of an account that an entry of its contact list has changed.
pub fn announce(tx: &mut Tx, owner: &Address, contact: &Address, state: Option<&str>) {
    let data = json!({ "contact": contact, "state": state });
    let stanza = Stanza::new(Kind::Notification, "jmpp:notify:roster", data).to(owner);
    tx.effects.live.push((owner.clone(), stanza));
}

fn enter(
    tx: &mut Tx,
    owner: &Address,
    contact: &Address,
    state: State,
    note: Option<&str>,
) -> Result<()> {
    contacts::set_state(tx, owner, contact, state, note)?;
    let name = match state {
        State::Outgoing => "outgoing",
        State::Incoming => "incoming",
        State::Mutual => {
            tx.effects.befriended.push((owner.clone(), contact.clone()));
            "mutual"
        }
    };
    announce(tx, owner, contact, Some(name));
    Ok(())
}

/// A local account takes a step.
pub fn take(
    tx: &mut Tx,
    owner: &Address,
    contact: &Address,
    step: Step,
    note: Option<&str>,
) -> Result<()> {
    if !contact.is_user() || owner == contact {
        return Err(Error::bad_request("target must be another account"));
    }
    if tx.is_local(contact) && step != Step::Unsubscribed {
        accounts::ensure(tx, contact)?;
    }
    let mut send = step;
    match (step, contacts::state(tx, owner, contact)?) {
        (_, Some(State::Mutual)) if step != Step::Unsubscribed => return Ok(()),
        // Asking somebody who has asked already is saying yes.
        (Step::Subscribe | Step::Subscribed, Some(State::Incoming)) => {
            enter(tx, owner, contact, State::Mutual, None)?;
            send = Step::Subscribed;
        }
        (Step::Subscribe, _) => enter(tx, owner, contact, State::Outgoing, note)?,
        (Step::Subscribed, _) => return Err(Error::not_found(format!("{contact} has not asked"))),
        (Step::Unsubscribed, None) => return Ok(()),
        (Step::Unsubscribed, Some(_)) => {
            contacts::remove(tx, owner, contact)?;
            announce(tx, owner, contact, None);
        }
    }
    pass_on(tx, owner, contact, send, note)
}

fn pass_on(
    tx: &mut Tx,
    from: &Address,
    to: &Address,
    step: Step,
    note: Option<&str>,
) -> Result<()> {
    if tx.is_local(to) {
        return receive(tx, to, from, step, note);
    }
    let mut stanza =
        Stanza::new(Kind::Presence, "jmpp:presence", json!({ "type": step.as_str() })).from(from);
    if let Some(note) = note {
        stanza.data.insert("this".into(), note.into());
    }
    outbox::push(tx, to, &stanza)
}

/// Somebody has taken a step towards a local account.
pub fn receive(
    tx: &mut Tx,
    owner: &Address,
    contact: &Address,
    step: Step,
    note: Option<&str>,
) -> Result<()> {
    if contacts::is_blocked(tx, owner, contact)? {
        // Silence tells less than a refusal.
        return Ok(());
    }
    match (step, contacts::state(tx, owner, contact)?) {
        (Step::Subscribe, None | Some(State::Incoming)) => {
            enter(tx, owner, contact, State::Incoming, note)
        }
        (Step::Subscribe, Some(State::Outgoing)) => {
            enter(tx, owner, contact, State::Mutual, None)?;
            pass_on(tx, owner, contact, Step::Subscribed, None)
        }
        // The other side has forgotten; the answer is still yes.
        (Step::Subscribe, Some(State::Mutual)) => {
            pass_on(tx, owner, contact, Step::Subscribed, None)
        }
        (Step::Subscribed, Some(State::Outgoing)) => enter(tx, owner, contact, State::Mutual, None),
        (Step::Unsubscribed, Some(_)) => {
            contacts::remove(tx, owner, contact)?;
            announce(tx, owner, contact, None);
            Ok(())
        }
        _ => Ok(()),
    }
}
