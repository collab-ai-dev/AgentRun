//! Every decoder of the guest's connections over hostile bytes: arbitrary input, and frames of the
//! wire with bytes overwritten. No decoder panics, and what one accepts it writes back to what it
//! reads again as the same.

use bytes::Bytes;
use proptest::prelude::*;
use prost::Message;

use crate::agent::v1::{SessionInput, host_envelope};
use crate::boot::BootArguments;
use crate::forward::{ForwardPrelude, ForwardReply};
use crate::operations::{GuestFrame, HostFrame};
use crate::transport::{parse_connect_line, parse_connect_reply};
use crate::{
    ControlFrame, FRAME_HEADER_BYTES, MAX_PAYLOAD_BYTES, StreamFrame, decode_control, decode_guest,
    decode_host, encode_control, encode_guest, encode_host, read_frame, split_frame,
};

/// The frames of the wire's vectors, and one of a stream's bytes.
fn frames() -> &'static [Vec<u8>] {
    static FRAMES: std::sync::OnceLock<Vec<Vec<u8>>> = std::sync::OnceLock::new();
    FRAMES.get_or_init(|| {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../fixtures/vectors/guest-wire/frames.valid.json"
        );
        let vectors: Vec<serde_json::Value> =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let mut frames: Vec<Vec<u8>> = (vectors.iter())
            .map(|vector| hex::decode(vector["bytes_hex"].as_str().unwrap()).unwrap())
            .collect();
        let input = host_envelope::Payload::SessionInput(SessionInput {
            request_id: 1 << 40,
            idempotency_key: "k-1".to_owned(),
            session_id: 3,
            data: Bytes::from_static(b"echo\n"),
            eof: true,
            offset: 300,
        });
        frames.push(StreamFrame::host(input).unwrap().to_vec());
        frames
    })
}

fn control<F: ControlFrame + PartialEq + std::fmt::Debug>(payload: &[u8]) {
    let Ok(frame) = decode_control::<F>(payload) else {
        return;
    };
    let again = encode_control(&frame).unwrap();
    let decoded = decode_control::<F>(&again[FRAME_HEADER_BYTES..]).unwrap();
    assert_eq!(decoded, frame);
}

/// A payload as each side of the wire reads it.
fn payload(bytes: &[u8]) {
    control::<HostFrame>(bytes);
    control::<GuestFrame>(bytes);
    let shared = Bytes::copy_from_slice(bytes);
    if let Ok(envelope) = decode_host(shared.clone())
        && envelope.encoded_len() > 0
    {
        let frame = encode_host(&envelope).unwrap();
        let again = Bytes::copy_from_slice(&frame[FRAME_HEADER_BYTES..]);
        assert_eq!(decode_host(again).unwrap(), envelope);
    }
    if let Ok(envelope) = decode_guest(shared)
        && envelope.encoded_len() > 0
    {
        let frame = encode_guest(&envelope).unwrap();
        let again = Bytes::copy_from_slice(&frame[FRAME_HEADER_BYTES..]);
        assert_eq!(decode_guest(again).unwrap(), envelope);
    }
}

/// Words of a kernel command line near the ones the guest reads.
fn words() -> impl Strategy<Value = String> {
    let key = prop::sample::select(vec![
        "agentrun_root",
        "agentrun_lower",
        "agentrun_lower_devices",
        "agentrun_lower_dax",
        "agentrun_direct",
        "agentrun_disk_atime",
        "agentrun_dev_shm",
        "agentrun_reclaim_min_age_ms",
        "agentrun_android",
        "aspace",
        "agentrun_sentry_userns",
        "agentrun_net_v1_mtu",
        "agentrun_net_v1_gateway_mac",
        "agentrun_net_v1_ipv4",
        "agentrun_net_v1_ipv6",
        "agentrun_net_v1_dns",
    ]);
    let value = prop_oneof![
        prop::sample::select(vec![
            "block:/dev/vdb",
            "/dev/pmem0",
            "/dev/pmem1,/dev/pmem2",
            "1",
            "on",
            "noatime",
            "64",
            "1500",
            "02:53:42:00:00:01",
            "169.254.0.21/30,169.254.0.22",
            "169.254.0.22",
            "fd00::2/64,fd00::1",
            "/data:/var/lib/x",
        ])
        .prop_map(str::to_owned),
        "[0-9a-f:./,]{0,24}",
        any::<String>(),
    ];
    let word = (key, value).prop_map(|(key, value)| format!("{key}={value}"));
    let line = prop::collection::vec(word, 0..10);
    line.prop_map(|words| {
        format!(
            "agentrun_root=block:/dev/vdb agentrun_lower=/dev/pmem0 {}",
            words.join(" ")
        )
    })
}

proptest! {
    #[test]
    fn a_damaged_frame_decodes_to_what_it_writes_or_is_refused(
        pick in any::<prop::sample::Index>(),
        damage in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..6),
        cut in any::<prop::sample::Index>(),
        whole in any::<bool>(),
    ) {
        let mut frame = pick.get(frames()).clone();
        for (at, byte) in damage {
            let at = at.index(frame.len());
            frame[at] = byte;
        }
        if !whole {
            frame.truncate(cut.index(frame.len() + 1));
        }
        let split = split_frame(&frame);
        let mut read = Vec::new();
        let streamed = read_frame(&mut &frame[..], &mut read);
        prop_assert!(read.len() <= MAX_PAYLOAD_BYTES as usize);
        match split {
            Ok(Some((bytes, taken))) => {
                prop_assert_eq!(taken, FRAME_HEADER_BYTES + bytes.len());
                prop_assert!(streamed.is_ok() && read == bytes);
                payload(bytes);
            }
            Ok(None) | Err(_) => prop_assert!(streamed.is_err()),
        }
        payload(&frame[FRAME_HEADER_BYTES.min(frame.len())..]);
    }

    #[test]
    fn arbitrary_bytes_are_decoded_or_refused(
        bytes in prop::collection::vec(any::<u8>(), 0..600),
    ) {
        let _ = split_frame(&bytes);
        payload(&bytes);
    }

    #[test]
    fn a_line_reads_back_as_what_it_said(
        start in prop::sample::select(vec!["", "FORWARD ", "OK ", "OK", "ERR ", "CONNECT "]),
        rest in prop_oneof![
            "[0-9 ]{0,40}".prop_map(String::into_bytes),
            "[a-z_]{0,30}".prop_map(String::into_bytes),
            prop::collection::vec(any::<u8>(), 0..70),
        ],
        newline in any::<bool>(),
    ) {
        let mut line = start.as_bytes().to_vec();
        line.extend_from_slice(&rest);
        if newline {
            line.push(b'\n');
        }
        if let Ok(prelude) = ForwardPrelude::parse(&line) {
            prop_assert_eq!(ForwardPrelude::parse(prelude.line().as_bytes()).unwrap(), prelude);
        }
        if let Ok(reply) = ForwardReply::parse(&line) {
            // A code that nobody knows is read as the one that says as much.
            prop_assert_eq!(ForwardReply::parse(reply.line().as_bytes()).unwrap(), reply);
            prop_assert!(reply != ForwardReply::Ok || line == b"OK\n");
        }
        let _ = (parse_connect_line(&line), parse_connect_reply(&line));
    }

    #[test]
    fn a_command_line_reads_back_as_what_it_said(line in words()) {
        if let Ok(arguments) = BootArguments::parse(&line) {
            let again = arguments.render().unwrap().join(" ");
            prop_assert_eq!(BootArguments::parse(&again).unwrap(), arguments);
        }
    }
}
