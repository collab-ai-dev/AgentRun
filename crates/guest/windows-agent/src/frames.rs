//! The frames of the agent wire as the service reads and writes them; every frame and payload is
//! the wire crate's.
//!
//! A host's control frame is checked against the operation schema before it is decoded: a
//! request the schema refuses is answered `invalid_request` under its ID and the reader reads on;
//! any other frame that does not decode ends the connection. A stream's bytes travel in the
//! envelope's protobuf variants, sliced from the frame's own buffer, and an output frame is
//! written around its borrowed bytes.

use agentrun_guest_wire::agent::v1::{
    self as pb, ExecutionCredit, FileCredit, FileInput, GuestEnvelope, OutputCredit,
    guest_envelope, host_envelope,
};
use agentrun_guest_wire::operations::{
    AgentError, AgentResponse, ErrorFrame, GuestFrame, HostFrame, OutputStream, Response,
};
use agentrun_guest_wire::{StreamFrame, check_schema, encode_control};
use bytes::Bytes;
use serde_json::Value;

use crate::outbox::Frame;
use crate::refusal::invalid;

/// The operation schema's definition of a host frame.
const HOST_FRAME: &str = "HostFrame";

/// One frame the host sent.
// A frame is decoded once and moved to its handler, never copied by size.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum HostMessage {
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
    /// A session's input, which a Windows guest refuses: its request ID.
    SessionInput {
        /// The request's ID.
        request_id: u64,
    },
    /// How far a client takes an output stream of a process.
    OutputCredit(OutputCredit),
    /// An upload's bytes.
    FileInput(FileInput),
    /// A download's credit.
    FileCredit(FileCredit),
}

/// Why a frame ends the connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Malformed(pub String);

/// Decodes one frame's payload from the host.
pub fn decode_host(payload: Bytes) -> Result<HostMessage, Malformed> {
    let envelope =
        agentrun_guest_wire::decode_host(payload).map_err(|error| Malformed(error.to_string()))?;
    let Some(payload) = envelope.payload else {
        return Err(Malformed("the envelope carries nothing".to_string()));
    };
    Ok(match payload {
        host_envelope::Payload::ControlJson(json) => decode_control_json(&json)?,
        host_envelope::Payload::ExecutionInput(input) => HostMessage::ExecutionInput {
            execution_id: input.execution_id,
            offset: input.offset,
            data: input.data,
            eof: input.eof,
        },
        host_envelope::Payload::SessionInput(input) => HostMessage::SessionInput {
            request_id: input.request_id,
        },
        host_envelope::Payload::OutputCredit(credit) => HostMessage::OutputCredit(credit),
        host_envelope::Payload::FileInput(input) => HostMessage::FileInput(input),
        host_envelope::Payload::FileCredit(credit) => HostMessage::FileCredit(credit),
    })
}

/// Decodes a host's control JSON: a frame the schema holds, or a request it refuses.
fn decode_control_json(json: &[u8]) -> Result<HostMessage, Malformed> {
    let value: Value =
        serde_json::from_slice(json).map_err(|error| Malformed(error.to_string()))?;
    if let Err(refused) = check_schema(HOST_FRAME, &value) {
        let request_id = (value.get("op").and_then(Value::as_str) == Some("request"))
            .then(|| value.get("request_id").and_then(Value::as_u64))
            .flatten();
        return match request_id {
            Some(request_id) => Ok(HostMessage::Refused {
                request_id,
                error: invalid(format!("the request is invalid: {refused}")),
            }),
            None => Err(Malformed(refused.to_string())),
        };
    }
    serde_json::from_value(value)
        .map(HostMessage::Control)
        .map_err(|error| Malformed(error.to_string()))
}

/// A whole control frame.
pub fn control(frame: &GuestFrame) -> Option<Frame> {
    encode_control(frame).ok().map(Frame::Whole)
}

/// An error frame, under a request where it answers one.
pub fn error(request_id: Option<u64>, error: AgentError) -> GuestFrame {
    GuestFrame::Error(ErrorFrame { request_id, error })
}

/// A response frame.
pub fn response(request_id: u64, response: AgentResponse) -> GuestFrame {
    GuestFrame::Response(Response {
        request_id,
        response,
    })
}

fn wire_stream(stream: OutputStream) -> i32 {
    let wire = match stream {
        OutputStream::Stdout => pb::OutputStream::Stdout,
        OutputStream::Stderr => pb::OutputStream::Stderr,
        OutputStream::Pty => pb::OutputStream::Pty,
    };
    wire as i32
}

/// An execution's output frame around its bytes.
pub fn execution_output(
    execution_id: u64,
    stream: OutputStream,
    offset: u64,
    data: Bytes,
) -> Option<Frame> {
    StreamFrame::guest(guest_envelope::Payload::ExecutionOutput(
        pb::ExecutionOutput {
            execution_id,
            stream: wire_stream(stream),
            data,
            offset,
        },
    ))
    .ok()
    .map(Frame::Split)
}

/// A download's bytes.
pub fn file_output(transfer_id: u64, offset: u64, data: Bytes) -> Option<Frame> {
    StreamFrame::guest(guest_envelope::Payload::FileOutput(pb::FileOutput {
        transfer_id,
        data,
        offset,
    }))
    .ok()
    .map(Frame::Split)
}

fn credit(payload: guest_envelope::Payload) -> Option<Frame> {
    let envelope = GuestEnvelope {
        payload: Some(payload),
    };
    (agentrun_guest_wire::encode_guest(&envelope).ok()).map(Frame::Whole)
}

/// An upload's credit: the host may send up to `up_to`.
pub fn file_credit(transfer_id: u64, up_to: u64) -> Option<Frame> {
    credit(guest_envelope::Payload::FileCredit(FileCredit {
        transfer_id,
        up_to,
    }))
}

/// The credit of an execution's input: the host may send up to `up_to`.
pub fn execution_credit(execution_id: u64, up_to: u64) -> Option<Frame> {
    credit(guest_envelope::Payload::ExecutionCredit(ExecutionCredit {
        execution_id,
        up_to,
    }))
}

#[cfg(test)]
#[path = "frames.test.rs"]
mod tests;
