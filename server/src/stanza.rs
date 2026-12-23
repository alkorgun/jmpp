//! The stanza: the only envelope of the protocol (JEP-000000).

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    address::Address,
    error::{Error, Result},
};

pub const MAX_ID: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Service,
    Bin,
    Error,
    Iq,
    Presence,
    Message,
    Notification,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stanza {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    /// What XMPP calls `xmlns`: the name of the structure of `data`.
    #[serde(rename = "struct")]
    pub schema: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Address>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Address>,
    /// When the origin server accepted the stanza.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// Position in the log of the reader. Only durable stanzas have one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    #[serde(default)]
    pub data: Map<String, Value>,
    /// What later stanzas did to this message. Written by servers only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<Map<String, Value>>,
}

/// A fresh identifier. UUIDv7 keeps identifiers sortable by time, which is handy in logs.
pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

pub fn format_time(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn parse_time(raw: &str) -> Option<i64> {
    let time = DateTime::parse_from_rfc3339(raw).ok()?;
    Some(time.timestamp_millis())
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        Value::Null => Map::new(),
        other => Map::from_iter([("this".to_owned(), other)]),
    }
}

impl Stanza {
    pub fn new(kind: Kind, schema: &str, data: Value) -> Self {
        Self {
            id: new_id(),
            kind,
            schema: schema.to_owned(),
            source: None,
            target: None,
            time: None,
            seq: None,
            data: object(data),
            state: None,
        }
    }

    pub fn from(mut self, source: &Address) -> Self {
        self.source = Some(source.clone());
        self
    }

    pub fn to(mut self, target: &Address) -> Self {
        self.target = Some(target.clone());
        self
    }

    pub fn with_id(mut self, id: &str) -> Self {
        self.id = id.to_owned();
        self
    }

    pub fn error(id: &str, data: Value) -> Self {
        Self::new(Kind::Error, "jmpp:error", data).with_id(id)
    }

    /// The acknowledgement of an accepted stanza.
    pub fn ack(id: &str, seq: u64, time: i64) -> Self {
        let mut ack = Self::new(Kind::Service, "jmpp:service#ack", Value::Null).with_id(id);
        ack.seq = (seq > 0).then_some(seq);
        ack.time = Some(format_time(time));
        ack
    }

    /// The `result` of an iq.
    pub fn result(&self, this: Value) -> Self {
        let data = serde_json::json!({ "type": "result", "this": this });
        let mut reply = Self::new(Kind::Iq, &self.schema, data).with_id(&self.id);
        reply.source = self.target.clone();
        reply.target = self.source.clone();
        reply
    }

    pub fn is_error(&self) -> bool {
        self.kind == Kind::Error
    }

    /// Who wrote it: rooms speak for their members and name them in `data.author`.
    pub fn author(&self) -> Option<Address> {
        let source = self.source.as_ref()?;
        if source.is_room() {
            return self.str("author")?.parse().ok();
        }
        Some(source.clone())
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        self.data.get(key).and_then(Value::as_str)
    }

    pub fn require(&self, key: &str) -> Result<&str> {
        self.str(key)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| Error::bad_request(format!("data.{key} must be a non-empty string")))
    }

    /// Like [`Self::require`], with an upper bound in characters.
    pub fn text(&self, key: &str, max: usize) -> Result<Option<&str>> {
        match self.data.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) if text.chars().count() <= max => Ok(Some(text)),
            Some(Value::String(_)) => {
                Err(Error::too_large(format!("data.{key} is longer than {max} characters")))
            }
            Some(_) => Err(Error::bad_request(format!("data.{key} must be a string"))),
        }
    }

    pub fn address(&self, key: &str) -> Result<Address> {
        self.require(key)?.parse()
    }

    pub fn check_id(&self) -> Result<()> {
        if self.id.is_empty()
            || self.id.len() > MAX_ID
            || !self.id.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(Error::bad_request(format!(
                "id must be 1 to {MAX_ID} printable ASCII characters without spaces"
            )));
        }
        Ok(())
    }

    /// Drops everything that only servers may write.
    pub fn sanitize(&mut self) {
        self.seq = None;
        self.state = None;
        self.time = None;
        if self.kind == Kind::Message {
            self.data.remove("author");
            self.data.remove("nick");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_wire_names() {
        let raw = r##"{"id":"St#01","type":"message","struct":"jmpp:message",
            "target":"bob@example.org","data":{"type":"chat","this":"hi","x":1}}"##;
        let stanza: Stanza = serde_json::from_str(raw).unwrap();
        stanza.check_id().unwrap();
        let back = serde_json::to_value(&stanza).unwrap();
        assert_eq!(back, serde_json::from_str::<Value>(raw).unwrap());
    }

    #[test]
    fn rooms_name_the_author() {
        let mut stanza =
            Stanza::new(Kind::Message, "jmpp:message", serde_json::json!({"author": "bob@b.test"}));
        stanza.source = Some("#r@a.test".parse().unwrap());
        assert_eq!(stanza.author().unwrap().as_str(), "bob@b.test");
        stanza.source = Some("eve@a.test".parse().unwrap());
        assert_eq!(stanza.author().unwrap().as_str(), "eve@a.test");
    }

    #[test]
    fn time_round_trips() {
        assert_eq!(format_time(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(parse_time(&format_time(1_545_000_000_123)), Some(1_545_000_000_123));
    }
}
