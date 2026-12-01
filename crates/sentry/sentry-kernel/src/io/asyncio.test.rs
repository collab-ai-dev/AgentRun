use super::*;
use crate::fs::FileKind;
use crate::io::file::O_NONBLOCK;
use crate::sys::nr;
use crate::testhost::io::{io_world, make_pipe};

#[test]
fn kinds_may_signal_when_either_holds_every_or_they_share_a_bit() {
    assert!(may_signal(KIND_PIPE, KIND_PIPE));
    assert!(!may_signal(KIND_PIPE, KIND_UNIX));
    assert!(may_signal(KIND_EVERY, KIND_UNIX));
    assert!(may_signal(0, KIND_EVERY));
    assert!(!may_signal(0, KIND_PIPE));
    assert_eq!(kinds_of(FileKind::Pipe), KIND_PIPE);
    assert_eq!(kinds_of(FileKind::Regular), 0);
    assert_eq!(kinds_of(FileKind::Terminal), KIND_EVERY);
}

#[test]
fn a_calls_kinds_are_every_until_a_file_is_armed() {
    let (world, mut ctx) = io_world();
    let (r, _w) = make_pipe(&mut ctx, O_NONBLOCK);
    ctx.regs.set_args([r as u64, 0, 0, 0, 0, 0]);
    assert_eq!(file_kinds(&ctx, u64::from(nr::READ)), ALL_KINDS);
    let file = crate::io::file::lookup(&mut ctx, r).unwrap();
    world.kernel.io.asyncio.arm(&file, true);
    assert!(world.kernel.io.asyncio.armed());
    assert_eq!(world.kernel.io.asyncio.kinds(), KIND_PIPE);
    assert_eq!(file_kinds(&ctx, u64::from(nr::READ)), KIND_PIPE);
    assert_eq!(file_kinds(&ctx, u64::from(nr::GETPID)), 0);
    ctx.regs.set_args([999, 0, 0, 0, 0, 0]);
    assert_eq!(file_kinds(&ctx, u64::from(nr::READ)), KIND_EVERY);
    assert_eq!(file_kinds(&ctx, u64::from(nr::CLOSE_RANGE)), ALL_KINDS);
    // A pipe signals no regular file's I/O: the file answers stay.
    assert!(!async_signals_regular_io(&world.kernel));
    world.kernel.io.asyncio.arm(&file, false);
    assert!(!world.kernel.io.asyncio.armed());
}

#[test]
fn an_event_of_an_armed_file_signals_its_owner_after_the_call() {
    use crate::io::fcntl::{F_SETFL, F_SETOWN, F_SETSIG};
    use crate::io::file::O_ASYNC;
    use crate::signals::{AsyncEvent, SIGIO};
    use crate::testhost::io::call;
    let (world, mut ctx) = io_world();
    world.host.set_spawn(crate::testhost::SpawnMode::Answer(0));
    let (r, _w) = make_pipe(&mut ctx, O_NONBLOCK);
    let pid = ctx.process.id() as u64;
    call(&mut ctx, nr::FCNTL, &[r as u64, u64::from(F_SETOWN), pid]).unwrap();
    call(
        &mut ctx,
        nr::FCNTL,
        &[
            r as u64,
            u64::from(F_SETFL),
            u64::from(O_ASYNC | O_NONBLOCK),
        ],
    )
    .unwrap();
    let raw = crate::io::file::lookup(&mut ctx, r).unwrap().raw().unwrap();
    assert_eq!(world.host.signals.armed(), [raw]);
    assert!(world.kernel.signals.watcher.started());
    // The guest's event of the pipe: the look after a read of the pipe takes it.
    world.host.signals.push_event(AsyncEvent::Io {
        fd: raw,
        band: i64::from(crate::platform::POLLIN),
    });
    ctx.regs.set_args([r as u64, 0, 0, 0, 0, 0]);
    ctx.file_kinds = file_kinds(&ctx, u64::from(nr::READ));
    after_call(&mut ctx, u64::from(nr::READ), &Ok(0));
    let info = ctx.process.signals.pending.take_signal(SIGIO).unwrap();
    assert_eq!(info.code, crate::signals::SI_KERNEL);
    // With F_SETSIG the event's code, band and the number that set the flag.
    call(&mut ctx, nr::FCNTL, &[r as u64, u64::from(F_SETSIG), 40]).unwrap();
    world.host.signals.push_event(AsyncEvent::Io {
        fd: raw,
        band: i64::from(crate::platform::POLLIN),
    });
    after_call(&mut ctx, u64::from(nr::READ), &Ok(0));
    let info = ctx.process.signals.pending.take_signal(40).unwrap();
    assert_eq!((info.code, info.fd), (1, r));
    // A clear flag sends nothing; the disarm reaches the guest.
    call(
        &mut ctx,
        nr::FCNTL,
        &[r as u64, u64::from(F_SETFL), u64::from(O_NONBLOCK)],
    )
    .unwrap();
    assert!(world.host.signals.armed().is_empty());
    assert!(!world.kernel.io.asyncio.armed());
}
