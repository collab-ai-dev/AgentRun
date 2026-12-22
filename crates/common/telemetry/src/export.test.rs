#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_metrics::{Exporter, Registry};

use super::*;

static REGISTRY: Registry = Registry::new();

fn section(exit_file: Option<&std::path::Path>) -> ExportSection {
    ExportSection {
        exit_file: exit_file.map(std::path::Path::to_path_buf),
        ..ExportSection::default()
    }
}

#[test]
fn a_section_that_names_no_file_exports_nothing() {
    assert_eq!(ExportSection::default().settings().unwrap(), None);
    // The exit snapshot turned off leaves its file unused.
    let off = ExportSection {
        exit_snapshot: false,
        ..section(Some(std::path::Path::new("/run/x/exit.prom")))
    };
    assert_eq!(off.settings().unwrap(), None);
}

#[test]
fn a_section_becomes_the_export_it_names() {
    let settings = section(Some(std::path::Path::new("/run/x/exit.prom")))
        .settings()
        .unwrap()
        .unwrap();
    assert!(settings.exit_snapshot);
    assert_eq!(settings.exit_file, std::path::Path::new("/run/x/exit.prom"));
    assert_eq!(settings.periodic, None);

    let periodic = ExportSection {
        periodic: Some(PeriodicSection {
            file: "/run/x/now.prom".into(),
            interval_secs: 15,
        }),
        ..section(None)
    }
    .settings()
    .unwrap()
    .unwrap();
    assert!(!periodic.exit_snapshot, "no exit file, no exit snapshot");
    assert_eq!(periodic.periodic.unwrap().interval_secs, 15);
}

#[test]
fn a_relative_file_a_short_interval_and_one_file_for_both_are_refused() {
    let relative = section(Some(std::path::Path::new("exit.prom")));
    assert!(relative.settings().is_err());
    let with = |file: &str, interval_secs| ExportSection {
        periodic: Some(PeriodicSection {
            file: file.into(),
            interval_secs,
        }),
        ..section(Some(std::path::Path::new("/run/x/exit.prom")))
    };
    assert!(with("/run/x/now.prom", 10).settings().is_ok());
    assert!(with("/run/x/now.prom", 9).settings().is_err());
    assert!(with("/run/x/exit.prom", 10).settings().is_err());
}

#[test]
fn a_finished_export_leaves_its_snapshot_and_a_file_that_cannot_be_written_is_only_logged() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("metrics").join("exit.prom");
    let settings = section(Some(&file)).settings().unwrap().unwrap();
    finish_export(Some(Exporter::start(&REGISTRY, settings).unwrap()));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("agentrun_metrics_name_conflicts_total"),
        "{text}"
    );

    // A file stands where the snapshot's directory would be made.
    let blocked = file.join("under-a-file.prom");
    let settings = section(Some(&blocked)).settings().unwrap().unwrap();
    finish_export(Some(Exporter::start(&REGISTRY, settings).unwrap()));
    assert!(!blocked.exists());
    finish_export(None);
}
