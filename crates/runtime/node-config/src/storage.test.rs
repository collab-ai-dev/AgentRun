use super::*;

fn keys(f: impl FnOnce(&mut Check)) -> Vec<String> {
    let mut check = Check::default();
    f(&mut check);
    check.keys()
}

fn full_migration() -> MigrationSettings {
    MigrationSettings {
        deadline_secs: Some(600),
        stop_timeout_secs: Some(120),
        restore_lease_secs: Some(120),
        retry_attempts: Some(3),
        retry_window_secs: Some(600),
        rounds: Some(8),
        round_residual_mib: Some(32),
        round_residual_ms: Some(200),
        rounds_secs: Some(30),
        hold_margin_secs: Some(180),
    }
}

#[test]
fn migration_has_no_defaults_and_is_named_whole_or_not_at_all() {
    let none = MigrationSettings::default();
    assert_eq!(none.enabled(), None);
    assert!(keys(|c| none.check(c)).is_empty());
    let full = full_migration();
    let enabled = full.enabled().unwrap();
    assert_eq!(enabled.deadline_secs, 600);
    assert_eq!(enabled.rounds, 8);
    assert!(keys(|c| full.check(c)).is_empty());
    let partial = MigrationSettings {
        hold_margin_secs: None,
        ..full
    };
    assert_eq!(partial.enabled(), None);
    assert_eq!(keys(|c| partial.check(c)), ["migration"]);
}

#[test]
fn migration_rules_hold_at_their_edges() {
    let rounds = |n| MigrationSettings {
        rounds: Some(n),
        ..full_migration()
    };
    assert!(keys(|c| rounds(0).check(c)).is_empty());
    assert!(keys(|c| rounds(32).check(c)).is_empty());
    assert_eq!(keys(|c| rounds(33).check(c)), ["migration.rounds"]);
    // rounds_secs + stop_timeout_secs < deadline_secs.
    let tight = MigrationSettings {
        rounds_secs: Some(479),
        ..full_migration()
    };
    assert!(keys(|c| tight.check(c)).is_empty());
    let over = MigrationSettings {
        rounds_secs: Some(480),
        ..full_migration()
    };
    assert_eq!(keys(|c| over.check(c)), ["migration"]);
    // hold_margin_secs >= restore_lease_secs.
    let margin = MigrationSettings {
        hold_margin_secs: Some(119),
        ..full_migration()
    };
    assert_eq!(keys(|c| margin.check(c)), ["migration.hold_margin_secs"]);
    let attempts = MigrationSettings {
        retry_attempts: Some(0),
        ..full_migration()
    };
    assert_eq!(keys(|c| attempts.check(c)), ["migration.retry_attempts"]);
}

#[test]
fn replica_settings_are_named_whole_or_not_at_all() {
    assert!(keys(|c| ReplicaSettings::default().check(c)).is_empty());
    let full = ReplicaSettings {
        rounds_at_once: Some(2),
        busy_cpu_permille: Some(10),
        start_deferral_secs: Some(30),
    };
    assert!(keys(|c| full.check(c)).is_empty());
    let partial = ReplicaSettings {
        start_deferral_secs: None,
        ..full
    };
    assert_eq!(keys(|c| partial.check(c)), ["replica"]);
    let bad = ReplicaSettings {
        rounds_at_once: Some(0),
        busy_cpu_permille: Some(1_001),
        ..full
    };
    assert_eq!(
        keys(|c| bad.check(c)),
        ["replica.rounds_at_once", "replica.busy_cpu_permille"]
    );
}

#[test]
fn an_s3_origin_parses_with_its_credentials_and_defaults() {
    let storage: ArtifactStorageSettings = toml::from_str(
        r#"
        root = "/srv/agentrun/artifacts"
        [origin]
        kind = "s3"
        id = "primary"
        endpoint = "https://s3.example.net"
        region = "eu-1"
        bucket = "agentrun"
        prefix = "cell-a/"
        addressing = "virtual_host"
        credentials = { kind = "file", path = "/etc/agentrun/s3.json" }
        conditional_create = { header = "if-none-match", value = "*", on_multipart = true }
        "#,
    )
    .unwrap();
    let Some(Origin::S3(s3)) = &storage.origin else {
        panic!("an s3 origin");
    };
    assert_eq!(s3.addressing, Addressing::VirtualHost);
    assert_eq!(s3.part_bytes(), 16 << 20);
    assert_eq!(s3.max_concurrent_parts(), 4);
    assert_eq!(s3.request_timeout_secs(), 60);
    assert!(keys(|c| storage.check(c)).is_empty());

    let set = S3Origin {
        part_bytes: 8 << 20,
        max_concurrent_parts: 2,
        request_timeout_secs: 5,
        ..s3.clone()
    };
    assert_eq!(set.part_bytes(), 8 << 20);
    assert_eq!(set.max_concurrent_parts(), 2);
    assert_eq!(set.request_timeout_secs(), 5);

    let conditional = |header: &str| {
        let conditional = ConditionalCreate {
            header: header.to_owned(),
            ..s3.conditional_create.clone().unwrap()
        };
        let storage = ArtifactStorageSettings {
            root: None,
            origin: Some(Origin::S3(S3Origin {
                conditional_create: Some(conditional),
                ..s3.clone()
            })),
        };
        keys(|c| storage.check(c))
    };
    assert!(conditional("X-OSS-Forbid-Overwrite").is_empty());
    for unknown in ["", "if-non-match"] {
        assert_eq!(
            conditional(unknown),
            ["artifact_storage.origin.conditional_create.header"]
        );
    }

    let small = ArtifactStorageSettings {
        root: None,
        origin: Some(Origin::S3(S3Origin {
            part_bytes: S3_PART_MIN_BYTES - 1,
            prefix: "no-slash".into(),
            endpoint: "s3.example.net".into(),
            credentials: Credentials::Process {
                command: Vec::new(),
            },
            ..s3.clone()
        })),
    };
    assert_eq!(
        keys(|c| small.check(c)),
        [
            "artifact_storage.origin.endpoint",
            "artifact_storage.origin.prefix",
            "artifact_storage.origin.part_bytes",
            "artifact_storage.origin.credentials.command"
        ]
    );
}

#[test]
fn origin_kinds_and_their_unknown_fields() {
    let fs: ArtifactStorageSettings = toml::from_str(
        r#"
        [origin]
        kind = "filesystem"
        id = "drill"
        root = "/srv/origin"
        "#,
    )
    .unwrap();
    assert!(matches!(fs.origin, Some(Origin::Filesystem { .. })));
    assert!(keys(|c| fs.check(c)).is_empty());
    for text in [
        "[origin]\nkind = \"filesystem\"\nid = \"x\"\nroot = \"/o\"\nextra = 1",
        "[origin]\nkind = \"gcs\"\nid = \"x\"",
        "[origin]\nkind = \"s3\"\nid = \"x\"\nendpoint = \"https://e\"\nregion = \"r\"\n\
         bucket = \"b\"\ncredentials = { kind = \"environment\", token = \"t\" }",
        "[origin]\nkind = \"s3\"\nid = \"x\"\nendpoint = \"https://e\"\nregion = \"r\"\n\
         bucket = \"b\"\ncredentials = { kind = \"environment\" }\nsurprise = true",
    ] {
        assert!(
            toml::from_str::<ArtifactStorageSettings>(text).is_err(),
            "{text}"
        );
    }
    let environment: ArtifactStorageSettings = toml::from_str(
        "[origin]\nkind = \"s3\"\nid = \"x\"\nendpoint = \"https://e\"\nregion = \"r\"\n\
         bucket = \"b\"\ncredentials = { kind = \"environment\" }",
    )
    .unwrap();
    let Some(Origin::S3(s3)) = environment.origin else {
        panic!("an s3 origin");
    };
    assert_eq!(s3.credentials, Credentials::Environment {});
    let stat: ArtifactStorageSettings = toml::from_str(
        "[origin]\nkind = \"s3\"\nid = \"x\"\nendpoint = \"http://127.0.0.1:9000\"\nregion = \"r\"\n\
         bucket = \"b\"\ncredentials = { kind = \"static\", access_key_id = \"a\", secret_access_key = \"s\" }",
    )
    .unwrap();
    assert!(keys(|c| stat.check(c)).is_empty());
}

#[test]
fn mount_providers_are_named_and_bounded() {
    let mounts: MountsSettings = toml::from_str(
        r#"
        credentials_dir = "/etc/agentrun/mount-credentials"
        [providers.s3-main]
        kind = "s3"
        max_mounts = 64
        server = "/opt/agentrun/mount-server"
        endpoint = "https://s3.example.net"
        region = "eu-1"
        file_mode = 0o777
        keep_attributes = false
        "#,
    )
    .unwrap();
    assert!(keys(|c| mounts.check(c)).is_empty());
    for mode in [0o1777, 0o200] {
        let mut wrong = mounts.clone();
        let provider = wrong.providers.get_mut("s3-main").unwrap();
        assert_eq!(provider.file_mode.replace(mode), Some(0o777));
        assert_eq!(
            keys(|c| wrong.check(c)),
            ["mounts.providers.s3-main.file_mode"]
        );
    }
    let shares = |paths: &[&str]| MountsSettings {
        host_paths: paths.iter().map(std::path::PathBuf::from).collect(),
        ..mounts.clone()
    };
    assert!(keys(|c| shares(&["/srv/a", "/srv/ab", "/run/fs.sock"]).check(c)).is_empty());
    assert_eq!(keys(|c| shares(&["srv"]).check(c)), ["mounts.host_paths"]);
    let nested = shares(&["/srv/a", "/srv/a/b"]);
    assert_eq!(keys(|c| nested.check(c)), ["mounts.host_paths"]);
    // The hold of a workload before a pause: 10 s, a sandbox names 60 s at most.
    let holds = |budget: u32, most: u32| MountsSettings {
        workload_hold_budget_ms: budget,
        workload_hold_budget_max_ms: most,
        ..mounts.clone()
    };
    assert_eq!(mounts, holds(10_000, 60_000));
    assert!(keys(|c| holds(600_000, 600_000).check(c)).is_empty());
    for (budget, most) in [(0, 60_000), (60_001, 60_000)] {
        assert_eq!(
            keys(|c| holds(budget, most).check(c)),
            ["mounts.workload_hold_budget_ms"]
        );
    }
    assert_eq!(
        keys(|c| holds(1, 600_001).check(c)),
        ["mounts.workload_hold_budget_max_ms"]
    );
    // The mount server's memory is kept from what the node sells, where a provider needs one.
    assert_eq!(mounts.held_memory_mib(), 1_024);
    assert_eq!(MountsSettings::default().held_memory_mib(), 0);
    let small = MountsSettings {
        server_memory_mib: 128,
        ..mounts.clone()
    };
    assert_eq!(keys(|c| small.check(c)), ["mounts.server_memory_mib"]);
    let provider = &mounts.providers["s3-main"];
    assert_eq!(provider.kind, ProviderKind::S3);
    let mut bad = mounts.clone();
    let mut wrong = provider.clone();
    wrong.max_mounts = 0;
    wrong.server = "server".into();
    wrong.endpoint = String::new();
    bad.providers.insert("Bad Name".into(), wrong);
    assert_eq!(keys(|c| bad.check(c)).len(), 4);
    // A provider is named as every mount source and template slot names it.
    let longest = format!("p{}", "0".repeat(63));
    for name in ["s3.main", "0", "s3-", longest.as_str()] {
        let mut named = mounts.clone();
        named.providers.insert(name.into(), provider.clone());
        assert!(keys(|c| named.check(c)).is_empty(), "{name:?}");
    }
    let mut many = mounts.clone();
    for n in many.providers.len()..32 {
        many.providers.insert(format!("s3-{n}"), provider.clone());
    }
    assert!(keys(|c| many.check(c)).is_empty());
    many.providers.insert("one-more".into(), provider.clone());
    assert_eq!(keys(|c| many.check(c)), ["mounts.providers"]);
    let too_long = format!("{longest}0");
    for name in ["s3_main", "-s3", ".s3", "S3", too_long.as_str()] {
        let mut named = mounts.clone();
        named.providers.insert(name.into(), provider.clone());
        assert_eq!(
            keys(|c| named.check(c)),
            [format!("mounts.providers.{name}")],
            "{name:?}"
        );
    }
    assert!(
        toml::from_str::<MountsSettings>(
            "[providers.a]\nkind = \"nfs\"\nmax_mounts = 1\nserver = \"/s\"\nendpoint = \"e\""
        )
        .is_err()
    );
}

#[test]
fn templates_and_the_startup_build_are_checked() {
    let template: TemplateSettings = toml::from_str(
        r#"
        build_fill_stall_secs = 600
        [artifacts.base-image]
        backend = "firecracker"
        remote_rootfs = { manifest_path = "/srv/templates/base/manifest.json" }
        [artifacts.base-image.start]
        command = ["/usr/bin/app"]
        readiness = { period_ms = 200, timeout_secs = 60 }
        [startup_settle]
        commands = [["ls", "-al", "/"], ["true"]]
        [startup_reclaim]
        steps = ["sync"]
        "#,
    )
    .unwrap();
    assert!(keys(|c| template.check(c)).is_empty());
    assert!(template.artifacts["base-image"].start.is_some());
    let mut two = template.clone();
    (two.artifacts).insert("same".into(), two.artifacts["base-image"].clone());
    assert_eq!(
        two.object_dirs(),
        [std::path::Path::new("/srv/templates/base")]
    );
    let defaults = TemplateSettings::default();
    assert_eq!(defaults.startup_settle.commands, [vec!["ls", "-al", "/"]]);
    assert_eq!(
        (
            defaults.startup_settle.command_budget_ms,
            defaults.startup_settle.wait_ms
        ),
        (5_000, 3_000)
    );
    assert!(defaults.startup_reclaim.steps.is_empty());
    assert_eq!(
        (
            defaults.startup_reclaim.step_budget_ms,
            defaults.startup_reclaim.hinting_bound_ms
        ),
        (5_000, 10_000)
    );
    assert_eq!(defaults.build_fill_stall_secs, 600);

    let mut bad = template.clone();
    bad.startup_reclaim.steps = vec!["fstrim".into()];
    bad.startup_settle.commands = vec![Vec::new()];
    let mut auto = bad.artifacts["base-image"].clone();
    auto.backend = crate::vmm::Backend::Auto;
    auto.remote_rootfs = Some(RemoteRootfs {
        manifest_path: "manifest.json".into(),
    });
    bad.artifacts.insert("-bad".into(), auto);
    assert_eq!(
        keys(|c| bad.check(c)),
        [
            "template.artifacts.-bad",
            "template.artifacts.-bad.backend",
            "template.artifacts.-bad.remote_rootfs.manifest_path",
            "template.startup_settle.commands",
            "template.startup_reclaim.steps"
        ]
    );
    assert!(
        toml::from_str::<TemplateSettings>("[artifacts.a]\nbackend = \"simulated\"\nimage = \"x\"")
            .is_err()
    );
}
