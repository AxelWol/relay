use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};
use uuid::Uuid;

macro_rules! id {
    ($($(#[$doc:meta])* $name:ident),+ $(,)?) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Uuid);
        impl $name {
            /// A random identifier. It says nothing about when it was made.
            pub fn new() -> Self { Self(Uuid::new_v4()) }
        }
        impl Default for $name { fn default() -> Self { Self::new() } }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { self.0.fmt(f) }
        }
        impl FromStr for $name {
            type Err = uuid::Error;
            fn from_str(s: &str) -> Result<Self, Self::Err> { Uuid::parse_str(s).map(Self) }
        }
    )+};
}

id!(
    /// A channel or direct conversation. Unique across all servers.
    ChannelId,
    CategoryId,
    TeamId,
    /// People who are given access together.
    GroupId,
    EventId,
    DeviceId,
    BlobId,
);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("'{0}' is not a valid address; expected something like @anna:chat.example.org")]
pub struct AddrError(pub String);

/// Globally unique user address: `@name:server`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UserAddr {
    name: String,
    server: String,
}

impl UserAddr {
    pub fn new(name: &str, server: &str) -> Result<Self, AddrError> {
        let (name, server) = (name.to_ascii_lowercase(), server.to_ascii_lowercase());
        if valid_username(&name) && valid_server_name(&server) {
            Ok(Self { name, server })
        } else {
            Err(AddrError(format!("@{name}:{server}")))
        }
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn server(&self) -> &str {
        &self.server
    }
}

/// The user name of the bot that greets new people. Nobody can register with it.
pub const WELCOME_BOT: &str = "welcome-bot";
/// Stands for the server itself where a sender is needed. Nobody can register with it either.
pub const SYSTEM: &str = "relay.integration";

/// Lowercase ASCII only: look-alike Unicode names would allow impersonation.
pub fn valid_username(s: &str) -> bool {
    (2..=32).contains(&s.len())
        && s.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}

/// A DNS name with optional port.
pub fn valid_server_name(s: &str) -> bool {
    let (host, port) = s.split_once(':').map_or((s, None), |(h, p)| (h, Some(p)));
    (1..=253).contains(&host.len())
        && host.split('.').all(|l| {
            (1..=63).contains(&l.len())
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        && port.is_none_or(|p| p.parse::<u16>().is_ok_and(|p| p > 0))
}

impl fmt::Display for UserAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "@{}:{}", self.name, self.server)
    }
}
impl FromStr for UserAddr {
    type Err = AddrError;
    fn from_str(s: &str) -> Result<Self, AddrError> {
        let err = || AddrError(s.chars().take(80).collect());
        let (name, server) = s.strip_prefix('@').and_then(|r| r.split_once(':')).ok_or_else(err)?;
        Self::new(name, server).map_err(|_| err())
    }
}
impl Serialize for UserAddr {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for UserAddr {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

/// Byte string that travels as base64 in JSON.
#[derive(Clone, PartialEq, Eq, Default, Hash)]
pub struct B64(pub Vec<u8>);

impl fmt::Debug for B64 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "B64({} bytes)", self.0.len())
    }
}
impl From<Vec<u8>> for B64 {
    fn from(v: Vec<u8>) -> Self {
        Self(v)
    }
}
impl From<&[u8]> for B64 {
    fn from(v: &[u8]) -> Self {
        Self(v.to_vec())
    }
}
impl AsRef<[u8]> for B64 {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}
impl Serialize for B64 {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
        s.serialize_str(&STANDARD_NO_PAD.encode(&self.0))
    }
}
impl<'de> Deserialize<'de> for B64 {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
        let s = String::deserialize(d)?;
        STANDARD_NO_PAD.decode(s.trim_end_matches('=')).map(Self).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_round_trips_and_is_case_folded() {
        let a: UserAddr = "@Anna:Chat.Example.org:8448".parse().unwrap();
        assert_eq!(a.to_string(), "@anna:chat.example.org:8448");
        assert_eq!(serde_json::from_str::<UserAddr>(&serde_json::to_string(&a).unwrap()).unwrap(), a);
    }

    #[test]
    fn lookalike_and_malformed_addresses_are_rejected() {
        // The second one uses a Cyrillic 'а'.
        for bad in ["anna:x.org", "@аnna:x.org", "@a:x.org", "@anna:", "@anna:-x.org", "@an na:x.org",
                    "@anna:x.org:0", "@anna:x.org:99999", "@../etc:x.org", "@anna:x/../y"] {
            assert!(bad.parse::<UserAddr>().is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn b64_round_trips_with_and_without_padding() {
        let v = B64(vec![1, 2, 3, 4]);
        let s = serde_json::to_string(&v).unwrap();
        assert_eq!(serde_json::from_str::<B64>(&s).unwrap(), v);
        assert_eq!(serde_json::from_str::<B64>("\"AQIDBA==\"").unwrap(), v);
    }
}
