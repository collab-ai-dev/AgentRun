use std::sync::Arc;

use super::*;
use crate::platform::SpaceCore;
use crate::sys::{Arm, CallTable, Handler};
use crate::testhost::{TestSpace, World};

fn sys(ctx: &mut ThreadContext, f: Handler, args: [u64; 6]) -> SysResult<u64> {
    ctx.regs.set_args(args);
    f(ctx)
}

fn ok(r: SysResult<u64>) -> u64 {
    r.unwrap_or_else(|e| panic!("{e}"))
}

fn read(space: &TestSpace, at: u64, n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    space.read(at, &mut b).unwrap_or_else(|e| panic!("{e}"));
    b
}

#[test]
fn sysinfo_counts_the_sentrys_processes() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.fault_at(0x9_0000_0000);
    ok(sys(&mut ctx, sysinfo, [0x6000, 0, 0, 0, 0, 0]));
    let rec = read(&space, 0x6000, 112);
    assert_eq!(rec[..8], 100u64.to_le_bytes());
    let procs = world.kernel.table.lock().process_count() as u16;
    assert_eq!(rec[80..82], procs.to_le_bytes());
    assert_ne!(procs, 7);
    assert_eq!(
        sys(&mut ctx, sysinfo, [0x9_0000_0000, 0, 0, 0, 0, 0]),
        Err(Errno::EFAULT)
    );
}

#[test]
fn syslog_reads_nothing() {
    let world = World::new();
    let mut ctx = world.context();
    assert_eq!(ok(sys(&mut ctx, syslog, [10, 0, 0, 0, 0, 0])), 131_072);
    assert_eq!(ok(sys(&mut ctx, syslog, [3, 0x6000, 100, 0, 0, 0])), 0);
    assert_eq!(
        sys(&mut ctx, syslog, [3, 0, 100, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, syslog, [3, 0x6000, u64::MAX, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    for action in [0, 1, 2, 4, 5, 6, 7, 8, 9] {
        assert_eq!(
            sys(&mut ctx, syslog, [action, 0x6000, 10, 0, 0, 0]),
            Err(Errno::EPERM)
        );
    }
    // An unknown action: EINVAL for a caller with CAP_SYS_ADMIN, else EPERM.
    assert_eq!(
        sys(&mut ctx, syslog, [11, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    let mut c = (*ctx.thread.creds.get()).clone();
    c.caps.effective = 0;
    drop(ctx.thread.creds.commit(Arc::new(c)));
    assert_eq!(
        sys(&mut ctx, syslog, [11, 0, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
    assert_eq!(ok(sys(&mut ctx, syslog, [10, 0, 0, 0, 0, 0])), 131_072);
}

#[test]
fn getrandom_checks_flags_and_cuts_the_count() {
    let world = World::new();
    world.host.set_seed(&[7, 8, 9]);
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.fault_at(0x9_0000_0000);
    assert_eq!(
        sys(&mut ctx, getrandom, [0x6000, 8, 8, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, getrandom, [0x6000, 8, 6, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(ok(sys(&mut ctx, getrandom, [0x6000, 0, 0, 0, 0, 0])), 0);
    assert_eq!(ok(sys(&mut ctx, getrandom, [0x6000, 5, 1, 0, 0, 0])), 5);
    assert_eq!(read(&space, 0x6000, 5), [7, 8, 9, 7, 8]);
    let flags = world
        .host
        .mm
        .random_flags
        .lock()
        .map(|f| f.clone())
        .unwrap_or_default();
    assert_eq!(flags, [1]);
    // A count past 1 MiB is cut to it; more than the stack's 256 bytes takes the heap.
    let n = ok(sys(&mut ctx, getrandom, [0x10_0000, 1 << 30, 0, 0, 0, 0]));
    assert_eq!(n, 1 << 20);
    assert_eq!(read(&space, 0x10_0000 + 300, 3), [7, 8, 9]);
    assert_eq!(
        sys(&mut ctx, getrandom, [0x9_0000_0000, 4, 0, 0, 0, 0]),
        Err(Errno::EFAULT)
    );
}

#[test]
fn whole_guest_calls_are_refused_with_a_fixed_error() {
    let table = CallTable::build();
    for n in [
        153, 163, 167, 168, 169, 172, 173, 175, 176, 179, 246, 313, 320,
    ] {
        assert!(
            matches!(table.arm(n), Arm::Fixed(e) if e == Errno::EPERM),
            "{n}"
        );
    }
    for n in [425, 426, 427] {
        assert!(
            matches!(table.arm(n), Arm::Fixed(e) if e == Errno::ENOSYS),
            "{n}"
        );
    }
    for n in [
        24, 99, 103, 140, 141, 142, 143, 144, 145, 146, 147, 148, 203, 204, 237, 238, 239, 250,
        251, 252, 309, 314, 315, 318,
    ] {
        assert!(matches!(table.arm(n), Arm::Handler(_)), "{n}");
    }
}
