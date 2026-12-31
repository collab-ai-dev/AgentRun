//! Stream frames written without a copy: a frame that carries a stream's bytes is a head (the
//! length, the envelope's keys and the fields before the bytes), the borrowed bytes, and a tail
//! (the fields after them), sent in one vectored write. The three parts are byte for byte the
//! frame the protobuf encoding writes.

use bytes::Bytes;
use prost::Message;
use prost::encoding::{WireType, encode_key, encode_varint, encoded_len_varint, key_len};
use snafu::ResultExt;

use crate::agent::v1::{
    ExecutionInput, ExecutionOutput, FileInput, FileOutput, GuestEnvelope, HostEnvelope,
    ResponseData, SessionInput, SessionOutput, guest_envelope, host_envelope,
};
use crate::error::{EnvelopeSnafu, Error};
use crate::frame::{FRAME_HEADER_BYTES, frame_header};

/// One frame as a head, borrowed bytes and a tail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamFrame {
    head: Vec<u8>,
    data: Bytes,
    tail: Vec<u8>,
}

/// A message's fields around its bytes: those before, the bytes' field number, the bytes, and
/// those after, each part a message whose other fields are left at their defaults.
struct Split {
    envelope_tag: u32,
    before: Vec<u8>,
    data_tag: Option<u32>,
    data: Bytes,
    after: Vec<u8>,
}

impl Split {
    fn message(envelope_tag: u32, before: impl Message, data_tag: u32, data: Bytes) -> Split {
        Split {
            envelope_tag,
            before: before.encode_to_vec(),
            data_tag: Some(data_tag),
            data,
            after: Vec::new(),
        }
    }

    fn then(mut self, after: impl Message) -> Split {
        self.after = after.encode_to_vec();
        self
    }

    /// A bytes field of the envelope itself, such as the control JSON.
    fn bytes(envelope_tag: u32, data: Bytes) -> Split {
        Split {
            envelope_tag,
            before: Vec::new(),
            data_tag: None,
            data,
            after: Vec::new(),
        }
    }

    fn into_frame(self) -> Result<StreamFrame, Error> {
        let data_len = self.data.len();
        // Like the encoding, an empty bytes field of a message is left out.
        let data_field = match self.data_tag {
            Some(tag) if data_len > 0 => {
                key_len(tag) + encoded_len_varint(data_len as u64) + data_len
            }
            Some(_) => 0,
            None => data_len,
        };
        let inner = self.before.len() + data_field + self.after.len();
        let envelope = key_len(self.envelope_tag) + encoded_len_varint(inner as u64) + inner;
        let mut head = Vec::with_capacity(FRAME_HEADER_BYTES + 32 + self.before.len());
        head.extend_from_slice(&frame_header(envelope)?);
        encode_key(self.envelope_tag, WireType::LengthDelimited, &mut head);
        encode_varint(inner as u64, &mut head);
        head.extend_from_slice(&self.before);
        let data = match self.data_tag {
            Some(tag) if data_len > 0 => {
                encode_key(tag, WireType::LengthDelimited, &mut head);
                encode_varint(data_len as u64, &mut head);
                self.data
            }
            Some(_) => Bytes::new(),
            None => self.data,
        };
        Ok(StreamFrame {
            head,
            data,
            tail: self.after,
        })
    }
}

impl StreamFrame {
    /// A frame the host sends.
    pub fn host(payload: host_envelope::Payload) -> Result<StreamFrame, Error> {
        use host_envelope::Payload as P;
        let split = match payload {
            P::ControlJson(json) => Split::bytes(1, Bytes::from(json)),
            P::ExecutionInput(m) => Split::message(
                2,
                ExecutionInput {
                    execution_id: m.execution_id,
                    ..Default::default()
                },
                2,
                m.data,
            )
            .then(ExecutionInput {
                eof: m.eof,
                offset: m.offset,
                ..Default::default()
            }),
            P::SessionInput(m) => Split::message(
                3,
                SessionInput {
                    request_id: m.request_id,
                    idempotency_key: m.idempotency_key,
                    session_id: m.session_id,
                    ..Default::default()
                },
                4,
                m.data,
            )
            .then(SessionInput {
                eof: m.eof,
                offset: m.offset,
                ..Default::default()
            }),
            P::FileInput(m) => Split::message(
                4,
                FileInput {
                    transfer_id: m.transfer_id,
                    ..Default::default()
                },
                2,
                m.data,
            )
            .then(FileInput {
                eof: m.eof,
                offset: m.offset,
                ..Default::default()
            }),
            P::FileCredit(m) => Split::message(5, m, 0, Bytes::new()),
            P::OutputCredit(m) => Split::message(6, m, 0, Bytes::new()),
        };
        split.into_frame()
    }

    /// A frame the guest sends.
    pub fn guest(payload: guest_envelope::Payload) -> Result<StreamFrame, Error> {
        use guest_envelope::Payload as P;
        let split = match payload {
            P::ControlJson(json) => Split::bytes(1, Bytes::from(json)),
            P::ExecutionOutput(m) => Split::message(
                2,
                ExecutionOutput {
                    execution_id: m.execution_id,
                    stream: m.stream,
                    ..Default::default()
                },
                3,
                m.data,
            )
            .then(ExecutionOutput {
                offset: m.offset,
                ..Default::default()
            }),
            P::SessionOutput(m) => Split::message(
                3,
                SessionOutput {
                    session_id: m.session_id,
                    stream: m.stream,
                    ..Default::default()
                },
                3,
                m.data,
            )
            .then(SessionOutput {
                offset: m.offset,
                ..Default::default()
            }),
            P::ResponseData(m) => Split::message(
                4,
                ResponseData {
                    request_id: m.request_id,
                    ..Default::default()
                },
                2,
                m.data,
            )
            .then(ResponseData {
                offset: m.offset,
                ..Default::default()
            }),
            P::FileOutput(m) => Split::message(
                5,
                FileOutput {
                    transfer_id: m.transfer_id,
                    ..Default::default()
                },
                2,
                m.data,
            )
            .then(FileOutput {
                offset: m.offset,
                ..Default::default()
            }),
            P::FileCredit(m) => Split::message(6, m, 0, Bytes::new()),
            P::ExecutionCredit(m) => Split::message(7, m, 0, Bytes::new()),
            P::SessionCredit(m) => Split::message(8, m, 0, Bytes::new()),
        };
        split.into_frame()
    }

    /// The three parts, in the order they are written.
    pub fn parts(&self) -> [&[u8]; 3] {
        [&self.head, &self.data, &self.tail]
    }

    /// The frame's length, header included.
    pub fn len(&self) -> usize {
        self.head.len() + self.data.len() + self.tail.len()
    }

    /// Whether the frame is empty; a frame never is.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The whole frame in one buffer.
    pub fn to_vec(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.len());
        for part in self.parts() {
            out.extend_from_slice(part);
        }
        out
    }
}

/// One whole frame carrying a host envelope, encoded in one buffer.
pub fn encode_host(envelope: &HostEnvelope) -> Result<Vec<u8>, Error> {
    encode_envelope(envelope)
}

/// One whole frame carrying a guest envelope, encoded in one buffer.
pub fn encode_guest(envelope: &GuestEnvelope) -> Result<Vec<u8>, Error> {
    encode_envelope(envelope)
}

/// Decodes a frame's payload as a host envelope; a stream's bytes are slices of `payload`.
pub fn decode_host(payload: Bytes) -> Result<HostEnvelope, Error> {
    HostEnvelope::decode(payload).context(EnvelopeSnafu)
}

/// Decodes a frame's payload as a guest envelope; a stream's bytes are slices of `payload`.
pub fn decode_guest(payload: Bytes) -> Result<GuestEnvelope, Error> {
    GuestEnvelope::decode(payload).context(EnvelopeSnafu)
}

fn encode_envelope(envelope: &impl Message) -> Result<Vec<u8>, Error> {
    let length = envelope.encoded_len();
    let mut out = Vec::with_capacity(FRAME_HEADER_BYTES + length);
    out.extend_from_slice(&frame_header(length)?);
    envelope.encode_raw(&mut out);
    Ok(out)
}

#[cfg(test)]
#[path = "stream.test.rs"]
mod tests;
