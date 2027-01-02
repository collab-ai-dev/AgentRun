#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use agentrun_identity::{SandboxId, TenantId};
use agentrun_net::channel::frames::{FrameReader, send_frame};
use agentrun_node_channel::records::RecordVersion;
use agentrun_node_channel::records::backing::{
    DiskReadRecord, MEMORY_DEVICE, MEMORY_OWNER, MEMORY_READS, MemoryBackingOwner,
    MemoryBackingSpec, MemoryDeviceSpec, MemoryReadRecord, Playback, PresentedMemoryDevice,
    ROOT_OWNER, ROOT_READS, RootfsBackingOwner, RootfsBackingSpec,
};
use agentrun_node_channel::remote::v1 as wire;
use agentrun_node_channel::{ContractVersion, frame_length};
use prost::Message;

use super::{BackingKind, ExpectedVmm, RemoteBackings, RemoteChannel, ServedBackings, records_dir};

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

fn envelope(answer: wire::answer::Answer) -> wire::Answer {
    wire::Answer {
        version: Some(ContractVersion::REMOTE.into()),
        answer: Some(answer),
    }
}

fn read_request(stream: &mut std::os::unix::net::UnixStream) -> wire::request::Request {
    let mut header = [0u8; 4];
    stream.read_exact(&mut header).unwrap();
    let mut body = vec![0u8; frame_length(header).unwrap()];
    stream.read_exact(&mut body).unwrap();
    wire::Request::decode(body.as_slice())
        .unwrap()
        .request
        .unwrap()
}

fn root_spec(system: &Path) -> RootfsBackingSpec {
    let dir = records_dir(system, BackingKind::Rootfs, sandbox(), 3);
    RootfsBackingSpec {
        version: RecordVersion::CURRENT,
        read_admission: None,
        sandbox: sandbox(),
        execution: 3,
        incarnation: "control-1".into(),
        manifest: "{}".into(),
        source: "sha256:00".into(),
        tenant_id: TenantId::parse("t0a1b2c3").unwrap(),
        artifact: None,
        grants: Vec::new(),
        owner_path: dir.join("owner.json"),
        lowers: Vec::new(),
        image_reads: None,
        held_base: None,
        device_root: None,
    }
}

fn memory_spec(system: &Path) -> MemoryBackingSpec {
    let dir = records_dir(system, BackingKind::Memory, sandbox(), 3);
    MemoryBackingSpec {
        version: RecordVersion::CURRENT,
        read_admission: None,
        sandbox: sandbox(),
        execution: 3,
        incarnation: "control-1".into(),
        manifest: "{}".into(),
        source: "sha256:00".into(),
        tenant_id: TenantId::parse("t0a1b2c3").unwrap(),
        artifact: None,
        grants: Vec::new(),
        listener_path: dir.join("pager.sock"),
        state_dir: dir,
        prefetch_pages: 0,
        fault_deadline_ms: 30_000,
        take_over: None,
        device: Some(MemoryDeviceSpec {
            queues: 4,
            queue_depth: 64,
            max_io_bytes: 256 << 10,
            part: None,
            base: None,
        }),
        playback: Playback::Off,
        playback_install: None,
        playback_budget_pages: 0,
        first_reads: Vec::new(),
    }
}

/// A remote process that serves one open of a root: it writes the owner record, hands a file
/// over as the device, wakes twice, then reads the expected VMM and closes.
fn serve_root(socket: PathBuf, device: PathBuf) -> JoinHandle<Option<wire::ExpectedVmm>> {
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let wire::request::Request::OpenRootfs(open) = read_request(&mut stream) else {
            panic!("an open of a root");
        };
        let spec: RootfsBackingSpec = serde_json::from_slice(&open.spec).unwrap();
        std::fs::create_dir_all(spec.owner_path.parent().unwrap()).unwrap();
        let owner = RootfsBackingOwner {
            version: RecordVersion::CURRENT,
            backing: 9,
            pid: 77,
            start_time: 5,
            sandbox: spec.sandbox,
            execution: spec.execution,
            incarnation: spec.incarnation.clone(),
            ended: false,
            device_id: 4,
            block_device: device.clone(),
            base: device.clone(),
            lower_bases: Vec::new(),
            lower_devices: Vec::new(),
        };
        std::fs::write(&spec.owner_path, serde_json::to_vec(&owner).unwrap()).unwrap();
        let file = std::fs::File::open(&device).unwrap();
        send_frame(
            &mut stream,
            &envelope(wire::answer::Answer::OpenedRootfs(wire::OpenedRootfs {
                backing: 9,
                pid: 77,
                start_time: 5,
            })),
            Some(file.as_fd()),
        )
        .unwrap();
        stream.write_all(&[1, 1]).unwrap();
        let mut reader = FrameReader::new();
        let frame = reader.read_frame(&stream).unwrap().unwrap();
        let message = wire::BackingMessage::decode(frame.as_slice()).unwrap();
        message
            .message
            .map(|wire::backing_message::Message::ExpectedVmm(vmm)| vmm)
    })
}

#[test]
fn a_root_open_hands_its_device_over_and_its_connection_carries_the_vmm() {
    let dir = tempfile::Builder::new().prefix("bk").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let device = dir.path().join("ublkb4");
    std::fs::write(&device, b"device bytes").unwrap();
    let server = serve_root(socket.clone(), device.clone());
    let channel = RemoteChannel::new(&socket);
    let opened = channel.open_rootfs(&root_spec(dir.path())).unwrap();
    assert_eq!(opened.backing, 9);
    assert_eq!(opened.pid, 77);
    assert_eq!(opened.owner.block_device, device);
    let mut handed = std::fs::File::from(opened.device);
    let mut bytes = String::new();
    handed.read_to_string(&mut bytes).unwrap();
    assert_eq!(bytes, "device bytes");
    assert!(!opened.connection.ended());
    opened
        .connection
        .expect_vmm(ExpectedVmm {
            pid: 1234,
            start_time: 99,
            uid: 0,
        })
        .unwrap();
    let vmm = server.join().unwrap().unwrap();
    assert_eq!((vmm.pid, vmm.start_time), (1234, 99));
    // The remote process closed its end: the backing ended.
    assert!(opened.connection.ended());
}

#[test]
fn a_memory_open_reads_the_device_its_records_present() {
    let dir = tempfile::Builder::new().prefix("bk").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let wire::request::Request::OpenMemory(open) = read_request(&mut stream) else {
            panic!("an open of memory");
        };
        let spec: MemoryBackingSpec = serde_json::from_slice(&open.spec).unwrap();
        std::fs::create_dir_all(&spec.state_dir).unwrap();
        let device = PresentedMemoryDevice {
            version: RecordVersion::CURRENT,
            backing: 11,
            device_id: 2,
            block_device: PathBuf::from("/dev/ublkb2"),
            part: None,
            base: None,
        };
        std::fs::write(
            spec.state_dir.join(MEMORY_DEVICE),
            serde_json::to_vec(&device).unwrap(),
        )
        .unwrap();
        let owner = MemoryBackingOwner {
            version: RecordVersion::CURRENT,
            backing: 11,
            pid: 77,
            start_time: 5,
            sandbox: spec.sandbox,
            execution: spec.execution,
            incarnation: spec.incarnation.clone(),
            listener_path: spec.listener_path.clone(),
            ended: false,
        };
        send_frame(
            &mut stream,
            &envelope(wire::answer::Answer::Opened(wire::Record {
                json: serde_json::to_vec(&owner).unwrap(),
            })),
            None,
        )
        .unwrap();
        stream
    });
    let channel = RemoteChannel::new(&socket);
    let opened = channel.open_memory(&memory_spec(dir.path())).unwrap();
    let _stream = server.join().unwrap();
    assert_eq!(opened.owner.backing, 11);
    assert_eq!(
        opened.device.unwrap().block_device,
        PathBuf::from("/dev/ublkb2")
    );
    assert!(!opened.connection.ended());
}

#[test]
fn a_sent_memory_open_is_answered_after_what_the_start_does_meanwhile() {
    let dir = tempfile::Builder::new().prefix("bk").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let (got, read) = std::sync::mpsc::channel();
    let (go, answer) = std::sync::mpsc::channel::<()>();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let wire::request::Request::OpenMemory(open) = read_request(&mut stream) else {
            panic!("an open of memory");
        };
        let spec: MemoryBackingSpec = serde_json::from_slice(&open.spec).unwrap();
        got.send(()).unwrap();
        // The answer waits until the start has done its other work.
        answer.recv().unwrap();
        let owner = MemoryBackingOwner {
            version: RecordVersion::CURRENT,
            backing: 12,
            pid: 77,
            start_time: 5,
            sandbox: spec.sandbox,
            execution: spec.execution,
            incarnation: spec.incarnation.clone(),
            listener_path: spec.listener_path.clone(),
            ended: false,
        };
        send_frame(
            &mut stream,
            &envelope(wire::answer::Answer::Opened(wire::Record {
                json: serde_json::to_vec(&owner).unwrap(),
            })),
            None,
        )
        .unwrap();
        stream
    });
    let channel = RemoteChannel::new(&socket);
    // The send returns before any answer: the remote process has the request.
    let sent = channel.send_memory(&memory_spec(dir.path())).unwrap();
    read.recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    go.send(()).unwrap();
    let opened = sent.receive().unwrap();
    let _stream = server.join().unwrap();
    assert_eq!(opened.owner.backing, 12);
    assert!(opened.device.is_none(), "this backing presents no device");
}

#[test]
fn a_refused_open_carries_whether_it_is_retryable() {
    let dir = tempfile::Builder::new().prefix("bk").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = read_request(&mut stream);
        send_frame(
            &mut stream,
            &envelope(wire::answer::Answer::Refused(wire::Refused {
                reason: "the remote process is recovering".into(),
                retryable: true,
            })),
            None,
        )
        .unwrap();
    });
    let channel = RemoteChannel::new(&socket);
    let error = channel.open_memory(&memory_spec(dir.path())).unwrap_err();
    server.join().unwrap();
    assert!(
        matches!(
            error,
            crate::error::EngineError::RemoteRefused {
                retryable: true,
                ..
            }
        ),
        "{error:?}"
    );
}

#[test]
fn a_memory_read_record_is_flushed_then_read_from_the_backing_s_records() {
    let dir = tempfile::Builder::new().prefix("bk").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let system = dir.path().join("system");
    let records = records_dir(&system, BackingKind::Memory, sandbox(), 4);
    let written = MemoryReadRecord {
        version: RecordVersion::CURRENT,
        reads: 3,
        full: false,
        runs: vec![[5, 2], [2, 1]],
    };
    let server = {
        let records = records.clone();
        let written = written.clone();
        std::thread::spawn(move || {
            let mut flushed = Vec::new();
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let wire::request::Request::FlushMemory(flush) = read_request(&mut stream) else {
                    panic!("a flush of memory");
                };
                assert_eq!(flush.kind, wire::BackingKind::Memory as i32);
                flushed.push((flush.sandbox, flush.execution));
                // The first flush finds a device that keeps no record; the second publishes one.
                if flushed.len() == 2 {
                    std::fs::create_dir_all(&records).unwrap();
                    std::fs::write(
                        records.join(MEMORY_READS),
                        serde_json::to_vec(&written).unwrap(),
                    )
                    .unwrap();
                }
                send_frame(
                    &mut stream,
                    &envelope(wire::answer::Answer::Flushed(wire::Flushed {})),
                    None,
                )
                .unwrap();
            }
            flushed
        })
    };
    let backings = RemoteBackings::new(RemoteChannel::new(&socket), &system, "i");
    assert_eq!(backings.memory_reads(sandbox(), 4).unwrap(), None);
    assert_eq!(backings.memory_reads(sandbox(), 4).unwrap(), Some(written));
    let flushed = server.join().unwrap();
    assert_eq!(flushed, vec![(sandbox().to_string(), 4); 2]);
}

#[test]
fn a_root_read_record_is_flushed_by_its_kind_then_read_from_the_root_backing_s_records() {
    let dir = tempfile::Builder::new().prefix("bk").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let system = dir.path().join("system");
    let records = records_dir(&system, BackingKind::Rootfs, sandbox(), 4);
    let written = DiskReadRecord {
        version: RecordVersion::CURRENT,
        reads: 2,
        full: false,
        block_bytes: 4096,
        runs: vec![[7, 1], [0, 3]],
    };
    let server = {
        let records = records.clone();
        let written = written.clone();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let wire::request::Request::FlushMemory(flush) = read_request(&mut stream) else {
                panic!("a flush");
            };
            std::fs::create_dir_all(&records).unwrap();
            std::fs::write(
                records.join(ROOT_READS),
                serde_json::to_vec(&written).unwrap(),
            )
            .unwrap();
            send_frame(
                &mut stream,
                &envelope(wire::answer::Answer::Flushed(wire::Flushed {})),
                None,
            )
            .unwrap();
            (flush.sandbox, flush.execution, flush.kind)
        })
    };
    let backings = RemoteBackings::new(RemoteChannel::new(&socket), &system, "i");
    assert_eq!(backings.disk_reads(sandbox(), 4).unwrap(), Some(written));
    assert_eq!(
        server.join().unwrap(),
        (sandbox().to_string(), 4, wire::BackingKind::Rootfs as i32)
    );
}

/// A memory open that asks for no device is answered by a pager: the socket that it takes the VMM at,
/// its receipt once it is armed, and what its guest gave back.
#[test]
fn a_memory_open_without_a_device_is_a_pager_s() {
    let dir = tempfile::Builder::new().prefix("bk").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let wire::request::Request::OpenMemory(open) = read_request(&mut stream) else {
            panic!("an open of memory");
        };
        let spec: MemoryBackingSpec = serde_json::from_slice(&open.spec).unwrap();
        assert!(spec.device.is_none());
        std::fs::create_dir_all(&spec.state_dir).unwrap();
        let owner = MemoryBackingOwner {
            version: RecordVersion::CURRENT,
            backing: 13,
            pid: 77,
            start_time: 5,
            sandbox: spec.sandbox,
            execution: spec.execution,
            incarnation: spec.incarnation.clone(),
            listener_path: spec.listener_path.clone(),
            ended: false,
        };
        let opened = wire::answer::Answer::Opened(wire::Record {
            json: serde_json::to_vec(&owner).unwrap(),
        });
        send_frame(&mut stream, &envelope(opened), None).unwrap();
        (stream, spec)
    });
    let backings = RemoteBackings::new(RemoteChannel::new(&socket), dir.path(), "epoch");
    let spec = MemoryBackingSpec {
        device: None,
        ..memory_spec(dir.path())
    };
    let served = backings.open_memory(spec).unwrap();
    let (_stream, asked) = server.join().unwrap();
    assert!(served.paged);
    assert_eq!(served.node, asked.listener_path);
    assert_eq!(served.hold.armed_for().unwrap(), None);
    let receipt = agentrun_node_channel::records::backing::ArmedPagerReceipt {
        version: RecordVersion::CURRENT,
        sandbox: asked.sandbox,
        execution: asked.execution,
        vmm: 4_321,
        image_bytes: 1 << 20,
        generations: 1,
    };
    let armed = (asked.state_dir).join(agentrun_node_channel::records::backing::MEMORY_ARMED);
    std::fs::write(&armed, serde_json::to_vec(&receipt).unwrap()).unwrap();
    assert_eq!(served.hold.armed_for().unwrap(), Some(4_321));
    // No pager kept records there: the capture is told so, and not that nothing was given back.
    assert!(
        backings
            .given_back(asked.sandbox, asked.execution, 256)
            .is_err()
    );
}

/// The remote process writes a backing's end in its owner's record, and its channel is not asked.
#[test]
fn the_records_of_a_backing_say_that_it_ended() {
    let dir = tempfile::Builder::new().prefix("bk").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let backings = RemoteBackings::new(RemoteChannel::new(&socket), dir.path(), "i");
    for (kind, owner) in [
        (BackingKind::Memory, MEMORY_OWNER),
        (BackingKind::Rootfs, ROOT_OWNER),
    ] {
        let has_ended = || backings.has_ended(kind, sandbox(), 4);
        assert!(!has_ended(), "it has no records");
        let records = records_dir(dir.path(), kind, sandbox(), 4);
        std::fs::create_dir_all(&records).unwrap();
        for (written, ended) in [
            (r#"{"ended":false,"backing":1}"#, false),
            (r#"{"ended":true,"backing":1}"#, true),
            (r#"{"backing":1}"#, false),
            ("{", false),
        ] {
            std::fs::write(records.join(owner), written).unwrap();
            assert_eq!(has_ended(), ended, "{written}");
        }
    }
}
