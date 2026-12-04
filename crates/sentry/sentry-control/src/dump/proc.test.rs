use super::*;

#[test]
fn maps_lines() {
    let text = "\
55550000-55551000 r--p 00000000 fd:00 12        /tools/agentrun-sentry
55551000-55553000 r-xp 00001000 fd:00 12        /tools/agentrun-sentry (deleted)
7ffd0000-7ffd2000 rw-p 00000000 00:00 0         [stack]
7f0000000000-7f0000001000 ---p 00000000 00:00 0
not a line
";
    let maps = parse_maps(text);
    assert_eq!(maps.len(), 4);
    assert_eq!(
        maps[1],
        Mapping {
            start: 0x5555_1000,
            end: 0x5555_3000,
            exec: true,
            offset: 0x1000,
            path: "/tools/agentrun-sentry (deleted)".to_owned(),
        }
    );
    assert!(!maps[0].exec);
    assert_eq!(maps[2].path, "[stack]");
    assert_eq!(maps[3].path, "");
}

#[test]
fn a_parent_read_past_a_name_with_parentheses_and_spaces() {
    let text = "77 (a (b) c) S 42 77 77 0 -1 4194560 100 0 0 0 5 7 0 0 20 0 3 0 100 0 0";
    let s = parse_stat(text).unwrap();
    assert_eq!(s.comm, "a (b) c");
    assert_eq!(s.state, "S");
    assert_eq!(s.ppid, 42);
    assert_eq!(s.ticks, 12);
    assert!(parse_stat("77 (x) S 1").is_none());
    assert!(parse_stat("no name").is_none());
}

#[test]
fn a_thread_named_by_its_innermost_namespace_id() {
    let status = "Name:\tsentry\nNSpid:\t4242\t17\t3\nThreads:\t1\n";
    assert_eq!(innermost_nspid(status), Some(3));
    assert_eq!(innermost_nspid("NSpid:\t42\n"), Some(42));
    assert_eq!(innermost_nspid("Name:\tx\n"), None);
}

#[test]
fn host_calls() {
    assert_eq!(parse_syscall("running\n"), Some(HostCall::Running));
    assert_eq!(
        parse_syscall("202 0x55553810 0x80 0x2 0x0 0x0 0x0 0x7ffd1000 0x55551302\n"),
        Some(HostCall::In {
            nr: 202,
            args: vec![0x5555_3810, 0x80, 2, 0, 0, 0],
            sp: 0x7ffd_1000,
            pc: 0x5555_1302,
        })
    );
    assert_eq!(
        parse_syscall("-1 0x7ffd1000 0x55551302"),
        Some(HostCall::In {
            nr: -1,
            args: vec![],
            sp: 0x7ffd_1000,
            pc: 0x5555_1302,
        })
    );
    assert_eq!(parse_syscall("202 0x1"), None);
    assert_eq!(parse_syscall("x 0x1 0x2"), None);
    assert_eq!(parse_syscall("7 zz 0x1 0x2"), None);
}

#[test]
fn kernel_stack_lines_lose_their_prefix() {
    let text = "[<0>] futex_wait_queue+0x60/0x90\n[<0>] __x64_sys_futex+0x5e/0x1d0\nplain\n\n";
    assert_eq!(
        kernel_lines(text, 16),
        vec![
            "futex_wait_queue+0x60/0x90".to_owned(),
            "__x64_sys_futex+0x5e/0x1d0".to_owned(),
            "plain".to_owned(),
        ]
    );
    assert_eq!(kernel_lines(text, 1).len(), 1);
}

#[cfg(unix)]
#[test]
fn a_tree_shaped_like_proc_reads() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("42/task/43")).unwrap();
    std::fs::create_dir_all(root.join("42/task/45")).unwrap();
    std::fs::create_dir_all(root.join("self")).unwrap();
    std::fs::write(root.join("42/maps"), b"maps").unwrap();
    std::fs::write(root.join("42/mem"), b"0123456789").unwrap();
    std::fs::write(root.join("binary"), b"bin").unwrap();
    std::os::unix::fs::symlink(root.join("binary"), root.join("42/exe")).unwrap();
    let p = ProcFs::new(root);
    assert_eq!(p.read("42/maps").unwrap(), b"maps");
    assert_eq!(p.read("42/exe").unwrap(), b"bin");
    assert!(p.read_link("42/exe").unwrap().ends_with(b"binary"));
    let id = p.file_id("42/exe").unwrap();
    assert_eq!(id, p.file_id("binary").unwrap());
    let mut buf = [0u8; 4];
    assert_eq!(p.read_at("42/mem", 3, &mut buf).unwrap(), 4);
    assert_eq!(&buf, b"3456");
    assert_eq!(p.numbers("42/task").unwrap(), vec![43, 45]);
    assert_eq!(p.numbers("").unwrap(), vec![42]);
    assert!(p.read("41/maps").is_err());
}
