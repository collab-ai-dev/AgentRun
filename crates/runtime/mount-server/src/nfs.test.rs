use super::*;
use crate::fake_s3::FakeS3;
use crate::protocol::{Secret, StoreSpec};
use crate::rpc::{Xdr, call, reply_body};
use crate::store::Store;
use crate::volume::VolumeSettings;

async fn volume(s3: &FakeS3, dir: &std::path::Path, read_only: bool) -> Volume {
    let store = Store::open(
        &StoreSpec {
            endpoint: s3.endpoint(),
            region: None,
            product: None,
            bucket: "bkt".into(),
            prefix: String::new(),
        },
        Some(&Secret::new(s3.credential())),
    )
    .unwrap();
    Volume::open(
        store,
        VolumeSettings {
            read_only,
            cookie: Some(77),
            fsid: 5,
            ..VolumeSettings::new(dir.join("cache"), dir.join("lost"))
        },
    )
    .await
    .unwrap()
    .0
}

async fn answer(volume: &Volume, record: &[u8]) -> Vec<u8> {
    dispatch(volume, record, &DataPlaces::new(1), &mut None)
        .await
        .unwrap()
}

async fn ask(volume: &Volume, program: u32, procedure: u32, args: &[u8]) -> Vec<u8> {
    let record = call(1, program, 3, procedure, 0, 0, args);
    let reply = answer(volume, &record[4..]).await;
    let (xid, body) = reply_body(&reply[4..]).expect("an accepted success");
    assert_eq!(xid, 1);
    body.to_vec()
}

fn handle_args(handle: &[u8]) -> XdrOut {
    let mut out = XdrOut::default();
    out.opaque(handle);
    out
}

fn no_sattr(out: &mut XdrOut) {
    out.bool(false)
        .bool(false)
        .bool(false)
        .bool(false)
        .u32(0)
        .u32(0);
}

#[tokio::test]
async fn the_root_mounts_and_a_file_is_made_written_read_and_listed() {
    let s3 = FakeS3::start("bkt", "AKNFS");
    s3.put("seed.txt", b"seed");
    let dir = tempfile::tempdir().unwrap();
    let volume = volume(&s3, dir.path(), false).await;

    let mut mnt = XdrOut::default();
    mnt.opaque(b"/");
    let body = ask(&volume, MOUNT_PROGRAM, 1, &mnt.into_bytes()).await;
    let mut x = Xdr::new(&body);
    assert_eq!(x.u32(), Some(0));
    let root = x.opaque(64).unwrap().to_vec();
    assert_eq!((x.u32(), x.u32()), (Some(1), Some(1)));
    let mut other = XdrOut::default();
    other.opaque(b"/elsewhere");
    let body = ask(&volume, MOUNT_PROGRAM, 1, &other.into_bytes()).await;
    assert_eq!(Xdr::new(&body).u32(), Some(2));

    // CREATE guarded.
    let mut create = handle_args(&root);
    create.opaque(b"hello.txt").u32(1);
    no_sattr(&mut create);
    let body = ask(&volume, NFS_PROGRAM, 8, &create.into_bytes()).await;
    let mut x = Xdr::new(&body);
    assert_eq!(x.u32(), Some(0));
    assert_eq!(x.bool(), Some(true));
    let file = x.opaque(64).unwrap().to_vec();

    // WRITE answers FILE_SYNC with the server's verifier.
    let mut write = handle_args(&file);
    write.u64(0).u32(5).u32(0).opaque(b"howdy");
    let body = ask(&volume, NFS_PROGRAM, 7, &write.into_bytes()).await;
    let mut x = Xdr::new(&body);
    assert_eq!(x.u32(), Some(0));
    // The size and the times it had before.
    assert_eq!((x.bool(), x.u64()), (Some(true), Some(0)));
    x.fixed(16).unwrap();
    assert_eq!(x.bool(), Some(true));
    x.fixed(84).unwrap();
    assert_eq!((x.u32(), x.u32()), (Some(5), Some(2)));
    assert_eq!(x.fixed(8), Some(&77u64.to_be_bytes()[..]));

    // READ.
    let mut read = handle_args(&file);
    read.u64(1).u32(100);
    let body = ask(&volume, NFS_PROGRAM, 6, &read.into_bytes()).await;
    let mut x = Xdr::new(&body);
    assert_eq!(x.u32(), Some(0));
    assert_eq!(x.bool(), Some(true));
    x.fixed(84).unwrap();
    assert_eq!(x.u32(), Some(4));
    assert_eq!(x.bool(), Some(true));
    assert_eq!(x.opaque(100), Some(&b"owdy"[..]));

    // READDIRPLUS lists both files, and gives the attributes and the handle of what it knows: the
    // object of the other one was not read yet.
    let mut list = handle_args(&root);
    list.u64(0).fixed(&[0; 8]).u32(4096).u32(65_536);
    let body = ask(&volume, NFS_PROGRAM, 17, &list.into_bytes()).await;
    let mut x = Xdr::new(&body);
    assert_eq!(x.u32(), Some(0));
    assert_eq!(x.bool(), Some(true));
    x.fixed(84).unwrap();
    x.fixed(8).unwrap();
    let mut names = Vec::new();
    while x.bool() == Some(true) {
        x.u64().unwrap();
        let name = x.string(255).unwrap().to_owned();
        x.u64().unwrap();
        let is_known = name != "seed.txt";
        assert_eq!(x.bool(), Some(is_known));
        if is_known {
            x.fixed(84).unwrap();
        }
        assert_eq!(x.bool(), Some(is_known));
        if is_known {
            x.opaque(64).unwrap();
        }
        names.push(name);
    }
    assert_eq!(x.bool(), Some(true), "the listing ended");
    names[2..].sort();
    assert_eq!(names, [".", "..", "hello.txt", "seed.txt"]);

    // LOOKUP of a missing name, and a stale handle.
    let mut lookup = handle_args(&root);
    lookup.opaque(b"missing");
    let body = ask(&volume, NFS_PROGRAM, 3, &lookup.into_bytes()).await;
    assert_eq!(Xdr::new(&body).u32(), Some(Status::NoEnt as u32));
    let mut stale = root.clone();
    stale[0] ^= 0xff;
    let body = ask(&volume, NFS_PROGRAM, 1, &handle_args(&stale).into_bytes()).await;
    assert_eq!(Xdr::new(&body).u32(), Some(Status::Stale as u32));

    // SYMLINK and READLINK.
    let mut symlink = handle_args(&root);
    symlink.opaque(b"l");
    no_sattr(&mut symlink);
    symlink.opaque(b"../to \xff");
    let body = ask(&volume, NFS_PROGRAM, 10, &symlink.into_bytes()).await;
    let mut x = Xdr::new(&body);
    assert_eq!((x.u32(), x.bool()), (Some(0), Some(true)));
    let link = x.opaque(64).unwrap().to_vec();
    assert_eq!((x.bool(), x.u32()), (Some(true), Some(5)), "NF3LNK");
    let body = ask(&volume, NFS_PROGRAM, 5, &handle_args(&link).into_bytes()).await;
    let mut x = Xdr::new(&body);
    assert_eq!((x.u32(), x.bool()), (Some(0), Some(true)));
    x.fixed(84).unwrap();
    assert_eq!(x.opaque(1_024), Some(&b"../to \xff"[..]));
    let body = ask(&volume, NFS_PROGRAM, 5, &handle_args(&file).into_bytes()).await;
    assert_eq!(Xdr::new(&body).u32(), Some(Status::Inval as u32));
    let mut read = handle_args(&link);
    read.u64(1).u32(100);
    let body = ask(&volume, NFS_PROGRAM, 6, &read.into_bytes()).await;
    assert_eq!(Xdr::new(&body).u32(), Some(Status::Inval as u32));

    // LINK and MKNOD are refused.
    let mut node = handle_args(&root);
    node.opaque(b"n").u32(7);
    let body = ask(&volume, NFS_PROGRAM, 11, &node.into_bytes()).await;
    assert_eq!(Xdr::new(&body).u32(), Some(Status::Perm as u32));
    let mut hard = handle_args(&file);
    hard.opaque(&root).opaque(b"h");
    let body = ask(&volume, NFS_PROGRAM, 15, &hard.into_bytes()).await;
    assert_eq!(Xdr::new(&body).u32(), Some(Status::Perm as u32));

    volume.flush(true).await;
    assert_eq!(s3.get("hello.txt").unwrap(), b"howdy");
}

#[tokio::test]
async fn another_program_or_version_is_refused_by_rpc() {
    let s3 = FakeS3::start("bkt", "AKNFS2");
    let dir = tempfile::tempdir().unwrap();
    let volume = volume(&s3, dir.path(), true).await;
    let record = call(3, 100_021, 4, 0, 0, 0, &[]);
    let reply = answer(&volume, &record[4..]).await;
    assert!(reply_body(&reply[4..]).is_none());
    let record = call(3, NFS_PROGRAM, 4, 0, 0, 0, &[]);
    let reply = answer(&volume, &record[4..]).await;
    assert!(reply_body(&reply[4..]).is_none());
    // A read-only volume's WRITE is ROFS.
    let mut write = handle_args(&volume.handle(crate::volume::ROOT));
    write.u64(0).u32(1).u32(2).opaque(b"x");
    let body = ask(&volume, NFS_PROGRAM, 7, &write.into_bytes()).await;
    assert_eq!(Xdr::new(&body).u32(), Some(Status::Rofs as u32));
}

/// The bytes of a reply stay in memory until they are sent: a read waits for one of the places
/// of its connection, and what asks for an attribute does not.
#[tokio::test]
async fn a_read_waits_for_a_place_and_a_lookup_goes_past_it() {
    let s3 = FakeS3::start("bkt", "AKNFSPLACE");
    s3.put("a", b"bytes");
    let dir = tempfile::tempdir().unwrap();
    let volume = volume(&s3, dir.path(), false).await;
    let id = volume.lookup(crate::volume::ROOT, "a").unwrap();
    let places = DataPlaces::new(1);
    let mut arguments = handle_args(&volume.handle(id));
    arguments.u64(0).u32(5);
    let read = call(1, NFS_PROGRAM, 3, 6, 0, 0, &arguments.into_bytes());
    let mut first = None;
    let reply = dispatch(&volume, &read[4..], &places, &mut first).await;
    assert!(reply.is_some() && first.is_some());
    let mut second = None;
    let wait = std::time::Duration::from_millis(100);
    let waits = dispatch(&volume, &read[4..], &places, &mut second);
    assert!(tokio::time::timeout(wait, waits).await.is_err());
    let look = call(
        2,
        NFS_PROGRAM,
        3,
        1,
        0,
        0,
        &handle_args(&volume.handle(id)).into_bytes(),
    );
    let mut none = None;
    let looked = dispatch(&volume, &look[4..], &places, &mut none).await;
    assert!(looked.is_some() && none.is_none());
    drop(first);
    let reply = dispatch(&volume, &read[4..], &places, &mut second).await;
    assert!(reply.is_some() && second.is_some());
}

/// A client goes on with a listing only where it began: another session has other entries.
#[tokio::test]
async fn a_listing_goes_on_with_its_own_servers_cookies_only() {
    const READDIR: u32 = 16;
    let s3 = FakeS3::start("bkt", "AKNFS");
    for i in 0..40 {
        s3.put(&format!("{i:02}"), b"x");
    }
    let dir = tempfile::tempdir().unwrap();
    let volume = volume(&s3, dir.path(), false).await;
    let root = volume.handle(crate::volume::ROOT);
    let page = |cookie: u64, verifier: [u8; 8]| {
        let mut list = handle_args(&root);
        list.u64(cookie).fixed(&verifier).u32(512);
        let args = list.into_bytes();
        let volume = &volume;
        async move { ask(volume, NFS_PROGRAM, READDIR, &args).await }
    };
    let (mut cookie, mut verifier, mut names) = (0, [0; 8], Vec::new());
    loop {
        let body = page(cookie, verifier).await;
        assert!(body.len() <= 512);
        let mut x = Xdr::new(&body);
        assert_eq!((x.u32(), x.bool()), (Some(0), Some(true)));
        x.fixed(84).unwrap();
        verifier = x.fixed(8).unwrap().try_into().unwrap();
        while x.bool() == Some(true) {
            x.u64().unwrap();
            names.push(x.string(255).unwrap().to_owned());
            cookie = x.u64().unwrap();
        }
        if x.bool() == Some(true) {
            break;
        }
    }
    assert_eq!(names.len(), 42);
    assert_eq!(verifier, 77u64.to_be_bytes());
    let body = page(cookie, 78u64.to_be_bytes()).await;
    assert_eq!(Xdr::new(&body).u32(), Some(Status::BadCookie as u32));
}

#[tokio::test]
async fn a_change_is_refused_where_the_guard_names_another_time() {
    let s3 = FakeS3::start("bkt", "AKNFS");
    s3.put("f", b"12345");
    let dir = tempfile::tempdir().unwrap();
    let volume = volume(&s3, dir.path(), false).await;
    let id = volume.lookup(crate::volume::ROOT, "f").unwrap();
    let seen = volume.attributes(id).unwrap().ctime;
    let cut = |nanos: u32| {
        let mut args = handle_args(&volume.handle(id));
        args.bool(false).bool(false).bool(false);
        args.bool(true).u64(1).u32(0).u32(0);
        args.bool(true).u32(seen.seconds).u32(nanos);
        let args = args.into_bytes();
        let volume = &volume;
        async move { ask(volume, NFS_PROGRAM, 2, &args).await }
    };
    let body = cut(seen.nanos ^ 1).await;
    assert_eq!(Xdr::new(&body).u32(), Some(Status::NotSync as u32));
    assert_eq!(volume.attributes(id).unwrap().size, 5);
    let body = cut(seen.nanos).await;
    assert_eq!(Xdr::new(&body).u32(), Some(0));
    assert_eq!(volume.attributes(id).unwrap().size, 1);
}
