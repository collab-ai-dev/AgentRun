//! An object's name as a record's text: `sha256:<hex>`, or `uuid7:<tenant>-<uuid>` for one its
//! writer named.

use agentrun_artifact_format::ObjectName;
use serde::{Deserialize, Deserializer, Serializer};

pub(crate) fn serialize<S: Serializer>(name: &ObjectName, to: S) -> Result<S::Ok, S::Error> {
    to.collect_str(name)
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<ObjectName, D::Error> {
    let text = String::deserialize(from)?;
    ObjectName::parse(&text).map_err(serde::de::Error::custom)
}
