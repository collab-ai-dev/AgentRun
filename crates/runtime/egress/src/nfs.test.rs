use super::*;
use crate::admission::AdmissionKey;
use crate::export::ExportTables;
use crate::rpc::tests::call;
use crate::rpc::{XdrOut, parse_call};
use agentrun_node_channel::net::v1 as wire;

fn key() -> AdmissionKey {
    AdmissionKey {
        epoch: "e".into(),
        mark: 1,
    }
}

fn tables() -> ExportTables {
    let mut tables = ExportTables::default();
    tables.add_image(
        &wire::ExportImage {
            digest: vec![4; 32],
            length: 4_096,
        },
        None,
    );
    tables
        .set_table(
            &key(),
            &[wire::ExportEntry {
                index: 2,
                tree: wire::ExportTree::Mounts as i32,
                name: "2".into(),
                digest: vec![4; 32],
                toolkit: "tk".into(),
            }],
        )
        .unwrap();
    tables
}

struct Fixed;

impl ImageFiles for Fixed {
    fn root_inode(&self, _entry: &ExportEntry) -> Result<u64, NfsStatus> {
        Ok(36)
    }

    fn call(
        &self,
        _entry: &ExportEntry,
        procedure: u32,
        inode: u64,
        _arguments: &mut Xdr<'_>,
        _auth: &AuthSys,
        out: &mut XdrOut,
    ) -> Result<(), NfsStatus> {
        // What a failure wrote is not in the reply.
        out.u32(0xab);
        if procedure == GETATTR && inode == 36 {
            Ok(())
        } else {
            Err(NfsStatus::NoEnt)
        }
    }
}

/// The reply's body after the accepted header, and its accept status.
fn body(reply: &[u8]) -> (u32, Vec<u8>) {
    let status = u32::from_be_bytes(reply[24..28].try_into().unwrap());
    (status, reply[28..].to_vec())
}

fn dispatch(program: u32, version: u32, procedure: u32, arguments: &[u8]) -> (u32, Vec<u8>) {
    let table = tables().table(&key());
    let server = ExportServer::new(&table, &Fixed);
    let record = call(1, program, version, procedure, arguments);
    body(&server.dispatch(&parse_call(&record).unwrap()))
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap())
}

#[test]
fn mount_answers_the_two_trees_and_refuses_others() {
    let mut path = XdrOut::default();
    path.opaque(b"/mounts");
    let (accept, reply) = dispatch(MOUNT_PROGRAM, VERSION, 1, &path.into_bytes());
    assert_eq!(accept, 0);
    assert_eq!(word(&reply, 0), 0);
    assert_eq!(word(&reply, 4), 29);
    assert_eq!(
        Handle::decode(&reply[8..37]),
        Some(Handle::Root(Tree::Mounts))
    );
    let mut other = XdrOut::default();
    other.opaque(b"/etc");
    assert_eq!(
        word(
            &dispatch(MOUNT_PROGRAM, VERSION, 1, &other.into_bytes()).1,
            0
        ),
        2
    );
    let (_, exports) = dispatch(MOUNT_PROGRAM, VERSION, 5, &[]);
    assert!(exports.windows(8).any(|window| window == b"/exports"));
    assert_eq!(dispatch(MOUNT_PROGRAM, VERSION, 9, &[]).0, 3);
    assert_eq!(dispatch(MOUNT_PROGRAM, 1, 0, &[]).0, 2);
    assert_eq!(dispatch(7, 1, 0, &[]).0, 1);
}

#[test]
fn every_write_procedure_is_read_only() {
    for (procedure, zeros) in WRITE_PROCEDURES {
        let (accept, reply) = dispatch(NFS_PROGRAM, VERSION, procedure, &[]);
        assert_eq!(accept, 0);
        assert_eq!(word(&reply, 0), NfsStatus::Rofs as u32);
        assert_eq!(reply.len(), 4 + zeros, "procedure {procedure}");
    }
}

fn handle_args(handle: &Handle, extra: &[u8]) -> Vec<u8> {
    let mut out = XdrOut::default();
    out.opaque(&handle.encode());
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(extra);
    bytes
}

#[test]
fn roots_answer_from_the_table() {
    let root = Handle::Root(Tree::Mounts);
    let (_, attributes) = dispatch(NFS_PROGRAM, VERSION, GETATTR, &handle_args(&root, &[]));
    assert_eq!(word(&attributes, 0), 0);
    assert_eq!(word(&attributes, 4), 2, "a directory");
    let (_, info) = dispatch(NFS_PROGRAM, VERSION, FSINFO, &handle_args(&root, &[]));
    assert_eq!(word(&info, info.len() - 4), 0x0b);

    let mut name = XdrOut::default();
    name.opaque(b"2");
    let (_, found) = dispatch(
        NFS_PROGRAM,
        VERSION,
        LOOKUP,
        &handle_args(&root, &name.into_bytes()),
    );
    assert_eq!(word(&found, 0), 0);
    let handle = Handle::decode(&found[8..37]).unwrap();
    assert_eq!(
        handle,
        Handle::File {
            index: 2,
            digest_prefix: [4; 16],
            inode: 36
        }
    );

    let mut listing = XdrOut::default();
    listing.u64(0).u64(0).u32(4_096);
    let (_, entries) = dispatch(
        NFS_PROGRAM,
        VERSION,
        READDIR,
        &handle_args(&root, &listing.into_bytes()),
    );
    assert_eq!(word(&entries, 0), 0);
    assert!(
        entries.windows(4).any(|window| window == [0, 0, 0, 5]),
        "the entry's cookie, index plus 3"
    );
}

#[test]
fn file_handles_go_to_the_image_and_stale_ones_are_refused() {
    let file = Handle::File {
        index: 2,
        digest_prefix: [4; 16],
        inode: 36,
    };
    let (_, reply) = dispatch(NFS_PROGRAM, VERSION, GETATTR, &handle_args(&file, &[]));
    assert_eq!(reply, vec![0, 0, 0, 0, 0, 0, 0, 0xab]);
    let (_, refused) = dispatch(NFS_PROGRAM, VERSION, ACCESS, &handle_args(&file, &[]));
    assert_eq!(refused, vec![0, 0, 0, 2, 0, 0, 0, 0]);
    let stale = Handle::File {
        index: 2,
        digest_prefix: [5; 16],
        inode: 36,
    };
    assert_eq!(
        word(
            &dispatch(NFS_PROGRAM, VERSION, GETATTR, &handle_args(&stale, &[])).1,
            0
        ),
        NfsStatus::Stale as u32
    );
    let mut short = XdrOut::default();
    short.opaque(&[1, 2, 3]);
    assert_eq!(
        word(
            &dispatch(NFS_PROGRAM, VERSION, GETATTR, &short.into_bytes()).1,
            0
        ),
        NfsStatus::BadHandle as u32
    );
}
