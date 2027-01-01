#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn the_drives_sentry_is_only_for_an_agent_on_the_drive() {
    assert_eq!(
        sentry_binary(Path::new("/run/agentrun-tools/bin/agentrun-agent")),
        DRIVE_SENTRY
    );
    assert_eq!(
        sentry_binary(Path::new("/usr/bin/agentrun-agent")),
        IMAGE_SENTRY
    );
}

#[test]
fn the_one_user_is_written_as_the_sentry_reads_it() {
    let user = TenantUser::new(1000, 1000, &[27, 1000, 4, 27]);
    assert_eq!(user.groups, [4, 27, 1000]);
    assert_eq!(user.text(), "1000:1000:4,27,1000");
    assert_eq!(user.short(), "1000:1000");
    assert_eq!(TenantUser::new(5, 6, &[]).text(), "5:6");
    // Compared by the groups sorted without repeats.
    assert_eq!(
        TenantUser::new(1, 2, &[3, 2]),
        TenantUser::new(1, 2, &[2, 3, 3])
    );
}

#[test]
fn the_control_directory_is_the_pid_xor_the_nanoseconds() {
    assert_eq!(control_name(0b1100, 0b1010), "6");
}

#[test]
fn the_command_line_keeps_its_order() {
    let base = Launch {
        log: 3,
        aspace: 4,
        control: 5,
        confine: Path::new("/run/agentrun-sentry/9/root"),
        bind_point: 6,
        barrier: false,
        closed: ClosedSockets::default(),
        network_namespaces: None,
        userns: None,
        file_rules: true,
        tenant_user: None,
        root: 7,
    };
    assert_eq!(
        sentry_args(&base).join(" "),
        "--log-fd 3 --aspace-fd 4 --control-fd 5 --confine /run/agentrun-sentry/9/root \
         --bind-point-fd 6 --no-guest-record-locks --bind-fd 7 /"
    );
    let user = TenantUser::new(1000, 100, &[100]);
    let every = Launch {
        barrier: true,
        closed: ClosedSockets {
            multicast: true,
            urgent_data: true,
            ..ClosedSockets::default()
        },
        network_namespaces: Some(2),
        userns: Some(8),
        file_rules: false,
        tenant_user: Some(&user),
        ..base
    };
    let args = sentry_args(&every);
    assert!(!args.iter().any(|arg| arg == "--watchdog"));
    assert_eq!(
        args.join(" "),
        "--log-fd 3 --aspace-fd 4 --control-fd 5 --confine /run/agentrun-sentry/9/root \
         --bind-point-fd 6 --no-guest-record-locks --indirect-branch-barrier \
         --close multicast,urgent_data --network-namespaces-max 2 --userns-fd 8 \
         --no-landlock-file-rules \
         --tenant-user 1000:100:100 --bind-fd 7 /"
    );
}
