#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use agentrun_node_config::{CapacityComponents, MemoryProtection, NodeConfiguration, NodeSettings};

use super::{UnitFile, exec_command, exec_words};
use crate::command::Command;

fn deploy() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy/systemd")
}

fn unit(name: &str) -> UnitFile {
    let path = deploy().join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    UnitFile::parse(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn a_unit_file_reads_as_sections_of_assignments() {
    let file = UnitFile::parse(
        "# a comment\n[Unit]\nDescription=x\n\n[Service]\n; another\nExecStart=/usr/bin/agentrund \\\n  --config /etc/a.toml\nEnvironment=A=1\nEnvironment=B=2\n",
    )
    .unwrap();
    assert_eq!(file.sections(), vec!["Unit", "Service"]);
    assert_eq!(
        file.get("Service", "ExecStart"),
        Some("/usr/bin/agentrund  --config /etc/a.toml")
    );
    assert_eq!(file.all("Service", "Environment"), vec!["A=1", "B=2"]);
    assert_eq!(file.get("Service", "Environment"), Some("B=2"));
    assert!(UnitFile::parse("Key=value\n").is_err(), "outside a section");
    assert!(UnitFile::parse("[A]\nnot an assignment\n").is_err());
    assert!(UnitFile::parse("[A]\nKey=a \\\n").is_err());
}

#[test]
fn an_exec_start_names_agentrund_and_only_its_flags() {
    assert_eq!(
        exec_words("-/usr/bin/agentrund net --config /c"),
        vec!["/usr/bin/agentrund", "net", "--config", "/c"]
    );
    assert_eq!(
        exec_command("/usr/bin/agentrund remote --config /c").unwrap(),
        Command::Remote {
            config: "/c".into()
        }
    );
    assert!(
        exec_command("agentrund --config /c").is_err(),
        "a relative program"
    );
    assert!(exec_command("/usr/bin/other --config /c").is_err());
    assert!(exec_command("/usr/bin/agentrund --config /c --verbose").is_err());
    assert!(exec_command("/usr/bin/agentrund remote --listen 1").is_err());
    assert!(exec_command("").is_err());
}

/// The MiB of a systemd size (`256M`, `4G`).
fn mib(size: &str) -> u64 {
    let (number, unit) = size.split_at(size.len() - 1);
    let number: u64 = number.parse().unwrap();
    match unit {
        "M" => number,
        "G" => number * 1_024,
        other => panic!("unit {other}"),
    }
}

const NODE_FILE: &str = "/etc/agentrun/config.toml";

#[test]
fn every_node_unit_runs_its_process_s_command_form() {
    let config = PathBuf::from(NODE_FILE);
    assert_eq!(
        unit("agentrund.service").command().unwrap(),
        Command::Run {
            config: config.clone()
        }
    );
    assert_eq!(
        unit("agentrund-remote.service").command().unwrap(),
        Command::Remote {
            config: config.clone()
        }
    );
    assert_eq!(
        unit("agentrund-net.service").command().unwrap(),
        Command::Net { config }
    );
}

#[test]
fn every_unit_and_drop_in_names_only_real_commands() {
    let mut checked = 0;
    for entry in std::fs::read_dir(deploy()).unwrap() {
        let path = entry.unwrap().path();
        let files: Vec<PathBuf> = if path.is_dir() {
            assert!(
                path.extension().is_some_and(|e| e == "d"),
                "{} is not a drop-in directory",
                path.display()
            );
            std::fs::read_dir(&path)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .collect()
        } else if path.extension().is_some_and(|e| e == "service")
            // The units of other hosts than nodes are checked beside their own binaries.
            && path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("agentrund"))
        {
            vec![path]
        } else {
            continue;
        };
        for file in files {
            let parsed = UnitFile::parse(&std::fs::read_to_string(&file).unwrap())
                .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
            for exec in parsed.all("Service", "ExecStart") {
                exec_command(exec).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
            }
            checked += 1;
        }
    }
    assert!(checked >= 4, "{checked} unit files");
}

fn settings(name: &str, expected: &[(&str, &str, &str)]) {
    let file = unit(name);
    for (section, key, value) in expected {
        assert_eq!(
            file.get(section, key),
            Some(*value),
            "{name}: [{section}] {key}"
        );
    }
}

#[test]
fn the_units_hold_the_settings_of_their_processes() {
    for name in [
        "agentrund.service",
        "agentrund-remote.service",
        "agentrund-net.service",
    ] {
        settings(
            name,
            &[
                ("Service", "Type", "notify"),
                ("Unit", "StartLimitIntervalSec", "0"),
                ("Service", "OOMScoreAdjust", "-500"),
                ("Service", "TasksMax", "infinity"),
                ("Service", "NoNewPrivileges", "yes"),
            ],
        );
    }
    settings(
        "agentrund.service",
        &[
            ("Service", "Restart", "on-failure"),
            ("Service", "RestartSec", "1s"),
            ("Service", "TimeoutStopSec", "60s"),
            ("Service", "WatchdogSec", "60s"),
            ("Service", "KillMode", "process"),
            ("Service", "TimeoutStartSec", "infinity"),
            ("Service", "FileDescriptorStoreMax", "1"),
            ("Service", "FileDescriptorStorePreserve", "yes"),
            ("Service", "LimitNOFILE", "1048576"),
            ("Service", "MemoryLow", "256M"),
            ("Service", "MemoryMax", "4G"),
        ],
    );
    settings(
        "agentrund-remote.service",
        &[
            ("Service", "Restart", "always"),
            ("Service", "RestartSec", "100ms"),
            ("Service", "TimeoutStartSec", "600s"),
            ("Service", "TimeoutStopSec", "6s"),
            ("Service", "LimitNOFILE", "1048576"),
            ("Service", "WatchdogSec", "20s"),
            ("Service", "FileDescriptorStoreMax", "1"),
            ("Service", "FileDescriptorStorePreserve", "yes"),
            ("Service", "MemoryMin", "4G"),
            ("Service", "LimitCORE", "0"),
        ],
    );
    let remote = unit("agentrund-remote.service");
    assert_eq!(remote.get("Service", "MemoryMax"), None);
    assert_eq!(remote.get("Service", "MemoryHigh"), None);
    assert_eq!(remote.get("Service", "KillMode"), None);
    settings(
        "agentrund-net.service",
        &[
            ("Service", "User", crate::net::NET_ACCOUNT),
            ("Service", "NotifyAccess", "all"),
            ("Service", "Restart", "always"),
            ("Service", "RestartSec", "100ms"),
            ("Service", "TimeoutStopSec", "60s"),
            ("Service", "WatchdogSec", "20s"),
            ("Service", "FileDescriptorStoreMax", "3"),
            ("Service", "FileDescriptorStorePreserve", "yes"),
            ("Service", "MemoryLow", "256M"),
            ("Service", "MemoryMax", "4G"),
            (
                "Service",
                "CapabilityBoundingSet",
                "CAP_NET_BIND_SERVICE CAP_DAC_OVERRIDE",
            ),
            (
                "Service",
                "AmbientCapabilities",
                "CAP_NET_BIND_SERVICE CAP_DAC_OVERRIDE",
            ),
            ("Service", "LimitNOFILE", "1048576"),
            ("Service", "SystemCallErrorNumber", "EPERM"),
            ("Service", "RestrictNamespaces", "yes"),
            (
                "Service",
                "RestrictAddressFamilies",
                "AF_UNIX AF_INET AF_INET6 AF_NETLINK",
            ),
            ("Service", "RestrictRealtime", "yes"),
            ("Service", "RestrictSUIDSGID", "yes"),
            ("Service", "LockPersonality", "yes"),
            ("Service", "MemoryDenyWriteExecute", "yes"),
            ("Service", "PrivateDevices", "yes"),
            ("Service", "ProtectProc", "invisible"),
            ("Service", "ProtectClock", "yes"),
            ("Service", "ProtectControlGroups", "yes"),
            ("Service", "ProtectHostname", "yes"),
            ("Service", "ProtectKernelLogs", "yes"),
            ("Service", "ProtectKernelModules", "yes"),
            ("Service", "ProtectKernelTunables", "yes"),
            ("Service", "LogsDirectory", "agentrun-net"),
        ],
    );
    assert!(
        unit("agentrund.service")
            .get("Service", "CapabilityBoundingSet")
            .is_some()
    );
}

#[test]
fn the_network_unit_admits_the_system_calls_of_its_own_landlock_ruleset() {
    // systemd 255's service set names no Landlock call: a filter of it alone kills the network
    // process when it probes Landlock, before it could hold a ruleset.
    let filter = unit("agentrund-net.service")
        .get("Service", "SystemCallFilter")
        .unwrap()
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    for call in [
        "@system-service",
        "landlock_create_ruleset",
        "landlock_add_rule",
        "landlock_restrict_self",
    ] {
        assert!(
            filter.iter().any(|named| named == call),
            "{call} is not in the filter: {filter:?}"
        );
    }
}

#[test]
fn the_control_unit_bounds_the_capabilities_a_restore_over_a_served_device_needs() {
    let bound = unit("agentrund.service")
        .get("Service", "CapabilityBoundingSet")
        .unwrap()
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let text = std::fs::read_to_string(deploy().join("agentrund.service")).unwrap();
    for capability in ["CAP_MKNOD", "CAP_FSETID", "CAP_CHOWN", "CAP_SYS_ADMIN"] {
        assert!(
            bound.iter().any(|named| named == capability),
            "{capability} is not in the bound: {bound:?}"
        );
    }
    // Each capability of the bound says why: an item of the comment's list names it before its
    // reason. Each added for a restore has an item of its own.
    let reasons: Vec<(Vec<&str>, &str)> = text
        .lines()
        .filter_map(|line| line.strip_prefix("# - "))
        .filter_map(|item| item.split_once(": "))
        .map(|(names, why)| (names.split(", ").collect(), why.trim()))
        .collect();
    for capability in &bound {
        assert!(
            reasons
                .iter()
                .any(|(names, why)| names.contains(&capability.as_str()) && !why.is_empty()),
            "{capability} has no reason"
        );
    }
    for capability in ["CAP_MKNOD", "CAP_FSETID"] {
        assert!(
            reasons.iter().any(|(names, _)| names[..] == [capability]),
            "{capability} has no reason of its own"
        );
    }
}

#[test]
fn each_unit_protects_the_memory_its_component_requests() {
    for (name, protection) in CapacityComponents::default().unit_memory_protection() {
        let file = unit(name);
        let (key, wanted) = match protection {
            MemoryProtection::Low(mib) => ("MemoryLow", mib),
            MemoryProtection::Min(mib) => ("MemoryMin", mib),
        };
        let held = file
            .get("Service", key)
            .unwrap_or_else(|| panic!("{name}: {key}"));
        assert_eq!(mib(held), wanted, "{name}: {key}");
    }
}

#[test]
fn the_network_unit_hides_the_node_s_directories_and_secrets() {
    let drop_in = unit("agentrund-net.service.d/10-node-directories.conf");
    let system = NodeSettings::default().system_dir;
    assert_eq!(
        drop_in.get("Service", "TemporaryFileSystem"),
        Some(format!("{}:ro", system.display()).as_str())
    );
    assert_eq!(
        drop_in.get("Service", "BindReadOnlyPaths"),
        Some(system.join("vms").display().to_string().as_str())
    );
    let lists = drop_in.all("Service", "InaccessiblePaths");
    let hidden: Vec<_> = lists
        .iter()
        .flat_map(|list| list.split_whitespace())
        .filter_map(|path| path.strip_prefix('-'))
        .collect();
    assert!(hidden.contains(&"/etc/agentrun/node.token"));
    // Every secret the example names, but one beneath the directories the unit covers.
    let example = std::fs::read_to_string(deploy().join("../agentrund.example.toml")).unwrap();
    let example = NodeConfiguration::parse(&example).unwrap();
    for secret in crate::restrict::secrets(&example) {
        assert!(
            secret.starts_with(&system) || hidden.iter().any(|path| secret.starts_with(path)),
            "{}",
            secret.display()
        );
    }
    let ingress = &example.network.ingress;
    let tls = ingress.tls.as_ref().unwrap();
    for own in [&ingress.forwarded_metadata_key_file, &tls.key_file] {
        assert!(
            !hidden.iter().any(|path| own.starts_with(path)),
            "the network process reads its own key"
        );
    }
}
