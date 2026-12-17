use std::sync::Arc;

use super::*;
use crate::exec::stack::{
    AT_BASE, AT_ENTRY, AT_EXECFN, AT_MINSIGSTKSZ, AT_NULL, AT_PHDR, AT_PHNUM, AT_PLATFORM,
    AT_RANDOM, AT_SECURE, AT_SYSINFO_EHDR, AT_UID,
};
use crate::mm::record::{PAGE, USER_TOP};
use crate::platform::SpaceCore;
use crate::task::rlimit::RLIMIT_AS;
use crate::testhost::mm::{Image, Seg, elf_image, static_program};
use crate::testhost::{TestSpace, World};

fn ok<T>(r: SysResult<T>) -> T {
    r.unwrap_or_else(|e| panic!("{e}"))
}

fn read_u64(space: &TestSpace, at: u64) -> u64 {
    let mut b = [0u8; 8];
    ok(space.read(at, &mut b));
    u64::from_le_bytes(b)
}

fn read_str(space: &TestSpace, at: u64) -> Vec<u8> {
    let mut out = Vec::new();
    let mut a = at;
    loop {
        let mut b = [0u8; 1];
        ok(space.read(a, &mut b));
        if b[0] == 0 {
            return out;
        }
        out.push(b[0]);
        a += 1;
    }
}

/// The stack a program starts with: argc, argv, envp and the vector.
struct Started {
    argv: Vec<Vec<u8>>,
    envp: Vec<Vec<u8>>,
    auxv: Vec<(u64, u64)>,
}

fn started(space: &TestSpace, sp: u64) -> Started {
    let argc = read_u64(space, sp);
    let mut at = sp + 8;
    let mut argv = Vec::new();
    for _ in 0..argc {
        argv.push(read_str(space, read_u64(space, at)));
        at += 8;
    }
    assert_eq!(read_u64(space, at), 0);
    at += 8;
    let mut envp = Vec::new();
    loop {
        let p = read_u64(space, at);
        at += 8;
        if p == 0 {
            break;
        }
        envp.push(read_str(space, p));
    }
    let mut auxv = Vec::new();
    loop {
        let (k, v) = (read_u64(space, at), read_u64(space, at + 8));
        at += 16;
        auxv.push((k, v));
        if k == AT_NULL {
            break;
        }
    }
    Started { argv, envp, auxv }
}

fn aux(s: &Started, key: u64) -> Option<u64> {
    s.auxv.iter().find(|(k, _)| *k == key).map(|&(_, v)| v)
}

#[test]
fn a_static_program_starts_with_its_stack_and_vector() {
    let world = World::new();
    world
        .host
        .add_image(b"/bin/prog", Image::of(static_program()));
    let seed: Vec<u8> = (1..=32).collect();
    world.host.set_seed(&seed);
    world.host.set_minsigstksz(3_000);
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.set_vdso(0x7f00_2000_0000);
    let argv = vec![b"prog".to_vec(), b"-x".to_vec()];
    let envp = vec![b"HOME=/root".to_vec()];
    // A name the thread gave itself goes with the old image.
    ctx.thread.proc.set_name(b"before");
    ok(load(&mut ctx, b"/bin/prog", &argv, &envp));
    assert_eq!(&ctx.thread.proc.name.lock()[..5], b"prog\0");
    assert_eq!(ctx.regs.rip, 0x40_0080);
    assert_eq!(ctx.regs.rflags, 0x202);
    assert_eq!(ctx.regs.rsp % 16, 0);
    let s = started(&space, ctx.regs.rsp);
    assert_eq!(s.argv, argv);
    assert_eq!(s.envp, envp);
    // The vector's order and values.
    let keys: Vec<u64> = s.auxv.iter().map(|&(k, _)| k).collect();
    assert_eq!(
        keys,
        [
            3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 14, 23, 17, 25, 15, 16, 26, 31, 33, 51, 0
        ]
    );
    assert_eq!(aux(&s, AT_PHDR), Some(0x40_0040));
    assert_eq!(aux(&s, AT_PHNUM), Some(2));
    assert_eq!(aux(&s, AT_BASE), Some(0));
    assert_eq!(aux(&s, AT_ENTRY), Some(0x40_0080));
    assert_eq!(aux(&s, AT_UID), Some(0));
    assert_eq!(aux(&s, AT_SECURE), Some(0));
    assert_eq!(aux(&s, AT_SYSINFO_EHDR), Some(0x7f00_2000_0000));
    assert_eq!(aux(&s, AT_MINSIGSTKSZ), Some(3_000));
    // The random bytes are the first 16 of the exec's 32.
    let mut random = [0u8; 16];
    ok(space.read(aux(&s, AT_RANDOM).unwrap_or(0), &mut random));
    assert_eq!(&random[..], &seed[..16]);
    assert_eq!(
        read_str(&space, aux(&s, AT_PLATFORM).unwrap_or(0)),
        b"x86_64"
    );
    assert_eq!(
        read_str(&space, aux(&s, AT_EXECFN).unwrap_or(0)),
        b"/bin/prog"
    );
    // The record: the program's segments, the vDSO's three, the stack.
    let map = ctx.process.mm.map.get();
    let m = map.lock();
    let stack = m
        .iter()
        .find(|r| r.named_as() == Some(Named::Stack))
        .cloned()
        .unwrap_or_else(|| panic!("no stack"));
    // An infinite stack limit maps the most.
    assert_eq!(stack.len(), STACK_MAX);
    assert_eq!(stack.prot, PROT_READ | PROT_WRITE);
    assert!(stack.end <= m.layout.stack_ceiling);
    assert!(m.iter().any(|r| r.named_as() == Some(Named::Vdso)));
    assert_eq!(
        m.brk_start,
        page_up(0x40_4100).unwrap_or(0) + m.layout.brk_gap
    );
    assert_eq!(m.auxv.last(), Some(&(AT_NULL, 0)));
    drop(m);
    // The comm and the executable.
    let st = ctx.process.state.lock();
    assert_eq!(st.comm(), b"prog");
    assert_eq!(st.exec.exe, b"/bin/prog");
    drop(st);
    // The space's executable is the program's descriptor.
    assert!(space.mm.exe.load(std::sync::atomic::Ordering::SeqCst) >= 3000);
}

#[test]
fn a_dynamic_program_starts_in_its_interpreter() {
    let world = World::new();
    let interp_path = b"/lib/ld.so\0";
    let prog_segs = [
        Seg {
            kind: elf::PT_INTERP,
            offset: 0x200,
            filesz: 11,
            ..Seg::default()
        },
        Seg {
            kind: elf::PT_LOAD,
            flags: 5,
            offset: 0,
            vaddr: 0,
            filesz: 0x300,
            memsz: 0x300,
            align: 0x1000,
        },
    ];
    let prog = elf_image(
        elf::ET_DYN,
        0x100,
        &prog_segs,
        0x300,
        &[(0x200, interp_path)],
    );
    let ld_segs = [Seg {
        kind: elf::PT_LOAD,
        flags: 5,
        offset: 0,
        vaddr: 0,
        filesz: 0x200,
        memsz: 0x3000,
        align: 0x1000,
    }];
    let ld = elf_image(elf::ET_DYN, 0x40, &ld_segs, 0x200, &[]);
    world.host.add_image(b"/bin/dyn", Image::of(prog));
    world.host.add_image(b"/lib/ld.so", Image::of(ld));
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    ok(load(&mut ctx, b"/bin/dyn", &[b"dyn".to_vec()], &[]));
    let s = started(&space, ctx.regs.rsp);
    let base = aux(&s, AT_BASE).unwrap_or(0);
    let entry = aux(&s, AT_ENTRY).unwrap_or(0);
    assert_ne!(base, 0);
    assert_eq!(ctx.regs.rip, base + 0x40);
    // The program sits at the PIE base, the interpreter below the mmap top.
    let m = ctx.process.mm.map.get();
    let m = m.lock();
    assert_eq!(entry, m.layout.pie_base + 0x100);
    assert_eq!(base + 0x3000, m.layout.mmap_top);
    drop(m);
    assert_eq!(
        world.host.opened(),
        [b"/bin/dyn".to_vec(), b"/lib/ld.so".to_vec()]
    );
}

#[test]
fn a_script_runs_its_interpreter_with_its_name() {
    let world = World::new();
    world
        .host
        .add_image(b"/bin/prog", Image::of(static_program()));
    world.host.add_image(
        b"/usr/local/run.sh",
        Image::of(b"#!/bin/prog -e\necho".to_vec()),
    );
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    ok(load(
        &mut ctx,
        b"/usr/local/run.sh",
        &[b"run".to_vec(), b"a".to_vec()],
        &[],
    ));
    let s = started(&space, ctx.regs.rsp);
    assert_eq!(
        s.argv,
        [
            b"/bin/prog".to_vec(),
            b"-e".to_vec(),
            b"/usr/local/run.sh".to_vec(),
            b"a".to_vec()
        ]
    );
    // `comm` is the script's own name.
    assert_eq!(ctx.process.state.lock().comm(), b"run.sh");
    // More than five levels of scripts.
    for i in 0..7 {
        let next = format!("#!/s{}\n", i + 1);
        world
            .host
            .add_image(format!("/s{i}").as_bytes(), Image::of(next.into_bytes()));
    }
    assert_eq!(load(&mut ctx, b"/s0", &[], &[]), Err(Errno::ELOOP));
}

#[test]
fn an_open_that_is_no_program() {
    let world = World::new();
    world.host.add_image(
        b"/dir",
        Image {
            mode: 0o040_755,
            ..Image::of(Vec::new())
        },
    );
    world.host.add_image(
        b"/mnt/prog",
        Image {
            noexec: true,
            ..Image::of(static_program())
        },
    );
    world
        .host
        .add_image(b"/bin/text", Image::of(b"hello".to_vec()));
    let mut ctx = world.context();
    assert_eq!(load(&mut ctx, b"/dir", &[], &[]), Err(Errno::EACCES));
    assert_eq!(load(&mut ctx, b"/mnt/prog", &[], &[]), Err(Errno::EACCES));
    assert_eq!(load(&mut ctx, b"/bin/text", &[], &[]), Err(Errno::ENOEXEC));
}

#[test]
fn the_stack_takes_at_most_128_mib_and_what_rlimit_as_leaves() {
    assert_eq!(stack_size(8 << 20, RLIM_INFINITY, 0), 8 << 20);
    assert_eq!(stack_size(RLIM_INFINITY, RLIM_INFINITY, 0), STACK_MAX);
    assert_eq!(stack_size(1 << 10, RLIM_INFINITY, 0), STACK_MIN);
    assert_eq!(stack_size(8 << 20, 5 << 20, 1 << 20), 4 << 20);
    assert_eq!(stack_size(8 << 20, 1 << 20, 1 << 20), STACK_MIN);
    assert_eq!(stack_size((8 << 20) + 100, RLIM_INFINITY, 0), 8 << 20);
    // Through a load: RLIMIT_AS shrinks the stack.
    let world = World::new();
    world
        .host
        .add_image(b"/bin/prog", Image::of(static_program()));
    let mut ctx = world.context();
    ok(ctx
        .process
        .state
        .lock()
        .rlimits
        .set(RLIMIT_AS, 1 << 20, 1 << 20));
    ok(load(&mut ctx, b"/bin/prog", &[], &[]));
    let (lo, hi) = ctx.process.mm.map.get().lock().stack;
    let size = hi - lo;
    // The program's four pages were mapped first.
    assert_eq!(size, (1 << 20) - 4 * PAGE);
}

#[test]
fn four_arguments_of_128_kib_pass_the_budget() {
    let world = World::new();
    world
        .host
        .add_image(b"/bin/prog", Image::of(static_program()));
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    // The path, then argv of four strings of 128 KiB less their NUL... each at its own place.
    space.poke(0x1000, b"/bin/prog\0");
    let big = vec![b'a'; (128 << 10) - 1];
    let mut ptrs = Vec::new();
    for i in 0..4u64 {
        let at = 0x100_0000 + i * 0x2_0000;
        space.poke(at, &big);
        space.poke(at + big.len() as u64, &[0]);
        ptrs.extend_from_slice(&at.to_le_bytes());
    }
    ptrs.extend_from_slice(&0u64.to_le_bytes());
    space.poke(0x2000, &ptrs);
    ctx.regs.set_args([0x1000, 0x2000, 0, 0, 0, 0]);
    ok(ctx
        .process
        .state
        .lock()
        .rlimits
        .set(RLIMIT_STACK, 1 << 20, 1 << 20));
    assert_eq!(execve(&mut ctx), Err(Errno::E2BIG));
    // An empty path.
    space.poke(0x1000, b"\0");
    assert_eq!(execve(&mut ctx), Err(Errno::ENOENT));
}

#[test]
fn execve_swaps_the_space_and_keeps_the_old_one() {
    let world = World::new();
    world
        .host
        .add_image(b"/bin/prog", Image::of(static_program()));
    let mut ctx = world.context();
    let first = world.space_of(&ctx);
    ok(load(&mut ctx, b"/bin/prog", &[b"prog".to_vec()], &[]));
    let first_map = Arc::as_ptr(&ctx.process.mm.map.get()) as usize;
    // An exec from the running program.
    first.poke(0x40_2100, b"/bin/prog\0");
    let mut ptrs = Vec::new();
    ptrs.extend_from_slice(&0x40_2100u64.to_le_bytes());
    ptrs.extend_from_slice(&0u64.to_le_bytes());
    first.poke(0x40_2180, &ptrs);
    ctx.regs.set_args([0x40_2100, 0x40_2180, 0, 0, 0, 0]);
    let count = ctx.process.exec_count();
    ok(execve(&mut ctx));
    assert_eq!(ctx.regs.rax, 0);
    assert!(ctx.result.rax_final);
    assert_eq!(ctx.regs.rip, 0x40_0080);
    assert_ne!(ctx.space.id(), first.id());
    assert_eq!(ctx.thread.space().map(|s| s.id()), Some(ctx.space.id()));
    assert_ne!(first_map, Arc::as_ptr(&ctx.process.mm.map.get()) as usize);
    assert_eq!(ctx.process.exec_count(), count + 1);
    // The old space waits in the thread's slot until its first wait, its end or the sweep.
    assert!(ctx.thread.old_space.kept_at().is_some());
    ctx.thread.old_space.let_go();
    assert!(ctx.thread.old_space.kept_at().is_none());
    // The process ran an exec: its parent's setpgid answers EACCES from here on.
    assert!(ctx.process.state.lock().proc.execed);
    // The new space starts at the new image's stack.
    let space = crate::testhost::mm::space(ctx.space.id())
        .or_else(|| {
            world
                .host
                .spaces()
                .into_iter()
                .find(|s| s.id() == ctx.space.id())
        })
        .unwrap_or_else(|| panic!("no new space"));
    let s = started(&space, ctx.regs.rsp);
    assert_eq!(s.argv, [b"/bin/prog".to_vec()]);
    assert!(ctx.regs.rsp < USER_TOP);
}

#[test]
fn a_failure_past_the_point_of_no_return_ends_the_process() {
    let world = World::new();
    world
        .host
        .add_image(b"/bin/prog", Image::of(static_program()));
    let mut ctx = world.context();
    ok(load(&mut ctx, b"/bin/prog", &[], &[]));
    let first = world.space_of(&ctx);
    first.poke(0x40_2100, b"/bin/prog\0");
    ctx.regs.set_args([0x40_2100, 0, 0, 0, 0, 0]);
    // The next spaces the host creates refuse every map.
    let before = world.host.spaces().len();
    let res = {
        // A data segment that ends past the top: refused at the load, past the point of no
        // return.
        let segs = [Seg {
            kind: elf::PT_LOAD,
            flags: 6,
            offset: 0,
            vaddr: USER_TOP - PAGE,
            filesz: 0x10,
            memsz: 0x2000,
            align: 0x1000,
        }];
        world.host.add_image(
            b"/bin/bad",
            Image::of(elf_image(elf::ET_EXEC, 0, &segs, 0x100, &[])),
        );
        first.poke(0x40_2100, b"/bin/bad\0");
        execve(&mut ctx)
    };
    assert_eq!(res, Ok(0));
    assert!(ctx.result.ends);
    assert_eq!(
        ctx.process.state.lock().exiting,
        Some(ExitStatus::Signaled {
            signo: signals::SIGSEGV,
            core: true
        })
    );
    assert_eq!(world.host.spaces().len(), before + 1);
}

#[test]
fn a_program_open_for_writing_is_busy() {
    let world = World::new();
    world
        .host
        .add_image(b"/bin/prog", Image::of(static_program()));
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.fail_next(crate::testhost::mm::MmOp::SetExe, Errno::ETXTBSY);
    assert_eq!(load(&mut ctx, b"/bin/prog", &[], &[]), Err(Errno::ETXTBSY));
}

#[test]
fn an_exec_ends_the_other_threads() {
    use crate::proc::clone::{CLONE_FILES, CLONE_FS, CLONE_SIGHAND, CLONE_THREAD, CLONE_VM, clone};
    let world = World::new();
    world.host.set_spawn(crate::testhost::SpawnMode::Threads);
    world
        .host
        .add_image(b"/bin/prog", Image::of(static_program()));
    let mut ctx = world.context();
    ok(load(&mut ctx, b"/bin/prog", &[], &[]));
    let space = world.space_of(&ctx);
    crate::testhost::mm::keep(&space);
    // A second thread, which runs in the same space until it is told to end.
    let flags = CLONE_VM | CLONE_FS | CLONE_FILES | CLONE_SIGHAND | CLONE_THREAD;
    ctx.regs.set_args([flags, 0x7000_0000, 0, 0, 0, 0]);
    let tid = ok(clone(&mut ctx)) as i32;
    assert_ne!(tid, ctx.process.id());
    assert_eq!(ctx.process.threads().len(), 2);
    // The exec interrupts it and waits until it is the only thread.
    space.poke(0x40_2100, b"/bin/prog\0");
    ctx.regs.set_args([0x40_2100, 0, 0, 0, 0, 0]);
    ok(execve(&mut ctx));
    let threads = ctx.process.threads();
    assert_eq!(threads.len(), 1);
    assert!(Arc::ptr_eq(&threads[0], &ctx.thread));
    assert_eq!(ctx.process.state.lock().exec_tid, 0);
    assert!(!ctx.process.attention());
    world.host.join();
    assert!(world.kernel.table.lock().thread(tid).is_none());
}

#[test]
fn the_launchers_program_is_process_2_and_its_end_is_waited_for() {
    let world = World::new();
    world.host.set_spawn(crate::testhost::SpawnMode::Threads);
    world
        .host
        .add_image(b"/bin/prog", Image::of(static_program()));
    let host = Arc::clone(&world.host);
    // The program's first call is `exit_group(0)`.
    world.host.on_next_spawn(move || {
        if let Some(s) = host.spaces().last() {
            s.script_exits([Ok(crate::platform::Exit::Syscall {
                nr: u64::from(nr::EXIT_GROUP),
            })]);
        }
    });
    let launched = ok(world.kernel.launch(launch::Launch {
        argv: vec![b"/bin/prog".to_vec()],
        cwd: b"/".to_vec(),
        ..launch::Launch::default()
    }));
    assert_eq!(launched.pid, 2);
    assert_eq!(launched.wait(), ExitStatus::Exited(0));
    world.host.join();
    // The sweep's timer belongs to the first thread now.
    assert!(world.kernel.exec.sweep.timer() >= 0);
}

/// A world whose host opens programs below a directory of the view: `/bin/sh` links to the set-ID
/// `/bin/prog`; `/jail` holds a program of its own; `/nx` and `/ns` bind `/bin` again, `noexec` and
/// `nosuid` in the view alone.
fn view_world() -> crate::testhost::fs::Caller {
    use crate::fs::types::{MNT_NOEXEC, MNT_NOSUID};
    let c = crate::testhost::fs::Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"bin", 0o755);
        fs.file(dev, b"bin/prog", &static_program(), 0o4755);
        fs.link(dev, b"bin/sh", b"prog");
        fs.dir(dev, b"jail", 0o755);
        fs.dir(dev, b"jail/bin", 0o755);
        fs.file(dev, b"jail/bin/prog", &static_program(), 0o755);
        fs.file(dev, b"jail/bin/data", b"not a program", 0o644);
        fs.dir(dev, b"nx", 0o755);
        fs.dir(dev, b"ns", 0o755);
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
        let bin = fs.mount(dev, b"bin", false, false);
        fs.bind(b"/nx", bin, MNT_NOEXEC);
        let bin = fs.mount(dev, b"bin", false, false);
        fs.bind(b"/ns", bin, MNT_NOSUID);
    });
    c.host().exec_by_view();
    c
}

fn exe(c: &crate::testhost::fs::Caller) -> Vec<u8> {
    c.ctx.process.state.lock().exec.exe.clone()
}

#[test]
fn a_program_opens_below_its_mount_through_the_view_and_its_links() {
    let mut c = view_world();
    let argv = vec![b"sh".to_vec()];
    ok(load(&mut c.ctx, b"/bin/sh", &argv, &[]));
    // The fast attempt meets the link, and the walk opens the program it names.
    let opened = c.host().opened_at();
    let names: Vec<&[u8]> = opened.iter().map(|(_, n, _)| n.as_slice()).collect();
    assert_eq!(names, [&b"bin/sh"[..], b"bin/prog"]);
    assert!(opened.iter().all(|&(_, _, r)| r == VIEW_SCOPE));
    assert!(c.host().opened().is_empty());
    assert_eq!(exe(&c), b"/bin/prog");
    // A relative path starts at the working directory.
    let mut c = view_world();
    assert_eq!(c.path_call(crate::sys::nr::CHDIR, b"/bin", &[]), Ok(0));
    ok(load(&mut c.ctx, b"prog", &argv, &[]));
    assert_eq!(exe(&c), b"/bin/prog");
}

#[test]
fn a_program_opens_under_the_callers_root() {
    let mut c = view_world();
    assert_eq!(c.path_call(crate::sys::nr::CHROOT, b"/jail", &[]), Ok(0));
    ok(load(&mut c.ctx, b"/bin/prog", &[b"p".to_vec()], &[]));
    assert_eq!(exe(&c), b"/jail/bin/prog");
    assert_eq!(
        load(&mut c.ctx, b"/bin/data", &[b"d".to_vec()], &[]),
        Err(Errno::EACCES)
    );
    assert_eq!(
        load(&mut c.ctx, b"/bin/prog/", &[b"p".to_vec()], &[]),
        Err(Errno::ENOTDIR)
    );
    assert_eq!(
        load(&mut c.ctx, b"/bin/none", &[b"p".to_vec()], &[]),
        Err(Errno::ENOENT)
    );
}

#[test]
fn the_resolved_view_mount_decides_noexec_and_nosuid() {
    let mut c = view_world();
    assert_eq!(
        load(&mut c.ctx, b"/nx/prog", &[b"p".to_vec()], &[]),
        Err(Errno::EACCES)
    );
    // A tree's node is no program.
    assert_eq!(
        load(&mut c.ctx, b"/proc/self/status", &[b"p".to_vec()], &[]),
        Err(Errno::EACCES)
    );
    c.become_user(1000, 1000);
    ok(load(&mut c.ctx, b"/ns/prog", &[b"p".to_vec()], &[]));
    assert_eq!(c.ctx.thread.creds.get().euid, 1000);
    ok(load(&mut c.ctx, b"/bin/prog", &[b"p".to_vec()], &[]));
    assert_eq!(c.ctx.thread.creds.get().euid, 0);
}

/// A view world with programs a user of 1000 may only execute: `/bin/xonly` (mode 0711, root's),
/// `/bin/nox` (0700, root's: no right of the user's), and a script `/bin/script` whose interpreter
/// is `/jail/bin/prog`.
fn rights_world() -> crate::testhost::fs::Caller {
    use crate::fs::types::MNT_NOEXEC;
    let c = crate::testhost::fs::Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"bin", 0o755);
        fs.file(dev, b"bin/prog", &static_program(), 0o4755);
        fs.file(dev, b"bin/xonly", &static_program(), 0o711);
        fs.file(dev, b"bin/nox", &static_program(), 0o700);
        fs.file(dev, b"bin/script", b"#!/jail/bin/prog -x\n", 0o755);
        fs.link(dev, b"bin/sh", b"prog");
        fs.dir(dev, b"jail", 0o755);
        fs.dir(dev, b"jail/bin", 0o755);
        fs.file(dev, b"jail/bin/prog", &static_program(), 0o755);
        fs.dir(dev, b"nx", 0o755);
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
        let bin = fs.mount(dev, b"bin", false, false);
        fs.bind(b"/nx", bin, MNT_NOEXEC);
    });
    c.host().exec_by_view();
    c
}

fn wears(c: &crate::testhost::fs::Caller) -> Vec<Option<u32>> {
    c.host()
        .log()
        .into_iter()
        .filter_map(|e| match e {
            crate::testhost::HostLog::Wear(id) => Some(id.map(|i| i.fsuid)),
            _ => None,
        })
        .collect()
}

#[test]
fn an_execute_only_program_is_opened_again_as_the_sentry() {
    let mut c = rights_world();
    c.become_user(1000, 1000);
    let before = wears(&c).len();
    ok(load(&mut c.ctx, b"/bin/xonly", &[b"x".to_vec()], &[]));
    // The read-only open was refused; the path descriptor was checked, then opened again in
    // the sentry's own identity, and the thread wears its own again.
    let checked = c.host().mm.checked.lock().unwrap().clone();
    let reopened = c.host().mm.reopened.lock().unwrap().clone();
    assert_eq!(checked.len(), 1);
    assert_eq!(reopened, checked);
    assert_eq!(wears(&c)[before..], [None, Some(1000)]);
    assert_eq!(exe(&c), b"/bin/xonly");
    // An image the user may not read makes the process undumpable.
    assert!(!c.ctx.process.state.lock().dumpable);
    // A readable program keeps it dumpable and is opened once.
    let mut c = rights_world();
    c.become_user(1000, 1000);
    ok(load(&mut c.ctx, b"/jail/bin/prog", &[b"p".to_vec()], &[]));
    assert!(c.host().mm.reopened.lock().unwrap().is_empty());
    assert!(c.ctx.process.state.lock().dumpable);
}

#[test]
fn an_execute_only_program_that_changed_or_has_no_right_answers_eacces() {
    let mut c = rights_world();
    c.become_user(1000, 1000);
    c.host()
        .mm
        .reopen_other
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        load(&mut c.ctx, b"/bin/xonly", &[b"x".to_vec()], &[]),
        Err(Errno::EACCES)
    );
    // The thread wears its own identity again.
    assert_eq!(wears(&c).last(), Some(&Some(1000)));
    // No execute right: the check through the path descriptor refuses, and nothing opens again.
    let mut c = rights_world();
    c.become_user(1000, 1000);
    assert_eq!(
        load(&mut c.ctx, b"/bin/nox", &[b"x".to_vec()], &[]),
        Err(Errno::EACCES)
    );
    assert_eq!(c.host().mm.checked.lock().unwrap().len(), 1);
    assert!(c.host().mm.reopened.lock().unwrap().is_empty());
    // A noexec mount refuses before any open as the sentry.
    let mut c = rights_world();
    c.become_user(1000, 1000);
    assert_eq!(
        load(&mut c.ctx, b"/nx/xonly", &[b"x".to_vec()], &[]),
        Err(Errno::EACCES)
    );
    assert!(c.host().mm.reopened.lock().unwrap().is_empty());
}

/// Runs `execveat(dirfd, path, [arg0], NULL, flags)` after a first image; answers the result and
/// the new stack.
fn execveat_of(
    c: &mut crate::testhost::fs::Caller,
    dirfd: i32,
    path: &[u8],
    flags: u32,
) -> SysResult<Started> {
    let p = c.str(path);
    let arg0 = c.str(b"arg0");
    let argv = c.bytes(&[arg0.to_le_bytes(), 0u64.to_le_bytes()].concat());
    c.call(
        nr::EXECVEAT,
        &[i64::from(dirfd) as u64, p, argv, 0, u64::from(flags)],
    )?;
    let id = c.ctx.space.id();
    let space = crate::testhost::mm::space(id)
        .or_else(|| c.host().spaces().into_iter().find(|s| s.id() == id))
        .unwrap_or_else(|| panic!("no new space"));
    Ok(started(&space, c.ctx.regs.rsp))
}

fn execfn(s: &Started, c: &crate::testhost::fs::Caller) -> Vec<u8> {
    let id = c.ctx.space.id();
    let space = crate::testhost::mm::space(id)
        .or_else(|| c.host().spaces().into_iter().find(|s| s.id() == id))
        .unwrap_or_else(|| panic!("no new space"));
    read_str(&space, aux(s, AT_EXECFN).unwrap_or(0))
}

fn first_image() -> crate::testhost::fs::Caller {
    let mut c = rights_world();
    ok(load(&mut c.ctx, b"/jail/bin/prog", &[b"p".to_vec()], &[]));
    c
}

#[test]
fn execveat_runs_a_path_below_a_directory_descriptor() {
    use crate::fs::types::{O_DIRECTORY, O_RDONLY};
    let mut c = first_image();
    let dir = ok(c.open(b"/bin", O_RDONLY | O_DIRECTORY, 0));
    let s = ok(execveat_of(&mut c, dir, b"prog", 0));
    assert_eq!(exe(&c), b"/bin/prog");
    assert_eq!(s.argv, [b"arg0".to_vec()]);
    assert_eq!(execfn(&s, &c), format!("/dev/fd/{dir}/prog").into_bytes());
    assert_eq!(c.ctx.process.state.lock().comm(), b"prog");
    // A path that is absolute ignores the descriptor and is named as given.
    let mut c = first_image();
    let dir = ok(c.open(b"/bin", O_RDONLY | O_DIRECTORY, 0));
    let s = ok(execveat_of(&mut c, dir, b"/jail/bin/prog", 0));
    assert_eq!(execfn(&s, &c), b"/jail/bin/prog");
    // A descriptor that is no directory: ENOTDIR; a free one: EBADF.
    let mut c = first_image();
    let file = ok(c.open(b"/bin/prog", O_RDONLY, 0));
    assert_eq!(
        execveat_of(&mut c, file, b"prog", 0).err(),
        Some(Errno::ENOTDIR)
    );
    assert_eq!(
        execveat_of(&mut c, 900, b"prog", 0).err(),
        Some(Errno::EBADF)
    );
    // No-follow of a last name that is a link: ELOOP.
    assert_eq!(
        execveat_of(&mut c, AT_FDCWD, b"/bin/sh", AT_SYMLINK_NOFOLLOW).err(),
        Some(Errno::ELOOP)
    );
    // Other flags: EINVAL.
    assert_eq!(
        execveat_of(&mut c, AT_FDCWD, b"/bin/prog", 0x4).err(),
        Some(Errno::EINVAL)
    );
}

#[test]
fn execveat_runs_a_descriptors_own_object() {
    use crate::fs::types::{O_DIRECTORY, O_PATH, O_RDONLY};
    // A readable descriptor serves the exec itself.
    let mut c = first_image();
    let fd = ok(c.open(b"/jail/bin/prog", O_RDONLY, 0));
    let s = ok(execveat_of(&mut c, fd, b"", AT_EMPTY_PATH));
    assert_eq!(exe(&c), b"/jail/bin/prog");
    assert_eq!(execfn(&s, &c), format!("/dev/fd/{fd}").into_bytes());
    // `comm` is the image's own file name.
    assert_eq!(c.ctx.process.state.lock().comm(), b"prog");
    assert!(c.host().mm.reopened.lock().unwrap().is_empty());
    assert_eq!(c.host().mm.checked.lock().unwrap().len(), 1);
    // An `O_PATH` descriptor is opened again as the sentry.
    let mut c = first_image();
    c.become_user(1000, 1000);
    let fd = ok(c.open(b"/bin/xonly", O_PATH, 0));
    ok(execveat_of(&mut c, fd, b"", AT_EMPTY_PATH));
    assert_eq!(exe(&c), b"/bin/xonly");
    assert_eq!(c.host().mm.reopened.lock().unwrap().len(), 1);
    assert!(!c.ctx.process.state.lock().dumpable);
    assert_eq!(wears(&c).last(), Some(&Some(1000)));
    // An empty path needs AT_EMPTY_PATH.
    let mut c = first_image();
    let fd = ok(c.open(b"/jail/bin/prog", O_RDONLY, 0));
    assert_eq!(execveat_of(&mut c, fd, b"", 0).err(), Some(Errno::ENOENT));
    // A directory, the working directory, and a file of a noexec mount: EACCES.
    let dir = ok(c.open(b"/bin", O_RDONLY | O_DIRECTORY, 0));
    assert_eq!(
        execveat_of(&mut c, dir, b"", AT_EMPTY_PATH).err(),
        Some(Errno::EACCES)
    );
    assert_eq!(
        execveat_of(&mut c, AT_FDCWD, b"", AT_EMPTY_PATH).err(),
        Some(Errno::EACCES)
    );
    let nx = ok(c.open(b"/nx/prog", O_RDONLY, 0));
    assert_eq!(
        execveat_of(&mut c, nx, b"", AT_EMPTY_PATH).err(),
        Some(Errno::EACCES)
    );
    // A descriptor of a set-ID program through a mount that allows it takes the identity.
    let mut c = first_image();
    c.become_user(1000, 1000);
    let fd = ok(c.open(b"/bin/prog", O_RDONLY, 0));
    ok(execveat_of(&mut c, fd, b"", AT_EMPTY_PATH));
    assert_eq!(c.ctx.thread.creds.get().euid, 0);
}

#[test]
fn a_script_through_a_close_on_exec_descriptor_answers_enoent() {
    use crate::fs::types::{O_CLOEXEC, O_DIRECTORY, O_RDONLY};
    let mut c = first_image();
    let fd = ok(c.open(b"/bin/script", O_RDONLY | O_CLOEXEC, 0));
    assert_eq!(
        execveat_of(&mut c, fd, b"", AT_EMPTY_PATH).err(),
        Some(Errno::ENOENT)
    );
    let dir = ok(c.open(b"/bin", O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0));
    assert_eq!(
        execveat_of(&mut c, dir, b"script", 0).err(),
        Some(Errno::ENOENT)
    );
    // A program through a close-on-exec descriptor runs.
    ok(execveat_of(&mut c, dir, b"prog", 0));
    // Without close-on-exec the interpreter takes the descriptor's name for the script.
    let mut c = first_image();
    let fd = ok(c.open(b"/bin/script", O_RDONLY, 0));
    let s = ok(execveat_of(&mut c, fd, b"", AT_EMPTY_PATH));
    assert_eq!(
        s.argv,
        [
            b"/jail/bin/prog".to_vec(),
            b"-x".to_vec(),
            format!("/dev/fd/{fd}").into_bytes(),
        ]
    );
    assert_eq!(exe(&c), b"/jail/bin/prog");
}

#[test]
fn an_exec_keeps_the_old_images_most_resident_memory() {
    let world = World::new();
    world
        .host
        .add_image(b"/bin/prog", Image::of(static_program()));
    let mut ctx = world.context();
    let first = world.space_of(&ctx);
    ok(load(&mut ctx, b"/bin/prog", &[b"prog".to_vec()], &[]));
    // The old image peaked at 50 resident pages.
    ctx.process.mm.map.get().lock().peak_resident = 50;
    first.poke(0x40_2100, b"/bin/prog\0");
    ctx.regs.set_args([0x40_2100, 0, 0, 0, 0, 0]);
    ok(execve(&mut ctx));
    assert_eq!(ctx.process.mm.map.get().lock().peak_resident, 0);
    assert_eq!(ctx.process.state.lock().ended_maxrss_kb, 200);
}
