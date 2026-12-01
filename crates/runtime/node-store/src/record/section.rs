//! A section of a record whose shape another subsystem owns.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// A part of a record whose fields another subsystem owns (the network, the mounts, the root
/// disk...). The store keeps it as it was given and reads nothing in it. It is never empty: a
/// record leaves an empty section out.
#[derive(Clone, PartialEq, Eq)]
pub struct Section(Value);

impl Section {
    /// A section of a JSON value; `None` for `null`, which a record leaves out.
    pub fn new(value: Value) -> Option<Self> {
        if value.is_null() {
            None
        } else {
            Some(Section(value))
        }
    }

    /// A section of a value the subsystem serializes.
    pub fn of<T: Serialize>(value: &T) -> Result<Option<Self>, serde_json::Error> {
        serde_json::to_value(value).map(Section::new)
    }

    /// The section as a JSON value.
    pub fn value(&self) -> &Value {
        &self.0
    }

    /// The section decoded as the subsystem's type.
    pub fn decode<T: for<'de> Deserialize<'de>>(&self) -> Result<T, serde_json::Error> {
        T::deserialize(&self.0)
    }

    /// The section's JSON value.
    pub fn into_value(self) -> Value {
        self.0
    }
}

impl fmt::Debug for Section {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Section({})", self.0)
    }
}

impl Serialize for Section {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Section {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Section::new(value).ok_or_else(|| serde::de::Error::custom("a stored section is not null"))
    }
}
