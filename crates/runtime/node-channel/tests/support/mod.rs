//! A generated message in the vectors' JSON form, read through the crate's descriptor set:
//! fields by schema name, bytes as lowercase hexadecimal, enum values by name, 64-bit integers
//! as numbers, maps as objects; a field is present when it is set.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage, Kind, MapKey, Value as Field};
use serde_json::{Map, Value};

/// The crate's schemas and their imports, as the generator compiled them.
pub fn pool() -> DescriptorPool {
    DescriptorPool::decode(include_bytes!("../../src/generated/file_descriptor_set.bin").as_slice())
        .unwrap()
}

/// The vectors of `file`, relative to the vector copy.
pub fn read(file: &str) -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors")
        .join(file);
    let text = std::fs::read_to_string(&path).unwrap();
    let items: Vec<Value> = serde_json::from_str(&text).unwrap();
    assert!(!items.is_empty(), "{file} holds no vector");
    items
}

/// The vector's name, message name and bytes.
pub fn parts(item: &Value) -> (&str, &str, Vec<u8>) {
    let name = item["name"].as_str().unwrap();
    let message = item["message"].as_str().unwrap();
    let bytes = hex::decode(item["bytes_hex"].as_str().unwrap()).unwrap();
    (name, message, bytes)
}

/// Decodes a valid vector with the generated type `M`; its encoding must give the vector's
/// bytes back, and the message must be the vector's value.
pub fn decode_valid<M: Message + Default>(pool: &DescriptorPool, item: &Value) {
    let (name, message_name, bytes) = parts(item);
    let message = M::decode(bytes.as_slice()).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(
        message.encode_to_vec(),
        bytes,
        "{name}: the encoding differs"
    );
    let descriptor = pool.get_message_by_name(message_name).unwrap();
    let mut dynamic = DynamicMessage::new(descriptor);
    dynamic.transcode_from(&message).unwrap();
    assert_eq!(to_json(&dynamic), item["value"], "{name}");
}

/// An invalid vector: the generated type `M` refuses its bytes.
pub fn refuse<M: Message + Default>(item: &Value) {
    let (name, _, bytes) = parts(item);
    assert_eq!(item["expect"], "refused", "{name}");
    assert!(M::decode(bytes.as_slice()).is_err(), "{name}: decoded");
}

fn to_json(message: &DynamicMessage) -> Value {
    let mut object = Map::new();
    for (field, value) in message.fields() {
        object.insert(field.name().to_string(), field_json(&field.kind(), value));
    }
    Value::Object(object)
}

fn field_json(kind: &Kind, value: &Field) -> Value {
    match value {
        Field::Bool(b) => Value::from(*b),
        Field::I32(n) => Value::from(*n),
        Field::I64(n) => Value::from(*n),
        Field::U32(n) => Value::from(*n),
        Field::U64(n) => Value::from(*n),
        Field::F32(n) => Value::from(*n),
        Field::F64(n) => Value::from(*n),
        Field::String(text) => Value::from(text.as_str()),
        Field::Bytes(bytes) => Value::from(hex::encode(bytes)),
        Field::EnumNumber(number) => match kind {
            Kind::Enum(descriptor) => descriptor
                .get_value(*number)
                .map_or(Value::from(*number), |v| Value::from(v.name())),
            _ => Value::from(*number),
        },
        Field::Message(message) => to_json(message),
        Field::List(items) => items.iter().map(|item| field_json(kind, item)).collect(),
        Field::Map(map) => {
            let Kind::Message(entry) = kind else {
                panic!("a map field of a kind that is not an entry");
            };
            let value_kind = entry.map_entry_value_field().kind();
            let mut object = Map::new();
            for (key, value) in map {
                let key = match key {
                    MapKey::String(text) => text.clone(),
                    MapKey::Bool(b) => b.to_string(),
                    MapKey::I32(n) => n.to_string(),
                    MapKey::I64(n) => n.to_string(),
                    MapKey::U32(n) => n.to_string(),
                    MapKey::U64(n) => n.to_string(),
                };
                object.insert(key, field_json(&value_kind, value));
            }
            Value::Object(object)
        }
    }
}
