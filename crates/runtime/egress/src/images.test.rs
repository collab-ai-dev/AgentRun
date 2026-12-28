use super::*;
use crate::admission::AdmissionKey;
use crate::export::ExportTables;
use crate::nfs::{ExportServer, NFS_PROGRAM, VERSION};
use crate::rpc::{AUTH_SYS, parse_call};
use crate::support::sample_toolkit;
use agentrun_node_channel::net::v1 as wire;
use sha2::Digest as _;

fn key() -> AdmissionKey {
    AdmissionKey {
        epoch: "e1".into(),
        mark: 9,
    }
}

/// Tables serving the sample toolkit as mount 0 and as the export `tools`, index 1.
fn tables() -> (ExportTables, [u8; 32]) {
    let image = sample_toolkit();
    let digest: [u8; 32] = sha2::Sha256::digest(&image).into();
    let mut tables = ExportTables::default();
    tables.add_image_bytes(digest, Box::new(image));
    tables
        .set_table(
            &key(),
            &[
                wire::ExportEntry {
                    index: 0,
                    tree: wire::ExportTree::Mounts as i32,
                    name: "0".into(),
                    digest: digest.to_vec(),
                    toolkit: "tk".into(),
                },
                wire::ExportEntry {
                    index: 1,
                    tree: wire::ExportTree::Exports as i32,
                    name: "tools".into(),
                    digest: digest.to_vec(),
                    toolkit: "tk".into(),
                },
            ],
        )
        .unwrap();
    (tables, digest)
}

fn record(uid: u32, procedure: u32, arguments: &[u8]) -> Vec<u8> {
    let mut credential = XdrOut::default();
    credential.u32(0).opaque(b"guest").u32(uid).u32(uid).u32(0);
    let credential = credential.into_bytes();
    let mut out = XdrOut::default();
    out.u32(5)
        .u32(0)
        .u32(2)
        .u32(NFS_PROGRAM)
        .u32(VERSION)
        .u32(procedure)
        .u32(AUTH_SYS)
        .opaque(&credential)
        .u32(0)
        .u32(0);
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(arguments);
    bytes
}

/// Calls `procedure` as `uid` and answers the reply's body after the accept status.
fn ask(tables: &ExportTables, uid: u32, procedure: u32, arguments: &[u8]) -> Vec<u8> {
    let table = tables.table(&key());
    let images = TableImages::new(&table);
    let server = ExportServer::new(&table, &images);
    let record = record(uid, procedure, arguments);
    let reply = server.dispatch(&parse_call(&record).unwrap());
    assert_eq!(u32::from_be_bytes(reply[24..28].try_into().unwrap()), 0);
    reply[28..].to_vec()
}

fn with_handle(handle: &Handle, rest: impl FnOnce(&mut XdrOut)) -> Vec<u8> {
    let mut out = XdrOut::default();
    out.opaque(&handle.encode());
    rest(&mut out);
    out.into_bytes()
}

/// Looks `path` up from the root of the mounts tree; answers the handle.
fn walk(tables: &ExportTables, uid: u32, path: &str) -> Result<Handle, u32> {
    let mut handle = Handle::Root(Tree::Mounts);
    for component in path.split('/').filter(|c| !c.is_empty()) {
        let reply = ask(
            tables,
            uid,
            LOOKUP,
            &with_handle(&handle, |out| {
                out.opaque(component.as_bytes());
            }),
        );
        let mut xdr = Xdr::new(&reply);
        let status = xdr.u32().unwrap();
        if status != 0 {
            return Err(status);
        }
        handle = Handle::decode(xdr.opaque(64).unwrap()).unwrap();
    }
    Ok(handle)
}

/// Skips a `fattr3`.
fn skip_attributes(xdr: &mut Xdr<'_>) -> (u32, u32, u64, u64) {
    let kind = xdr.u32().unwrap();
    let mode = xdr.u32().unwrap();
    for _ in 0..3 {
        xdr.u32().unwrap();
    }
    let size = xdr.u64().unwrap();
    xdr.u64().unwrap();
    xdr.u32().unwrap();
    xdr.u32().unwrap();
    xdr.u64().unwrap();
    let file_id = xdr.u64().unwrap();
    for _ in 0..6 {
        xdr.u32().unwrap();
    }
    (kind, mode, size, file_id)
}

#[test]
fn a_guest_walks_reads_and_lists_a_toolkit_through_the_server() {
    let (tables, digest) = tables();
    let tool = walk(&tables, 1000, "0/bin/tool").unwrap();
    let Handle::File {
        index,
        digest_prefix,
        ..
    } = tool
    else {
        panic!("a root");
    };
    assert_eq!(index, 0);
    assert_eq!(digest_prefix, digest[..16]);

    let reply = ask(&tables, 1000, GETATTR, &with_handle(&tool, |_| {}));
    let mut xdr = Xdr::new(&reply);
    assert_eq!(xdr.u32(), Some(0));
    let (kind, mode, size, file_id) = skip_attributes(&mut xdr);
    assert_eq!((kind, mode, size), (1, 0o755, 20));
    assert_eq!(file_id, tool.file_id());
    assert_eq!(file_id >> 32, 1, "the entry's index plus one");

    let reply = ask(
        &tables,
        1000,
        READ,
        &with_handle(&tool, |out| {
            out.u64(10).u32(100);
        }),
    );
    let mut xdr = Xdr::new(&reply);
    assert_eq!(xdr.u32(), Some(0));
    assert_eq!(xdr.u32(), Some(1));
    skip_attributes(&mut xdr);
    assert_eq!(xdr.u32(), Some(10));
    assert_eq!(xdr.u32(), Some(1), "end of file");
    assert_eq!(xdr.opaque(100).unwrap(), b"echo tool\n");

    let link = walk(&tables, 1000, "0/lib/tool").unwrap();
    let reply = ask(&tables, 1000, READLINK, &with_handle(&link, |_| {}));
    let mut xdr = Xdr::new(&reply);
    assert_eq!(xdr.u32(), Some(0));
    xdr.u32();
    skip_attributes(&mut xdr);
    assert_eq!(xdr.opaque(4096).unwrap(), b"../bin/tool");

    // The same image under the exports tree answers its handles with its own index.
    let mut handle = Handle::Root(Tree::Exports);
    for component in ["tools", "bin", "tool"] {
        let reply = ask(
            &tables,
            1000,
            LOOKUP,
            &with_handle(&handle, |out| {
                out.opaque(component.as_bytes());
            }),
        );
        let mut xdr = Xdr::new(&reply);
        assert_eq!(xdr.u32(), Some(0));
        handle = Handle::decode(xdr.opaque(64).unwrap()).unwrap();
    }
    assert!(matches!(handle, Handle::File { index: 1, .. }));
}

/// Lists `dir` with `procedure` in pages of `count` bytes; answers each name with its cookie.
fn list_all(tables: &ExportTables, dir: &Handle, procedure: u32, count: u32) -> Vec<(String, u64)> {
    let mut cookie = 0;
    let mut names = Vec::new();
    let mut pages = 0;
    loop {
        pages += 1;
        assert!(pages < 1_000);
        let reply = ask(
            tables,
            1000,
            procedure,
            &with_handle(dir, |out| {
                out.u64(cookie).u64(0).u32(count);
                if procedure == READDIRPLUS {
                    out.u32(count);
                }
            }),
        );
        let mut xdr = Xdr::new(&reply);
        assert_eq!(xdr.u32(), Some(0), "the listing's status");
        assert_eq!(xdr.u32(), Some(1));
        skip_attributes(&mut xdr);
        assert_eq!(xdr.u64(), Some(0), "the verifier");
        while xdr.u32() == Some(1) {
            let _file_id = xdr.u64().unwrap();
            let name = String::from_utf8(xdr.opaque(255).unwrap().to_vec()).unwrap();
            cookie = xdr.u64().unwrap();
            if procedure == READDIRPLUS {
                if xdr.u32() == Some(1) {
                    skip_attributes(&mut xdr);
                }
                if xdr.u32() == Some(1) {
                    Handle::decode(xdr.opaque(64).unwrap()).unwrap();
                }
            }
            names.push((name, cookie));
        }
        if xdr.u32() == Some(1) {
            return names;
        }
    }
}

#[test]
fn listings_page_by_cookie_and_answer_the_same_on_every_node() {
    let (served, _) = tables();
    let tables = served;
    let many = walk(&tables, 1000, "0/many").unwrap();
    for (procedure, count) in [(READDIR, 1_024), (READDIRPLUS, 4_096), (READDIR, 65_536)] {
        let names = list_all(&tables, &many, procedure, count);
        assert_eq!(
            names.len(),
            402,
            "procedure {procedure} in pages of {count}"
        );
        let mut cookies: Vec<u64> = names.iter().map(|(_, cookie)| *cookie).collect();
        let sorted = {
            let mut sorted = cookies.clone();
            sorted.sort_unstable();
            sorted
        };
        assert_eq!(cookies, sorted, "cookies rise");
        cookies.dedup();
        assert_eq!(cookies.len(), 402, "cookies are distinct");
        assert!(names.iter().any(|(name, _)| name == "file-0123"));
    }
    // The tree root lists its entries.
    let root = list_all(&tables, &Handle::Root(Tree::Mounts), READDIRPLUS, 4_096);
    let names: Vec<&str> = root.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, [".", "..", "0"]);

    // A second server over the same image answers the same handles and cookies.
    let (other, _) = self::tables();
    assert_eq!(walk(&other, 1000, "0/many").unwrap(), many);
    assert_eq!(
        list_all(&other, &many, READDIR, 2_048),
        list_all(&tables, &many, READDIR, 2_048)
    );
}

#[test]
fn permissions_follow_the_guest_user() {
    let (tables, _) = tables();
    let private = walk(&tables, 1000, "0/data/private").unwrap();
    let read = |uid| {
        let reply = ask(
            &tables,
            uid,
            READ,
            &with_handle(&private, |out| {
                out.u64(0).u32(16);
            }),
        );
        u32::from_be_bytes(reply[..4].try_into().unwrap())
    };
    assert_eq!(read(1000), 0, "the owner");
    assert_eq!(read(0), 0, "root");
    assert_eq!(read(2000), NfsStatus::Access as u32, "another user");

    let access = |uid| {
        let reply = ask(
            &tables,
            uid,
            ACCESS,
            &with_handle(&private, |out| {
                out.u32(0x3f);
            }),
        );
        let mut xdr = Xdr::new(&reply);
        assert_eq!(xdr.u32(), Some(0));
        xdr.u32();
        skip_attributes(&mut xdr);
        xdr.u32().unwrap()
    };
    assert_eq!(access(1000), 0x01, "read alone: the image is read-only");
    assert_eq!(access(2000), 0);
}

#[test]
fn stale_and_foreign_handles_are_refused() {
    let (tables, _) = tables();
    let tool = walk(&tables, 1000, "0/bin/tool").unwrap();
    let Handle::File { digest_prefix, .. } = tool else {
        panic!("a root");
    };
    // A node the image does not hold.
    let foreign = Handle::File {
        index: 0,
        digest_prefix,
        inode: 1 << 40,
    };
    let reply = ask(&tables, 1000, GETATTR, &with_handle(&foreign, |_| {}));
    assert_eq!(
        u32::from_be_bytes(reply[..4].try_into().unwrap()),
        NfsStatus::Stale as u32
    );
    // An index the table does not hold.
    let gone = Handle::File {
        index: 7,
        digest_prefix,
        inode: 36,
    };
    let reply = ask(&tables, 1000, GETATTR, &with_handle(&gone, |_| {}));
    assert_eq!(
        u32::from_be_bytes(reply[..4].try_into().unwrap()),
        NfsStatus::Stale as u32
    );
    // A missing name.
    assert_eq!(
        walk(&tables, 1000, "0/bin/nothing"),
        Err(NfsStatus::NoEnt as u32)
    );
    // A file is no directory.
    assert_eq!(
        walk(&tables, 1000, "0/bin/tool/x"),
        Err(NfsStatus::NotDir as u32)
    );
}

#[test]
fn each_refusal_is_the_one_a_client_knows() {
    let (tables, _) = tables();
    let root = Handle::Root(Tree::Mounts);
    let dir = walk(&tables, 1000, "0/bin").unwrap();
    let file = walk(&tables, 1000, "0/bin/tool").unwrap();
    let Handle::File { digest_prefix, .. } = file else {
        panic!("a root");
    };
    let gone = Handle::File {
        index: 7,
        digest_prefix,
        inode: 36,
    };
    let name = |length: usize| {
        move |out: &mut XdrOut| {
            out.opaque(&vec![b'n'; length]);
        }
    };
    let range = |out: &mut XdrOut| {
        out.u64(0).u32(4_096);
    };
    let page = |out: &mut XdrOut| {
        out.u64(0).u64(0).u32(16);
    };
    let attributes_alone = |_: &mut XdrOut| {};
    let refused: [(&str, u32, Vec<u8>, NfsStatus, usize); 9] = [
        (
            "a read of a tree's root",
            READ,
            with_handle(&root, range),
            NfsStatus::IsDir,
            8,
        ),
        (
            "a read of a directory",
            READ,
            with_handle(&dir, range),
            NfsStatus::IsDir,
            8,
        ),
        (
            "a long name in a root",
            LOOKUP,
            with_handle(&root, name(256)),
            NfsStatus::NameTooLong,
            8,
        ),
        (
            "a long name",
            LOOKUP,
            with_handle(&dir, name(256)),
            NfsStatus::NameTooLong,
            8,
        ),
        (
            "a page for no name in a root",
            READDIR,
            with_handle(&root, page),
            NfsStatus::TooSmall,
            8,
        ),
        (
            "a page for no name",
            READDIR,
            with_handle(&dir, page),
            NfsStatus::TooSmall,
            8,
        ),
        (
            "a listing of a file",
            READDIR,
            with_handle(&file, page),
            NfsStatus::NotDir,
            8,
        ),
        (
            "the target of a file",
            READLINK,
            with_handle(&file, attributes_alone),
            NfsStatus::Inval,
            8,
        ),
        (
            "attributes of what is gone",
            GETATTR,
            with_handle(&gone, attributes_alone),
            NfsStatus::Stale,
            4,
        ),
    ];
    for (what, procedure, arguments, status, length) in refused {
        let reply = ask(&tables, 1000, procedure, &arguments);
        assert_eq!(
            u32::from_be_bytes(reply[..4].try_into().unwrap()),
            status as u32,
            "{what}"
        );
        assert_eq!(reply.len(), length, "{what}: the reply's length");
    }
}

/// The words of a root's `fattr3` that say whether a guest lists it again: links, size and the
/// three times.
fn root_state(attributes: &[u8]) -> (u32, u64, Vec<u32>) {
    let mut xdr = Xdr::new(attributes);
    xdr.u32();
    xdr.u32();
    let links = xdr.u32().unwrap();
    xdr.u32();
    xdr.u32();
    let size = xdr.u64().unwrap();
    for _ in 0..8 {
        xdr.u32();
    }
    let times = std::iter::from_fn(|| {
        let seconds = xdr.u32()?;
        xdr.u32()?;
        Some(seconds)
    });
    (links, size, times.take(3).collect())
}

#[test]
fn an_entry_that_comes_changes_what_its_tree_s_root_says() {
    let (mut tables, digest) = tables();
    let exports = Handle::Root(Tree::Exports);
    let state = |tables: &ExportTables, root: &Handle| {
        root_state(&ask(tables, 1000, GETATTR, &with_handle(root, |_| {}))[4..])
    };
    let before = state(&tables, &exports);
    let mounts = state(&tables, &Handle::Root(Tree::Mounts));
    assert_eq!(before, (3, 8_192, vec![1; 3]));
    let more = wire::ExportEntry {
        index: 2,
        tree: wire::ExportTree::Exports as i32,
        name: "more".into(),
        digest: digest.to_vec(),
        toolkit: "tk".into(),
    };
    tables.add_entries(&key(), &[more]).unwrap();
    assert_eq!(state(&tables, &exports), (4, 12_288, vec![2; 3]));
    assert_eq!(state(&tables, &Handle::Root(Tree::Mounts)), mounts);
    // The way up from an export answers the same bytes as the root itself.
    let look_up = |from: &Handle, name: &[u8]| {
        let arguments = with_handle(from, |out| {
            out.opaque(name);
        });
        ask(&tables, 1000, LOOKUP, &arguments)
    };
    let more = Handle::decode(&look_up(&exports, b"more")[8..37]).unwrap();
    let up = look_up(&more, b"..");
    assert_eq!(Handle::decode(&up[8..37]), Some(exports));
    let own = ask(&tables, 1000, GETATTR, &with_handle(&exports, |_| {}));
    assert_eq!(up[44..44 + 84], own[4..]);
}

#[test]
fn a_read_takes_the_room_of_what_the_file_holds() {
    let (tables, _) = tables();
    let table = tables.table(&key());
    let images = TableImages::new(&table);
    let server = ExportServer::new(&table, &images);
    let read = |path: &str, offset: u64| {
        let file = walk(&tables, 1000, path).unwrap();
        let arguments = with_handle(&file, |out| {
            out.u64(offset).u32(1 << 20);
        });
        let record = record(1000, READ, &arguments);
        server.dispatch(&parse_call(&record).unwrap())
    };
    let small = read("0/bin/tool", 0);
    assert!(small.capacity() < 1_024, "{}", small.capacity());
    let large = read("0/data/big.bin", 0);
    assert!(large.len() > 10_000);
    assert!(large.capacity() < large.len() + 1_024);
    // Past the end: no byte, and the end.
    let past = read("0/data/big.bin", u64::MAX);
    assert_eq!(
        past[past.len() - 12..],
        [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0]
    );
}

#[test]
fn a_disk_that_does_not_read_is_no_stale_handle() {
    use std::io::{Error, ErrorKind};
    let answer = |kind: ErrorKind| no_inode(Error::from(kind));
    assert_eq!(answer(ErrorKind::InvalidData), NfsStatus::Stale);
    assert_eq!(answer(ErrorKind::UnexpectedEof), NfsStatus::Io);
    assert_eq!(no_inode(Error::from_raw_os_error(5)), NfsStatus::Io);
}

/// A reply with attributes reads an inode for each of its names, so its names are bounded.
#[test]
fn a_page_with_attributes_holds_a_thousand_names_at_most() {
    let names: Vec<Vec<u8>> = (0..2_500).map(|n| format!("{n:05}").into_bytes()).collect();
    let bytes = crate::erofs::tests::directory(&names);
    let image = Erofs::open(Box::new(bytes) as Bytes).unwrap();
    let missed = None;
    let image = image.through(|bytes| View { bytes, missed });
    let root = image.inode(image.root_nid()).unwrap();
    let (tables, _) = tables();
    let table = tables.table(&key());
    let entry = &table.entries()[0];
    let mut pages = Vec::new();
    let mut cookie = 0;
    loop {
        let mut page = Page {
            images: TableImages::new(&table),
            image: &image,
            entry,
            at_root: false,
            plus: true,
            budget: MAX_READ as usize,
            used: LISTING_FIXED,
            written: 0,
        };
        let mut out = XdrOut::default();
        let ended = image.list(&root, cookie, |found| {
            let taken = page.add(&mut out, &found);
            if taken {
                cookie = found.next;
            }
            taken
        });
        pages.push(page.written);
        if ended.unwrap() {
            break;
        }
    }
    assert_eq!(pages, [1_024, 1_024, 452]);
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config::with_cases(64))]

    /// A directory of any size, asked for in pages of any size: each name comes once, in order,
    /// and what a page ends with is where the next begins. The image's directory names no `.`, so
    /// the server ends the listing with one.
    #[test]
    fn a_listing_in_pages_has_every_name_once(
        names in proptest::collection::btree_set("[a-z0-9_-]{1,60}", 0..600),
        count in 1_024u32..70_000,
    ) {
        let listed: Vec<Vec<u8>> = names.iter().map(|name| name.clone().into_bytes()).collect();
        let mut tables = ExportTables::default();
        let digest = [7u8; 32];
        tables.add_image_bytes(digest, Box::new(crate::erofs::tests::directory(&listed)));
        let entry = wire::ExportEntry {
            index: 0,
            tree: wire::ExportTree::Mounts as i32,
            name: "0".into(),
            digest: digest.to_vec(),
            toolkit: "tk".into(),
        };
        tables.set_table(&key(), &[entry]).unwrap();
        let root = walk(&tables, 1000, "0").unwrap();
        for procedure in [READDIR, READDIRPLUS] {
            let found = list_all(&tables, &root, procedure, count);
            let found: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
            let expected: Vec<&str> = names.iter().map(String::as_str).chain(["."]).collect();
            proptest::prop_assert_eq!(found, expected);
        }
    }
}
