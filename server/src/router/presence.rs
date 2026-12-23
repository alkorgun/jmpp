//! Presence: who is online, and what they say about it (JEP-050000).

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use serde_json::{Value, json};

use super::{
    Sender,
    contacts::{self as handshake, Step},
};
use crate::{
    address::Address,
    app::App,
    error::{Error, Result},
    hub::{Presence, Show},
    stanza::{Kind, Stanza, format_time, now_ms},
    store::{accounts, contacts},
};

const MAX_STATUS: usize = 200;
const MAX_NOTE: usize = 500;

fn stanza(data: Value) -> Stanza {
    Stanza::new(Kind::Presence, "jmpp:presence", data)
}

pub async fn handle(app: &Arc<App>, sender: &Sender, stanza: Stanza) -> Result<Stanza> {
    let ack = Stanza::ack(&stanza.id, 0, now_ms());
    let kind = stanza.require("type")?.to_owned();
    if stanza.schema != "jmpp:presence" {
        return Err(Error::unsupported("unknown structure of a presence"));
    }

    if let Some(step) = Step::parse(&kind) {
        let target =
            stanza.target.clone().ok_or_else(|| Error::bad_request("target is missing"))?;
        let note = stanza.text("this", MAX_NOTE)?.map(str::to_owned);
        let (who, is_local) = (sender.address.clone(), sender.session.is_some());
        app.write(move |tx| {
            if is_local {
                return handshake::take(tx, &who, &target, step, note.as_deref());
            }
            accounts::ensure(tx, &target)?;
            handshake::receive(tx, &target, &who, step, note.as_deref())
        })
        .await?;
        return Ok(ack);
    }

    match (&sender.session, stanza.target.clone()) {
        (Some(session), None) if kind == "available" => {
            let show = Show::parse(stanza.str("show").unwrap_or("online"))
                .ok_or_else(|| Error::bad_request("unknown data.show"))?;
            let text = stanza.text("this", MAX_STATUS)?.unwrap_or_default().trim().to_owned();
            if let Some(now) =
                app.hub.set_presence(&sender.address, session, Presence { show, text })
            {
                broadcast(app, &sender.address, Some(now)).await?;
            }
            Ok(ack)
        }
        (None, Some(target)) => {
            let (owner, contact) = (target.clone(), sender.address.clone());
            let friends =
                app.store.read(move |conn| contacts::state(conn, &owner, &contact)).await?
                    == Some(contacts::State::Mutual);
            match kind.as_str() {
                _ if !friends => Err(Error::forbidden("you are not contacts")),
                "probe" => current(app, &target).await,
                "available" | "unavailable" => {
                    app.hub.push(&target, stanza);
                    Ok(ack)
                }
                _ => Err(Error::bad_request("unknown data.type")),
            }
        }
        _ => Err(Error::bad_request("unknown data.type or superfluous target")),
    }
}

/// The presence of a local account as its contacts see it.
async fn current(app: &Arc<App>, account: &Address) -> Result<Stanza> {
    if let Some(presence) = app.hub.presence(account) {
        return Ok(stanza(presence.to_data()).from(account));
    }
    let who = account.clone();
    let last = app.store.read(move |conn| accounts::last_seen(conn, &who)).await?;
    Ok(stanza(json!({ "type": "unavailable", "last": last.map(format_time) })).from(account))
}

/// Tells the contacts of an account that its presence has changed; `None` is offline.
pub async fn broadcast(
    app: &Arc<App>,
    account: &Address,
    presence: Option<Presence>,
) -> Result<()> {
    let data = match presence {
        Some(presence) => presence.to_data(),
        None => json!({ "type": "unavailable", "last": format_time(now_ms()) }),
    };
    let stanza = stanza(data).from(account);
    let who = account.clone();
    let friends = app.store.read(move |conn| contacts::mutual(conn, &who)).await?;
    let mut remote: BTreeMap<&str, Vec<Stanza>> = BTreeMap::new();
    for contact in &friends {
        if app.config.is_local(contact) {
            app.hub.push(contact, stanza.clone().to(contact));
        } else {
            remote.entry(contact.domain()).or_default().push(stanza.clone().to(contact));
        }
    }
    for (domain, stanzas) in remote {
        app.federation.send_and_forget(app, domain, stanzas);
    }
    // The other devices of the account show it, too.
    app.hub.push(account, stanza.to(account));
    Ok(())
}

/// What a new stream starts with: the presence of every contact on this server. The presence of
/// the others follows as soon as their servers answer.
pub async fn snapshot(app: &Arc<App>, account: &Address) -> Result<Vec<Stanza>> {
    let who = account.clone();
    let friends = app.store.read(move |conn| contacts::mutual(conn, &who)).await?;
    let mut known = Vec::new();
    let mut remote: BTreeMap<String, Vec<Address>> = BTreeMap::new();
    if let Some(presence) = app.hub.presence(account) {
        known.push(stanza(presence.to_data()).from(account).to(account));
    }
    for contact in friends {
        if app.config.is_local(&contact) {
            known.push(current(app, &contact).await?.to(account));
        } else {
            remote.entry(contact.domain().to_owned()).or_default().push(contact);
        }
    }
    for contacts in remote.into_values() {
        tokio::spawn(probe(app.clone(), account.clone(), contacts));
    }
    Ok(known)
}

/// Asks one remote server about contacts of a local account.
async fn probe(app: Arc<App>, account: Address, contacts: Vec<Address>) {
    for batch in contacts.chunks(crate::federation::BATCH) {
        let probes = batch
            .iter()
            .map(|contact| stanza(json!({ "type": "probe" })).from(&account).to(contact))
            .collect();
        let Ok(answers) = app.federation.send(batch[0].domain(), probes).await else {
            return;
        };
        for (contact, answer) in batch.iter().zip(answers) {
            if answer.kind == Kind::Presence {
                app.hub.push(&account, answer.from(contact).to(&account));
            }
        }
    }
}

/// Two accounts have become contacts: let them see each other.
pub async fn greet(app: Arc<App>, account: Address, contact: Address) {
    if let Some(presence) = app.hub.presence(&account) {
        let hello = stanza(presence.to_data()).from(&account).to(&contact);
        if app.config.is_local(&contact) {
            app.hub.push(&contact, hello);
        } else {
            app.federation.send_and_forget(&app, contact.domain(), vec![hello]);
        }
    }
    if app.config.is_local(&contact) {
        if let Ok(theirs) = current(&app, &contact).await {
            app.hub.push(&account, theirs.to(&account));
        }
    } else {
        probe(app, account, vec![contact]).await;
    }
}

/// Keeps a device online for as long as it lives, and a little longer.
pub struct Guard {
    app: Arc<App>,
    account: Address,
    session: String,
}

impl Guard {
    pub fn new(app: Arc<App>, account: Address, session: String) -> Self {
        Self { app, account, session }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let Some(epoch) = self.app.hub.detach(&self.account, &self.session) else {
            return;
        };
        let (app, account, session) =
            (self.app.clone(), self.account.clone(), self.session.clone());
        let grace = Duration::from_secs(app.config.limits.presence_grace_seconds);
        tokio::spawn(async move {
            tokio::time::sleep(grace).await;
            let Some((before, after)) = app.hub.expire(&account, &session, epoch) else {
                return;
            };
            if after.is_none() {
                let who = account.clone();
                let _ = app.write(move |tx| accounts::touch(tx, &who)).await;
            }
            if after.as_ref() != Some(&before) {
                let _ = broadcast(&app, &account, after).await;
            }
        });
    }
}
