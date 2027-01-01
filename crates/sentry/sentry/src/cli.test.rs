use std::ffi::OsString;

use super::*;

fn words(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

fn run(list: &[&str]) -> Options {
    match parse(&words(list)).unwrap() {
        Command::Run(o) => *o,
        other => panic!("{other:?}"),
    }
}

fn refused(list: &[&str]) {
    assert!(parse(&words(list)).is_err(), "{list:?} was taken");
}

#[test]
fn every_option_takes_its_value() {
    let o = run(&[
        "--aspace-fd",
        "5",
        "--control-fd",
        "6",
        "--bind-point-fd",
        "7",
        "--console-fd",
        "8",
        "--hostname",
        "h",
        "--domainname",
        "d",
        "--uid",
        "1000",
        "--gid",
        "-1",
        "--cwd",
        "/w",
        "--confine",
        "/run/x/root",
        "--userns-fd",
        "9",
        "--no-landlock-file-rules",
        "--netns-factory-fd",
        "10",
        "--log-fd",
        "2",
        "--watchdog",
        "180",
        "--watchdog-action",
        "abort",
        "--indirect-branch-barrier",
        "--no-guest-record-locks",
        "--close",
        "multicast,congestion_control",
        "--network-namespaces-max",
        "3",
    ]);
    assert_eq!(o.aspace_fd, Some(5));
    assert_eq!(o.control_fd, Some(6));
    assert_eq!(o.bind_point_fd, Some(7));
    assert_eq!(o.console_fd, Some(8));
    assert_eq!(o.hostname.as_deref(), Some(&b"h"[..]));
    assert_eq!(o.domainname.as_deref(), Some(&b"d"[..]));
    assert_eq!(o.uid, 1000);
    assert_eq!(o.gid, 4_294_967_295, "-1 is the ID 4,294,967,295");
    assert_eq!(o.cwd, b"/w");
    assert_eq!(o.confine.as_deref(), Some(&b"/run/x/root"[..]));
    assert_eq!(o.userns_fd, Some(9));
    assert!(o.no_landlock_file_rules);
    assert_eq!(o.netns_factory_fd, Some(10));
    assert_eq!(o.log_fd, Some(2));
    assert_eq!(o.watchdog, Some(180));
    assert_eq!(o.watchdog_action, WatchdogAction::Abort);
    assert!(o.indirect_branch_barrier);
    assert!(o.no_guest_record_locks);
    assert_eq!(
        o.features,
        Features {
            multicast: false,
            congestion_control: false,
            network_namespaces: 3,
            ..Features::default()
        }
    );
    assert_eq!(o.named_fds(), vec![2, 5, 6, 7, 8, 9, 10]);
}

#[test]
fn defaults_are_root_and_the_root_directory() {
    let o = run(&[]);
    assert_eq!((o.uid, o.gid, o.cwd.as_slice()), (0, 0, &b"/"[..]));
    assert!(o.exec.is_none() && o.binds.is_empty() && o.watchdog.is_none());
    // The record locks of the guest kernel are on unless a launcher turns them off, and the
    // option needs no --confine.
    assert!(!o.no_guest_record_locks);
    // Everything of the sockets is open, and a close needs no --confine either.
    assert_eq!(o.features, Features::default());
    run(&["--close", "urgent_data"]).check().unwrap();
    run(&["--no-guest-record-locks"]).check().unwrap();
}

#[test]
fn bind_flags_letters_and_dash() {
    let o = run(&[
        "--bind-flags",
        "rsdx",
        "--bind-fd",
        "3",
        "/",
        "--bind-flags",
        "-",
        "--bind",
        "/a:b",
        "/x:y",
        "--bind-fd",
        "4",
        "/z",
    ]);
    assert_eq!(
        o.binds[0].flags,
        Some(BindFlags {
            read_only: true,
            nosuid: true,
            nodev: true,
            noexec: true
        })
    );
    assert_eq!(o.binds[1].flags, Some(BindFlags::default()));
    assert_eq!(o.binds[1].source, BindSource::Path(b"/a:b".to_vec()));
    assert_eq!(
        o.binds[1].dest, b"/x:y",
        "a bind takes two words, so a colon stays"
    );
    assert_eq!(o.binds[2].flags, None);
    refused(&["--bind-flags", "", "--bind-fd", "3", "/"]);
    refused(&["--bind-flags", "rw", "--bind-fd", "3", "/"]);
    refused(&["--bind-flags", "r"]);
    refused(&["--bind-flags", "r", "--uid", "0", "--bind-fd", "3", "/"]);
    refused(&["--bind-fd", "3", "relative"]);
}

#[test]
fn a_file_bind_needs_its_flags_and_one_plain_name() {
    let o = run(&[
        "--bind-flags",
        "r",
        "--bind-file-fd",
        "3",
        "resolv.conf",
        "/etc/resolv.conf",
    ]);
    assert_eq!(
        o.binds[0].source,
        BindSource::File {
            fd: 3,
            name: b"resolv.conf".to_vec()
        }
    );
    assert!(o.binds[0].is_file());
    refused(&["--bind-file-fd", "3", "resolv.conf", "/etc/resolv.conf"]);
    for bad in ["", "a/b", ".", ".."] {
        refused(&["--bind-flags", "r", "--bind-file-fd", "3", bad, "/x"]);
    }
}

#[test]
fn tenant_user_text() {
    assert_eq!(
        TenantUser::parse(b"1000:1000"),
        Some(TenantUser {
            uid: 1000,
            gid: 1000,
            groups: vec![]
        })
    );
    assert_eq!(
        TenantUser::parse(b"1000:100:0,27").map(|t| t.groups),
        Some(vec![0, 27]),
        "a group 0 is a group"
    );
    for bad in [
        &b"0:0"[..],
        b"1000",
        b"1:2:3:4",
        b"a:1",
        b"1:4294967295",
        b"1:-1",
        b"1:2:3,",
        b"4294967296:1",
    ] {
        assert_eq!(
            TenantUser::parse(bad),
            None,
            "{:?}",
            String::from_utf8_lossy(bad)
        );
    }
}

#[test]
fn the_three_confinement_options_need_confine() {
    for list in [
        &["--userns-fd", "4"][..],
        &["--no-landlock-file-rules"],
        &["--tenant-user", "1000:1000"],
    ] {
        assert!(run(list).check().is_err(), "{list:?}");
        let mut with = list.to_vec();
        with.extend(["--confine", "/r"]);
        run(&with).check().unwrap();
    }
}

#[test]
fn uid_beside_another_tenant_user_is_refused() {
    let base = ["--confine", "/r", "--tenant-user", "1000:1000"];
    let mut other = base.to_vec();
    other.extend(["--uid", "1001"]);
    assert!(run(&other).check().is_err());
    let mut same = base.to_vec();
    same.extend(["--uid", "1000", "--gid", "0"]);
    run(&same).check().unwrap();
    let o = run(&same);
    assert_eq!(o.program_identity(), (1000, 1000, vec![]));
}

#[test]
fn numbers_are_signed_32_bit_decimals() {
    refused(&["--uid", "2147483648"]);
    refused(&["--uid", "0x10"]);
    refused(&["--uid", ""]);
    refused(&["--aspace-fd", "-1"]);
    refused(&["--watchdog", "0"]);
    refused(&["--watchdog", "-1"]);
    refused(&["--watchdog-action", "kill"]);
    refused(&["--uid"]);
    assert_eq!(run(&["--uid", "-2147483648"]).uid, 0x8000_0000);
}

#[test]
fn old_and_unknown_names_are_refused() {
    refused(&["--aspace", "3"]);
    refused(&["--control", "x"]);
    refused(&["--memory-watch"]);
    refused(&["-h"]);
}

#[test]
fn help_after_exec_belongs_to_the_program() {
    assert_eq!(parse(&words(&["--help"])).unwrap(), Command::Help);
    assert_eq!(
        parse(&words(&["--uid", "0", "--help", "--bogus"])).unwrap(),
        Command::Help
    );
    let o = run(&["--exec", "/bin/sh", "--help", "-c", "x"]);
    assert_eq!(
        o.exec,
        Some(vec![
            b"/bin/sh".to_vec(),
            b"--help".to_vec(),
            b"-c".to_vec(),
            b"x".to_vec()
        ])
    );
    refused(&["--exec"]);
}

#[test]
fn a_close_names_what_it_knows_and_the_namespaces_keep_to_the_helpers() {
    refused(&["--close"]);
    refused(&["--close", ""]);
    refused(&["--close", "multicast,raw"]);
    refused(&["--network-namespaces-max", "65"]);
    refused(&["--network-namespaces-max", "-1"]);
    refused(&["--network-namespaces-max", "few"]);
}

#[test]
fn dump_and_broker_branch() {
    assert_eq!(
        parse(&words(&["--dump", "42", "--dump-control", "/s"])).unwrap(),
        Command::Dump(DumpArgs {
            pid: 42,
            control: Some(b"/s".to_vec()),
            symbols: None
        })
    );
    refused(&["--dump-control", "/s"]);
    assert_eq!(
        parse(&words(&["--netns-broker", "3", "--userns-fd", "4"])).unwrap(),
        Command::Broker {
            channel: 3,
            userns: Some(4),
            network_namespaces: 64,
        }
    );
    assert_eq!(
        parse(&words(&[
            "--netns-broker",
            "3",
            "--network-namespaces-max",
            "0"
        ]))
        .unwrap(),
        Command::Broker {
            channel: 3,
            userns: None,
            network_namespaces: 0,
        }
    );
}
