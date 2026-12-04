//! A protobuf reader and writer driven by a compiled `FileDescriptorSet` alone, with no
//! generated code: the second decoder the vectors are checked with.
//!
//! A message decodes to a JSON object in the vectors' form: fields by their schema names, bytes
//! as lowercase hexadecimal, enum values by name (a number the schema does not name stays a
//! number), 64-bit integers as JSON numbers, maps as objects. A field is present when it was on
//! the wire. Decoding skips unknown fields and refuses a truncated value, a varint over ten bytes,
//! a wire type a known field cannot have, a group, field number zero and a string that is not
//! UTF-8. Encoding writes fields in field-number order, leaves out a proto3 default unless the
//! field tracks presence, and packs repeated numbers.

use std::any::Any;
use std::collections::HashMap;

use agentrun_error::{ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use prost_types::field_descriptor_proto::{Label, Type};
use prost_types::{DescriptorProto, FileDescriptorSet};
use serde_json::{Map, Number, Value};
use snafu::{Location, OptionExt, ResultExt, Snafu, ensure};

/// Why bytes do not decode, or a value does not encode, under a schema.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum WireError {
    #[snafu(display("the schemas have no message {name}"))]
    UnknownMessage {
        name: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("field {field} names the type {type_name}, which the schemas lack"))]
    UnknownType {
        field: String,
        type_name: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("field {field} has a type this reader does not support"))]
    UnsupportedType {
        field: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the bytes end inside a value"))]
    Truncated {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a varint runs over ten bytes or 64 bits"))]
    VarintOverflow {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("field number {number} is outside the valid range"))]
    FieldNumber {
        number: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("wire type {wire_type} is not a proto3 wire type"))]
    UnsupportedWireType {
        wire_type: u8,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("field {field} cannot have wire type {wire_type}"))]
    WireType {
        field: String,
        wire_type: u8,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("field {field} is not UTF-8"))]
    Utf8 {
        field: String,
        #[snafu(source)]
        error: std::str::Utf8Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("{message} has no field {field}"))]
    UnknownField {
        message: String,
        field: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("field {field} holds {value}, which its type cannot take"))]
    Value {
        field: String,
        value: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("field {field} is not hexadecimal"))]
    Hex {
        field: String,
        #[snafu(source)]
        error: hex::FromHexError,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for WireError {
    fn status_code(&self) -> StatusCode {
        StatusCode::Public(PublicCode::InvalidRequest.answer())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

type Result<T, E = WireError> = std::result::Result<T, E>;

const VARINT: u8 = 0;
const FIXED64: u8 = 1;
const DELIMITED: u8 = 2;
const FIXED32: u8 = 5;

/// The messages and enums of a set of schema files, by full name without a leading dot.
#[derive(Debug)]
pub struct Schema {
    messages: HashMap<String, Message>,
    enums: HashMap<String, Enum>,
}

#[derive(Debug)]
struct Message {
    /// By field number, ascending.
    fields: Vec<Field>,
    is_map_entry: bool,
}

#[derive(Debug, Default)]
struct Enum {
    names: HashMap<i32, String>,
    numbers: HashMap<String, i32>,
}

#[derive(Debug)]
struct Field {
    name: String,
    number: u32,
    kind: Kind,
    repeated: bool,
    /// Written even at its default: an `optional` field or a oneof member.
    presence: bool,
    /// The index of a real (not synthetic) oneof the field belongs to.
    oneof: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Double,
    Float,
    Int64,
    Uint64,
    Int32,
    Fixed64,
    Fixed32,
    Bool,
    String,
    Bytes,
    Uint32,
    Sfixed32,
    Sfixed64,
    Sint32,
    Sint64,
    Enum(String),
    Message(String),
}

impl Kind {
    fn wire_type(&self) -> u8 {
        match self {
            Kind::Double | Kind::Fixed64 | Kind::Sfixed64 => FIXED64,
            Kind::Float | Kind::Fixed32 | Kind::Sfixed32 => FIXED32,
            Kind::String | Kind::Bytes | Kind::Message(_) => DELIMITED,
            _ => VARINT,
        }
    }

    fn packable(&self) -> bool {
        !matches!(self, Kind::String | Kind::Bytes | Kind::Message(_))
    }
}

impl Schema {
    /// Reads every message and enum of `set`.
    pub fn new(set: &FileDescriptorSet) -> Result<Self> {
        let mut schema = Schema {
            messages: HashMap::new(),
            enums: HashMap::new(),
        };
        let mut pending = Vec::new();
        for file in &set.file {
            let package = file.package();
            for item in &file.enum_type {
                schema.add_enum(package, item);
            }
            for message in &file.message_type {
                schema.collect(package, message, &mut pending);
            }
        }
        for (name, message) in pending {
            let built = schema.build(&name, message)?;
            schema.messages.insert(name, built);
        }
        Ok(schema)
    }

    fn add_enum(&mut self, scope: &str, item: &prost_types::EnumDescriptorProto) {
        let mut built = Enum::default();
        for value in &item.value {
            built
                .names
                .entry(value.number())
                .or_insert_with(|| value.name().to_string());
            built
                .numbers
                .insert(value.name().to_string(), value.number());
        }
        self.enums.insert(join(scope, item.name()), built);
    }

    fn collect<'a>(
        &mut self,
        scope: &str,
        message: &'a DescriptorProto,
        pending: &mut Vec<(String, &'a DescriptorProto)>,
    ) {
        let name = join(scope, message.name());
        for item in &message.enum_type {
            self.add_enum(&name, item);
        }
        for nested in &message.nested_type {
            self.collect(&name, nested, pending);
        }
        pending.push((name, message));
    }

    fn build(&self, name: &str, message: &DescriptorProto) -> Result<Message> {
        let mut fields = Vec::with_capacity(message.field.len());
        for field in &message.field {
            let full = format!("{name}.{}", field.name());
            let type_name = field.type_name().trim_start_matches('.').to_string();
            let kind = match field.r#type() {
                Type::Double => Kind::Double,
                Type::Float => Kind::Float,
                Type::Int64 => Kind::Int64,
                Type::Uint64 => Kind::Uint64,
                Type::Int32 => Kind::Int32,
                Type::Fixed64 => Kind::Fixed64,
                Type::Fixed32 => Kind::Fixed32,
                Type::Bool => Kind::Bool,
                Type::String => Kind::String,
                Type::Bytes => Kind::Bytes,
                Type::Uint32 => Kind::Uint32,
                Type::Sfixed32 => Kind::Sfixed32,
                Type::Sfixed64 => Kind::Sfixed64,
                Type::Sint32 => Kind::Sint32,
                Type::Sint64 => Kind::Sint64,
                Type::Enum => Kind::Enum(type_name),
                Type::Message => Kind::Message(type_name),
                Type::Group => return UnsupportedTypeSnafu { field: full }.fail(),
            };
            let proto3_optional = field.proto3_optional();
            fields.push(Field {
                name: field.name().to_string(),
                number: u32::try_from(field.number()).unwrap_or(0),
                kind,
                repeated: field.label() == Label::Repeated,
                presence: proto3_optional || field.oneof_index.is_some(),
                oneof: field.oneof_index.filter(|_| !proto3_optional),
            });
        }
        fields.sort_by_key(|field| field.number);
        Ok(Message {
            fields,
            is_map_entry: message
                .options
                .as_ref()
                .is_some_and(|options| options.map_entry()),
        })
    }

    fn message(&self, name: &str) -> Result<&Message> {
        let name = name.trim_start_matches('.');
        self.messages
            .get(name)
            .context(UnknownMessageSnafu { name })
    }

    fn map_entry(&self, field: &Field) -> Option<&Message> {
        match &field.kind {
            Kind::Message(name) if field.repeated => {
                self.messages.get(name).filter(|entry| entry.is_map_entry)
            }
            _ => None,
        }
    }

    /// Decodes `bytes` as the message named `message`.
    pub fn decode(&self, message: &str, bytes: &[u8]) -> Result<Value> {
        let message = self.message(message)?;
        self.decode_message(message, bytes).map(Value::Object)
    }

    fn decode_message(&self, message: &Message, bytes: &[u8]) -> Result<Map<String, Value>> {
        let mut out = Map::new();
        // A singular message field met more than once merges: its parts decode as one.
        let mut parts: HashMap<u32, Vec<u8>> = HashMap::new();
        let mut reader = Reader { bytes, at: 0 };
        while !reader.done() {
            let key = reader.varint()?;
            let number = key >> 3;
            ensure!(
                (1..=0x1FFF_FFFF).contains(&number),
                FieldNumberSnafu { number }
            );
            let wire_type = (key & 7) as u8;
            let raw = reader.value(wire_type)?;
            let Some(field) = message
                .fields
                .iter()
                .find(|field| u64::from(field.number) == number)
            else {
                continue;
            };
            if let Some(oneof) = field.oneof {
                for sibling in &message.fields {
                    if sibling.oneof == Some(oneof) && sibling.number != field.number {
                        out.remove(&sibling.name);
                        parts.remove(&sibling.number);
                    }
                }
            }
            if let Some(entry) = self.map_entry(field) {
                check_wire_type(field, wire_type, DELIMITED)?;
                let (key, value) = self.decode_map_entry(entry, raw)?;
                if let Value::Object(map) = out
                    .entry(field.name.clone())
                    .or_insert_with(|| Value::Object(Map::new()))
                {
                    map.insert(key, value);
                }
            } else if field.repeated {
                let list = match out
                    .entry(field.name.clone())
                    .or_insert_with(|| Value::Array(Vec::new()))
                {
                    Value::Array(list) => list,
                    _ => continue,
                };
                if wire_type == DELIMITED && field.kind.packable() {
                    let mut packed = Reader { bytes: raw, at: 0 };
                    let element = field.kind.wire_type();
                    while !packed.done() {
                        let item = packed.value(element)?;
                        list.push(self.scalar(field, element, item)?);
                    }
                } else {
                    list.push(self.scalar(field, wire_type, raw)?);
                }
            } else if let Kind::Message(name) = &field.kind {
                check_wire_type(field, wire_type, DELIMITED)?;
                let whole = parts.entry(field.number).or_default();
                whole.extend_from_slice(raw);
                let decoded = self.decode_message(self.message(name)?, whole)?;
                out.insert(field.name.clone(), Value::Object(decoded));
            } else {
                out.insert(field.name.clone(), self.scalar(field, wire_type, raw)?);
            }
        }
        Ok(out)
    }

    fn decode_map_entry(&self, entry: &Message, bytes: &[u8]) -> Result<(String, Value)> {
        let mut decoded = self.decode_message(entry, bytes)?;
        let mut take = |number: u32| -> Result<Value> {
            let field = entry
                .fields
                .iter()
                .find(|field| field.number == number)
                .context(UnsupportedTypeSnafu { field: "map entry" })?;
            match decoded.remove(&field.name) {
                Some(value) => Ok(value),
                None => self.default_value(field),
            }
        };
        let key = match take(1)? {
            Value::String(key) => key,
            other => other.to_string(),
        };
        Ok((key, take(2)?))
    }

    fn default_value(&self, field: &Field) -> Result<Value> {
        Ok(match &field.kind {
            Kind::String | Kind::Bytes => Value::String(String::new()),
            Kind::Bool => Value::Bool(false),
            Kind::Double | Kind::Float => Value::from(0.0),
            Kind::Message(_) => Value::Object(Map::new()),
            Kind::Enum(name) => self.enum_value(name, 0),
            _ => Value::from(0),
        })
    }

    fn enum_value(&self, name: &str, number: i32) -> Value {
        match self.enums.get(name).and_then(|e| e.names.get(&number)) {
            Some(name) => Value::String(name.clone()),
            None => Value::from(number),
        }
    }

    fn scalar(&self, field: &Field, wire_type: u8, raw: &[u8]) -> Result<Value> {
        check_wire_type(field, wire_type, field.kind.wire_type())?;
        let varint = || Reader { bytes: raw, at: 0 }.varint();
        Ok(match &field.kind {
            Kind::Int32 => Value::from(varint()? as i32),
            Kind::Int64 => Value::from(varint()? as i64),
            Kind::Uint32 => Value::from(varint()? as u32),
            Kind::Uint64 => Value::from(varint()?),
            Kind::Sint32 => {
                let n = varint()? as u32;
                Value::from(((n >> 1) as i32) ^ -((n & 1) as i32))
            }
            Kind::Sint64 => {
                let n = varint()?;
                Value::from(((n >> 1) as i64) ^ -((n & 1) as i64))
            }
            Kind::Bool => Value::Bool(varint()? != 0),
            Kind::Enum(name) => self.enum_value(name, varint()? as i32),
            Kind::Fixed64 => Value::from(u64::from_le_bytes(fixed(raw)?)),
            Kind::Sfixed64 => Value::from(i64::from_le_bytes(fixed(raw)?)),
            Kind::Double => float(f64::from_le_bytes(fixed(raw)?), field)?,
            Kind::Fixed32 => Value::from(u32::from_le_bytes(fixed(raw)?)),
            Kind::Sfixed32 => Value::from(i32::from_le_bytes(fixed(raw)?)),
            Kind::Float => float(f64::from(f32::from_le_bytes(fixed(raw)?)), field)?,
            Kind::String => Value::String(
                std::str::from_utf8(raw)
                    .context(Utf8Snafu {
                        field: field.name.clone(),
                    })?
                    .to_string(),
            ),
            Kind::Bytes => Value::String(hex::encode(raw)),
            Kind::Message(name) => Value::Object(self.decode_message(self.message(name)?, raw)?),
        })
    }

    /// Encodes `value` as the message named `message`.
    pub fn encode(&self, message: &str, value: &Value) -> Result<Vec<u8>> {
        let message_name = message.trim_start_matches('.');
        let message = self.message(message_name)?;
        let mut out = Vec::new();
        self.encode_message(message_name, message, value, &mut out)?;
        Ok(out)
    }

    fn encode_message(
        &self,
        name: &str,
        message: &Message,
        value: &Value,
        out: &mut Vec<u8>,
    ) -> Result<()> {
        let object = value.as_object().context(ValueSnafu {
            field: name,
            value: value.to_string(),
        })?;
        for key in object.keys() {
            ensure!(
                message.fields.iter().any(|field| &field.name == key),
                UnknownFieldSnafu {
                    message: name,
                    field: key.clone(),
                }
            );
        }
        for field in &message.fields {
            let Some(item) = object.get(&field.name) else {
                continue;
            };
            if let Some(entry) = self.map_entry(field) {
                let map = item.as_object().context(ValueSnafu {
                    field: field.name.clone(),
                    value: item.to_string(),
                })?;
                let key_field = entry.fields.iter().find(|f| f.number == 1);
                let value_field = entry.fields.iter().find(|f| f.number == 2);
                let (Some(key_field), Some(value_field)) = (key_field, value_field) else {
                    return UnsupportedTypeSnafu {
                        field: field.name.clone(),
                    }
                    .fail();
                };
                let mut keys: Vec<_> = map.keys().collect();
                keys.sort();
                for key in keys {
                    let key_value = map_key(key_field, key)?;
                    let mut body = Vec::new();
                    self.encode_field(key_field, &key_value, &mut body)?;
                    self.encode_field(value_field, &map[key], &mut body)?;
                    put_key(out, field.number, DELIMITED);
                    put_varint(out, body.len() as u64);
                    out.extend_from_slice(&body);
                }
            } else if field.repeated {
                let list = item.as_array().context(ValueSnafu {
                    field: field.name.clone(),
                    value: item.to_string(),
                })?;
                if field.kind.packable() {
                    let mut packed = Vec::new();
                    for element in list {
                        self.put_scalar(field, element, &mut packed)?;
                    }
                    if !packed.is_empty() {
                        put_key(out, field.number, DELIMITED);
                        put_varint(out, packed.len() as u64);
                        out.extend_from_slice(&packed);
                    }
                } else {
                    for element in list {
                        self.encode_field(field, element, out)?;
                    }
                }
            } else if field.presence
                || matches!(field.kind, Kind::Message(_))
                || !self.is_default(field, item)
            {
                self.encode_field(field, item, out)?;
            }
        }
        Ok(())
    }

    fn is_default(&self, field: &Field, value: &Value) -> bool {
        match (&field.kind, value) {
            (Kind::Enum(name), Value::String(text)) => self
                .enums
                .get(name)
                .and_then(|e| e.numbers.get(text))
                .is_some_and(|number| *number == 0),
            (_, Value::Bool(b)) => !b,
            (_, Value::String(text)) => text.is_empty(),
            (_, Value::Number(n)) => n.as_f64() == Some(0.0),
            (_, Value::Null) => true,
            _ => false,
        }
    }

    /// Writes one field: its key and its value.
    fn encode_field(&self, field: &Field, value: &Value, out: &mut Vec<u8>) -> Result<()> {
        put_key(out, field.number, field.kind.wire_type());
        if let Kind::Message(name) = &field.kind {
            let mut body = Vec::new();
            self.encode_message(name, self.message(name)?, value, &mut body)?;
            put_varint(out, body.len() as u64);
            out.extend_from_slice(&body);
            return Ok(());
        }
        self.put_scalar(field, value, out)
    }

    /// Writes a value without its key; a string or bytes value with its length.
    fn put_scalar(&self, field: &Field, value: &Value, out: &mut Vec<u8>) -> Result<()> {
        let bad = || ValueSnafu {
            field: field.name.clone(),
            value: value.to_string(),
        };
        match &field.kind {
            Kind::Int32 | Kind::Int64 => {
                let n = value.as_i64().with_context(bad)?;
                if field.kind == Kind::Int32 {
                    ensure!(i32::try_from(n).is_ok(), bad());
                }
                put_varint(out, n as u64);
            }
            Kind::Uint32 => {
                let n = value.as_u64().filter(|n| *n <= u64::from(u32::MAX));
                put_varint(out, n.with_context(bad)?);
            }
            Kind::Uint64 => put_varint(out, value.as_u64().with_context(bad)?),
            Kind::Sint32 => {
                let n = value.as_i64().and_then(|n| i32::try_from(n).ok());
                let n = n.with_context(bad)?;
                put_varint(out, u64::from(((n << 1) ^ (n >> 31)) as u32));
            }
            Kind::Sint64 => {
                let n = value.as_i64().with_context(bad)?;
                put_varint(out, ((n << 1) ^ (n >> 63)) as u64);
            }
            Kind::Bool => put_varint(out, u64::from(value.as_bool().with_context(bad)?)),
            Kind::Enum(name) => {
                let number = match value {
                    Value::String(text) => self
                        .enums
                        .get(name)
                        .and_then(|e| e.numbers.get(text))
                        .copied(),
                    _ => value.as_i64().and_then(|n| i32::try_from(n).ok()),
                };
                put_varint(out, i64::from(number.with_context(bad)?) as u64);
            }
            Kind::Fixed64 => {
                out.extend_from_slice(&value.as_u64().with_context(bad)?.to_le_bytes())
            }
            Kind::Sfixed64 => {
                out.extend_from_slice(&value.as_i64().with_context(bad)?.to_le_bytes())
            }
            Kind::Double => out.extend_from_slice(&value.as_f64().with_context(bad)?.to_le_bytes()),
            Kind::Fixed32 => {
                let n = value.as_u64().and_then(|n| u32::try_from(n).ok());
                out.extend_from_slice(&n.with_context(bad)?.to_le_bytes());
            }
            Kind::Sfixed32 => {
                let n = value.as_i64().and_then(|n| i32::try_from(n).ok());
                out.extend_from_slice(&n.with_context(bad)?.to_le_bytes());
            }
            Kind::Float => {
                let n = value.as_f64().with_context(bad)? as f32;
                out.extend_from_slice(&n.to_le_bytes());
            }
            Kind::String => {
                let text = value.as_str().with_context(bad)?;
                put_varint(out, text.len() as u64);
                out.extend_from_slice(text.as_bytes());
            }
            Kind::Bytes => {
                let text = value.as_str().with_context(bad)?;
                let bytes = hex::decode(text).context(HexSnafu {
                    field: field.name.clone(),
                })?;
                put_varint(out, bytes.len() as u64);
                out.extend_from_slice(&bytes);
            }
            Kind::Message(_) => return bad().fail(),
        }
        Ok(())
    }
}

fn join(scope: &str, name: &str) -> String {
    if scope.is_empty() {
        name.to_string()
    } else {
        format!("{scope}.{name}")
    }
}

fn check_wire_type(field: &Field, got: u8, want: u8) -> Result<()> {
    ensure!(
        got == want,
        WireTypeSnafu {
            field: field.name.clone(),
            wire_type: got,
        }
    );
    Ok(())
}

fn fixed<const N: usize>(raw: &[u8]) -> Result<[u8; N]> {
    raw.try_into().ok().context(TruncatedSnafu)
}

fn float(n: f64, field: &Field) -> Result<Value> {
    Number::from_f64(n).map(Value::Number).context(ValueSnafu {
        field: field.name.clone(),
        value: n.to_string(),
    })
}

/// A map key as the value its field holds: a JSON object's keys are text.
fn map_key(field: &Field, key: &str) -> Result<Value> {
    Ok(match field.kind {
        Kind::String => Value::String(key.to_string()),
        Kind::Bool => Value::Bool(key == "true"),
        _ => serde_json::from_str::<Value>(key)
            .ok()
            .filter(Value::is_number)
            .context(ValueSnafu {
                field: field.name.clone(),
                value: key,
            })?,
    })
}

fn put_key(out: &mut Vec<u8>, number: u32, wire_type: u8) {
    put_varint(out, (u64::from(number) << 3) | u64::from(wire_type));
}

fn put_varint(out: &mut Vec<u8>, mut n: u64) {
    while n >= 0x80 {
        out.push((n as u8) | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn done(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(n).context(TruncatedSnafu)?;
        let slice = self.bytes.get(self.at..end).context(TruncatedSnafu)?;
        self.at = end;
        Ok(slice)
    }

    fn varint(&mut self) -> Result<u64> {
        let mut n = 0u64;
        for index in 0..10 {
            let byte = *self.bytes.get(self.at).context(TruncatedSnafu)?;
            self.at += 1;
            ensure!(index < 9 || byte <= 1, VarintOverflowSnafu);
            n |= u64::from(byte & 0x7F) << (7 * index);
            if byte & 0x80 == 0 {
                return Ok(n);
            }
        }
        VarintOverflowSnafu.fail()
    }

    /// The raw value of one field: a varint's own bytes, a fixed width's bytes, or a delimited
    /// value's content.
    fn value(&mut self, wire_type: u8) -> Result<&'a [u8]> {
        match wire_type {
            VARINT => {
                let start = self.at;
                self.varint()?;
                Ok(&self.bytes[start..self.at])
            }
            FIXED64 => self.take(8),
            DELIMITED => {
                let length = self.varint()?;
                let length = usize::try_from(length).ok().context(TruncatedSnafu)?;
                self.take(length)
            }
            FIXED32 => self.take(4),
            _ => UnsupportedWireTypeSnafu { wire_type }.fail(),
        }
    }
}

#[cfg(test)]
#[path = "wire_json.test.rs"]
mod tests;
