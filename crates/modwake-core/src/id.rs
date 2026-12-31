use std::fmt;

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;
use ts_rs::TS;

const MAX_LEN: usize = 64;

#[derive(Debug, Error)]
#[error("invalid id {0:?}: use 1 to 64 characters of a-z, 0-9, '-' or '_'")]
pub struct InvalidId(String);

/// Stable identifier of a game plugin. It becomes a directory name, so it is
/// restricted to a safe alphabet.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, TS)]
#[ts(export, type = "string")]
pub struct GameId(String);

impl GameId {
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidId> {
        let value = value.into();
        let valid = !value.is_empty()
            && value.len() <= MAX_LEN
            && value
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
        if valid {
            Ok(Self(value))
        } else {
            Err(InvalidId(value))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Serialize for GameId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for GameId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

impl fmt::Display for GameId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_slugs() {
        assert!(GameId::new("dontstarvetogether").is_ok());
        assert!(GameId::new("fallout-4_b").is_ok());
    }

    #[test]
    fn rejects_path_like_values() {
        for bad in ["", "../x", "a/b", "A", "a b", &"a".repeat(65)] {
            assert!(GameId::new(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn deserialization_validates() {
        assert!(serde_json::from_str::<GameId>("\"ok\"").is_ok());
        assert!(serde_json::from_str::<GameId>("\"../no\"").is_err());
    }
}
