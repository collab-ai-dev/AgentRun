use super::*;
use crate::platform::SysResult;
use crate::serve::serve;
use crate::sys::CallTable;
use crate::testhost::{TestHost, World};

const TOLD: u32 = 7;
const REFUSED: u32 = 8;
const NO_ACCESS: u32 = 9;
const CARRIED: u32 = 10;

/// The lines that `run` writes on this thread.
fn lines(run: impl FnOnce()) -> Vec<String> {
    LINES.set(Some(Vec::new()));
    run();
    LINES.take().unwrap()
}

fn carried(ctx: &mut ThreadContext) -> SysResult<u64> {
    if !ctx.carry.serve_yourself {
        ctx.carry.armed = true;
    }
    Ok(0x40)
}

fn world() -> World {
    let mut table = CallTable::empty();
    table.handle(TOLD, |ctx| Ok(ctx.arg(0) + 1));
    table.refuse(REFUSED, Errno::EPERM);
    table.refuse(NO_ACCESS, Errno::EACCES);
    table.handle(CARRIED, carried);
    table.handle(nr::FUTEX, |_| Ok(0));
    World::with(TestHost::new(), table)
}

/// A line without the time at its end.
fn timeless(line: &str) -> &str {
    let (said, micros) = line.rsplit_once(' ').unwrap();
    micros.parse::<u64>().unwrap();
    said
}

#[test]
fn a_call_has_a_line_as_it_starts_and_one_as_it_ends() {
    let world = world();
    let mut ctx = world.context();
    let (pid, tid) = (ctx.process.id(), ctx.thread.id());
    ctx.regs.set_args([0x1f, 2, 3, 4, 5, 6]);
    let said = lines(|| serve(&mut ctx, u64::from(TOLD)));
    assert_eq!(said.len(), 2);
    assert_eq!(
        said[0],
        format!("agentrun-sentry-trace: {pid} {tid} > 7 0x1f 0x2 0x3 0x4")
    );
    assert_eq!(
        timeless(&said[1]),
        format!("agentrun-sentry-trace: {pid} {tid} < 7 0x20")
    );
}

#[test]
fn a_refused_call_has_a_line_of_its_own() {
    let world = world();
    let mut ctx = world.context();
    let (pid, tid) = (ctx.process.id(), ctx.thread.id());
    ctx.regs.set_args([0x1f, 2, 3, 4, 5, 6]);
    for (call, errno) in [(REFUSED, 1), (NO_ACCESS, 13)] {
        let said = lines(|| serve(&mut ctx, u64::from(call)));
        assert_eq!(said.len(), 3);
        assert_eq!(
            timeless(&said[1]),
            format!("agentrun-sentry-trace: {pid} {tid} < {call} -{errno}")
        );
        assert_eq!(
            said[2],
            format!("agentrun-sentry-refusal: {pid} {call} 0x1f 0x2 {errno}")
        );
    }
    // Another error is no refusal.
    assert_eq!(lines(|| serve(&mut ctx, 300)).len(), 2);
}

#[test]
fn a_carried_call_ends_once_it_ran() {
    let world = world();
    let mut ctx = world.context();
    let call = u64::from(CARRIED);
    assert_eq!(lines(|| serve(&mut ctx, call)).len(), 1);
    world.space_of(&ctx).set_call_done(Ok(0x40));
    let said = lines(|| crate::serve::carried_done(&mut ctx));
    assert!(timeless(&said[0]).ends_with("< 10 0x40"), "{said:?}");
    // One that the sentry serves itself after all.
    assert_eq!(lines(|| serve(&mut ctx, call)).len(), 1);
    let said = lines(|| crate::serve::redo(&mut ctx));
    assert_eq!(said.len(), 1);
    assert!(timeless(&said[0]).ends_with("< 10 0x40"), "{said:?}");
}

#[test]
fn a_frequent_call_has_a_line_only_when_it_is_slow() {
    let world = world();
    let mut ctx = world.context();
    let call = u64::from(nr::FUTEX);
    assert!(lines(|| serve(&mut ctx, call)).is_empty());
    started(&ctx);
    STARTED.set(Instant::now().checked_sub(SLOW));
    let said = lines(|| ended(&ctx, 0));
    assert_eq!(said.len(), 1);
    assert!(timeless(&said[0]).ends_with("< 202 0x0"), "{said:?}");
}
