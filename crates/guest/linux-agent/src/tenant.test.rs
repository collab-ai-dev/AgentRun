use super::*;

fn boot(cmdline: &str) -> BootArguments {
    BootArguments::parse(&format!(
        "init=/agentrun/init agentrun_root=block:/dev/vdb agentrun_lower=/dev/vdc {cmdline}"
    ))
    .unwrap()
}

#[test]
fn a_guest_without_the_sentry_is_refused() {
    assert!(plan(&boot("")).is_err());
}

#[test]
fn without_a_range_the_tree_is_prepared_as_root_s() {
    let steps = plan(&boot("aspace=on agentrun_dev_shm=128")).unwrap();
    assert_eq!(steps[0], Step::NameTree);
    assert!(!steps.contains(&Step::IdmapCopies));
    assert!(
        steps.contains(&Step::MakeDirs(
            [
                "/run/agentrun-tenant/proc",
                "/run/agentrun-tenant/sys",
                "/run/agentrun-tenant/dev",
                "/run/agentrun-tenant/run",
                "/run/agentrun-tenant/tmp",
                "/run/agentrun-tenant/dev/shm",
            ]
            .map(String::from)
            .to_vec()
        ))
    );
    assert!(steps.contains(&Step::Chmod {
        path: "/run/agentrun-tenant/tmp".to_string(),
        mode: 0o1777,
    }));
    assert!(steps.contains(&Step::Tmpfs {
        target: "/run/agentrun-tenant/run".to_string(),
        data: "mode=0755,size=64m".to_string(),
    }));
    assert!(steps.contains(&Step::Tmpfs {
        target: "/run/agentrun-tenant/dev/shm".to_string(),
        data: "mode=1777,size=128m".to_string(),
    }));
    assert!(steps.contains(&Step::BindReadOnly {
        source: "/run/agentrun-tools".to_string(),
        target: "/run/agentrun-tenant/run/agentrun-tools".to_string(),
    }));
    assert_eq!(steps.last(), Some(&Step::EtcFixes));
}

#[test]
fn the_environment_file_s_directory_is_the_tenant_root_s_and_read_only_in_its_tree() {
    for (cmdline, owner) in [
        ("aspace=on", None),
        ("aspace=on agentrun_sentry_userns=on", Some(100_000)),
    ] {
        let steps = plan(&boot(cmdline)).unwrap();
        let at = |step: &Step| steps.iter().position(|s| s == step).unwrap();
        let made = at(&Step::MakePrivate {
            path: "/run/agentrun".to_string(),
            owner,
        });
        let bound = at(&Step::BindReadOnly {
            source: "/run/agentrun".to_string(),
            target: "/run/agentrun-tenant/run/agentrun".to_string(),
        });
        assert!(made < bound, "{cmdline}");
    }
    assert!(
        agentrun_guest_wire::boot::ENVIRONMENT_FILE
            .strip_prefix(ENVIRONMENT_DIR)
            .is_some_and(|name| name.starts_with('/'))
    );
}

#[test]
fn the_runs_tmpfs_is_mounted_before_what_lives_in_it() {
    let steps = plan(&boot("aspace=on")).unwrap();
    let run = steps
        .iter()
        .position(|s| matches!(s, Step::Tmpfs { target, .. } if target.ends_with("/run")))
        .unwrap();
    let tools = steps
        .iter()
        .position(|s| matches!(s, Step::BindReadOnly { target, .. } if target.ends_with("agentrun-tools")))
        .unwrap();
    assert!(run < tools);
}

#[test]
fn with_a_range_the_overlay_stands_on_mapped_copies_and_the_tmpfs_are_the_tenant_s() {
    let steps = plan(&boot(
        "aspace=on agentrun_sentry_userns=on agentrun_disk_atime=noatime agentrun_direct=/srv/data:/home",
    ))
    .unwrap();
    assert_eq!(steps[0], Step::IdmapCopies);
    let Step::Overlay { data, noatime } = &steps[1] else {
        panic!("no overlay: {steps:?}");
    };
    assert_eq!(
        data,
        "lowerdir=/run/agentrun-storage/idmap/lower,upperdir=/run/agentrun-storage/idmap/root/upper,\
         workdir=/run/agentrun-storage/idmap/root/work,index=on,redirect_dir=on,xino=auto,metacopy=on,volatile"
    );
    assert!(*noatime);
    assert_eq!(
        steps[2],
        Step::Direct {
            source: "/run/agentrun-storage/idmap/root/direct/srv/data".to_string(),
            target: "/run/agentrun-tenant/srv/data".to_string(),
        }
    );
    assert!(steps.contains(&Step::Tmpfs {
        target: "/run/agentrun-tenant/dev/shm".to_string(),
        data: "mode=1777,size=25%,uid=100000,gid=100000".to_string(),
    }));
}

#[test]
fn the_layers_map_the_range_and_the_guest_s_root() {
    assert_eq!(layer_map(), "0 100000 65536\n65536 0 1\n");
    // A sentry's namespace maps the tenant's range only.
    assert_eq!(tenant_map(), "0 100000 65536\n");
}

#[test]
fn a_symbolic_link_on_the_way_is_found() {
    let links = ["/run/agentrun-tenant/etc"];
    let is_link = |p: &str| links.contains(&p);
    assert!(passes_link(
        "/run/agentrun-tenant",
        "/run/agentrun-tenant/etc/machine-id",
        is_link
    ));
    assert!(!passes_link(
        "/run/agentrun-tenant",
        "/run/agentrun-tenant/run/agentrun-tools",
        is_link
    ));
    assert!(passes_link(
        "/run/agentrun-tenant",
        "/run/agentrun-tenant/../etc",
        |_| false
    ));
    assert!(passes_link("/run/agentrun-tenant", "/elsewhere", |_| false));
}
