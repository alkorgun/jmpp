//! Configuration: a TOML file, with the essentials overridable by flags or the environment.

use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
};

use anyhow::{Context, ensure};
use serde::Deserialize;

use crate::address::Address;

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// The domain in addresses. It cannot be changed once there are accounts.
    pub domain: String,
    pub listen: SocketAddr,
    /// Where clients and other servers reach this server, without the `/jmpp/v1` suffix.
    pub public_url: String,
    pub data_dir: PathBuf,
    pub registration: Registration,
    /// Proxies whose `X-Forwarded-For` is believed: addresses or networks.
    pub trusted_proxies: Vec<Network>,
    pub limits: Limits,
    pub federation: Federation,
}

/// `10.0.0.7`, `10.0.0.0/8` or `fd00::/8`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Network {
    address: IpAddr,
    prefix: u32,
}

impl Network {
    pub fn contains(&self, ip: IpAddr) -> bool {
        let same = |a: u128, b: u128, width: u32| {
            let shift = 128 - width + width.saturating_sub(self.prefix);
            shift >= 128 || a << (128 - width) >> shift == b << (128 - width) >> shift
        };
        match (self.address, ip) {
            (IpAddr::V4(a), IpAddr::V4(b)) => same(a.to_bits().into(), b.to_bits().into(), 32),
            (IpAddr::V6(a), IpAddr::V6(b)) => same(a.to_bits(), b.to_bits(), 128),
            _ => false,
        }
    }
}

impl TryFrom<String> for Network {
    type Error = String;

    fn try_from(raw: String) -> Result<Self, String> {
        let wrong = || format!("not an address or a network: {raw}");
        let (address, prefix) = match raw.split_once('/') {
            Some((address, prefix)) => (address, Some(prefix)),
            None => (raw.as_str(), None),
        };
        let address: IpAddr = address.parse().map_err(|_| wrong())?;
        let width = if address.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            Some(prefix) => prefix.parse().ok().filter(|p| *p <= width).ok_or_else(wrong)?,
            None => width,
        };
        Ok(Self { address, prefix })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Registration {
    Open,
    #[default]
    Closed,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    pub stanza_bytes: usize,
    pub file_bytes: u64,
    /// Total size of the files of one account.
    pub quota_bytes: u64,
    pub room_members: u32,
    /// Sustained stanzas per second for one session; bursts may be ten times as large.
    pub stanzas_per_second: f64,
    /// Attempts to log in or register from one address per minute.
    pub logins_per_minute: f64,
    /// Sustained stanzas per second from one remote server; bursts may be ten times as large.
    pub federated_per_second: f64,
    pub session_days: u32,
    /// How long a contact stays online after the last stream has gone.
    pub presence_grace_seconds: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Federation {
    pub enabled: bool,
    /// When not empty, only these domains are talked to.
    pub allow: Vec<String>,
    pub deny: Vec<String>,
    /// Fixed base URLs for given domains. They skip discovery and the private address check.
    pub peers: HashMap<String, String>,
    /// How long undeliverable stanzas are retried before the sender is told.
    pub give_up_hours: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            domain: "localhost".into(),
            listen: ([127, 0, 0, 1], 5280).into(),
            public_url: String::new(),
            data_dir: "data".into(),
            registration: Registration::Closed,
            trusted_proxies: Vec::new(),
            limits: Limits::default(),
            federation: Federation::default(),
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            stanza_bytes: 64 * 1024,
            file_bytes: 50 * 1024 * 1024,
            quota_bytes: 1024 * 1024 * 1024,
            room_members: 1000,
            stanzas_per_second: 10.0,
            logins_per_minute: 10.0,
            federated_per_second: 100.0,
            session_days: 60,
            presence_grace_seconds: 20,
        }
    }
}

impl Default for Federation {
    fn default() -> Self {
        Self {
            enabled: true,
            allow: Vec::new(),
            deny: Vec::new(),
            peers: HashMap::new(),
            give_up_hours: 72,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        toml::from_str(&raw).with_context(|| format!("cannot parse {}", path.display()))
    }

    /// Fills in derived values and rejects what cannot work.
    pub fn finish(mut self) -> anyhow::Result<Self> {
        self.domain = self.domain.to_ascii_lowercase();
        Address::server(&self.domain).map_err(|e| anyhow::anyhow!(e.text)).context("domain")?;
        if self.public_url.is_empty() {
            self.public_url = if self.domain == "localhost" {
                format!("http://{}", self.listen)
            } else {
                format!("https://{}", self.domain)
            };
        }
        self.public_url.truncate(self.public_url.trim_end_matches('/').len());
        let url = url::Url::parse(&self.public_url).context("public_url")?;
        ensure!(
            matches!(url.scheme(), "http" | "https"),
            "public_url must be an http or https URL"
        );
        ensure!(self.limits.stanza_bytes >= 1024, "limits.stanza_bytes is below 1024");
        Ok(self)
    }

    /// The base URL of the API.
    pub fn api(&self) -> String {
        format!("{}/jmpp/v1", self.public_url)
    }

    pub fn is_local(&self, address: &Address) -> bool {
        address.domain() == self.domain
    }

    pub fn server_address(&self) -> Address {
        Address::server(&self.domain).expect("validated in finish()")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_the_public_url() {
        let config = Config { domain: "Chat.Example".into(), ..Config::default() };
        assert_eq!(config.finish().unwrap().api(), "https://chat.example/jmpp/v1");
        let config = Config { public_url: "https://x.example/".into(), ..Config::default() };
        assert_eq!(config.finish().unwrap().api(), "https://x.example/jmpp/v1");
    }

    #[test]
    fn rejects_bad_values() {
        assert!(Config { domain: "a b".into(), ..Config::default() }.finish().is_err());
        assert!(Config { public_url: "ftp://x".into(), ..Config::default() }.finish().is_err());
        assert!(toml::from_str::<Config>("domian = 'typo.example'").is_err());
    }

    #[test]
    fn networks_contain_addresses() {
        let contains = |network: &str, ip: &str| {
            Network::try_from(network.to_owned()).unwrap().contains(ip.parse().unwrap())
        };
        assert!(contains("10.0.0.7", "10.0.0.7") && !contains("10.0.0.7", "10.0.0.8"));
        assert!(
            contains("172.16.0.0/12", "172.31.255.1") && !contains("172.16.0.0/12", "172.32.0.1")
        );
        assert!(contains("0.0.0.0/0", "8.8.8.8") && !contains("0.0.0.0/0", "::1"));
        assert!(contains("fd00::/8", "fd12::1") && !contains("fd00::/8", "fe80::1"));
        assert!(contains("::/0", "2001:db8::1"));
        assert!(Network::try_from("10.0.0.0/33".to_owned()).is_err());
        assert!(Network::try_from("localhost".to_owned()).is_err());
    }

    #[test]
    fn the_sample_file_is_valid() {
        let sample = concat!(env!("CARGO_MANIFEST_DIR"), "/jmppd.example.toml");
        Config::load(Path::new(sample)).unwrap().finish().unwrap();
    }
}
