use super::*;
use crate::fs::trees::{Tree, Trees};
use crate::io::file::{O_RDONLY, O_RDWR};
use crate::io::rw::SEEK_END;
use crate::mm::record::{Mapping, PROT_READ};
use crate::pseudo::trees::PseudoTrees;
use crate::sys::nr;
use crate::testhost::io::{call, io_world, open_tree, peek, poke};

const RW: u64 = 0x40_0000;
const RO: u64 = 0x40_2000;
const GAP: u64 = 0x40_3000;
const BUF: u64 = 0x60_0000;

/// The thread runs in its space, as the run loop sets it, and the space has two mappings.
fn mapped(ctx: &ThreadContext) {
    drop(ctx.thread.set_space(Some(Arc::clone(&ctx.space))));
    let map = ctx.process.mm.map.get();
    let mut m = map.lock();
    m.insert(Mapping::anon(RW, RW + 0x2000, PROT_READ | PROT_WRITE));
    m.insert(Mapping::anon(RO, GAP, PROT_READ));
}

#[test]
fn reads_and_writes_stop_where_the_mappings_do() {
    let (_world, mut ctx) = io_world();
    mapped(&ctx);
    poke(&ctx, RW + 0x1ffc, b"abcd");
    poke(&ctx, RO, b"text");
    let fd = open_tree(&mut ctx, Tree::Proc, b"/self/mem", O_RDWR).unwrap();
    // A read across two mappings goes on; one into the gap stops there.
    assert_eq!(
        call(&mut ctx, nr::PREAD64, &[fd as u64, BUF, 8, RW + 0x1ffc]),
        Ok(8)
    );
    assert_eq!(peek(&ctx, BUF, 8), b"abcdtext");
    assert_eq!(
        call(&mut ctx, nr::PREAD64, &[fd as u64, BUF, 64, GAP - 4]),
        Ok(4)
    );
    // A first byte with no mapping.
    assert_eq!(
        call(&mut ctx, nr::PREAD64, &[fd as u64, BUF, 8, GAP]),
        Err(Errno::EIO)
    );
    // A negative positioned offset is the call's EINVAL; the position takes every offset.
    assert_eq!(
        call(&mut ctx, nr::PREAD64, &[fd as u64, BUF, 8, 1 << 63]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::LSEEK, &[fd as u64, 1 << 63, 0]),
        Ok(1 << 63)
    );
    assert_eq!(
        call(&mut ctx, nr::READ, &[fd as u64, BUF, 8]),
        Err(Errno::EIO)
    );
    // A write stops at a page that may not be written.
    poke(&ctx, BUF, b"XYZWXYZW");
    assert_eq!(
        call(&mut ctx, nr::PWRITE64, &[fd as u64, BUF, 8, RW + 0x1ffc]),
        Ok(4)
    );
    assert_eq!(peek(&ctx, RW + 0x1ffc, 8), b"XYZWtext");
    assert_eq!(
        call(&mut ctx, nr::PWRITE64, &[fd as u64, BUF, 4, RO]),
        Err(Errno::EIO)
    );
    // The position: SEEK_SET and SEEK_CUR, never SEEK_END.
    assert_eq!(call(&mut ctx, nr::LSEEK, &[fd as u64, RO, 0]), Ok(RO));
    assert_eq!(call(&mut ctx, nr::READ, &[fd as u64, BUF, 2]), Ok(2));
    assert_eq!(peek(&ctx, BUF, 2), b"te");
    assert_eq!(call(&mut ctx, nr::LSEEK, &[fd as u64, 2, 1]), Ok(RO + 4));
    assert_eq!(
        call(&mut ctx, nr::LSEEK, &[fd as u64, 0, u64::from(SEEK_END)]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn a_space_that_is_gone_reads_nothing() {
    let (_world, mut ctx) = io_world();
    mapped(&ctx);
    let fd = open_tree(&mut ctx, Tree::Proc, b"/self/mem", O_RDONLY).unwrap();
    let old = ctx
        .process
        .mm
        .map
        .replace(Arc::new(Lock::new(AddressMap::default())));
    drop(old);
    assert_eq!(call(&mut ctx, nr::PREAD64, &[fd as u64, BUF, 8, RW]), Ok(0));
}

#[test]
fn another_users_process_needs_the_read_right() {
    let (world, ctx) = io_world();
    let other = world.made();
    let pid = other.process.id();
    let mem = format!("/{pid}/mem");
    let status = format!("/{pid}/status");
    // Root holds CAP_SYS_PTRACE.
    assert!(PseudoTrees.lookup(&ctx, Tree::Proc, mem.as_bytes()).is_ok());
    let creds = crate::task::Credentials::for_spawn(1000, 1000, &[], None, false, None).unwrap();
    drop(ctx.thread.creds.commit(Arc::new(creds)));
    for name in ["mem", "environ", "maps", "fd", "exe", "auxv", "io"] {
        let path = format!("/{pid}/{name}");
        assert_eq!(
            PseudoTrees
                .lookup(&ctx, Tree::Proc, path.as_bytes())
                .map(|_| ()),
            Err(Errno::EACCES),
            "{name}"
        );
    }
    // The other files need no right; the reader's own process needs none.
    assert!(
        PseudoTrees
            .lookup(&ctx, Tree::Proc, status.as_bytes())
            .is_ok()
    );
    assert!(
        PseudoTrees
            .lookup(&ctx, Tree::Proc, b"/self/environ")
            .is_ok()
    );
}
