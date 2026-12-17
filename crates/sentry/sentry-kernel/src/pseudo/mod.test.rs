use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::*;
use crate::signals::{SIGCONT, SIGHUP};
use crate::testhost::World;

#[test]
fn an_inode_is_the_fnv_of_its_path_and_at_least_2() {
    assert_eq!(inode(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(inode(b"/proc/version"), inode(b"/proc/version"));
    assert_ne!(inode(b"/proc/version"), inode(b"/proc/cmdline"));
}

#[test]
fn a_spawn_with_a_terminal_takes_it_as_its_controlling_terminal() {
    let world = World::new();
    let made = world
        .made_with(&crate::spawn::SpawnRequest {
            argv: vec![b"/bin/sh".to_vec()],
            terminal: Some((24, 80)),
            new_session: true,
            ..crate::spawn::SpawnRequest::default()
        })
        .unwrap();
    let t = made.process.state.lock().pseudo.tty.clone().unwrap();
    assert_eq!(t.lock().winsize[..2], [24, 80]);
    assert_eq!(t.session(), made.process.id());
    assert_eq!(t.foreground(), made.process.id());
    assert!(!t.is_locked());
    // Its slave is descriptors 0, 1 and 2, read-write.
    let files = made.thread.fs.files.get();
    for n in 0..3 {
        let f = files.get(n).unwrap();
        assert_eq!(f.kind, crate::fs::FileKind::Terminal);
        assert!(f.readable() && f.writable());
        assert_eq!(
            f.path.as_deref(),
            Some(format!("/dev/pts/{}", t.index()).as_bytes())
        );
    }
}

#[test]
fn the_pump_moves_the_agents_pipes_through_the_terminal() {
    use crate::platform::HostFd;
    use crate::testhost::io::pipe_bytes;
    let world = World::new();
    world.host.set_spawn(crate::testhost::SpawnMode::Threads);
    let host = Arc::clone(world.kernel.host());
    let (in_r, in_w) = host.io_pipe(false).unwrap();
    let (out_r, out_w) = host.io_pipe(false).unwrap();
    let attached = |fd: i32| crate::fs::Attached {
        target: 0,
        fd: HostFd::new(fd, Arc::clone(&host)),
        status: 0,
        kind: crate::fs::AttachedKind::Pipe,
    };
    let made = world
        .made_with(&crate::spawn::SpawnRequest {
            argv: vec![b"/bin/sh".to_vec()],
            terminal: Some((24, 80)),
            new_session: true,
            attached: vec![attached(in_r), attached(out_w)],
            ..crate::spawn::SpawnRequest::default()
        })
        .unwrap();
    let t = made.process.state.lock().pseudo.tty.clone().unwrap();
    pty::start_pump(&world.kernel, &t).unwrap();
    // A line typed by the agent comes back as its echo.
    host.io_write(in_w, b"ls\n", None).unwrap();
    let mut shown = Vec::new();
    let start = std::time::Instant::now();
    while shown != b"ls\r\n" && start.elapsed() < std::time::Duration::from_secs(20) {
        let mut b = [0u8; 16];
        if let Ok(n) = host.io_read(out_r, &mut b, None) {
            shown.extend_from_slice(&b[..n]);
        }
        std::thread::yield_now();
    }
    assert_eq!(shown, b"ls\r\n");
    // The slave's end ends the pump, which closes the output pipe.
    drop(
        made.thread
            .fs
            .files
            .replace(Arc::new(crate::fs::FdTable::default())),
    );
    world.host.join();
    assert!(pipe_bytes(out_r).is_empty());
    assert!(t.lock().master_closed);
}

#[test]
fn a_hang_up_is_queued_and_sent_at_the_end_of_a_call() {
    let world = World::new();
    let ctx = world.context();
    let pgid = ctx.process.state.lock().pgid;
    world.kernel.pseudo.hangups.deliver(&world.kernel);
    let t = world
        .kernel
        .pseudo
        .devpts
        .allocate(world.kernel.host(), (0, 0))
        .unwrap();
    t.set_foreground(pgid);
    let side = pty::PtySide::open(
        Arc::clone(&t),
        tty::Side::Master,
        &world.kernel.pseudo.devpts,
    );
    let file = crate::io::file::sentry_file(
        crate::fs::FileKind::Terminal,
        crate::io::file::O_RDWR,
        side,
        None,
    );
    // The master's last close queues the hang-up.
    drop(file);
    assert!(!ctx.process.signals.pending.has(SIGHUP));
    let continues = ctx.process.signals.continue_seq.load(Ordering::SeqCst);
    deliver_hangups(&world.kernel);
    assert!(ctx.process.signals.pending.has(SIGHUP));
    // SIGCONT goes through the send: its job control runs, and its default action, which
    // ignores it, leaves nothing pending.
    assert_eq!(
        ctx.process.signals.continue_seq.load(Ordering::SeqCst),
        continues + 1
    );
    assert!(!ctx.process.signals.pending.has(SIGCONT));
}
