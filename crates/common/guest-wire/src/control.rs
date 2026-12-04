//! Control frames: canonical JSON in an envelope's `control_json`, tagged by `op`.
//!
//! A control frame of the wire's own types is checked against the operation schema before it is
//! decoded, so every pattern, length, bound and count the schema states holds for a decoded
//! frame; the generated types then refuse every unknown field and every `null` where a value
//! belongs. A frame is encoded as canonical JSON: keys sorted by byte value, no insignificant
//! whitespace, integers only.

use prost::Message;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use snafu::{OptionExt, ResultExt};

use crate::agent::v1::{GuestEnvelope, HostEnvelope, guest_envelope, host_envelope};
use crate::canonical;
use crate::error::{
    ControlSnafu, EnvelopeSnafu, Error, NoSchemaSnafu, NotCanonicalSnafu, NotControlSnafu,
    SchemaSnafu,
};
use crate::frame::{FRAME_HEADER_BYTES, frame_header};
use crate::operations;
use crate::operations::validate::{self, Validated};

/// A direction's control frames and the envelope that carries them.
pub trait ControlFrame: Serialize + DeserializeOwned {
    /// The protobuf envelope of this direction.
    type Envelope: Message + Default;

    /// The definition of the operation schema a frame's JSON is checked against before it is
    /// decoded; `None` decodes the JSON as the type alone allows.
    const SCHEMA: Option<&'static str> = None;

    /// The control JSON an envelope carries, or `None` for a stream's bytes.
    fn control_json(envelope: Self::Envelope) -> Option<Vec<u8>>;

    /// An envelope carrying `json`.
    fn envelope(json: Vec<u8>) -> Self::Envelope;
}

fn host_control_json(envelope: HostEnvelope) -> Option<Vec<u8>> {
    match envelope.payload? {
        host_envelope::Payload::ControlJson(json) => Some(json),
        _ => None,
    }
}

fn host_envelope_of(json: Vec<u8>) -> HostEnvelope {
    HostEnvelope {
        payload: Some(host_envelope::Payload::ControlJson(json)),
    }
}

fn guest_control_json(envelope: GuestEnvelope) -> Option<Vec<u8>> {
    match envelope.payload? {
        guest_envelope::Payload::ControlJson(json) => Some(json),
        _ => None,
    }
}

fn guest_envelope_of(json: Vec<u8>) -> GuestEnvelope {
    GuestEnvelope {
        payload: Some(guest_envelope::Payload::ControlJson(json)),
    }
}

impl ControlFrame for operations::HostFrame {
    type Envelope = HostEnvelope;
    const SCHEMA: Option<&'static str> = Some(<operations::HostFrame as Validated>::NAME);

    fn control_json(envelope: HostEnvelope) -> Option<Vec<u8>> {
        host_control_json(envelope)
    }

    fn envelope(json: Vec<u8>) -> HostEnvelope {
        host_envelope_of(json)
    }
}

impl ControlFrame for operations::GuestFrame {
    type Envelope = GuestEnvelope;
    const SCHEMA: Option<&'static str> = Some(<operations::GuestFrame as Validated>::NAME);

    fn control_json(envelope: GuestEnvelope) -> Option<Vec<u8>> {
        guest_control_json(envelope)
    }

    fn envelope(json: Vec<u8>) -> GuestEnvelope {
        guest_envelope_of(json)
    }
}

/// Checks a JSON value against the definition `name` of the operation schema.
pub fn check_schema(name: &str, value: &Value) -> Result<(), Error> {
    match validate::validate(name, value) {
        Some(Ok(())) => Ok(()),
        Some(Err(violation)) => SchemaSnafu {
            at: violation.at,
            rule: violation.rule,
        }
        .fail(),
        None => NoSchemaSnafu { name }.fail(),
    }
}

/// Decodes a JSON value as the model `T` after checking it against `T`'s definition: an
/// operation's payload or answer, or any other definition of the operation schema.
pub fn decode_checked<T: Validated + DeserializeOwned>(value: Value) -> Result<T, Error> {
    check_schema(T::NAME, &value)?;
    serde_json::from_value(value).context(ControlSnafu)
}

/// Decodes a control frame's JSON as a frame of direction `F`.
pub fn decode_control_json<F: ControlFrame>(json: &[u8]) -> Result<F, Error> {
    match F::SCHEMA {
        None => serde_json::from_slice(json).context(ControlSnafu),
        Some(name) => {
            let value: Value = serde_json::from_slice(json).context(ControlSnafu)?;
            check_schema(name, &value)?;
            serde_json::from_value(value).context(ControlSnafu)
        }
    }
}

/// Decodes a frame's payload, an envelope, as a control frame of direction `F`.
pub fn decode_control<F: ControlFrame>(payload: &[u8]) -> Result<F, Error> {
    let envelope = F::Envelope::decode(payload).context(EnvelopeSnafu)?;
    let json = F::control_json(envelope).context(NotControlSnafu)?;
    decode_control_json(&json)
}

/// The canonical JSON of `value`: keys sorted by byte value, no insignificant whitespace.
pub fn canonical_json<T: Serialize>(value: &T) -> Result<Vec<u8>, Error> {
    let value = serde_json::to_value(value).context(ControlSnafu)?;
    let mut json = Vec::new();
    canonical::write(&value, &mut json).context(NotCanonicalSnafu)?;
    Ok(json)
}

/// One whole frame carrying `frame` as canonical JSON: the length, then the envelope.
pub fn encode_control<F: ControlFrame>(frame: &F) -> Result<Vec<u8>, Error> {
    let envelope = F::envelope(canonical_json(frame)?);
    let length = envelope.encoded_len();
    let mut out = Vec::with_capacity(FRAME_HEADER_BYTES + length);
    out.extend_from_slice(&frame_header(length)?);
    envelope.encode_raw(&mut out);
    Ok(out)
}

#[cfg(test)]
#[path = "control.test.rs"]
mod tests;
