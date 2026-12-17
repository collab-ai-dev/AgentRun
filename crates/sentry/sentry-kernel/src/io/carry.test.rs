use super::*;
use std::sync::atomic::Ordering;

use crate::sys::nr;
use crate::testhost::io::{call, install_real, io_world, make_pipe, poke};

#[test]
fn a_read_and_a_write_of_a_pipe_are_left_to_the_enter() {
    let (world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, 0);
    let space = world.space_of(&ctx);
    // A space that carries nothing: the sentry serves the write.
    assert_eq!(call(&mut ctx, nr::WRITE, &[w as u64, 0x10_0000, 4]), Ok(4));
    assert!(!ctx.carry.armed);
    space.carries.store(true, Ordering::SeqCst);
    assert_eq!(call(&mut ctx, nr::READ, &[r as u64, 0x10_0000, 4]), Ok(0));
    assert!(ctx.carry.armed);
    let armed = space.armed.lock().unwrap().clone();
    let real = crate::fs::fd::file(&mut ctx, r).unwrap().raw().unwrap() as u64;
    assert_eq!(armed, [(nr::READ, [real, 0x10_0000, 4, 0, 0, 0], 0, 0)]);
    // A redo serves the call itself.
    ctx.carry.armed = false;
    ctx.carry.serve_yourself = true;
    assert_eq!(call(&mut ctx, nr::READ, &[r as u64, 0x10_0000, 4]), Ok(4));
    assert!(!ctx.carry.armed);
    // A blocking write past `PIPE_BUF` stays in the sentry.
    ctx.carry.serve_yourself = false;
    assert!(call(&mut ctx, nr::WRITE, &[w as u64, 0x10_0000, 8192]).is_ok());
    assert!(!ctx.carry.armed);
}

#[test]
fn no_call_is_left_to_the_enter_while_a_file_it_may_signal_has_the_flag() {
    use crate::io::asyncio::{KIND_EVERY, KIND_PIPE};
    let (_world, mut ctx) = io_world();
    let (r, _w) = make_pipe(&mut ctx, 0);
    let pipe = crate::fs::fd::file(&mut ctx, r).unwrap();
    let kernel = std::sync::Arc::clone(&ctx.kernel);
    let watch = &kernel.io.asyncio;
    watch.arm(&pipe, true);
    assert_eq!(watch.kinds(), KIND_PIPE);
    ctx.file_kinds = 0;
    assert!(may_carry(&ctx));
    ctx.file_kinds = KIND_PIPE;
    assert!(!may_carry(&ctx));
    // An inotify instance signals at an event of any file: a call of no kind may not carry.
    let raw = crate::testhost::io::install_real(&mut ctx, 9_000, crate::fs::FileKind::Inotify, 0);
    let inotify = crate::fs::fd::file(&mut ctx, raw).unwrap();
    watch.arm(&inotify, true);
    assert_ne!(watch.kinds() & KIND_EVERY, 0);
    ctx.file_kinds = 0;
    assert!(!may_carry(&ctx));
    watch.arm(&inotify, false);
    watch.arm(&pipe, false);
    assert!(may_carry(&ctx));
}

#[test]
fn mincore_of_a_mapped_range_is_left_to_the_guest_kernel() {
    const PAGE: u64 = 4096;
    let (world, mut ctx) = io_world();
    let space = world.space_of(&ctx);
    let a = call(&mut ctx, nr::MMAP, &[0, 2 * PAGE, 3, 0x22, 0, 0]).unwrap();
    space.carries.store(true, Ordering::SeqCst);
    assert_eq!(
        call(&mut ctx, nr::MINCORE, &[a, 2 * PAGE - 1, 0x9000]),
        Ok(0)
    );
    let armed = std::mem::take(&mut *space.armed.lock().unwrap());
    assert_eq!(
        armed,
        [(nr::MINCORE, [a, 2 * PAGE - 1, 0x9000, 0, 0, 0], 14, 0)]
    );
    ctx.carry.armed = false;
    // A range past the mappings answers in the sentry.
    assert_eq!(
        call(&mut ctx, nr::MINCORE, &[a, 3 * PAGE, 0x9000]),
        Err(crate::platform::Errno::ENOMEM)
    );
    assert!(space.armed.lock().unwrap().is_empty());
    // A redo answers every page resident.
    ctx.carry.serve_yourself = true;
    assert_eq!(
        call(&mut ctx, nr::MINCORE, &[a, 2 * PAGE - 1, 0x9000]),
        Ok(0)
    );
    let mut v = [0u8; 2];
    crate::platform::SpaceCore::read(&*space, 0x9000, &mut v).unwrap();
    assert_eq!(v, [1, 1]);
}

/// The calls the space was asked to leave to the enter, with their arguments; taken.
fn taken(space: &crate::testhost::TestSpace) -> Vec<(u32, [u64; 6])> {
    std::mem::take(&mut *space.armed.lock().unwrap())
        .into_iter()
        .map(|(nr, args, _, _)| (nr, args))
        .collect()
}

#[test]
fn the_count_of_an_eventfd_is_read_and_written_at_the_enter() {
    let (world, mut ctx) = io_world();
    let space = world.space_of(&ctx);
    let e = install_real(
        &mut ctx,
        9_100,
        crate::fs::FileKind::EventFd,
        crate::io::file::O_RDWR,
    );
    space.carries.store(true, Ordering::SeqCst);
    // A read of room past the count reads the count alone.
    assert_eq!(call(&mut ctx, nr::READ, &[e as u64, 0x10_0000, 64]), Ok(0));
    assert_eq!(taken(&space), [(nr::READ, [9_100, 0x10_0000, 8, 0, 0, 0])]);
    ctx.carry.armed = false;
    // A write of the count.
    assert_eq!(call(&mut ctx, nr::WRITE, &[e as u64, 0x10_0000, 8]), Ok(0));
    assert_eq!(taken(&space), [(nr::WRITE, [9_100, 0x10_0000, 8, 0, 0, 0])]);
    ctx.carry.armed = false;
    // Less room than the count, or a write of other than 8 bytes, stays in the sentry.
    let _ = call(&mut ctx, nr::READ, &[e as u64, 0x10_0000, 4]);
    let _ = call(&mut ctx, nr::WRITE, &[e as u64, 0x10_0000, 16]);
    assert!(taken(&space).is_empty());
}

#[test]
fn a_stat_a_directory_read_and_random_bytes_are_left_to_the_enter() {
    const PAGE: u64 = 4096;
    let (world, mut ctx) = io_world();
    let space = world.space_of(&ctx);
    let dir = install_real(&mut ctx, 9_200, crate::fs::FileKind::Directory, 0);
    let buf = call(&mut ctx, nr::MMAP, &[0, 2 * PAGE, 3, 0x22, 0, 0]).unwrap();
    space.carries.store(true, Ordering::SeqCst);
    assert_eq!(call(&mut ctx, nr::FSTAT, &[dir as u64, buf]), Ok(0));
    assert_eq!(taken(&space), [(nr::FSTAT, [9_200, buf, 0, 0, 0, 0])]);
    ctx.carry.armed = false;
    assert_eq!(
        call(&mut ctx, nr::GETDENTS64, &[dir as u64, buf, 2 * PAGE]),
        Ok(0)
    );
    assert_eq!(
        taken(&space),
        [(nr::GETDENTS64, [9_200, buf, 2 * PAGE, 0, 0, 0])]
    );
    ctx.carry.armed = false;
    // A buffer the application may not write whole is the sentry's to answer.
    let _ = call(&mut ctx, nr::GETDENTS64, &[dir as u64, buf, 3 * PAGE]);
    assert!(taken(&space).is_empty());
    ctx.carry.armed = false;
    assert_eq!(call(&mut ctx, nr::GETRANDOM, &[buf, 16, 0]), Ok(0));
    assert_eq!(taken(&space), [(nr::GETRANDOM, [buf, 16, 0, 0, 0, 0])]);
    ctx.carry.armed = false;
    // No bytes asked: nothing to leave.
    assert_eq!(call(&mut ctx, nr::GETRANDOM, &[buf, 0, 0]), Ok(0));
    assert!(taken(&space).is_empty());
}

#[test]
fn a_vectored_read_and_write_are_left_to_the_enter() {
    let (world, mut ctx) = io_world();
    let space = world.space_of(&ctx);
    let (r, w) = make_pipe(&mut ctx, crate::fs::types::O_NONBLOCK);
    let real_r = crate::fs::fd::file(&mut ctx, r).unwrap().raw().unwrap() as u64;
    let real_w = crate::fs::fd::file(&mut ctx, w).unwrap().raw().unwrap() as u64;
    const IOV: u64 = 0x20_0000;
    let vectors = |v: &[(u64, u64)]| -> Vec<u8> {
        v.iter()
            .flat_map(|&(b, l)| [b.to_ne_bytes(), l.to_ne_bytes()].concat())
            .collect()
    };
    space.carries.store(true, Ordering::SeqCst);
    // One filled range goes as the plain call of that range.
    poke(&ctx, IOV, &vectors(&[(0x10_0000, 0), (0x10_1000, 4)]));
    assert_eq!(call(&mut ctx, nr::READV, &[r as u64, IOV, 2]), Ok(0));
    assert_eq!(taken(&space), [(nr::READ, [real_r, 0x10_1000, 4, 0, 0, 0])]);
    ctx.carry.armed = false;
    // More go as the call itself, with the application's array.
    poke(&ctx, IOV, &vectors(&[(0x10_0000, 2), (0x10_1000, 4)]));
    assert_eq!(call(&mut ctx, nr::READV, &[r as u64, IOV, 2]), Ok(0));
    assert_eq!(taken(&space), [(nr::READV, [real_r, IOV, 2, 0, 0, 0])]);
    ctx.carry.armed = false;
    assert_eq!(call(&mut ctx, nr::WRITEV, &[w as u64, IOV, 2]), Ok(0));
    assert_eq!(taken(&space), [(nr::WRITEV, [real_w, IOV, 2, 0, 0, 0])]);
}
