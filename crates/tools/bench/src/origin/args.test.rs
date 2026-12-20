use clap::{CommandFactory as _, Parser as _};

use super::*;

/// A run every refusal below starts from.
fn base() -> Vec<&'static str> {
    vec![
        "agentrun-bench-origin-restore",
        "--producer",
        "http://127.0.0.1:2666",
        "--producer-token-file",
        "/t/p",
        "--producer-control-token-file",
        "/t/pc",
        "--consumer",
        "http://127.0.0.1:3666",
        "--consumer-token-file",
        "/t/c",
        "--consumer-control-token-file",
        "/t/cc",
        "--consumer-instance",
        "0190a3b4-0000-7000-8000-000000000001",
        "--concurrency",
        "16",
    ]
}

fn refusal(extra: &[&str]) -> String {
    let mut argv = base();
    argv.extend_from_slice(extra);
    OriginArgs::try_parse_from(argv)
        .unwrap()
        .check()
        .expect_err("refused")
}

#[test]
fn the_reference_run_is_accepted_with_its_defaults() {
    let args = OriginArgs::try_parse_from(base()).unwrap();
    args.check().unwrap();
    assert_eq!(args.template, "acceptance");
    assert_eq!(args.vmm_backend, "firecracker");
    assert_eq!((args.vcpus, args.mem_mib), (2, 2048));
    assert_eq!(args.push_fence, 1);
    assert_eq!(args.producer_start, "boot");
    assert_eq!(args.source_profile, "unspecified");
    assert_eq!(args.consumer_remote_metrics, "http://127.0.0.1:2677");
    assert_eq!((args.warmup, args.samples), (1, 30));
    assert_eq!(
        args.checkpoint_count(),
        16,
        "every restore of a burst has a checkpoint of its own"
    );
    assert_eq!(
        args.memory_fill_mib(),
        1024,
        "half the guest, at most 1024 MiB"
    );
    assert_eq!(args.realizations(), ["served", "assembled"]);
    assert_eq!(args.wire_backend(), "firecracker");
    assert_eq!(args.placed_base, "flat");
    assert!(args.burst_usable());
}

#[test]
fn the_fill_defaults_to_half_a_small_guest() {
    let mut argv = base();
    argv.extend_from_slice(&["--mem-mib", "512"]);
    let args = OriginArgs::try_parse_from(argv).unwrap();
    args.check().unwrap();
    assert_eq!(args.memory_fill_mib(), 256);
    let mut argv = base();
    argv.extend_from_slice(&["--fill-memory-mib", "1024"]);
    OriginArgs::try_parse_from(argv).unwrap().check().unwrap();
}

#[test]
fn a_realization_and_a_backend_are_named_as_the_node_s_wire_names_them() {
    for (rootfs, wanted) in [
        ("served", &["served"][..]),
        ("assembled", &["assembled"][..]),
        ("any", &["served", "assembled"][..]),
    ] {
        let mut argv = base();
        argv.extend_from_slice(&["--rootfs", rootfs]);
        let args = OriginArgs::try_parse_from(argv).unwrap();
        args.check().unwrap();
        assert_eq!(args.realizations(), wanted, "{rootfs}");
    }
    let mut argv = base();
    argv.extend_from_slice(&["--vmm-backend", "cloud-hypervisor"]);
    let args = OriginArgs::try_parse_from(argv).unwrap();
    args.check().unwrap();
    assert_eq!(args.wire_backend(), "cloud-hv");
    assert_eq!(
        refusal(&["--rootfs", "overlay"]),
        "--rootfs is one of served, assembled, any"
    );
}

#[test]
fn the_placed_creates_and_the_verifications_name_what_they_need() {
    for (extra, refused) in [
        (
            &["--placed-creates", "8"][..],
            "--placed-creates are sent over the consumer's placement channel, which needs --consumer-placement and --consumer-node-id",
        ),
        (
            &["--placed-creates", "8", "--placed-base", "warm"][..],
            "--placed-base is one of flat, full, hot, head",
        ),
        (
            &[
                "--placed-creates",
                "8",
                "--consumer-placement",
                "127.0.0.1:3672",
                "--consumer-node-id",
                "node-b",
                "--aio-usable",
            ][..],
            "--aio-usable follows each placed guest until its business service answers its template's id, which needs --business-id and --consumer-token-file",
        ),
        (
            &["--verify-control-outage"][..],
            "--verify-control-outage kills the consumer's control process, which needs --control-kill and --control-start",
        ),
        (
            &[
                "--verify-control-outage",
                "--control-kill",
                "k",
                "--control-start",
                "s",
                "--producer-builds-unfilled",
            ][..],
            "--verify-recapture and --verify-control-outage compare each guest's fill with its producer's, which --producer-builds-unfilled does not write",
        ),
    ] {
        assert_eq!(refusal(extra), refused, "{extra:?}");
    }
    let mut argv = base();
    argv.extend_from_slice(&[
        "--placed-creates",
        "8",
        "--placed-base",
        "head",
        "--consumer-placement",
        "127.0.0.1:3672",
        "--consumer-node-id",
        "node-b",
        "--aio-usable",
        "--business-id",
        "0",
        "--verify-control-outage",
        "--control-kill",
        "k",
        "--control-start",
        "s",
        "--remote-pid-command",
        "cat /run/remote.pid",
    ]);
    OriginArgs::try_parse_from(argv).unwrap().check().unwrap();
}

#[test]
fn every_listed_flag_is_named() {
    let names: Vec<String> = OriginArgs::command()
        .get_arguments()
        .filter(|argument| argument.get_long().is_some())
        .map(|argument| argument.get_id().to_string())
        .filter(|name| name != "help" && name != "version")
        .collect();
    let listed = [
        "producer",
        "producer_instance",
        "producer_start",
        "producer_token_file",
        "producer_control_token_file",
        "consumer",
        "consumer_instance",
        "consumer_control_token_file",
        "consumer_remote_metrics",
        "consumer_token_file",
        "consumer_placement",
        "consumer_node_id",
        "placement_domain",
        "template",
        "vmm_backend",
        "vcpus",
        "vcpus_max",
        "mem_mib",
        "mem_max_mib",
        "mem_resize_mode",
        "fill_memory_mib",
        "fill_disk_mib",
        "remote_memory",
        "rootfs",
        "fill_wait_secs",
        "concurrency",
        "checkpoints",
        "make_concurrency",
        "warmup",
        "samples",
        "cell",
        "output",
        "predistribute",
        "origin_id",
        "predistribute_wait_secs",
        "push_fence",
        "flat_disk",
        "flat_memory",
        "late_settle_secs",
        "skip_burst_read_back",
        "connect_in_burst",
        "before_burst",
        "disk_reread",
        "probe_tail_secs",
        "placed_creates",
        "placed_base",
        "placed_template",
        "registered_template",
        "registered_tenant",
        "producer_probe_template",
        "producer_holds_whole",
        "producer_builds_unfilled",
        "template_start",
        "aio_usable",
        "consumer_ticket_seed_file",
        "consumer_ingress",
        "consumer_ticket_kid",
        "business_id",
        "gateway_port",
        "business_port",
        "usable_timeout_secs",
        "cycler",
        "cycler_instance",
        "cycler_control_token_file",
        "cycler_token_file",
        "cycler_memory",
        "cycles",
        "resize_after_restore",
        "warm_restore",
        "warm_burst",
        "warm_stock",
        "warm_outage",
        "host_memory",
        "remote_cpu_command",
        "remote_pid_command",
        "remote_kill",
        "remote_start",
        "control_kill",
        "control_start",
        "restart_fresh",
        "restarts",
        "verify_disk_outage",
        "outage_data_dir",
        "outage_cgroup",
        "verify_flat_outage",
        "verify_missing_outage",
        "verify_control_outage",
        "outage_creates",
        "local_template",
        "publish_beside_mib",
        "cold_captures",
        "capture_mode",
        "capture_data_dir",
        "capture_delta_root",
        "capture_cgroup",
        "verify_empty_base",
        "capture_consumer_data",
        "capture_consumer_deltas",
        "capture_consumer_cgroup",
        "fetch_config",
        "source_profile",
        "peer_endpoint",
        "verify_recapture",
    ];
    assert_eq!(names, listed);
}

#[test]
fn the_flags_interlock_as_their_refusals_say() {
    for (extra, refused) in [
        (
            &["--resize-after-restore"][..],
            "--resize-after-restore needs --mem-max-mib and --mem-resize-mode grow-and-shrink",
        ),
        (
            &["--checkpoints", "17"][..],
            "--checkpoints must be between one and the burst's width",
        ),
        (
            &["--checkpoints", "0"][..],
            "--checkpoints must be between one and the burst's width",
        ),
        (
            &["--flat-disk"][..],
            "--flat-disk asks a disk laid out from every layer --predistribute full holds",
        ),
        (
            &["--flat-memory", "--predistribute", "hot"][..],
            "--flat-memory asks memory decoded from every generation --predistribute full holds",
        ),
        (
            &["--verify-recapture"][..],
            "--verify-recapture runs after a flat burst with --concurrency above one",
        ),
        (
            &["--fill-memory-mib", "1025"][..],
            "--fill-memory-mib must leave the guest at least half its memory",
        ),
        (
            &["--fill-memory-mib", "0"][..],
            "--fill-memory-mib must write something for a restore to read",
        ),
        (
            &["--restart-fresh"][..],
            "--restart-fresh probes fresh guests across a restart, which needs --remote-kill",
        ),
        (
            &["--cycler", "http://127.0.0.1:4666"][..],
            "--cycler needs its incarnation and its control and tenant tokens",
        ),
        (
            &["--placed-template", "base"][..],
            "--placed-template, --registered-template, --template-start and --aio-usable follow the creates of --placed-creates",
        ),
        (
            &["--producer-probe-template", "probe"][..],
            "--producer-probe-template builds the startup snapshots of --registered-template",
        ),
    ] {
        assert_eq!(refusal(extra), refused, "{extra:?}");
    }
    assert!(refusal(&["--cycles", "3"]).starts_with("--cycles above one needs --cycler: "));
    assert!(refusal(&["--publish-beside-mib", "64"]).starts_with(
        "--publish-beside-mib makes its archive on the consumer, which needs --local-template and"
    ));
    assert!(refusal(&["--outage-creates", "4", "--local-template", "t"]).starts_with(
        "--outage-creates stops the consumer's remote process, which needs --remote-kill, and starts local guests"
    ));
    assert!(
        refusal(&[
            "--skip-burst-read-back",
            "--remote-kill",
            "k",
            "--remote-start",
            "s"
        ])
        .starts_with("--skip-burst-read-back ends a burst at its restores' answers")
    );
    assert!(
        refusal(&["--warm-restore"])
            .starts_with("--warm-restore restores one archive after its fill")
    );
    assert!(
        refusal(&["--verify-disk-outage"])
            .starts_with("--verify-disk-outage needs a restored burst")
    );
}

#[test]
fn a_warm_burst_names_the_consumer_and_a_stock_for_every_take() {
    let pushed = ["--predistribute", "head", "--consumer-node-id", "node-b"];
    let with = |extra: &[&'static str]| {
        let mut argv: Vec<&'static str> = pushed.to_vec();
        argv.extend_from_slice(extra);
        argv
    };
    for (extra, refused) in [
        (
            vec!["--warm-stock", "16"],
            "--warm-stock sizes the stock of --warm-burst",
        ),
        (
            with(&["--warm-burst", "--warm-stock", "15"]),
            "--warm-stock must be at least the burst's width: each take has stock of its own",
        ),
        (
            vec![
                "--warm-burst",
                "--consumer-node-id",
                "node-b",
                "--predistribute",
                "none",
            ],
            "--warm-burst builds its stock of the pushed checkpoints, which needs --predistribute",
        ),
        (
            vec!["--warm-burst", "--predistribute", "head"],
            "--warm-burst builds and takes its stock at the consumer's incarnation, which needs --consumer-node-id",
        ),
        (
            with(&["--warm-outage"]),
            "--warm-outage kills the consumer's remote process under the stock, which needs --remote-kill",
        ),
    ] {
        assert_eq!(refusal(&extra), refused, "{extra:?}");
    }
    assert!(
        refusal(&with(&[
            "--warm-outage",
            "--remote-kill",
            "k",
            "--remote-start",
            "s",
            "--restarts",
            "2",
        ]))
        .starts_with("--warm-outage restarts the remote process once between each stock's build")
    );
    assert!(
        refusal(&with(&["--warm-burst", "--warm-restore"]))
            .starts_with("--warm-restore restores one archive after its fill")
    );

    let parse = |extra: &[&'static str]| {
        let mut argv = base();
        argv.extend_from_slice(&with(extra));
        let args = OriginArgs::try_parse_from(argv).unwrap();
        args.check().unwrap();
        args
    };
    let burst = parse(&["--warm-burst"]);
    assert!(burst.warm());
    assert_eq!(
        burst.warm_stock_count(),
        16,
        "one stocked guest for each take"
    );
    assert_eq!(
        parse(&["--warm-burst", "--warm-stock", "64"]).warm_stock_count(),
        64
    );
    let outage = parse(&["--warm-outage", "--remote-kill", "k", "--remote-start", "s"]);
    assert!(outage.warm(), "an outage of the stock is a warm burst");
}

#[test]
fn a_mode_this_build_cannot_run_is_refused_as_not_yet_ported() {
    assert!(refusal(&["--cold-captures", "2"]).starts_with(
        "not yet ported: --cold-captures: it reads each capture's VMM, root writer and memory"
    ));
    assert!(refusal(&["--verify-empty-base"]).starts_with("not yet ported: --verify-empty-base"));
    for (extra, flag) in [
        (&["--verify-flat-outage"][..], "--verify-flat-outage"),
        (&["--verify-missing-outage"][..], "--verify-missing-outage"),
        (
            &[
                "--verify-disk-outage",
                "--predistribute",
                "full",
                "--flat-memory",
            ][..],
            "--verify-disk-outage",
        ),
        (
            &[
                "--placed-creates",
                "8",
                "--consumer-placement",
                "127.0.0.1:3672",
                "--consumer-node-id",
                "node-b",
                "--registered-template",
                "biz",
            ][..],
            "--registered-template",
        ),
    ] {
        let refused = refusal(extra);
        assert!(
            refused.starts_with(&format!("not yet ported: {flag}: it reads"))
                || refused.starts_with(&format!("not yet ported: {flag}: its placed creates")),
            "{extra:?}: {refused}"
        );
    }
}

#[test]
fn a_read_back_needs_the_consumer_s_tenant_token() {
    let argv: Vec<&str> = base()
        .into_iter()
        .filter(|arg| *arg != "--consumer-token-file" && *arg != "/t/c")
        .collect();
    let args = OriginArgs::try_parse_from(argv.clone()).unwrap();
    assert!(args.check().unwrap_err().contains("--consumer-token-file"));
    let mut skipped = argv;
    skipped.push("--skip-burst-read-back");
    OriginArgs::try_parse_from(skipped)
        .unwrap()
        .check()
        .unwrap();
}
