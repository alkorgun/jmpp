//! Addresses: `domain.tld`, `user@domain.tld` and `#room@domain.tld`.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::Error;

const MAX_LOCAL: usize = 64;
const MAX_DOMAIN: usize = 253;

/// A validated, normalised address. Comparing two addresses is comparing two strings.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Address {
    full: String,
    /// Byte offset of `@`, if there is a local part.
    at: Option<usize>,
}

impl Address {
    pub fn server(domain: &str) -> Result<Self, Error> {
        let address: Self = domain.parse()?;
        if address.at.is_some() {
            return Err(Error::bad_request(format!("not a domain: {domain}")));
        }
        Ok(address)
    }

    pub fn user(name: &str, domain: &str) -> Result<Self, Error> {
        let address: Self = format!("{name}@{domain}").parse()?;
        if !address.is_user() {
            return Err(Error::bad_request(format!("not a user name: {name}")));
        }
        Ok(address)
    }

    pub fn as_str(&self) -> &str {
        &self.full
    }

    pub fn domain(&self) -> &str {
        self.at.map_or(&self.full, |at| &self.full[at + 1..])
    }

    /// The part before `@`, without the `#` of a room.
    pub fn local(&self) -> &str {
        let local = self.at.map_or("", |at| &self.full[..at]);
        local.strip_prefix('#').unwrap_or(local)
    }

    pub fn is_server(&self) -> bool {
        self.at.is_none()
    }

    pub fn is_room(&self) -> bool {
        self.full.starts_with('#')
    }

    pub fn is_user(&self) -> bool {
        self.at.is_some() && !self.is_room()
    }
}

fn valid_local(local: &str) -> bool {
    let edge = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
    local.len() <= MAX_LOCAL
        && edge(local.chars().next())
        && edge(local.chars().last())
        && !local.contains("..")
        && local.chars().all(|c| matches!(c, 'a'..='z' | '0'..='9' | '.' | '_' | '-'))
}

fn valid_domain(domain: &str) -> bool {
    !domain.is_empty()
        && domain.len() <= MAX_DOMAIN
        // The top label is never numeric, which rules out IP literals.
        && domain
            .rsplit('.')
            .next()
            .is_some_and(|top| top.starts_with(|c: char| c.is_ascii_lowercase()))
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '-'))
        })
}

impl FromStr for Address {
    type Err = Error;

    fn from_str(raw: &str) -> Result<Self, Error> {
        let full = raw.to_ascii_lowercase();
        let at = full.find('@');
        let (local, domain) = match at {
            Some(at) => (Some(&full[..at]), &full[at + 1..]),
            None => (None, full.as_str()),
        };
        let local_ok =
            local.is_none_or(|local| valid_local(local.strip_prefix('#').unwrap_or(local)));
        if !local_ok || !valid_domain(domain) {
            let shown: String = raw.chars().take(80).collect();
            return Err(Error::bad_request(format!("invalid address: {shown}")));
        }
        Ok(Self { full, at })
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.full)
    }
}

impl Serialize for Address {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.full)
    }
}

impl<'de> Deserialize<'de> for Address {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(|e: Error| serde::de::Error::custom(e.text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_kind() {
        let user: Address = "Alice@Example.ORG".parse().unwrap();
        assert_eq!(user.as_str(), "alice@example.org");
        assert_eq!((user.local(), user.domain()), ("alice", "example.org"));
        assert!(user.is_user());

        let room: Address = "#talks@example.org".parse().unwrap();
        assert_eq!(room.local(), "talks");
        assert!(room.is_room() && !room.is_user());

        let server: Address = "example.org".parse().unwrap();
        assert_eq!(server.domain(), "example.org");
        assert!(server.is_server());
    }

    #[test]
    fn rejects_malformed() {
        for raw in [
            "",
            "@",
            "@x.org",
            "a@",
            "a b@x.org",
            "a@x..org",
            "a@-x.org",
            "a@x.org/res",
            "a@b@x.org",
            ".a@x.org",
            "a..b@x.org",
            "##a@x.org",
            "#x.org",
            "a@127.0.0.1",
            "a@x.org:80",
            "а@x.org",
        ] {
            assert!(raw.parse::<Address>().is_err(), "{raw:?} must not parse");
        }
    }
}
