use super::*;

/// What `program` answers a call, as the kernel runs it.
fn verdict(program: &[Insn], architecture: u32, number: u32, arguments: [u32; 3]) -> u32 {
    let word = |offset: u32| match offset {
        NUMBER => number,
        ARCHITECTURE => architecture,
        offset => arguments[((offset - 16) / 8) as usize],
    };
    let (mut at, mut held) = (0usize, 0u32);
    loop {
        let insn = program[at];
        at += 1;
        let is_met = match insn.code {
            LOAD => {
                held = word(insn.k);
                continue;
            }
            RETURN => return insn.k,
            EQUAL => held == insn.k,
            AT_LEAST => held >= insn.k,
            code => panic!("no instruction {code:#x}"),
        };
        at += usize::from(if is_met { insn.jt } else { insn.jf });
    }
}

const REFUSED: u32 = ERRNO | 1;

#[test]
fn the_filter_refuses_what_it_names_and_lets_every_other_call_be() {
    for machine in [X86_64, AARCH64] {
        let program = program(&machine);
        let ask = |number, arguments| verdict(&program, machine.audit, number, arguments);
        let refused = [
            machine.mount,
            machine.umount2,
            machine.pivot_root,
            OPEN_TREE,
            MOVE_MOUNT,
            FSOPEN,
            FSCONFIG,
            FSMOUNT,
            FSPICK,
            MOUNT_SETATTR,
            OPEN_TREE_ATTR,
            IO_URING_SETUP,
            IO_URING_ENTER,
            IO_URING_REGISTER,
        ];
        for number in 0..600 {
            let expected = match number {
                CLONE3 => ERRNO | 38,
                number if refused.contains(&number) => REFUSED,
                _ => ALLOW,
            };
            assert_eq!(ask(number, [1, 0, 0]), expected, "{machine:?}: {number}");
        }

        // Sockets by their family, and netlink by its protocol.
        for (arguments, expected) in [
            ([1, 1, 0], ALLOW),
            ([2, 1, 6], ALLOW),
            ([10, 2, 17], ALLOW),
            ([AF_VSOCK, 1, 0], REFUSED),
            ([AF_NETLINK, 3, NETLINK_ROUTE], ALLOW),
            ([AF_NETLINK, 3, 9], REFUSED),
            ([AF_NETLINK, 3, 12], REFUSED),
        ] {
            assert_eq!(ask(machine.socket, arguments), expected, "{arguments:?}");
        }
        // The injection of input, and a terminal's ordinary requests.
        for (request, expected) in [
            (TIOCSTI, REFUSED),
            (TIOCLINUX, REFUSED),
            (0x5401, ALLOW),
            (0x5413, ALLOW),
        ] {
            assert_eq!(ask(machine.ioctl, [0, request, 0]), expected);
        }

        // Another architecture's call, which has the same numbers for others, and x32's.
        let other = if machine.has_x32 { AARCH64 } else { X86_64 };
        assert_eq!(verdict(&program, other.audit, 0, [0; 3]), KILL);
        assert_eq!(verdict(&program, 0x4000_0003, 0, [0; 3]), KILL);
        let x32 = ask(X32 | 1, [0; 3]);
        assert_eq!(x32, if machine.has_x32 { KILL } else { ALLOW });
        // A call that a tracer skipped.
        assert_eq!(ask(u32::MAX, [0; 3]), ALLOW);
    }
}

#[test]
fn the_filter_s_bytes_are_its_instructions() {
    let bytes = filter_bytes();
    assert_eq!(bytes.len(), size_of_val(filter()));
    assert_eq!(size_of::<Insn>(), 8);
    let first = Insn {
        code: u16::from_ne_bytes([bytes[0], bytes[1]]),
        jt: bytes[2],
        jf: bytes[3],
        k: u32::from_ne_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
    };
    assert_eq!(first, filter()[0]);
}

/// Linux: a thread of this test lives under the filter, which its kernel runs.
#[cfg(target_os = "linux")]
#[test]
#[allow(unsafe_code)]
fn a_thread_under_the_filter_is_refused_what_it_names() {
    let refusal = |answer: i64| match answer {
        -1 => std::io::Error::last_os_error().raw_os_error(),
        _ => None,
    };
    let answers = std::thread::spawn(move || {
        Confine::Hardened {
            filter: filter(),
            privileged: false,
        }
        .after_ids()
        .unwrap();
        // SAFETY: each call takes numbers and null pointers alone; the descriptors that two of them
        // make are closed with the process.
        unsafe {
            [
                refusal(libc::socket(libc::AF_VSOCK, libc::SOCK_STREAM, 0).into()),
                refusal(libc::socket(libc::AF_NETLINK, libc::SOCK_RAW, libc::NETLINK_AUDIT).into()),
                refusal(libc::syscall(libc::SYS_io_uring_setup, 1, 0)),
                refusal(libc::syscall(libc::SYS_fsopen, 0, 0)),
                refusal(libc::ioctl(-1, libc::TIOCSTI, 0).into()),
                refusal(libc::syscall(libc::SYS_clone3, 0, 0)),
                refusal(libc::ioctl(-1, libc::TIOCGWINSZ, 0).into()),
                refusal(libc::socket(libc::AF_NETLINK, libc::SOCK_RAW, libc::NETLINK_ROUTE).into()),
                refusal(libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0).into()),
            ]
        }
    })
    .join()
    .unwrap();
    assert_eq!(answers[..5], [Some(libc::EPERM); 5]);
    assert_eq!(answers[5], Some(libc::ENOSYS));
    // What the filter lets be fails or succeeds by itself.
    assert_eq!(answers[6], Some(libc::EBADF));
    assert_eq!(answers[7..], [None, None]);
}

/// Linux: the numbers are the C library's of this architecture.
#[cfg(target_os = "linux")]
#[test]
fn the_calls_have_the_numbers_of_the_library() {
    for (number, named) in [
        (HERE.socket, libc::SYS_socket),
        (HERE.ioctl, libc::SYS_ioctl),
        (HERE.mount, libc::SYS_mount),
        (HERE.umount2, libc::SYS_umount2),
        (HERE.pivot_root, libc::SYS_pivot_root),
        (IO_URING_SETUP, libc::SYS_io_uring_setup),
        (IO_URING_ENTER, libc::SYS_io_uring_enter),
        (IO_URING_REGISTER, libc::SYS_io_uring_register),
        (OPEN_TREE, libc::SYS_open_tree),
        (MOVE_MOUNT, libc::SYS_move_mount),
        (FSOPEN, libc::SYS_fsopen),
        (FSCONFIG, libc::SYS_fsconfig),
        (FSMOUNT, libc::SYS_fsmount),
        (FSPICK, libc::SYS_fspick),
        (CLONE3, libc::SYS_clone3),
        (MOUNT_SETATTR, libc::SYS_mount_setattr),
    ] {
        assert_eq!(i64::from(number), named);
    }
    assert_eq!(AF_VSOCK, libc::AF_VSOCK as u32);
    assert_eq!(AF_NETLINK, libc::AF_NETLINK as u32);
    assert_eq!(i64::from(TIOCSTI), i64::try_from(libc::TIOCSTI).unwrap());
}
