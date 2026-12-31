//! A client of one connection to the agent under test, one frame at a time.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use agentrun_guest_wire::agent::v1::{self as pb, guest_envelope, host_envelope};
use agentrun_guest_wire::operations::{
    EndTransferFrame, ExecAccepted, HostFrame, InputRefusedFrame, KillExecutionFrame, RequestFrame,
    TransferResult, UploadOpened,
};
use agentrun_guest_wire::{
    AgentError, AgentRequest, AgentResponse, GuestFrame, Hello, IdempotencyKey, StreamFrame,
    decode_control_json, decode_guest, encode_control, read_frame,
};
use bytes::Bytes;
use serde_json::{Value, json};
use snafu::ResultExt;

use crate::error::{BrokenSnafu, Fault, FrameSnafu, RefusedSnafu, RequestSnafu, SendSnafu};

/// One connection to the guest under test. Its reads end in an error past a bound the caller
/// sets, so that a silent agent fails a scenario instead of holding it.
pub trait Stream: Read + Write {}

impl<T: Read + Write> Stream for T {}

/// How an execution ended: its exit status and what it wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ended {
    pub(crate) status: i64,
    pub(crate) out: Vec<u8>,
    pub(crate) err: Vec<u8>,
}

/// How an upload was answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Moved {
    pub(crate) bytes: u64,
    pub(crate) sha256: Option<String>,
}

/// A key no other request of the guest has used, whatever ran against it before.
pub(crate) fn fresh_key() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("wire-{started:x}-{next}")
}

/// Fails the scenario with `rule` unless `kept`.
pub(crate) fn hold(kept: bool, rule: &'static str, saw: &dyn std::fmt::Debug) -> Result<(), Fault> {
    if kept {
        return Ok(());
    }
    BrokenSnafu {
        rule,
        saw: format!("{saw:?}"),
    }
    .fail()
}

/// The client.
pub(crate) struct Guest {
    stream: Box<dyn Stream>,
    /// Frames read while another answer was waited for.
    kept: VecDeque<guest_envelope::Payload>,
    next_request: u64,
}

impl Guest {
    /// Says hello over `stream`.
    pub(crate) fn greet(stream: Box<dyn Stream>) -> Result<Guest, Fault> {
        let mut guest = Guest {
            stream,
            kept: VecDeque::new(),
            next_request: 1,
        };
        guest.send(&HostFrame::Hello(Hello::fresh()))?;
        let ack = guest.control()?;
        hold(
            matches!(ack, GuestFrame::HelloAck(_)),
            "a hello is answered by the agent's version first",
            &ack,
        )?;
        let ready = guest.control()?;
        hold(
            matches!(ready, GuestFrame::Ready(_)),
            "a hello of a ready guest is answered by its readiness",
            &ready,
        )?;
        Ok(guest)
    }

    fn write(&mut self, frame: &[u8]) -> Result<(), Fault> {
        self.stream.write_all(frame).context(SendSnafu)?;
        self.stream.flush().context(SendSnafu)
    }

    fn send(&mut self, frame: &HostFrame) -> Result<(), Fault> {
        let bytes = encode_control(frame).context(FrameSnafu)?;
        self.write(&bytes)
    }

    fn send_stream(&mut self, payload: host_envelope::Payload) -> Result<(), Fault> {
        let frame = StreamFrame::host(payload).context(FrameSnafu)?;
        self.write(&frame.to_vec())
    }

    fn read(&mut self) -> Result<guest_envelope::Payload, Fault> {
        let mut payload = Vec::new();
        read_frame(&mut self.stream, &mut payload).context(FrameSnafu)?;
        let envelope = decode_guest(Bytes::from(payload)).context(FrameSnafu)?;
        match envelope.payload {
            Some(payload) => Ok(payload),
            None => BrokenSnafu {
                rule: "a frame carries a payload",
                saw: "none".to_string(),
            }
            .fail(),
        }
    }

    /// The next frame, one kept from before first.
    fn next(&mut self) -> Result<guest_envelope::Payload, Fault> {
        match self.kept.pop_front() {
            Some(frame) => Ok(frame),
            None => self.read(),
        }
    }

    fn control(&mut self) -> Result<GuestFrame, Fault> {
        match self.next()? {
            guest_envelope::Payload::ControlJson(json) => {
                decode_control_json(&json).context(FrameSnafu)
            }
            other => BrokenSnafu {
                rule: "the handshake is control frames alone",
                saw: format!("{other:?}"),
            }
            .fail(),
        }
    }

    /// Sends a request under `key` and answers with what the agent says of it. Other frames
    /// wait for whoever reads them.
    fn ask(
        &mut self,
        key: &str,
        request: Value,
    ) -> Result<Result<AgentResponse, AgentError>, Fault> {
        let request: AgentRequest = serde_json::from_value(request).context(RequestSnafu)?;
        let idempotency_key = IdempotencyKey::try_from(key).map_err(|saw| {
            BrokenSnafu {
                rule: "the scenario's own key fits the wire",
                saw,
            }
            .build()
        })?;
        let request_id = self.next_request;
        self.next_request += 1;
        self.send(&HostFrame::Request(RequestFrame {
            request_id,
            idempotency_key,
            request,
        }))?;
        loop {
            let payload = self.read()?;
            if let guest_envelope::Payload::ControlJson(json) = &payload {
                match decode_control_json(json).context(FrameSnafu)? {
                    GuestFrame::Response(response) if response.request_id == request_id => {
                        return Ok(Ok(response.response));
                    }
                    GuestFrame::Error(error) if error.request_id == Some(request_id) => {
                        return Ok(Err(error.error));
                    }
                    _ => {}
                }
            }
            self.kept.push_back(payload);
        }
    }

    /// The answer to a request that the agent must not refuse.
    pub(crate) fn request(
        &mut self,
        key: &str,
        what: &'static str,
        request: Value,
    ) -> Result<AgentResponse, Fault> {
        match self.ask(key, request)? {
            Ok(answer) => Ok(answer),
            Err(refused) => RefusedSnafu {
                what,
                refused: Box::new(refused),
            }
            .fail(),
        }
    }

    /// The refusal of a request that the agent must refuse.
    pub(crate) fn refusal(
        &mut self,
        key: &str,
        rule: &'static str,
        request: Value,
    ) -> Result<AgentError, Fault> {
        match self.ask(key, request)? {
            Err(refused) => Ok(refused),
            Ok(answer) => BrokenSnafu {
                rule,
                saw: format!("{answer:?}"),
            }
            .fail(),
        }
    }

    /// Starts `argv` under `key`.
    pub(crate) fn execute(&mut self, key: &str, argv: &[String]) -> Result<ExecAccepted, Fault> {
        self.accepted(
            key,
            json!({"operation": "execute", "payload": {"argv": argv}}),
        )
    }

    /// The execution that the start `request` is answered with.
    pub(crate) fn accepted(&mut self, key: &str, request: Value) -> Result<ExecAccepted, Fault> {
        match self.request(key, "a start", request)? {
            AgentResponse::ExecAccepted(accepted) => Ok(accepted),
            other => BrokenSnafu {
                rule: "a start is answered with its execution",
                saw: format!("{other:?}"),
            }
            .fail(),
        }
    }

    /// Starts `argv` under a key of its own: the execution.
    pub(crate) fn start(&mut self, argv: &[String]) -> Result<u64, Fault> {
        Ok(self.execute(&fresh_key(), argv)?.execution_id)
    }

    /// Reads `execution`'s output from the offsets `from` until its exit: every frame starts
    /// where the one before it ended.
    pub(crate) fn finish_from(&mut self, execution: u64, from: [u64; 2]) -> Result<Ended, Fault> {
        let mut ended = Ended {
            status: 0,
            out: Vec::new(),
            err: Vec::new(),
        };
        loop {
            match self.next()? {
                guest_envelope::Payload::ExecutionOutput(output)
                    if output.execution_id == execution =>
                {
                    let (held, start) = if output.stream == pb::OutputStream::Stdout as i32 {
                        (&mut ended.out, from[0])
                    } else {
                        (&mut ended.err, from[1])
                    };
                    hold(
                        output.offset == start + held.len() as u64,
                        "an output frame starts where the one before it ended",
                        &(output.stream, output.offset, start, held.len()),
                    )?;
                    held.extend_from_slice(&output.data);
                }
                guest_envelope::Payload::ControlJson(json) => {
                    if let GuestFrame::Exit(exit) =
                        decode_control_json(&json).context(FrameSnafu)?
                        && exit.result.execution_id == execution
                    {
                        ended.status = exit.result.exit_code;
                        return Ok(ended);
                    }
                }
                _ => {}
            }
        }
    }

    /// Reads `execution` from its first byte until its exit.
    pub(crate) fn finish(&mut self, execution: u64) -> Result<Ended, Fault> {
        self.finish_from(execution, [0, 0])
    }

    /// Sends input at `offset`.
    pub(crate) fn input(
        &mut self,
        execution_id: u64,
        offset: u64,
        data: &[u8],
        eof: bool,
    ) -> Result<(), Fault> {
        self.send_stream(host_envelope::Payload::ExecutionInput(pb::ExecutionInput {
            execution_id,
            data: Bytes::copy_from_slice(data),
            eof,
            offset,
        }))
    }

    /// Ends `execution_id`.
    pub(crate) fn kill(&mut self, execution_id: u64) -> Result<(), Fault> {
        self.send(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id,
            grace_ms: None,
        }))
    }

    /// Takes `execution`'s standard output as far as `up_to`.
    pub(crate) fn take(&mut self, execution: u64, up_to: u64) -> Result<(), Fault> {
        self.send_stream(host_envelope::Payload::OutputCredit(pb::OutputCredit {
            process: Some(pb::output_credit::Process::ExecutionId(execution)),
            stream: pb::OutputStream::Stdout as i32,
            up_to,
        }))
    }

    /// The next `bytes` of `execution`'s standard output.
    pub(crate) fn output(&mut self, execution: u64, bytes: usize) -> Result<Vec<u8>, Fault> {
        let mut read = Vec::new();
        while read.len() < bytes {
            if let guest_envelope::Payload::ExecutionOutput(output) = self.next()?
                && output.execution_id == execution
            {
                read.extend_from_slice(&output.data);
            }
        }
        Ok(read)
    }

    /// The next control frame that `wanted` takes something from.
    fn until<T>(&mut self, wanted: impl Fn(GuestFrame) -> Option<T>) -> Result<T, Fault> {
        loop {
            if let guest_envelope::Payload::ControlJson(json) = self.next()?
                && let Some(found) = wanted(decode_control_json(&json).context(FrameSnafu)?)
            {
                return Ok(found);
            }
        }
    }

    /// The refusal of input of `execution`.
    pub(crate) fn input_refused(&mut self, execution: u64) -> Result<InputRefusedFrame, Fault> {
        self.until(|frame| match frame {
            GuestFrame::InputRefused(refused) if refused.execution_id == execution => Some(refused),
            _ => None,
        })
    }

    /// The word that another connection took `execution`.
    pub(crate) fn detached(&mut self, execution: u64) -> Result<(), Fault> {
        self.until(|frame| match frame {
            GuestFrame::Detached(detached) if detached.id == execution => Some(()),
            _ => None,
        })
    }

    /// How the transfer `id` failed.
    pub(crate) fn transfer_failed(&mut self, id: u64) -> Result<AgentError, Fault> {
        self.until(|frame| match frame {
            GuestFrame::TransferFailed(failed) if failed.transfer_id == id => Some(failed.error),
            _ => None,
        })
    }

    /// How the transfer `id` ended.
    pub(crate) fn transfer_ended(&mut self, id: u64) -> Result<TransferResult, Fault> {
        self.until(|frame| match frame {
            GuestFrame::TransferEnded(ended) if ended.transfer_id == id => Some(ended.result),
            _ => None,
        })
    }

    /// Gives the transfer `transfer_id` up.
    pub(crate) fn end_transfer(&mut self, transfer_id: u64) -> Result<(), Fault> {
        self.send(&HostFrame::EndTransfer(EndTransferFrame { transfer_id }))
    }

    /// Sends bytes of an upload.
    pub(crate) fn file_input(
        &mut self,
        transfer_id: u64,
        offset: u64,
        data: &[u8],
        eof: bool,
    ) -> Result<(), Fault> {
        self.send_stream(host_envelope::Payload::FileInput(pb::FileInput {
            transfer_id,
            data: Bytes::copy_from_slice(data),
            eof,
            offset,
        }))
    }

    /// Opens an upload to `path` that commits in one step.
    pub(crate) fn open_upload(&mut self, key: &str, path: &str) -> Result<UploadOpened, Fault> {
        let request = json!({"operation": "open_transfer", "payload": {
            "path": path,
            "direction": {"kind": "upload", "commit": "atomic"},
            "digest": "sha256",
        }});
        match self.request(key, "an upload", request)? {
            AgentResponse::UploadOpened(opened) => Ok(opened),
            other => BrokenSnafu {
                rule: "an upload is opened",
                saw: format!("{other:?}"),
            }
            .fail(),
        }
    }

    /// Uploads `data` to `path` in one atomic commit, never past the agent's credit.
    pub(crate) fn upload(&mut self, path: &str, data: &[u8]) -> Result<Moved, Fault> {
        let opened = self.open_upload(&fresh_key(), path)?;
        let mut credit = opened.credit;
        let mut sent = 0usize;
        let mut done = false;
        loop {
            while !done && (sent < data.len() || data.is_empty()) && (sent as u64) < credit {
                let room = usize::try_from(credit).unwrap_or(usize::MAX) - sent;
                let take = (data.len() - sent).min(room).min(FRAME);
                let end = sent + take;
                done = end == data.len();
                let offset = sent as u64;
                self.file_input(opened.transfer_id, offset, &data[sent..end], done)?;
                sent = end;
            }
            match self.next()? {
                guest_envelope::Payload::FileCredit(more)
                    if more.transfer_id == opened.transfer_id =>
                {
                    credit = credit.max(more.up_to);
                }
                guest_envelope::Payload::ControlJson(json) => {
                    if let Some(moved) = transfer_end(&json, opened.transfer_id)? {
                        return Ok(moved);
                    }
                }
                _ => {}
            }
        }
    }

    /// Downloads the file at `path`, granting credit once half a window of it is used.
    pub(crate) fn download(&mut self, path: &str) -> Result<(Vec<u8>, Moved), Fault> {
        let request = json!({"operation": "open_transfer", "payload": {
            "path": path,
            "direction": {"kind": "download", "window": WINDOW},
            "digest": "sha256",
        }});
        let opened = match self.request(&fresh_key(), "a download", request)? {
            AgentResponse::DownloadOpened(opened) => opened,
            other => {
                return BrokenSnafu {
                    rule: "a download is opened",
                    saw: format!("{other:?}"),
                }
                .fail();
            }
        };
        let mut received = Vec::new();
        let mut credit = WINDOW;
        loop {
            match self.next()? {
                guest_envelope::Payload::FileOutput(output)
                    if output.transfer_id == opened.transfer_id =>
                {
                    hold(
                        output.offset == received.len() as u64,
                        "a download's frame starts where the one before it ended",
                        &(output.offset, received.len()),
                    )?;
                    received.extend_from_slice(&output.data);
                    hold(
                        received.len() as u64 <= credit,
                        "a download stays within the host's credit",
                        &(received.len(), credit),
                    )?;
                    if credit - received.len() as u64 <= WINDOW / 2 {
                        credit = received.len() as u64 + WINDOW;
                        self.send_stream(host_envelope::Payload::FileCredit(pb::FileCredit {
                            transfer_id: opened.transfer_id,
                            up_to: credit,
                        }))?;
                    }
                }
                guest_envelope::Payload::ControlJson(json) => {
                    if let Some(moved) = transfer_end(&json, opened.transfer_id)? {
                        return Ok((received, moved));
                    }
                }
                _ => {}
            }
        }
    }
}

/// The bytes of one upload frame.
const FRAME: usize = 256 << 10;

/// The credit a download holds at most.
const WINDOW: u64 = 1 << 20;

/// How the transfer `id` ended, if `json` says so.
fn transfer_end(json: &[u8], id: u64) -> Result<Option<Moved>, Fault> {
    match decode_control_json(json).context(FrameSnafu)? {
        GuestFrame::TransferEnded(ended) if ended.transfer_id == id => Ok(Some(Moved {
            bytes: ended.result.bytes,
            sha256: ended.result.sha256,
        })),
        GuestFrame::TransferFailed(failed) if failed.transfer_id == id => RefusedSnafu {
            what: "a transfer under way",
            refused: Box::new(failed.error),
        }
        .fail(),
        _ => Ok(None),
    }
}
