//! Who is online right now, and how to reach them.
//!
//! Durable stanzas do not travel through the hub: it only says that a log has grown, and every
//! stream reads the log from its own position. Hence a slow stream cannot lose or reorder them.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use serde_json::{Value, json};
use tokio::sync::{broadcast, watch};

use crate::{address::Address, stanza::Stanza};

const PUSH_BUFFER: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Show {
    ExtendedAway,
    Away,
    #[default]
    Online,
    Chat,
    DoNotDisturb,
}

impl Show {
    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw {
            "xa" => Self::ExtendedAway,
            "away" => Self::Away,
            "online" => Self::Online,
            "chat" => Self::Chat,
            "dnd" => Self::DoNotDisturb,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ExtendedAway => "xa",
            Self::Away => "away",
            Self::Online => "online",
            Self::Chat => "chat",
            Self::DoNotDisturb => "dnd",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Presence {
    pub show: Show,
    pub text: String,
}

impl Presence {
    pub fn to_data(&self) -> Value {
        json!({ "type": "available", "show": self.show.as_str(), "this": self.text })
    }
}

#[derive(Clone, Debug)]
pub enum Push {
    Stanza(Arc<Stanza>),
    /// The session with this id is over.
    Close(String),
}

struct Device {
    streams: usize,
    /// Distinguishes a stream that has just gone from one that has come back.
    epoch: u64,
    presence: Presence,
    /// Order of the last explicit presence, to pick the latest status text.
    changed: u64,
}

struct Online {
    grown: watch::Sender<u64>,
    push: broadcast::Sender<Push>,
    devices: HashMap<String, Device>,
}

impl Online {
    /// One account has one presence: the most telling `show` and the latest text.
    fn presence(&self) -> Presence {
        let show = self.devices.values().map(|d| d.presence.show).max().unwrap_or_default();
        let latest = self.devices.values().max_by_key(|d| d.changed);
        Presence { show, text: latest.map(|d| d.presence.text.clone()).unwrap_or_default() }
    }
}

#[derive(Default)]
pub struct Hub {
    accounts: Mutex<State>,
}

#[derive(Default)]
struct State {
    online: HashMap<Address, Online>,
    clock: u64,
}

pub struct Subscription {
    pub grown: watch::Receiver<u64>,
    pub push: broadcast::Receiver<Push>,
}

impl Hub {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.accounts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds a stream. The flag says that the account has just come online.
    pub fn attach(&self, account: &Address, session: &str) -> (Subscription, bool) {
        let mut state = self.lock();
        state.clock += 1;
        let clock = state.clock;
        let came = !state.online.contains_key(account);
        let online = state.online.entry(account.clone()).or_insert_with(|| Online {
            grown: watch::Sender::new(0),
            push: broadcast::Sender::new(PUSH_BUFFER),
            devices: HashMap::new(),
        });
        let device = online.devices.entry(session.to_owned()).or_insert(Device {
            streams: 0,
            epoch: 0,
            presence: Presence::default(),
            changed: 0,
        });
        device.streams += 1;
        device.epoch = clock;
        let subscription =
            Subscription { grown: online.grown.subscribe(), push: online.push.subscribe() };
        (subscription, came)
    }

    /// Removes a stream. Returns the epoch to pass to [`Self::expire`] if it was the last one.
    pub fn detach(&self, account: &Address, session: &str) -> Option<u64> {
        let mut state = self.lock();
        let device = state.online.get_mut(account)?.devices.get_mut(session)?;
        device.streams -= 1;
        (device.streams == 0).then_some(device.epoch)
    }

    /// Forgets a device that has not come back. Returns the presence of the account before and
    /// after; the latter is `None` if nobody is left.
    pub fn expire(
        &self,
        account: &Address,
        session: &str,
        epoch: u64,
    ) -> Option<(Presence, Option<Presence>)> {
        let mut state = self.lock();
        let online = state.online.get_mut(account)?;
        let device = online.devices.get(session)?;
        if device.streams > 0 || device.epoch != epoch {
            return None;
        }
        let before = online.presence();
        online.devices.remove(session);
        let after = (!online.devices.is_empty()).then(|| online.presence());
        if after.is_none() {
            state.online.remove(account);
        }
        Some((before, after))
    }

    /// Changes the presence of one device and returns that of the account if it is different now.
    pub fn set_presence(
        &self,
        account: &Address,
        session: &str,
        presence: Presence,
    ) -> Option<Presence> {
        let mut state = self.lock();
        state.clock += 1;
        let clock = state.clock;
        let online = state.online.get_mut(account)?;
        let before = online.presence();
        let device = online.devices.get_mut(session)?;
        device.presence = presence;
        device.changed = clock;
        let after = online.presence();
        (before != after).then_some(after)
    }

    pub fn presence(&self, account: &Address) -> Option<Presence> {
        self.lock().online.get(account).map(Online::presence)
    }

    /// Wakes the streams of an account up to read its log.
    pub fn grown(&self, account: &Address) {
        if let Some(online) = self.lock().online.get(account) {
            online.grown.send_modify(|generation| *generation += 1);
        }
    }

    pub fn push(&self, account: &Address, stanza: Stanza) {
        if let Some(online) = self.lock().online.get(account) {
            // Fails only if every stream is in its grace period.
            let _ = online.push.send(Push::Stanza(Arc::new(stanza)));
        }
    }

    pub fn close(&self, account: &Address, session: &str) {
        if let Some(online) = self.lock().online.get(account) {
            let _ = online.push.send(Push::Close(session.to_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(show: Show, text: &str) -> Presence {
        Presence { show, text: text.into() }
    }

    #[test]
    fn devices_share_one_presence() {
        let hub = Hub::default();
        let alice: Address = "alice@a.test".parse().unwrap();
        let (_phone, came) = hub.attach(&alice, "phone");
        assert!(came);
        let (_laptop, came) = hub.attach(&alice, "laptop");
        assert!(!came);

        // One device being idle does not make the person away.
        assert_eq!(hub.set_presence(&alice, "phone", at(Show::Away, "")), None);
        let busy = at(Show::DoNotDisturb, "writing a spec");
        assert_eq!(hub.set_presence(&alice, "laptop", busy.clone()), Some(busy));
    }

    #[test]
    fn a_stream_may_come_back() {
        let hub = Hub::default();
        let alice: Address = "alice@a.test".parse().unwrap();
        let _first = hub.attach(&alice, "phone");
        let epoch = hub.detach(&alice, "phone").unwrap();
        let _second = hub.attach(&alice, "phone");
        assert!(hub.expire(&alice, "phone", epoch).is_none());

        let epoch = hub.detach(&alice, "phone").unwrap();
        let (_, after) = hub.expire(&alice, "phone", epoch).unwrap();
        assert!(after.is_none() && hub.presence(&alice).is_none());
    }
}
