use super::*;
use crate::fs::trees::Tree;
use crate::io::file::{O_NONBLOCK, O_RDONLY, O_RDWR, O_WRONLY};
use crate::testhost::io::{
    call, file_bytes, install_real, io_world, make_pipe, open_tree, peek, pipe_bytes, poke,
    regular_file,
};

const OFF: u64 = 0x50_0000;
const BUF: u64 = 0x51_0000;

fn raw(ctx: &mut ThreadContext, fd: i32) -> i32 {
    lookup(ctx, fd).unwrap().raw().unwrap()
}

fn write(ctx: &mut ThreadContext, fd: i32, data: &[u8]) {
    poke(ctx, BUF, data);
    call(ctx, nr::WRITE, &[fd as u64, BUF, data.len() as u64]).unwrap();
}

#[test]
fn splice_moves_a_file_into_a_pipe_and_a_pipe_into_a_file() {
    let (_world, mut ctx) = io_world();
    let src = regular_file(b"0123456789");
    let f = install_real(&mut ctx, src, FileKind::Regular, O_RDONLY);
    let (r, w) = make_pipe(&mut ctx, 0);
    // From an offset: the file's own position stays.
    poke(&ctx, OFF, &2u64.to_ne_bytes());
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[f as u64, OFF, w as u64, 0, 5, 0]),
        Ok(5)
    );
    assert_eq!(peek(&ctx, OFF, 8), 7u64.to_ne_bytes());
    let rr = raw(&mut ctx, r);
    assert_eq!(pipe_bytes(rr), b"23456");
    // From the pipe into another file at its position.
    let dst = regular_file(b"");
    let g = install_real(&mut ctx, dst, FileKind::Regular, O_WRONLY);
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[r as u64, 0, g as u64, 0, 100, 0]),
        Ok(5)
    );
    assert_eq!(file_bytes(dst), b"23456");
    // A length of 0 answers 0 before the flags; flags past 0xf `EINVAL`.
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[999, 0, 999, 0, 0, 0x100]),
        Ok(0)
    );
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[f as u64, 0, w as u64, 0, 1, 0x10]),
        Err(Errno::EINVAL)
    );
    // The modes.
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[w as u64, 0, r as u64, 0, 1, 0]),
        Err(Errno::EBADF)
    );
}

#[test]
fn a_non_blocking_splice_from_an_empty_pipe_answers_eagain() {
    let (_world, mut ctx) = io_world();
    let (r, _w) = make_pipe(&mut ctx, O_NONBLOCK);
    let g = install_real(&mut ctx, regular_file(b""), FileKind::Regular, O_WRONLY);
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[r as u64, 0, g as u64, 0, 10, 0]),
        Err(Errno::EAGAIN)
    );
    let (r2, _w2) = make_pipe(&mut ctx, 0);
    assert_eq!(
        call(
            &mut ctx,
            nr::SPLICE,
            &[r2 as u64, 0, g as u64, 0, 10, u64::from(SPLICE_F_NONBLOCK)]
        ),
        Err(Errno::EAGAIN)
    );
}

#[test]
fn a_splice_into_a_pipe_with_no_reader_raises_sigpipe() {
    let (_world, mut ctx) = io_world();
    let f = install_real(&mut ctx, regular_file(b"abc"), FileKind::Regular, O_RDONLY);
    let (r, w) = make_pipe(&mut ctx, 0);
    crate::fs::fd::close(&mut ctx, r).unwrap();
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[f as u64, 0, w as u64, 0, 3, 0]),
        Err(Errno::EPIPE)
    );
    assert!(ctx.thread.signals.pending.has(crate::signals::SIGPIPE));
}

#[test]
fn tee_copies_between_two_pipes_and_leaves_the_input() {
    let (_world, mut ctx) = io_world();
    let (r1, w1) = make_pipe(&mut ctx, 0);
    let (r2, _w2) = make_pipe(&mut ctx, 0);
    write(&mut ctx, w1, b"teed");
    assert_eq!(
        call(&mut ctx, nr::TEE, &[r1 as u64, _w2 as u64, 100, 0]),
        Ok(4)
    );
    let (a, b) = (raw(&mut ctx, r1), raw(&mut ctx, r2));
    assert_eq!(pipe_bytes(a), b"teed");
    assert_eq!(pipe_bytes(b), b"teed");
    // Both sides real, else `EINVAL`.
    let null = open_tree(&mut ctx, Tree::Dev, b"/null", O_RDWR).unwrap();
    assert_eq!(
        call(&mut ctx, nr::TEE, &[r1 as u64, null as u64, 1, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::TEE, &[r1 as u64, null as u64, 1, 0x10]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn the_sentrys_files_move_where_the_kernels_do() {
    let (_world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, 0);
    let zero = open_tree(&mut ctx, Tree::Dev, b"/zero", O_RDWR).unwrap();
    let null = open_tree(&mut ctx, Tree::Dev, b"/null", O_RDWR).unwrap();
    let full = open_tree(&mut ctx, Tree::Dev, b"/full", O_RDWR).unwrap();
    // `/dev/zero` gives a splice: zeros into the pipe.
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[zero as u64, 0, w as u64, 0, 6, 0]),
        Ok(6)
    );
    let rr = raw(&mut ctx, r);
    assert_eq!(pipe_bytes(rr), [0; 6]);
    // `/dev/null` takes every byte of the pipe; `/dev/full` takes none.
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[r as u64, 0, full as u64, 0, 6, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[r as u64, 0, null as u64, 0, 6, 0]),
        Ok(6)
    );
    assert!(pipe_bytes(rr).is_empty());
    // `/dev/null` gives no splice.
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[null as u64, 0, w as u64, 0, 6, 0]),
        Err(Errno::EINVAL)
    );
    // Neither side a pipe.
    assert_eq!(
        call(
            &mut ctx,
            nr::SPLICE,
            &[zero as u64, 0, null as u64, 0, 6, 0]
        ),
        Err(Errno::EINVAL)
    );
    // An offset on a pipe side.
    poke(&ctx, OFF, &0u64.to_ne_bytes());
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[zero as u64, 0, w as u64, OFF, 6, 0]),
        Err(Errno::ESPIPE)
    );
}

#[test]
fn a_terminal_keeps_what_a_full_pipe_did_not_take() {
    let (_world, mut ctx) = io_world();
    let m = open_tree(&mut ctx, Tree::Dev, b"/ptmx", O_RDWR).unwrap();
    let file = lookup(&mut ctx, m).unwrap();
    let t = std::sync::Arc::clone(&crate::pseudo::pty::side_of(&file).unwrap().terminal);
    t.slave_write(&[b'x'; 5000]).unwrap();
    let (r, w) = make_pipe(&mut ctx, O_NONBLOCK);
    // Fill the pipe to one page short of full: a page is what a full pipe has no room for.
    let wr = raw(&mut ctx, w);
    let filler = vec![b'f'; crate::testhost::io::PIPE_CAPACITY - 4096];
    let host = std::sync::Arc::clone(ctx.kernel.host());
    let mut at = 0;
    while at < filler.len() {
        at += crate::io::HostIo::io_write(&*host, wr, &filler[at..], None).unwrap();
    }
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[m as u64, 0, w as u64, 0, 10_000, 0]),
        Ok(4096)
    );
    assert_eq!(t.output_len(), 5000 - 4096);
    // A full pipe answers `EAGAIN` and the terminal keeps every byte.
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[m as u64, 0, w as u64, 0, 10_000, 0]),
        Err(Errno::EAGAIN)
    );
    assert_eq!(t.output_len(), 5000 - 4096);
    let rr = raw(&mut ctx, r);
    assert_eq!(pipe_bytes(rr).len(), crate::testhost::io::PIPE_CAPACITY);
}

#[test]
fn a_pipe_moves_into_a_terminal_through_tee() {
    let (_world, mut ctx) = io_world();
    let m = open_tree(&mut ctx, Tree::Dev, b"/ptmx", O_RDWR).unwrap();
    let (r, w) = make_pipe(&mut ctx, 0);
    write(&mut ctx, w, b"typed\n");
    assert_eq!(
        call(&mut ctx, nr::SPLICE, &[r as u64, 0, m as u64, 0, 100, 0]),
        Ok(6)
    );
    let rr = raw(&mut ctx, r);
    assert!(pipe_bytes(rr).is_empty());
    let file = lookup(&mut ctx, m).unwrap();
    let t = std::sync::Arc::clone(&crate::pseudo::pty::side_of(&file).unwrap().terminal);
    assert_eq!(
        t.lock().input.iter().copied().collect::<Vec<u8>>(),
        b"typed\n"
    );
}

#[test]
fn sendfile_takes_a_regular_file_alone() {
    let (_world, mut ctx) = io_world();
    let src = regular_file(b"hello, world");
    let f = install_real(&mut ctx, src, FileKind::Regular, O_RDONLY);
    let dst = regular_file(b"");
    let g = install_real(&mut ctx, dst, FileKind::Regular, O_WRONLY);
    poke(&ctx, OFF, &7u64.to_ne_bytes());
    assert_eq!(
        call(&mut ctx, nr::SENDFILE, &[g as u64, f as u64, OFF, 100]),
        Ok(5)
    );
    assert_eq!(file_bytes(dst), b"world");
    assert_eq!(peek(&ctx, OFF, 8), 12u64.to_ne_bytes());
    // With no offset the input's position moves.
    assert_eq!(
        call(&mut ctx, nr::SENDFILE, &[g as u64, f as u64, 0, 5]),
        Ok(5)
    );
    assert_eq!(file_bytes(dst), b"worldhello");
    // A pipe input answers `EINVAL`; with an offset `ESPIPE`.
    let (r, w) = make_pipe(&mut ctx, 0);
    assert_eq!(
        call(&mut ctx, nr::SENDFILE, &[g as u64, r as u64, 0, 5]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::SENDFILE, &[g as u64, r as u64, OFF, 5]),
        Err(Errno::ESPIPE)
    );
    // A count of 0 answers 0; an output that takes no splice `EINVAL`.
    let full = open_tree(&mut ctx, Tree::Dev, b"/full", O_RDWR).unwrap();
    assert_eq!(
        call(&mut ctx, nr::SENDFILE, &[full as u64, f as u64, 0, 0]),
        Ok(0)
    );
    assert_eq!(
        call(&mut ctx, nr::SENDFILE, &[full as u64, f as u64, 0, 5]),
        Err(Errno::EINVAL)
    );
    // Into a pipe, by the guest's call.
    poke(&ctx, OFF, &0u64.to_ne_bytes());
    assert_eq!(
        call(&mut ctx, nr::SENDFILE, &[w as u64, f as u64, OFF, 5]),
        Ok(5)
    );
    let rr = raw(&mut ctx, r);
    assert_eq!(pipe_bytes(rr), b"hello");
}

#[test]
fn sendfile_copies_a_pseudo_file() {
    let (_world, mut ctx) = io_world();
    let version = open_tree(&mut ctx, Tree::Proc, b"/version", O_RDONLY).unwrap();
    let (r, w) = make_pipe(&mut ctx, 0);
    let n = call(&mut ctx, nr::SENDFILE, &[w as u64, version as u64, 0, 4096]).unwrap();
    let rr = raw(&mut ctx, r);
    assert_eq!(pipe_bytes(rr), crate::pseudo::proc::VERSION.as_bytes());
    assert_eq!(n as usize, crate::pseudo::proc::VERSION.len());
    // A process's file gives no splice.
    let status = open_tree(&mut ctx, Tree::Proc, b"/self/status", O_RDONLY).unwrap();
    assert_eq!(
        call(&mut ctx, nr::SENDFILE, &[w as u64, status as u64, 0, 10]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn copy_file_range_needs_real_files_and_writes_offsets_back() {
    let (_world, mut ctx) = io_world();
    let src = regular_file(b"abcdef");
    let f = install_real(&mut ctx, src, FileKind::Regular, O_RDONLY);
    let dst = regular_file(b"");
    let g = install_real(&mut ctx, dst, FileKind::Regular, O_WRONLY);
    poke(&ctx, OFF, &1u64.to_ne_bytes());
    assert_eq!(
        call(
            &mut ctx,
            nr::COPY_FILE_RANGE,
            &[f as u64, OFF, g as u64, 0, 3, 0]
        ),
        Ok(3)
    );
    assert_eq!(file_bytes(dst), b"bcd");
    assert_eq!(peek(&ctx, OFF, 8), 4u64.to_ne_bytes());
    assert_eq!(
        call(
            &mut ctx,
            nr::COPY_FILE_RANGE,
            &[f as u64, 0, g as u64, 0, 3, 1]
        ),
        Err(Errno::EINVAL)
    );
    let null = open_tree(&mut ctx, Tree::Dev, b"/null", O_RDWR).unwrap();
    assert_eq!(
        call(
            &mut ctx,
            nr::COPY_FILE_RANGE,
            &[f as u64, 0, null as u64, 0, 3, 0]
        ),
        Err(Errno::EINVAL)
    );
}
