//! The frames of the agent wire as the agent reads and writes them; every frame and payload is
//! the wire crate's.
//!
//! A host's control frame is checked against the operation schema before it is decoded. A
//! request the schema refuses is answered `invalid_request` under its ID and the reader reads
//! on; any other frame that does not decode ends the connection. A stream's bytes travel in the
//! envelope's protobuf variants: the host's input is decoded from the frame's own buffer, so its
//! bytes are slices of the frame, and an output frame is written as the wire's
//! [`StreamFrame`], so its bytes are never copied into a frame buffer.

use agentrun_guest_wire::agent::v1::{
    self as pb, FileCredit, FileInput, GuestEnvelope, HostEnvelope, OutputCredit, SessionInput,
    guest_envelope, host_envelope,
};
use agentrun_guest_wire::operations::{OutputStream, OutputStreamName};
use agentrun_guest_wire::{
    AgentError, GuestFrame, HostFrame, StreamFrame, check_schema, encode_control,
};
use bytes::Bytes;
use prost::Message;
use serde_json::Value;
use snafu::{OptionExt, ResultExt};

use crate::error::{EnvelopeSnafu, Error, FrameSnafu, NoPayloadSnafu, WireSnafu, invalid};
use crate::writer::CreditOf;

/// The operation schema's definition of a host frame.
const HOST_FRAME: &str = "HostFrame";

/// One frame the host sent.
// A frame is decoded once and moved to its handler, never copied by size.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum HostMessage {
    /// A control frame.
    Control(HostFrame),
    /// A request the operation schema refuses: answered under its ID.
    Refused {
        /// The request's ID.
        request_id: u64,
        /// Why.
        error: AgentError,
    },
    /// An execution's input.
    ExecutionInput {
        /// The execution.
        execution_id: u64,
        /// The offset of the first byte.
        offset: u64,
        /// The bytes, a slice of the frame.
        data: Bytes,
        /// Whether the input ends here.
        eof: bool,
    },
    /// A session's input.
    SessionInput(SessionInput),
    /// An upload's bytes.
    FileInput(FileInput),
    /// A download's credit.
    FileCredit(FileCredit),
    /// An attached process's output credit.
    OutputCredit(OutputCredit),
}

/// Decodes one frame's payload from the host.
pub(crate) fn decode_host(payload: Bytes) -> Result<HostMessage, Error> {
    let envelope = HostEnvelope::decode(payload).context(EnvelopeSnafu)?;
    Ok(match envelope.payload.context(NoPayloadSnafu)? {
        host_envelope::Payload::ControlJson(json) => decode_control_json(&json)?,
        host_envelope::Payload::ExecutionInput(input) => HostMessage::ExecutionInput {
            execution_id: input.execution_id,
            offset: input.offset,
            data: input.data,
            eof: input.eof,
        },
        host_envelope::Payload::SessionInput(input) => HostMessage::SessionInput(input),
        host_envelope::Payload::FileInput(input) => HostMessage::FileInput(input),
        host_envelope::Payload::FileCredit(credit) => HostMessage::FileCredit(credit),
        host_envelope::Payload::OutputCredit(credit) => HostMessage::OutputCredit(credit),
    })
}

/// Decodes a host's control JSON: a frame the schema holds, or a request it refuses.
fn decode_control_json(json: &[u8]) -> Result<HostMessage, Error> {
    let value: Value = serde_json::from_slice(json).context(FrameSnafu)?;
    if let Err(refused) = check_schema(HOST_FRAME, &value) {
        return match refused_request(&value) {
            Some(request_id) => Ok(HostMessage::Refused {
                request_id,
                error: invalid(format!("the request is invalid: {refused}")),
            }),
            None => Err(refused).context(WireSnafu),
        };
    }
    serde_json::from_value(value)
        .map(HostMessage::Control)
        .context(FrameSnafu)
}

/// The ID of a request frame, where `value` is one and names its ID.
fn refused_request(value: &Value) -> Option<u64> {
    (value.get("op")?.as_str()? == "request")
        .then(|| value.get("request_id")?.as_u64())
        .flatten()
}

/// A whole control frame: the length, then the envelope.
pub(crate) fn encode_guest(frame: &GuestFrame) -> Result<Vec<u8>, Error> {
    encode_control(frame).context(WireSnafu)
}

/// The protobuf value of an output stream.
fn wire_stream(stream: OutputStream) -> i32 {
    let wire = match stream {
        OutputStream::Stdout => pb::OutputStream::Stdout,
        OutputStream::Stderr => pb::OutputStream::Stderr,
        OutputStream::Pty => pb::OutputStream::Pty,
    };
    wire as i32
}

/// The stream a credit names, where it names one.
pub(crate) fn stream_of(wire: i32) -> Option<OutputStream> {
    match pb::OutputStream::try_from(wire) {
        Ok(pb::OutputStream::Stdout) => Some(OutputStream::Stdout),
        Ok(pb::OutputStream::Stderr) => Some(OutputStream::Stderr),
        Ok(pb::OutputStream::Pty) => Some(OutputStream::Pty),
        Ok(pb::OutputStream::Unspecified) | Err(_) => None,
    }
}

/// The name an attach gives an output stream.
pub(crate) fn stream_name(stream: OutputStream) -> OutputStreamName {
    match stream {
        OutputStream::Stdout => OutputStreamName::Stdout,
        OutputStream::Stderr => OutputStreamName::Stderr,
        OutputStream::Pty => OutputStreamName::Pty,
    }
}

fn guest_frame(payload: guest_envelope::Payload) -> Result<StreamFrame, Error> {
    StreamFrame::guest(payload).context(WireSnafu)
}

/// An execution's output frame.
pub(crate) fn execution_output(
    execution_id: u64,
    stream: OutputStream,
    offset: u64,
    data: Bytes,
) -> Result<StreamFrame, Error> {
    guest_frame(guest_envelope::Payload::ExecutionOutput(
        pb::ExecutionOutput {
            execution_id,
            stream: wire_stream(stream),
            data,
            offset,
        },
    ))
}

/// A session's output frame.
pub(crate) fn session_output(
    session_id: u64,
    stream: OutputStream,
    offset: u64,
    data: Bytes,
) -> Result<StreamFrame, Error> {
    guest_frame(guest_envelope::Payload::SessionOutput(pb::SessionOutput {
        session_id,
        stream: wire_stream(stream),
        data,
        offset,
    }))
}

/// A download's bytes.
pub(crate) fn file_output(
    transfer_id: u64,
    offset: u64,
    data: Bytes,
) -> Result<StreamFrame, Error> {
    guest_frame(guest_envelope::Payload::FileOutput(pb::FileOutput {
        transfer_id,
        data,
        offset,
    }))
}

/// Bytes that come before the answer of a request.
pub(crate) fn response_data(
    request_id: u64,
    offset: u64,
    data: Bytes,
) -> Result<StreamFrame, Error> {
    guest_frame(guest_envelope::Payload::ResponseData(pb::ResponseData {
        request_id,
        data,
        offset,
    }))
}

/// The credit of an upload or an input: the host may send up to `up_to`.
pub(crate) fn credit_frame(of: CreditOf, up_to: u64) -> Result<Vec<u8>, Error> {
    use guest_envelope::Payload;
    let payload = match of {
        CreditOf::Upload(transfer_id) => Payload::FileCredit(FileCredit { transfer_id, up_to }),
        CreditOf::Execution(execution_id) => Payload::ExecutionCredit(pb::ExecutionCredit {
            execution_id,
            up_to,
        }),
        CreditOf::Session(session_id) => {
            Payload::SessionCredit(pb::SessionCredit { session_id, up_to })
        }
    };
    agentrun_guest_wire::encode_guest(&GuestEnvelope {
        payload: Some(payload),
    })
    .context(WireSnafu)
}

#[cfg(test)]
#[path = "frames.test.rs"]
mod tests;
