use super::*;

fn overlay() -> BootArguments {
    BootArguments {
        root: "block:/dev/vdb".to_string(),
        disk_atime: DiskAtime::Noatime,
        lower: "/dev/vdc".to_string(),
        lower_devices: vec!["/dev/vdd".to_string(), "/dev/vde".to_string()],
        direct: vec!["/srv/data".to_string(), "/opt/x-1".to_string()],
        ..BootArguments::default()
    }
}

#[test]
fn renders_in_the_node_s_order_and_reads_back() {
    let mut args = overlay();
    args.dev_shm_mib = Some(512);
    args.sentry = Some(SentryArguments {
        user_namespace: true,
        landlock_file_rules: true,
        tenant_root: false,
        init_on_alloc: true,
        closed: ClosedSockets {
            multicast: true,
            socket_timestamps: true,
            ..ClosedSockets::default()
        },
        network_namespaces: Some(0),
        ..SentryArguments::default()
    });
    args.android = true;
    args.reclaim_min_age_ms = Some(30_000);
    let rendered = args.render().unwrap();
    assert_eq!(
        rendered,
        [
            "init=/agentrun/init",
            "agentrun_root=block:/dev/vdb",
            "agentrun_disk_atime=noatime",
            "agentrun_dev_shm=512",
            "aspace=on",
            "ia32_emulation=off",
            "oops=panic",
            "transparent_hugepage=never",
            "transparent_hugepage_shmem=never",
            "transparent_hugepage_tmpfs=never",
            "mitigations=off",
            "agentrun_sentry_userns=on",
            "agentrun_sentry_tenant_root=off",
            "init_on_alloc=1",
            "agentrun_sentry_closed=multicast,socket_timestamps",
            "agentrun_sentry_network_namespaces=0",
            "agentrun_lower=/dev/vdc",
            "agentrun_lower_devices=/dev/vdd,/dev/vde",
            "agentrun_direct=/srv/data:/opt/x-1",
            "agentrun_android=1",
            "agentrun_reclaim_min_age_ms=30000",
        ]
    );
    let line = format!("console=off panic=1 {}", rendered.join(" "));
    assert_eq!(BootArguments::parse(&line).unwrap(), args);
}

#[test]
fn what_a_sentry_closes_is_told_by_names_it_knows() {
    let every = ClosedSockets {
        multicast: true,
        urgent_data: true,
        congestion_control: true,
        socket_timestamps: true,
    };
    let list = every.list().unwrap();
    assert_eq!(
        list,
        "multicast,urgent_data,congestion_control,socket_timestamps"
    );
    assert_eq!(ClosedSockets::of(&list), Some(every));
    assert_eq!(ClosedSockets::default().list(), None);
    for wrong in [
        "agentrun_sentry_closed=",
        "agentrun_sentry_closed=multicast,raw",
        "agentrun_sentry_network_namespaces=65",
        "agentrun_sentry_network_namespaces=all",
    ] {
        let line = format!("agentrun_root=overlay agentrun_lower=/dev/vda aspace=on {wrong}");
        let refused = BootArguments::parse(&line).unwrap_err().to_string();
        assert!(refused.contains(wrong), "{refused}");
    }
}

#[test]
fn the_network_of_a_fresh_boot_reads_back() {
    let mut args = overlay();
    args.network = Some(NetworkArguments {
        mtu: 1500,
        gateway_mac: [0x02, 0, 0, 0, 0, 0x01],
        ipv4: Some(NetworkAddress {
            address: "10.0.0.2".parse().unwrap(),
            prefix: 30,
            gateway: "10.0.0.1".parse().unwrap(),
        }),
        ipv6: Some(NetworkAddress {
            address: "fd00::2".parse().unwrap(),
            prefix: 126,
            gateway: "fd00::1".parse().unwrap(),
        }),
        dns: Some("fd00::1".parse().unwrap()),
    });
    let rendered = args.render().unwrap();
    assert!(rendered.contains(&"agentrun_net_v1_gateway_mac=02:00:00:00:00:01".to_string()));
    assert!(rendered.contains(&"agentrun_net_v1_ipv6=fd00::2/126,fd00::1".to_string()));
    assert_eq!(BootArguments::parse(&rendered.join(" ")).unwrap(), args);
}

#[test]
fn absent_access_times_are_relatime_and_the_last_occurrence_wins() {
    let args = BootArguments::parse(
        "agentrun_root=r agentrun_lower=/dev/vdb agentrun_lower=/dev/vdc agentrun_dev_shm=64",
    )
    .unwrap();
    assert_eq!(args.disk_atime, DiskAtime::Relatime);
    assert_eq!(args.lower, "/dev/vdc");
    assert_eq!(args.dev_shm_mib, Some(64));
    assert!(args.sentry.is_none() && args.network.is_none());
}

#[test]
fn what_the_init_refuses_is_refused() {
    let base = "agentrun_root=r agentrun_lower=/dev/vdb";
    for bad in [
        "agentrun_lower=/dev/vdb",
        "agentrun_root=r",
        "agentrun_root=r agentrun_lower=/dev/vdb agentrun_lower_dax=2",
        "agentrun_root=r agentrun_lower=/dev/vdb agentrun_disk_atime=strictatime",
        "agentrun_root=r agentrun_lower=/dev/vdb agentrun_dev_shm=0",
        "agentrun_root=r agentrun_lower=/dev/vdb agentrun_dev_shm=064",
        "agentrun_root=r agentrun_lower=/dev/vdb agentrun_dev_shm=1m",
        "agentrun_root=r agentrun_lower=/dev/vdb agentrun_lower_devices=a,b,c,d,e",
        "agentrun_root=r agentrun_lower=/dev/vdb agentrun_direct=relative",
        "agentrun_root=r agentrun_lower=/dev/vdb agentrun_direct=/a/../b",
        "agentrun_root=r agentrun_lower=/dev/vdb agentrun_sentry_userns=on",
    ] {
        assert!(BootArguments::parse(bad).is_err(), "{bad}");
    }
    let net = |extra: &str| BootArguments::parse(&format!("{base} {extra}"));
    let good = "agentrun_net_v1_mtu=1500 agentrun_net_v1_gateway_mac=02:00:00:00:00:01 \
                agentrun_net_v1_ipv4=10.0.0.2/30,10.0.0.1";
    assert!(net(good).is_ok());
    for bad in [
        format!("{good} agentrun_net_v1_mtu=1400"),
        format!("{good} agentrun_net_v1_dns=fd00::1"),
        "agentrun_net_v1_mtu=1200 agentrun_net_v1_gateway_mac=02:00:00:00:00:01 \
         agentrun_net_v1_ipv6=fd00::2/126,fd00::1"
            .to_string(),
        format!("{good} agentrun_net_v1_dns="),
        format!("{good} agentrun_net_v1_extra=1"),
        "agentrun_net_v1_mtu=575 agentrun_net_v1_gateway_mac=02:00:00:00:00:01 \
         agentrun_net_v1_ipv4=10.0.0.2/30,10.0.0.1"
            .to_string(),
        "agentrun_net_v1_mtu=1500 agentrun_net_v1_gateway_mac=2:0:0:0:0:1 \
         agentrun_net_v1_ipv4=10.0.0.2/30,10.0.0.1"
            .to_string(),
        "agentrun_net_v1_mtu=1500 agentrun_net_v1_gateway_mac=02:00:00:00:00:01 \
         agentrun_net_v1_ipv4=10.0.0.2/33,10.0.0.1"
            .to_string(),
        "agentrun_net_v1_mtu=1500 agentrun_net_v1_gateway_mac=02:00:00:00:00:01 \
         agentrun_net_v1_ipv4=fd00::2/30,10.0.0.1"
            .to_string(),
        "agentrun_net_v1_mtu=1500 agentrun_net_v1_gateway_mac=02:00:00:00:00:01".to_string(),
    ] {
        assert!(net(&bad).is_err(), "{bad}");
    }
}

#[test]
fn a_render_refuses_what_a_boot_would() {
    let mut args = overlay();
    args.lower_devices = vec!["a".into(), "b".into(), "c".into(), "d".into(), "e".into()];
    assert!(args.render().is_err());
    let mut args = overlay();
    args.root = "has space".into();
    assert!(args.render().is_err());
    let mut args = overlay();
    args.direct = vec!["/a//b".into()];
    assert!(args.render().is_err());
}

#[test]
fn a_base_command_line_keeps_what_the_node_does_not_render() {
    let base = "console=off panic=1 mitigations=auto nosmt quiet";
    assert_eq!(
        base_command_line(base, false).unwrap(),
        [
            "console=off",
            "panic=1",
            "mitigations=auto",
            "nosmt",
            "quiet"
        ]
    );
    assert_eq!(
        base_command_line(base, true).unwrap(),
        ["console=off", "panic=1", "quiet"]
    );
    for bad in [
        "init=/sbin/init",
        "maxcpus=2",
        "nr_cpus=2",
        "possible_cpus=4",
        "memhp_default_state=online",
        "memory_hotplug.memmap_on_memory=1",
        "pci=off",
        "aspace=on",
        "agentrun_root=x",
        "agentrun_net_v1_mtu=1500",
    ] {
        assert!(base_command_line(bad, false).is_err(), "{bad}");
    }
    assert!(base_command_line("agentrun_sentry_userns=on", false).is_ok());
    assert!(sentry_owns("nospectre_v2"));
    assert!(sentry_owns("nosmt=force"));
    assert!(!sentry_owns("nosmtx"));
}

#[test]
fn a_root_that_keeps_its_syncs_is_one_word_and_one_set_of_overlay_options() {
    let mut arguments = BootArguments {
        root: "block:/dev/vda".to_owned(),
        lower: "/dev/vdc".to_owned(),
        ..BootArguments::default()
    };
    assert!(
        !arguments
            .render()
            .unwrap()
            .contains(&"agentrun_root_syncs=1".to_owned())
    );
    arguments.root_syncs = true;
    let rendered = arguments.render().unwrap();
    assert!(
        rendered.contains(&"agentrun_root_syncs=1".to_owned()),
        "{rendered:?}"
    );
    // What the node renders, the init and the agent read.
    let read = BootArguments::parse(&rendered.join(" ")).unwrap();
    assert_eq!(read, arguments);
    // Any other value is no setting: a guest that guessed would sync nothing.
    for word in [
        "agentrun_root_syncs=0",
        "agentrun_root_syncs",
        "agentrun_root_syncs=yes",
    ] {
        let line = format!(
            "agentrun_root={} agentrun_lower=/dev/vdc {word}",
            arguments.root
        );
        assert!(BootArguments::parse(&line).is_err(), "{word}");
    }
    // The overlay's options: the only difference is `volatile`.
    assert_eq!(
        overlay_tail(false),
        format!("{},volatile", overlay_tail(true))
    );
    // A base command line cannot set it: the node renders it.
    assert!(base_command_line("agentrun_root_syncs=1", false).is_err());
}
