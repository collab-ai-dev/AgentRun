use super::*;
use crate::io::file::{O_ACCMODE, lookup};
use crate::refusal::RefusalKind;
use crate::sys::nr;
use crate::testhost::io::{call, io_world, peek_i32, poke};

#[test]
fn pipe2_takes_its_three_flags_and_opens_two_ends() {
    let (_world, mut ctx) = io_world();
    assert_eq!(
        call(&mut ctx, nr::PIPE2, &[0x1000, 0o200]),
        Err(Errno::EINVAL)
    );
    call(
        &mut ctx,
        nr::PIPE2,
        &[0x1000, u64::from(O_NONBLOCK | O_CLOEXEC)],
    )
    .unwrap();
    let (r, w) = (peek_i32(&ctx, 0x1000), peek_i32(&ctx, 0x1004));
    let rf = lookup(&mut ctx, r).unwrap();
    let wf = lookup(&mut ctx, w).unwrap();
    assert_eq!(rf.status() & O_ACCMODE, O_RDONLY);
    assert_eq!(wf.status() & O_ACCMODE, O_WRONLY);
    assert_ne!(rf.status() & O_NONBLOCK, 0);
    assert_eq!(rf.kind, FileKind::Pipe);
    // F_GETFL shows no O_LARGEFILE for a pipe.
    assert_eq!(rf.getfl() & O_LARGEFILE, 0);
    assert_eq!(crate::fs::fd::table(&mut ctx).cloexec(r), Ok(true));
}

#[test]
fn a_failed_copy_of_the_numbers_takes_them_back() {
    let (_world, mut ctx) = io_world();
    let before = crate::fs::fd::table(&mut ctx).numbers();
    let top = agentrun_aspace_sys::abi::USER_TOP;
    assert_eq!(call(&mut ctx, nr::PIPE, &[top]), Err(Errno::EFAULT));
    assert_eq!(crate::fs::fd::table(&mut ctx).numbers(), before);
}

#[test]
fn memfd_create_refuses_other_flags_and_counts_them() {
    let (world, mut ctx) = io_world();
    poke(&ctx, 0x2000, b"name\0");
    assert_eq!(
        call(&mut ctx, nr::MEMFD_CREATE, &[0x2000, 4]),
        Err(Errno::EINVAL)
    );
    assert_eq!(world.kernel.stats.refusals.kind(RefusalKind::MemfdFlag), 1);
    poke(&ctx, 0x3000, &[b'x'; 250]);
    poke(&ctx, 0x3000 + 250, &[0]);
    assert_eq!(
        call(&mut ctx, nr::MEMFD_CREATE, &[0x3000, 0]),
        Err(Errno::EINVAL)
    );
    let fd = call(
        &mut ctx,
        nr::MEMFD_CREATE,
        &[0x2000, u64::from(MFD_CLOEXEC)],
    )
    .unwrap();
    let f = lookup(&mut ctx, fd as i32).unwrap();
    assert_eq!(f.kind, FileKind::MemFd);
    assert_eq!(f.status() & O_ACCMODE, O_RDWR);
}
