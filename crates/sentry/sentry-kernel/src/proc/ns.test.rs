use std::sync::Arc;

use super::*;
use crate::fs::trees::Tree;
use crate::io::file::O_RDONLY;
use crate::platform::SpaceCore;
use crate::sys::Handler;
use crate::task::Credentials;
use crate::testhost::World;
use crate::testhost::io::open_tree;

fn sys(ctx: &mut ThreadContext, f: Handler, args: [u64; 6]) -> SysResult<u64> {
    ctx.regs.set_args(args);
    f(ctx)
}

fn field_of(b: &[u8], i: usize) -> Vec<u8> {
    let f = &b[i * UTS_FIELD..(i + 1) * UTS_FIELD];
    let end = f.iter().position(|&c| c == 0).unwrap_or(f.len());
    f[..end].to_vec()
}

fn uname_of(world: &World, ctx: &mut ThreadContext) -> Vec<u8> {
    assert_eq!(sys(ctx, uname, [0x8000, 0, 0, 0, 0, 0]), Ok(0));
    let mut b = vec![0u8; UTS_FIELD * 6];
    world
        .space_of(ctx)
        .read(0x8000, &mut b)
        .unwrap_or_else(|e| panic!("{e}"));
    b
}

#[test]
fn uname_answers_the_namespaces_names_and_the_release() {
    let world = World::new();
    let mut ctx = world.context();
    *world.kernel.pseudo.names.lock() = (b"sandbox".to_vec(), b"(none)".to_vec());
    let b = uname_of(&world, &mut ctx);
    assert_eq!(field_of(&b, 0), b"Linux");
    assert_eq!(field_of(&b, 1), b"sandbox");
    assert_eq!(field_of(&b, 2), b"6.18.0-sentry");
    assert_eq!(field_of(&b, 3), b"#1 SMP");
    assert_eq!(field_of(&b, 4), b"x86_64");
    assert_eq!(field_of(&b, 5), b"(none)");
    ctx.process.state.lock().proc.personality = PER_LINUX32 | UNAME26;
    let b = uname_of(&world, &mut ctx);
    assert_eq!(field_of(&b, 2), b"2.6.78-sentry");
    assert_eq!(field_of(&b, 4), b"i686");
}

#[test]
fn sethostname_checks_and_keeps_the_bytes() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.poke(0x7000, b"a\xff\x00b");
    assert_eq!(
        sys(&mut ctx, sethostname, [0x7000, 65, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, sethostname, [0x7000, u64::MAX, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(sys(&mut ctx, sethostname, [0x7000, 4, 0, 0, 0, 0]), Ok(0));
    assert_eq!(world.kernel.pseudo.names.lock().0, b"a\xff\x00b");
    assert_eq!(sys(&mut ctx, setdomainname, [0x7000, 1, 0, 0, 0, 0]), Ok(0));
    assert_eq!(world.kernel.pseudo.names.lock().1, b"a");
    // No CAP_SYS_ADMIN: EPERM before the length.
    let user = Arc::new(
        Credentials::for_spawn(1000, 1000, &[], None, false, None)
            .unwrap_or_else(|e| panic!("{e}")),
    );
    drop(ctx.thread.creds.commit(user));
    assert_eq!(
        sys(&mut ctx, sethostname, [0x7000, 65, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        sys(&mut ctx, unshare, [CLONE_NEWUTS, 0, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
}

#[test]
fn unshare_of_uts_ipc_and_net_gives_the_caller_new_namespaces() {
    let world = World::new();
    let mut ctx = world.context();
    let mut other = world.context();
    *world.kernel.pseudo.names.lock() = (b"first".to_vec(), b"(none)".to_vec());
    let flags = CLONE_NEWUTS | CLONE_NEWIPC | CLONE_NEWNET;
    assert_eq!(sys(&mut ctx, unshare, [flags, 0, 0, 0, 0, 0]), Ok(0));
    // The copy took the names; a change stays in it.
    assert_eq!(uts_names(&world.kernel, &ctx.thread).0, b"first");
    world.space_of(&ctx).poke(0x7000, b"second");
    assert_eq!(sys(&mut ctx, sethostname, [0x7000, 6, 0, 0, 0, 0]), Ok(0));
    assert_eq!(uts_names(&world.kernel, &ctx.thread).0, b"second");
    assert_eq!(uts_names(&world.kernel, &other.thread).0, b"first");
    assert!(!ipc::namespace_of(&world.kernel, &ctx.thread).is_first());
    assert!(ipc::namespace_of(&world.kernel, &other.thread).is_first());
    assert!(net::namespace_of(&world.kernel, &ctx.thread).is_made());
    assert!(!net::namespace_of(&world.kernel, &other.thread).is_made());
    // The other process joins the first one's UTS namespace through its namespace file.
    let path = format!("/{}/ns/uts", ctx.process.id());
    let fd = open_tree(&mut ctx, Tree::Proc, path.as_bytes(), O_RDONLY)
        .unwrap_or_else(|e| panic!("{e}"));
    let file = crate::fs::fd::file(&mut ctx, fd).unwrap_or_else(|e| panic!("{e}"));
    let n = crate::fs::fd::install(&mut other, file, 0, false).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        sys(&mut other, setns, [n as u64, CLONE_NEWIPC, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut other, setns, [n as u64, CLONE_NEWUTS, 0, 0, 0, 0]),
        Ok(0)
    );
    assert_eq!(uts_names(&world.kernel, &other.thread).0, b"second");
}

#[test]
fn unshare_checks_its_flags() {
    let world = World::new();
    let mut ctx = world.context();
    assert_eq!(
        sys(&mut ctx, unshare, [0x80, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // A user namespace of the process's own is served.
    let mut other = world.context();
    assert_eq!(
        sys(&mut other, unshare, [CLONE_NEWUSER, 0, 0, 0, 0, 0]),
        Ok(0)
    );
    // A task that shares nothing: a no-op.
    assert_eq!(
        sys(
            &mut ctx,
            unshare,
            [CLONE_THREAD | CLONE_SIGHAND | CLONE_VM, 0, 0, 0, 0, 0]
        ),
        Ok(0)
    );
    // A PID namespace for the children, once.
    assert_eq!(sys(&mut ctx, unshare, [CLONE_NEWPID, 0, 0, 0, 0, 0]), Ok(0));
    let children = pidns_for_children(&ctx.process, &ctx.thread);
    assert!(!Arc::ptr_eq(&children, ctx.process.pidns()));
    assert!(children.is_or_below(ctx.process.pidns()));
    assert_eq!(
        sys(&mut ctx, unshare, [CLONE_NEWPID, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn unshare_of_the_mount_namespace_copies_the_view() {
    let world = World::new();
    let mut ctx = world.context();
    let before = Arc::clone(&fs::context(&mut ctx).state().view);
    assert_eq!(sys(&mut ctx, unshare, [CLONE_NEWNS, 0, 0, 0, 0, 0]), Ok(0));
    let after = Arc::clone(&fs::context(&mut ctx).state().view);
    assert_ne!(before.id(), after.id());
    assert_eq!(before.mounts().len(), after.mounts().len());
    let old: Vec<u64> = before.mounts().iter().map(|m| m.id).collect();
    assert!(after.mounts().iter().all(|m| !old.contains(&m.id)));
    // The namespace file of the copy names it; a second process joins it.
    let mut other = world.context();
    let ns = namespace_of(&world.kernel, &ctx.process, Some(&ctx.thread), "mnt")
        .unwrap_or_else(|| panic!("no mount namespace"));
    let file = ns_file(&world.kernel, ns, O_RDONLY);
    let n = crate::fs::fd::install(&mut other, file, 0, false).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(sys(&mut other, setns, [n as u64, 0, 0, 0, 0, 0]), Ok(0));
    assert_eq!(fs::context(&mut other).state().view.id(), after.id());
    assert_eq!(&*fs::context(&mut other).state().cwd, b"/");
}

#[test]
fn a_clone_gives_the_child_its_creators_namespaces() {
    let world = World::new();
    world.host.set_spawn(crate::testhost::SpawnMode::Answer(0));
    let mut ctx = world.context();
    assert_eq!(
        sys(
            &mut ctx,
            unshare,
            [CLONE_NEWUTS | CLONE_NEWIPC, 0, 0, 0, 0, 0]
        ),
        Ok(0)
    );
    let flags = u64::from(crate::signals::SIGCHLD);
    let pid = sys(&mut ctx, super::super::clone::clone, [flags, 0, 0, 0, 0, 0])
        .unwrap_or_else(|e| panic!("{e}"));
    let child = world
        .kernel
        .table
        .lock()
        .thread(pid as i32)
        .cloned()
        .unwrap_or_else(|| panic!("no child"));
    assert!(Arc::ptr_eq(
        &uts_of(&child).unwrap_or_else(|| panic!("no uts")),
        &uts_of(&ctx.thread).unwrap_or_else(|| panic!("no uts"))
    ));
    assert!(Arc::ptr_eq(
        &ipc::namespace_of(&world.kernel, &child),
        &ipc::namespace_of(&world.kernel, &ctx.thread)
    ));
    // A clone with CLONE_NEWUTS takes a copy of its own.
    let pid = sys(
        &mut ctx,
        super::super::clone::clone,
        [flags | CLONE_NEWUTS, 0, 0, 0, 0, 0],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let child = world
        .kernel
        .table
        .lock()
        .thread(pid as i32)
        .cloned()
        .unwrap_or_else(|| panic!("no child"));
    assert!(!Arc::ptr_eq(
        &uts_of(&child).unwrap_or_else(|| panic!("no uts")),
        &uts_of(&ctx.thread).unwrap_or_else(|| panic!("no uts"))
    ));
}

#[test]
fn namespaces_made_with_a_user_namespace_are_owned_by_it() {
    let world = World::new();
    let mut ctx = world.context();
    let flags = CLONE_NEWUSER | CLONE_NEWIPC | CLONE_NEWNET | CLONE_NEWPID;
    assert_eq!(sys(&mut ctx, unshare, [flags, 0, 0, 0, 0, 0]), Ok(0));
    let mine = ctx.thread.creds.get().userns.clone();
    let mine_id = crate::task::userns::id_of(&mine);
    assert_ne!(mine_id, crate::task::userns::FIRST_USERNS_ID);
    let ipc = ipc::namespace_of(&world.kernel, &ctx.thread);
    assert_eq!(crate::task::userns::id_of(&ipc.owner()), mine_id);
    let net = net::namespace_of(&world.kernel, &ctx.thread);
    assert_eq!(crate::task::userns::id_of(&net.owner()), mine_id);
    let pid = ctx.thread.proc.pidns_children.lock().clone();
    let pid = pid.unwrap_or_else(|| panic!("no PID namespace for children"));
    assert_eq!(crate::task::userns::id_of(&pid.owner()), mine_id);
    // A namespace file names that owner.
    let owner = NsRef::Ipc(Arc::clone(&ipc)).owner();
    assert_eq!(owner.map(|o| crate::task::userns::id_of(&o)), Some(mine_id));
    // The first namespaces are owned by the first user namespace.
    let other = world.context();
    let first = ipc::namespace_of(&world.kernel, &other.thread);
    assert!(first.owner().is_none());
}

#[test]
fn a_thread_that_ended_holds_no_namespace() {
    let world = World::new();
    let mut ctx = world.context();
    let flags = CLONE_NEWUTS | CLONE_NEWIPC | CLONE_NEWNET | CLONE_NEWCGROUP | CLONE_NEWPID;
    assert_eq!(sys(&mut ctx, unshare, [flags, 0, 0, 0, 0, 0]), Ok(0));
    let net = Arc::downgrade(&net::namespace_of(&world.kernel, &ctx.thread));
    let ipc = Arc::downgrade(&ipc::namespace_of(&world.kernel, &ctx.thread));
    let uts = Arc::downgrade(&uts_of(&ctx.thread).unwrap_or_else(|| panic!("no namespace")));
    let cgroup = Arc::downgrade(&cgroup_of(&ctx.thread).unwrap_or_else(|| panic!("none")));
    let children = Arc::downgrade(&pidns_for_children(&ctx.process, &ctx.thread));
    crate::proc::thread_end(&mut ctx);
    // The context that made the end still holds the thread.
    assert!(!net::namespace_of(&world.kernel, &ctx.thread).is_made());
    let held = [
        net.strong_count(),
        ipc.strong_count(),
        uts.strong_count(),
        cgroup.strong_count(),
        children.strong_count(),
    ];
    assert_eq!(held, [0; 5]);
    assert_eq!(uts_live(&world.kernel).load(Ordering::SeqCst), 0);
}
