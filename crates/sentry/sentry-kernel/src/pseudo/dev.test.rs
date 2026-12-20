use super::*;
use crate::context::ThreadContext;
use crate::fs::trees::Tree;
use crate::io::file::{O_RDONLY, O_RDWR};
use crate::sys::nr;
use crate::testhost::io::{call, io_world, open_tree, peek, poke};

const BUF: u64 = 0x90_0000;

#[test]
fn the_devices_read_and_write_as_the_kernels() {
    let (_world, mut ctx) = io_world();
    let null = open_tree(&mut ctx, Tree::Dev, b"/null", O_RDWR).unwrap();
    let zero = open_tree(&mut ctx, Tree::Dev, b"/zero", O_RDWR).unwrap();
    let full = open_tree(&mut ctx, Tree::Dev, b"/full", O_RDWR).unwrap();
    let urandom = open_tree(&mut ctx, Tree::Dev, b"/urandom", O_RDONLY).unwrap();
    assert_eq!(call(&mut ctx, nr::READ, &[null as u64, BUF, 10]), Ok(0));
    // `/dev/null` takes the count and reads no byte, even of a buffer that would fault.
    let top = agentrun_aspace_sys::abi::USER_TOP;
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[null as u64, top - 100, 100]),
        Ok(100)
    );
    poke(&ctx, BUF, &[7; 16]);
    assert_eq!(call(&mut ctx, nr::READ, &[zero as u64, BUF, 16]), Ok(16));
    assert_eq!(peek(&ctx, BUF, 16), [0; 16]);
    assert_eq!(call(&mut ctx, nr::WRITE, &[zero as u64, BUF, 16]), Ok(16));
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[full as u64, BUF, 1]),
        Err(Errno::ENOSPC)
    );
    assert_eq!(call(&mut ctx, nr::READ, &[full as u64, BUF, 4]), Ok(4));
    // A read past the first piece fills the whole count.
    let big = (1 << 20) + 5;
    assert_eq!(
        call(&mut ctx, nr::READ, &[urandom as u64, BUF, big]),
        Ok(big)
    );
}

#[test]
fn a_device_is_a_character_device_of_major_1() {
    let d = DevFile::new(Device::Urandom);
    let st = d.stat().unwrap();
    assert_eq!(st.mode, S_IFCHR | 0o666);
    assert_eq!(st.rdev, make_dev(1, 9));
    assert_eq!(d.link(3), b"/dev/urandom");
    assert!(d.gives_splice() && d.takes_splice());
    assert!(!DevFile::new(Device::Null).gives_splice());
    assert!(!DevFile::new(Device::Full).takes_splice());
}

#[test]
fn an_open_file_of_a_tree_has_the_identity_of_its_node() {
    // A program that compares its output's identity with `/dev/null`'s (grep does) must see
    // the same device and inode through the descriptor as through the path.
    let (_world, mut ctx) = io_world();
    let fstat = |ctx: &mut ThreadContext, fd: i32| {
        call(ctx, nr::FSTAT, &[fd as u64, BUF]).unwrap();
        let b = peek(ctx, BUF, 16);
        (
            u64::from_ne_bytes(b[..8].try_into().unwrap()),
            u64::from_ne_bytes(b[8..16].try_into().unwrap()),
        )
    };
    let of_path = |ctx: &ThreadContext, tree: Tree, inner: &[u8]| {
        let node = crate::pseudo::trees::resolve(ctx, tree, inner).unwrap();
        let st = crate::pseudo::trees::stat_of(ctx, tree, inner, &node).unwrap();
        (st.dev, st.ino)
    };
    // The node the files subsystem looks up: a plain one with an inode of its own.
    let of_lookup = |ctx: &ThreadContext, tree: Tree, inner: &[u8]| match crate::fs::trees::lookup(
        ctx, tree, inner,
    ) {
        Ok(crate::fs::trees::Node::Plain(st)) => {
            assert_ne!(st.ino, 0, "{}", String::from_utf8_lossy(inner));
            (st.dev, st.ino)
        }
        other => panic!("{}: {other:?}", String::from_utf8_lossy(inner)),
    };
    let mem = format!("/{}/mem", ctx.process.id()).into_bytes();
    let names: [(Tree, &[u8]); 6] = [
        (Tree::Dev, b"/null"),
        (Tree::Dev, b"/zero"),
        (Tree::Dev, b"/full"),
        (Tree::Dev, b"/random"),
        (Tree::Dev, b"/urandom"),
        (Tree::Proc, &mem),
    ];
    for (tree, name) in names {
        let fd = open_tree(&mut ctx, tree, name, O_RDONLY).unwrap();
        let got = fstat(&mut ctx, fd);
        assert_eq!(
            got,
            of_path(&ctx, tree, name),
            "{}",
            String::from_utf8_lossy(name)
        );
        assert_eq!(
            got,
            of_lookup(&ctx, tree, name),
            "{}",
            String::from_utf8_lossy(name)
        );
    }
}
