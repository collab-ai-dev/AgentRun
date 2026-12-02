use std::sync::Arc;

use super::*;
use crate::platform::SpaceCore;
use crate::proc::clone::{CLONE_NEWCGROUP, CLONE_NEWNS, CLONE_NEWUSER, CLONE_NEWUTS};
use crate::proc::{creds, ns};
use crate::sys::Handler;
use crate::task::cred::{ALL_CAPS, CAP_SYS_ADMIN};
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

/// A context of user 1000 with no capability, as a sandbox tool runs.
fn user_context(world: &World) -> ThreadContext {
    let ctx = world.context();
    let mut c = (*ctx.thread.creds.get()).clone();
    (c.ruid, c.euid, c.suid, c.fsuid) = (1000, 1000, 1000, 1000);
    (c.rgid, c.egid, c.sgid, c.fsgid) = (1000, 1000, 1000, 1000);
    c.caps = crate::task::CapSets::default();
    drop(ctx.thread.creds.commit(Arc::new(c)));
    ctx
}

/// The `ioctl` handler of the kernel's table.
fn ioctl(ctx: &mut ThreadContext) -> SysResult<u64> {
    match crate::sys::CallTable::build().arm(u64::from(crate::sys::nr::IOCTL)) {
        crate::sys::Arm::Handler(h) => h(ctx),
        _ => Err(Errno::ENOSYS),
    }
}

fn write_map(ctx: &ThreadContext, name: &str, text: &[u8]) -> SysResult<usize> {
    let opener = ctx.thread.creds.get();
    let p = Arc::clone(&ctx.process);
    write_file(ctx, &opener, &p, Some(&ctx.thread), name, text, 0)
}

#[test]
fn an_unprivileged_user_maps_itself_as_bubblewrap_does() {
    let world = World::new();
    let mut ctx = user_context(&world);
    assert_eq!(ok(sys(&mut ctx, creds::getuid, [0; 6])), 1000);
    ok(sys(&mut ctx, ns::unshare, [CLONE_NEWUSER, 0, 0, 0, 0, 0]));
    let c = ctx.thread.creds.get();
    assert!(c.userns.is_some());
    assert_eq!(c.caps.effective, ALL_CAPS);
    assert!(ctx.thread.creds.in_child_userns());
    // No map yet: every ID reads as the overflow ID; nothing counts in the first namespace.
    assert_eq!(
        ok(sys(&mut ctx, creds::getuid, [0; 6])),
        u64::from(OVERFLOW_ID)
    );
    assert!(!c.has(CAP_SYS_ADMIN));
    assert!(c.has_own(CAP_SYS_ADMIN));
    assert_eq!(c.file_identity().caps, 0);
    // The self-map of the user, then `setgroups` denied and the self-map of the group.
    assert_eq!(write_map(&ctx, "uid_map", b"0 1000 1\n"), Ok(9));
    assert_eq!(write_map(&ctx, "uid_map", b"0 1000 1\n"), Err(Errno::EPERM));
    assert_eq!(write_map(&ctx, "gid_map", b"0 1000 1\n"), Err(Errno::EPERM));
    assert_eq!(write_map(&ctx, "setgroups", b"deny"), Ok(4));
    assert_eq!(write_map(&ctx, "setgroups", b"allow"), Err(Errno::EPERM));
    assert_eq!(write_map(&ctx, "gid_map", b"0 1000 1\n"), Ok(9));
    assert_eq!(write_map(&ctx, "setgroups", b"deny\n"), Err(Errno::EPERM));
    assert_eq!(ok(sys(&mut ctx, creds::getuid, [0; 6])), 0);
    assert_eq!(ok(sys(&mut ctx, creds::getegid, [0; 6])), 0);
    // The map reads in the namespace's parent's IDs from inside.
    let p = Arc::clone(&ctx.process);
    assert_eq!(
        read_file(&ctx, &p, Some(&ctx.thread), "uid_map"),
        b"         0       1000          1\n"
    );
    assert_eq!(
        read_file(&ctx, &p, Some(&ctx.thread), "setgroups"),
        b"deny\n"
    );
    // setgroups is denied for good; setuid to an unmapped ID EINVAL, to root's own 0 passes.
    assert_eq!(
        sys(&mut ctx, creds::setgroups, [0, 0, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        sys(&mut ctx, creds::setuid, [5, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    ok(sys(&mut ctx, creds::setuid, [0, 0, 0, 0, 0, 0]));
    // Namespaces made inside are its own; a UTS name changes there.
    ok(sys(
        &mut ctx,
        ns::unshare,
        [CLONE_NEWUTS | CLONE_NEWNS, 0, 0, 0, 0, 0],
    ));
    let space = world.space_of(&ctx);
    poke(&space, 0x6000, b"sandbox");
    ok(sys(&mut ctx, ns::sethostname, [0x6000, 7, 0, 0, 0, 0]));
}

#[test]
fn a_map_of_other_ids_needs_the_capability_of_both() {
    let world = World::new();
    let mut ctx = user_context(&world);
    ok(sys(&mut ctx, ns::unshare, [CLONE_NEWUSER, 0, 0, 0, 0, 0]));
    // More than its own ID: CAP_SETUID over the parent, which a plain user lacks.
    assert_eq!(write_map(&ctx, "uid_map", b"0 1000 2\n"), Err(Errno::EPERM));
    assert_eq!(write_map(&ctx, "uid_map", b"0 2000 1\n"), Err(Errno::EPERM));
    // Bad text, and writes past the start.
    assert_eq!(
        write_map(&ctx, "uid_map", b"0 1000 x\n"),
        Err(Errno::EINVAL)
    );
    let opener = ctx.thread.creds.get();
    let p = Arc::clone(&ctx.process);
    assert_eq!(
        write_file(
            &ctx,
            &opener,
            &p,
            Some(&ctx.thread),
            "uid_map",
            b"0 1000 1",
            3
        ),
        Err(Errno::EINVAL)
    );
    // Root of the first namespace maps a range for a child it made.
    let mut root = world.context();
    ok(sys(&mut root, ns::unshare, [CLONE_NEWUSER, 0, 0, 0, 0, 0]));
    let parent_creds = {
        let mut c = (*root.thread.creds.get()).clone();
        c.userns = None;
        c.caps.effective = crate::task::cred::ROOT_CAPS;
        c
    };
    let rp = Arc::clone(&root.process);
    assert_eq!(
        write_file(
            &root,
            &parent_creds,
            &rp,
            Some(&root.thread),
            "uid_map",
            b"0 100000 65536",
            0
        ),
        Err(Errno::EPERM),
        "the writer inside holds no CAP_SETUID over the parent"
    );
    // The first namespace's files.
    let first = world.context();
    let fp = Arc::clone(&first.process);
    assert_eq!(
        read_file(&first, &fp, Some(&first.thread), "uid_map"),
        b"         0          0 4294967295\n"
    );
    assert_eq!(write_map(&first, "uid_map", b"0 0 1"), Err(Errno::EPERM));
}

#[test]
fn setns_joins_a_user_namespace_with_every_capability() {
    let world = World::new();
    let mut maker = user_context(&world);
    ok(sys(&mut maker, ns::unshare, [CLONE_NEWUSER, 0, 0, 0, 0, 0]));
    write_map(&maker, "uid_map", b"0 1000 1").unwrap_or_else(|e| panic!("{e}"));
    let target = maker.thread.creds.get().userns.clone();
    // A second user of the same ID joins through a namespace file: the owner holds every
    // capability over it.
    let mut joiner = user_context(&world);
    let file = ns::ns_file(&joiner.kernel, ns::NsRef::User(target.clone()), 0);
    let fd = crate::fs::fd::install(&mut joiner, file, 0, true).unwrap_or_else(|e| panic!("{e}"));
    ok(sys(
        &mut joiner,
        ns::setns,
        [fd as u64, CLONE_NEWUSER, 0, 0, 0, 0],
    ));
    assert!(crate::task::userns::same(
        &joiner.thread.creds.get().userns,
        &target
    ));
    assert_eq!(ok(sys(&mut joiner, creds::getuid, [0; 6])), 0);
    // The same namespace again: EINVAL.
    assert_eq!(
        sys(&mut joiner, ns::setns, [fd as u64, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // Another user may not join it.
    let mut other = world.context();
    let mut c = (*other.thread.creds.get()).clone();
    (c.ruid, c.euid, c.suid, c.fsuid) = (2000, 2000, 2000, 2000);
    c.caps = crate::task::CapSets::default();
    drop(other.thread.creds.commit(Arc::new(c)));
    let file = ns::ns_file(&other.kernel, ns::NsRef::User(target), 0);
    let fd = crate::fs::fd::install(&mut other, file, 0, true).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        sys(&mut other, ns::setns, [fd as u64, 0, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
}

#[test]
fn namespace_files_name_their_owner_and_parent() {
    let world = World::new();
    let mut ctx = user_context(&world);
    let space = world.space_of(&ctx);
    ok(sys(
        &mut ctx,
        ns::unshare,
        [CLONE_NEWUSER | CLONE_NEWCGROUP, 0, 0, 0, 0, 0],
    ));
    let mine = ctx.thread.creds.get().userns.clone();
    let user_file = ns::ns_file(&ctx.kernel, ns::NsRef::User(mine.clone()), 0);
    let fd = crate::fs::fd::install(&mut ctx, user_file, 0, true).unwrap_or_else(|e| panic!("{e}"));
    // The owner's uid, as the caller reads it: unmapped yet.
    ok(sys(
        &mut ctx,
        ioctl,
        [fd as u64, u64::from(ns::NS_GET_OWNER_UID), 0x6000, 0, 0, 0],
    ));
    assert_eq!(read(&space, 0x6000, 4), OVERFLOW_ID.to_le_bytes());
    // Its parent is the first namespace, outside the caller's line: EPERM.
    assert_eq!(
        sys(
            &mut ctx,
            ioctl,
            [fd as u64, u64::from(ns::NS_GET_PARENT), 0, 0, 0, 0]
        ),
        Err(Errno::EPERM)
    );
    // The cgroup namespace is owned by the new user namespace, which the caller sees.
    let link = ns::namespace_of(&ctx.kernel, &ctx.process, Some(&ctx.thread), "cgroup");
    let Some(cg) = link else {
        panic!("no cgroup namespace");
    };
    assert!(matches!(&cg, ns::NsRef::Cgroup(Some(_))));
    let cg_file = ns::ns_file(&ctx.kernel, cg, 0);
    let cfd = crate::fs::fd::install(&mut ctx, cg_file, 0, true).unwrap_or_else(|e| panic!("{e}"));
    let got = ok(sys(
        &mut ctx,
        ioctl,
        [cfd as u64, u64::from(ns::NS_GET_USERNS), 0, 0, 0, 0],
    ));
    assert!(got > cfd as u64);
    assert_eq!(
        sys(
            &mut ctx,
            ioctl,
            [cfd as u64, u64::from(ns::NS_GET_OWNER_UID), 0x6000, 0, 0, 0]
        ),
        Err(Errno::EINVAL)
    );
}

#[test]
fn the_namespace_of_an_id_is_found_while_it_lives() {
    let world = World::new();
    let mut ctx = user_context(&world);
    assert_eq!(thread_userns_id(&ctx.thread), FIRST_USERNS_ID);
    ok(sys(&mut ctx, ns::unshare, [CLONE_NEWUSER, 0, 0, 0, 0, 0]));
    let id = thread_userns_id(&ctx.thread);
    assert!(id >= 0xF000_0002);
    assert!(by_id(id).is_some());
    let inside = ctx.thread.creds.get();
    assert!(capable_over_id(&inside, id, CAP_SYS_ADMIN));
    assert!(!capable_over_id(&inside, FIRST_USERNS_ID, CAP_SYS_ADMIN));
    let root = world.context();
    assert!(capable_over_id(&root.thread.creds.get(), id, CAP_SYS_ADMIN));
    // A chroot makes no user namespace.
    let mut jailed = user_context(&world);
    jailed
        .thread
        .fs
        .context
        .get()
        .update(|s| s.root = Some(b"/jail".as_slice().into()));
    assert_eq!(
        sys(&mut jailed, ns::unshare, [CLONE_NEWUSER, 0, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
}

#[test]
fn a_clone_gives_its_child_the_user_namespace_it_makes() {
    let world = World::new();
    world.host.set_spawn(crate::testhost::SpawnMode::Answer(0));
    let mut ctx = user_context(&world);
    let flags = CLONE_NEWUSER | u64::from(crate::signals::SIGCHLD);
    let pid = ok(sys(
        &mut ctx,
        crate::proc::clone::clone,
        [flags, 0, 0, 0, 0, 0],
    )) as i32;
    let child = world.kernel.table.lock().thread(pid).cloned();
    let child = child.unwrap_or_else(|| panic!("no child"));
    let theirs = child.creds.get();
    assert!(theirs.userns.is_some());
    assert_eq!(theirs.caps.effective, ALL_CAPS);
    assert!(child.creds.in_child_userns());
    assert!(ctx.thread.creds.get().userns.is_none());
    // A user namespace made beside a thread, or with a shared context: EINVAL.
    let both = CLONE_NEWUSER | crate::proc::clone::CLONE_FS;
    assert_eq!(
        sys(&mut ctx, crate::proc::clone::clone, [both, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn proc_sys_reads_the_readers_namespaces() {
    use crate::fs::trees::Tree;
    use crate::testhost::io::{call, io_world, open_tree, peek};
    let (world, mut ctx) = io_world();
    let read = |ctx: &mut ThreadContext, inner: &[u8]| -> String {
        let fd = open_tree(ctx, Tree::Proc, inner, crate::io::file::O_RDONLY)
            .unwrap_or_else(|e| panic!("{e}"));
        let n = call(ctx, crate::sys::nr::READ, &[fd as u64, 0x60_0000, 4096])
            .unwrap_or_else(|e| panic!("{e}"));
        String::from_utf8(peek(ctx, 0x60_0000, n as usize)).unwrap_or_default()
    };
    assert_eq!(read(&mut ctx, b"/sys/user/max_user_namespaces"), "1024\n");
    let space = world.space_of(&ctx);
    poke(&space, 0x6000, b"inside\0x");
    ok(sys(&mut ctx, ns::unshare, [CLONE_NEWUTS, 0, 0, 0, 0, 0]));
    ok(sys(&mut ctx, ns::sethostname, [0x6000, 8, 0, 0, 0, 0]));
    assert_eq!(read(&mut ctx, b"/sys/kernel/hostname"), "inside\n");
    ok(sys(&mut ctx, ns::unshare, [CLONE_NEWUSER, 0, 0, 0, 0, 0]));
    assert_eq!(
        read(&mut ctx, b"/sys/user/max_user_namespaces"),
        "2147483647\n"
    );
}
