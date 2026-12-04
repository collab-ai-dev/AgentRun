use std::sync::Arc;

use super::*;
use crate::platform::SpaceCore;
use crate::sys::Handler;
use crate::testhost::{TestSpace, World};

fn sys(ctx: &mut ThreadContext, f: Handler, args: [u64; 6]) -> SysResult<u64> {
    ctx.regs.set_args(args);
    f(ctx)
}

fn ok(r: SysResult<u64>) -> u64 {
    r.unwrap_or_else(|e| panic!("{e}"))
}

fn poke(space: &TestSpace, at: u64, b: &[u8]) {
    space.write(at, b).unwrap_or_else(|e| panic!("{e}"));
}

fn read(space: &TestSpace, at: u64, n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    space.read(at, &mut b).unwrap_or_else(|e| panic!("{e}"));
    b
}

const SESSION: u64 = (-3i64) as u64;

fn as_user(ctx: &ThreadContext, uid: u32) {
    let mut c = (*ctx.thread.creds.get()).clone();
    (c.ruid, c.euid, c.suid, c.fsuid) = (uid, uid, uid, uid);
    (c.rgid, c.egid, c.sgid, c.fsgid) = (uid, uid, uid, uid);
    c.caps.effective = 0;
    drop(ctx.thread.creds.commit(Arc::new(c)));
}

#[test]
fn the_session_keyring_is_made_at_first_use() {
    let world = World::new();
    world.host.set_seed(&[1, 0, 0, 0]);
    let mut ctx = world.context();
    let id = ok(sys(&mut ctx, keyctl, [0, SESSION, 0, 0, 0, 0])) as i32;
    assert!(id >= 3);
    // The same keyring by its own serial: possessed, so searchable.
    assert_eq!(
        ok(sys(&mut ctx, keyctl, [0, id as u64, 0, 0, 0, 0])) as i32,
        id
    );
    // Special serials: group EINVAL, the others ENOSYS, 0 EINVAL, an unknown one ENOKEY.
    assert_eq!(
        sys(&mut ctx, keyctl, [0, (-6i64) as u64, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    for s in [-1i64, -2, -4, -5, -7, -8] {
        assert_eq!(
            sys(&mut ctx, keyctl, [0, s as u64, 0, 0, 0, 0]),
            Err(Errno::ENOSYS)
        );
    }
    assert_eq!(
        sys(&mut ctx, keyctl, [0, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, keyctl, [0, (-9i64) as u64, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, keyctl, [0, 123_456, 0, 0, 0, 0]),
        Err(Errno::ENOKEY)
    );
    // Any other command answers ENOSYS.
    assert_eq!(
        sys(&mut ctx, keyctl, [2, SESSION, 0, 0, 0, 0]),
        Err(Errno::ENOSYS)
    );
}

#[test]
fn describe_writes_the_whole_text_or_nothing() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    let len = ok(sys(&mut ctx, keyctl, [6, SESSION, 0, 0, 0, 0]));
    let text = b"keyring;0;0;3f030000;_ses\0";
    assert_eq!(len as usize, text.len());
    poke(&space, 0x6000, &[0xaa; 64]);
    assert_eq!(
        ok(sys(&mut ctx, keyctl, [6, SESSION, 0x6000, 4, 0, 0])),
        len
    );
    assert_eq!(read(&space, 0x6000, 4), [0xaa; 4]);
    ok(sys(&mut ctx, keyctl, [6, SESSION, 0x6000, 64, 0, 0]));
    assert_eq!(read(&space, 0x6000, text.len()), text);
}

#[test]
fn setperm_needs_the_right_and_the_owner() {
    let world = World::new();
    let mut ctx = world.context();
    let id = ok(sys(&mut ctx, keyctl, [0, SESSION, 0, 0, 0, 0]));
    assert_eq!(
        sys(&mut ctx, keyctl, [5, SESSION, 0x4000_0000, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // Only view for the possessor: no set-attribute right after.
    ok(sys(&mut ctx, keyctl, [5, SESSION, 0x0100_0000, 0, 0, 0]));
    assert_eq!(
        sys(&mut ctx, keyctl, [5, SESSION, 0x3f00_0000, 0, 0, 0]),
        Err(Errno::EACCES)
    );
    // By its own serial it is no longer searchable by its possessor: not possessed, no view
    // for the owner.
    assert_eq!(
        sys(&mut ctx, keyctl, [0, id, 0, 0, 0, 0]),
        Err(Errno::EACCES)
    );
}

#[test]
fn join_makes_and_joins_named_keyrings() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    poke(&space, 0x6000, b"work\0");
    let a = ok(sys(&mut ctx, keyctl, [1, 0x6000, 0, 0, 0, 0]));
    assert!(a >= 3);
    // A named keyring is found by name only once its owner may search it.
    let mut other = world.context();
    poke(&world.space_of(&other), 0x6000, b"work\0");
    assert_ne!(ok(sys(&mut other, keyctl, [1, 0x6000, 0, 0, 0, 0])), a);
    ok(sys(&mut ctx, keyctl, [5, SESSION, 0x3f1b_0000, 0, 0, 0]));
    // Joining what it holds answers 0.
    assert_eq!(ok(sys(&mut ctx, keyctl, [1, 0x6000, 0, 0, 0, 0])), 0);
    // Another thread joins the same keyring by name.
    assert_eq!(ok(sys(&mut other, keyctl, [1, 0x6000, 0, 0, 0, 0])), a);
    // Names: a leading dot EPERM, empty EINVAL, not UTF-8 EINVAL, too long EINVAL.
    poke(&space, 0x6100, b".x\0");
    assert_eq!(
        sys(&mut ctx, keyctl, [1, 0x6100, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
    poke(&space, 0x6200, b"\0");
    assert_eq!(
        sys(&mut ctx, keyctl, [1, 0x6200, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    poke(&space, 0x6300, &[0xff, 0xfe, 0]);
    assert_eq!(
        sys(&mut ctx, keyctl, [1, 0x6300, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    poke(&space, 0x7000, &[b'a'; 5000]);
    poke(&space, 0x7000 + 5000, &[0]);
    assert_eq!(
        sys(&mut ctx, keyctl, [1, 0x7000, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // A null name: a new unnamed keyring each time.
    let b = ok(sys(&mut ctx, keyctl, [1, 0, 0, 0, 0, 0]));
    let c = ok(sys(&mut ctx, keyctl, [1, 0, 0, 0, 0, 0]));
    assert_ne!(b, c);
}

#[test]
fn a_users_quota_bounds_its_keyrings() {
    let world = World::new();
    let mut ctx = world.context();
    as_user(&ctx, 1000);
    let space = world.space_of(&ctx);
    let mut held = Vec::new();
    for i in 0..MAXKEYS {
        let name = format!("k{i}\0");
        poke(&space, 0x6000, name.as_bytes());
        ok(sys(&mut ctx, keyctl, [1, 0x6000, 0, 0, 0, 0]));
        // Hold each so none ends.
        held.push(ctx.thread.proc.keys.session.lock().clone());
    }
    assert_eq!(ctx.kernel.proc.keys.usage(1000).0, MAXKEYS);
    poke(&space, 0x6000, b"one-more\0");
    assert_eq!(
        sys(&mut ctx, keyctl, [1, 0x6000, 0, 0, 0, 0]),
        Err(Errno::EDQUOT)
    );
    // Dropping a keyring gives its place back.
    held.clear();
    let _ = ctx.thread.proc.keys.session.swap(None);
    assert_eq!(ctx.kernel.proc.keys.usage(1000), (0, 0));
    ok(sys(&mut ctx, keyctl, [1, 0x6000, 0, 0, 0, 0]));
}
