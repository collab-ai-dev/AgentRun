use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::{
    ExportSettings, Exporter, MIN_PERIODIC_INTERVAL_SECS, Periodic, PeriodicExport,
    write_exit_snapshot, write_snapshot,
};
use crate::counter::Counter;
use crate::descriptor::Descriptor;
use crate::encoder::TextEncoder;
use crate::error::Error;
use crate::registry::Registry;

static EXPORTED: Counter =
    Counter::new(Descriptor::new("agentrun_test_exported_total", "Exported."));
static SNAPSHOT: Counter = Counter::new(Descriptor::new(
    "agentrun_test_snapshot_total",
    "Written in one snapshot test only.",
));

fn registry() -> &'static Registry {
    registry_of(&EXPORTED)
}

fn registry_of(family: &'static Counter) -> &'static Registry {
    let registry: &'static Registry = Box::leak(Box::new(Registry::new()));
    registry.register(family);
    registry
}

#[test]
fn the_defaults_write_an_exit_snapshot_under_the_run_directory() {
    let settings = ExportSettings::defaults(&PathBuf::from("/run/agentrun"));
    assert!(settings.exit_snapshot);
    assert_eq!(
        settings.exit_file,
        PathBuf::from("/run/agentrun/metrics/exit.prom")
    );
    assert!(settings.periodic.is_none());
    settings.validate().unwrap();
}

#[test]
fn settings_are_checked() {
    let mut settings = ExportSettings::defaults(&PathBuf::from("relative"));
    assert!(matches!(
        settings.validate(),
        Err(Error::RelativePath { .. })
    ));
    settings.exit_snapshot = false;
    settings.validate().unwrap();

    let mut settings = ExportSettings::defaults(&PathBuf::from("/run"));
    settings.periodic = Some(PeriodicExport {
        interval_secs: MIN_PERIODIC_INTERVAL_SECS - 1,
        file: PathBuf::from("/run/metrics/periodic.prom"),
    });
    let error = settings.validate().unwrap_err();
    assert!(matches!(error, Error::IntervalTooShort { .. }));
    assert!(error.to_string().contains("at least 10 s"), "{error}");

    settings.periodic = Some(PeriodicExport {
        interval_secs: MIN_PERIODIC_INTERVAL_SECS,
        file: PathBuf::from("/run/metrics/exit.prom"),
    });
    assert!(matches!(settings.validate(), Err(Error::SamePath { .. })));

    settings.periodic = Some(PeriodicExport {
        interval_secs: MIN_PERIODIC_INTERVAL_SECS,
        file: PathBuf::from("metrics/periodic.prom"),
    });
    assert!(matches!(
        settings.validate(),
        Err(Error::RelativePath { .. })
    ));
}

#[test]
fn a_snapshot_is_the_encoded_registry() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry_of(&SNAPSHOT);
    SNAPSHOT.inc();
    let path = dir.path().join("nested").join("now.prom");
    write_snapshot(registry, &path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text, TextEncoder::encode_to_string(registry));
    assert!(!dir.path().join("nested").join("now.prom.tmp").exists());
}

#[test]
fn an_exit_snapshot_keeps_the_file_it_replaces() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry();
    let path = dir.path().join("metrics").join("exit.prom");
    write_exit_snapshot(registry, &path).unwrap();
    let first = std::fs::read_to_string(&path).unwrap();
    assert!(!dir.path().join("metrics").join("exit.prom.last").exists());
    EXPORTED.add(10);
    write_exit_snapshot(registry, &path).unwrap();
    let last = std::fs::read_to_string(dir.path().join("metrics").join("exit.prom.last")).unwrap();
    assert_eq!(last, first);
    assert_ne!(std::fs::read_to_string(&path).unwrap(), first);
}

#[test]
fn a_file_without_a_parent_is_refused() {
    let registry = registry();
    let error = write_snapshot(registry, &PathBuf::from("/")).unwrap_err();
    assert!(matches!(error, Error::NoParent { .. }), "{error:?}");
}

#[test]
fn the_periodic_thread_writes_until_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry();
    let path = dir.path().join("periodic.prom");
    let periodic = Periodic::spawn(registry, path.clone(), Duration::from_millis(5)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while periodic.writes() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(periodic.writes() >= 2);
    assert_eq!(periodic.failures(), 0);
    periodic.stop().unwrap();
    assert!(path.exists());
}

#[test]
fn finish_stops_the_periodic_export_and_writes_the_exit_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry();
    let mut settings = ExportSettings::defaults(dir.path());
    settings.periodic = Some(PeriodicExport {
        interval_secs: 3600,
        file: dir.path().join("periodic.prom"),
    });
    let exporter = Exporter::start(registry, settings.clone()).unwrap();
    assert_eq!(exporter.periodic_writes(), 0);
    assert_eq!(exporter.periodic_failures(), 0);
    assert!(format!("{exporter:?}").contains("exit.prom"));
    let started = Instant::now();
    exporter.finish().unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(settings.exit_file.exists());
    assert!(!dir.path().join("periodic.prom").exists());

    // A dropped exporter stops its thread and writes no exit snapshot.
    std::fs::remove_file(&settings.exit_file).unwrap();
    drop(Exporter::start(registry, settings.clone()).unwrap());
    assert!(!settings.exit_file.exists());
}
