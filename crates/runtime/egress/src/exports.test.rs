use std::time::Duration;

use agentrun_node_channel::net::v1 as wire;
use sha2::Digest as _;
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

use super::*;
use crate::export::{Handle, Tree};
use crate::rpc::XdrOut;
use crate::rpc::tests::call;
use crate::support::sample_toolkit;

fn key() -> AdmissionKey {
    AdmissionKey {
        epoch: "e1".into(),
        mark: 3,
    }
}

fn service() -> Arc<ExportService> {
    let service = ExportService::new();
    let image = sample_toolkit();
    let digest: [u8; 32] = sha2::Sha256::digest(&image).into();
    let mut tables = service.write();
    tables.add_image_bytes(digest, Box::new(image));
    tables
        .set_table(
            &key(),
            &[wire::ExportEntry {
                index: 0,
                tree: wire::ExportTree::Mounts as i32,
                name: "0".into(),
                digest: digest.to_vec(),
                toolkit: "tk".into(),
            }],
        )
        .unwrap();
    drop(tables);
    service
}

fn marked(record: &[u8]) -> Vec<u8> {
    let mut out = ((record.len() as u32) | 0x8000_0000).to_be_bytes().to_vec();
    out.extend_from_slice(record);
    out
}

/// Reads one reply record; answers its xid and body after the accept status.
async fn reply(stream: &mut tokio::io::DuplexStream) -> (u32, Vec<u8>) {
    let mut marker = [0u8; 4];
    stream.read_exact(&mut marker).await.unwrap();
    let length = (u32::from_be_bytes(marker) & 0x7fff_ffff) as usize;
    let mut record = vec![0u8; length];
    stream.read_exact(&mut record).await.unwrap();
    let xid = u32::from_be_bytes(record[..4].try_into().unwrap());
    (xid, record[20..].to_vec())
}

#[tokio::test]
async fn pipelined_calls_are_each_answered_by_xid() {
    let (server, mut guest) = duplex(1 << 20);
    let cut = CancellationToken::new();
    let connection = ExportConnection {
        service: service(),
        key: key(),
        execution_reads: Arc::new(Semaphore::new(READS_PER_EXECUTION)),
        cut: cut.clone(),
    };
    let served = tokio::spawn(connection.serve(server));
    let mut path = XdrOut::default();
    path.opaque(b"/mounts");
    let mut lookup = XdrOut::default();
    lookup
        .opaque(&Handle::Root(Tree::Mounts).encode())
        .opaque(b"0");
    let mut calls = Vec::new();
    calls.extend(marked(&call(1, 100_005, 3, 1, &path.into_bytes())));
    calls.extend(marked(&call(2, 100_003, 3, 3, &lookup.into_bytes())));
    for xid in 3..10 {
        calls.extend(marked(&call(xid, 100_003, 3, 0, &[])));
    }
    // One write of every call: more than may be in flight at once.
    guest.write_all(&calls).await.unwrap();
    let mut seen = Vec::new();
    for _ in 1..10 {
        let (xid, body) = tokio::time::timeout(Duration::from_secs(5), reply(&mut guest))
            .await
            .unwrap();
        assert_eq!(&body[..4], &[0, 0, 0, 0], "accepted, call {xid}");
        if xid == 2 {
            assert_eq!(&body[4..8], &[0, 0, 0, 0], "the lookup found mount 0");
        }
        seen.push(xid);
    }
    seen.sort_unstable();
    assert_eq!(seen, (1..10).collect::<Vec<_>>());
    cut.cancel();
    tokio::time::timeout(Duration::from_secs(5), served)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn a_record_past_its_bound_ends_the_connection() {
    let (server, mut guest) = duplex(1 << 20);
    let connection = ExportConnection {
        service: service(),
        key: key(),
        execution_reads: Arc::new(Semaphore::new(READS_PER_EXECUTION)),
        cut: CancellationToken::new(),
    };
    let served = tokio::spawn(connection.serve(server));
    guest
        .write_all(&(9_000u32 | 0x8000_0000).to_be_bytes())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), served)
        .await
        .unwrap()
        .unwrap();
    let mut rest = Vec::new();
    guest.read_to_end(&mut rest).await.unwrap();
    assert!(rest.is_empty());
}

/// A connection of an execution with its own two places, over a pipe that holds `pipe` bytes.
fn connected(
    service: &Arc<ExportService>,
    pipe: usize,
) -> (
    tokio::io::DuplexStream,
    CancellationToken,
    Arc<Semaphore>,
    tokio::task::JoinHandle<()>,
) {
    let (server, guest) = duplex(pipe);
    let cut = CancellationToken::new();
    let execution_reads = Arc::new(Semaphore::new(READS_PER_EXECUTION));
    let connection = ExportConnection {
        service: Arc::clone(service),
        key: key(),
        execution_reads: Arc::clone(&execution_reads),
        cut: cut.clone(),
    };
    let served = tokio::spawn(connection.serve(server));
    (guest, cut, execution_reads, served)
}

/// Waits, for at most 5 s, until `done`.
async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} within 5 s");
}

#[tokio::test]
async fn guests_that_take_no_reply_hold_up_their_own_reads_alone() {
    let service = service();
    let mut stalled = Vec::new();
    for _ in 0..READS_PER_PROCESS {
        // The pipe holds less than one reply.
        let (guest, cut, places, served) = connected(&service, 16);
        let (reads, mut writes) = tokio::io::split(guest);
        let sending = tokio::spawn(async move {
            for xid in 0..32 {
                let call = marked(&call(xid, 100_003, 3, 0, &[]));
                if writes.write_all(&call).await.is_err() {
                    return;
                }
            }
        });
        stalled.push((reads, cut, places, served, sending));
    }
    for (_, _, places, ..) in &stalled {
        until("a guest's two places are taken", || {
            places.available_permits() == 0
        })
        .await;
    }
    until("the process's places are free", || {
        service.reads.available_permits() == READS_PER_PROCESS
    })
    .await;
    let (mut guest, _cut, _places, _served) = connected(&service, 1 << 20);
    guest
        .write_all(&marked(&call(7, 100_003, 3, 0, &[])))
        .await
        .unwrap();
    let (xid, _) = tokio::time::timeout(Duration::from_secs(5), reply(&mut guest))
        .await
        .unwrap();
    assert_eq!(xid, 7);
    // The admissions end: the calls, their replies and the sockets go with them.
    for (mut reads, cut, places, served, sending) in stalled {
        cut.cancel();
        tokio::time::timeout(Duration::from_secs(5), served)
            .await
            .unwrap()
            .unwrap();
        until("the guest's places are free", || {
            places.available_permits() == READS_PER_EXECUTION
        })
        .await;
        let mut rest = Vec::new();
        reads.read_to_end(&mut rest).await.unwrap();
        assert!(rest.len() <= 16);
        sending.await.unwrap();
    }
    assert_eq!(service.reads.available_permits(), READS_PER_PROCESS);
}
