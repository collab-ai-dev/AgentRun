use super::*;

fn keys(settings: &MetricsSettings) -> Vec<String> {
    let mut check = Check::default();
    settings.check(Path::new("/run/agentrun"), &mut check);
    check.keys()
}

#[test]
fn the_exit_snapshot_is_on_and_lies_under_the_run_directory() {
    let settings: MetricsSettings = toml::from_str("").unwrap();
    assert_eq!(settings, MetricsSettings::default());
    assert!(settings.exit_snapshot && settings.periodic.is_none());
    assert_eq!(
        settings.exit_file(Path::new("/run/agentrun")),
        Path::new("/run/agentrun/metrics/exit.prom")
    );
    assert!(keys(&settings).is_empty());
    let named: MetricsSettings = toml::from_str("exit_file = \"/var/exit.prom\"").unwrap();
    assert_eq!(
        named.exit_file(Path::new("/run/agentrun")),
        Path::new("/var/exit.prom")
    );
}

#[test]
fn the_two_files_are_absolute_and_differ_and_the_interval_has_a_floor() {
    let parse = |text: &str| keys(&toml::from_str(text).unwrap());
    assert_eq!(parse("exit_file = \"exit.prom\""), ["metrics.exit_file"]);
    assert!(parse("[periodic]\nfile = \"/run/now.prom\"\ninterval_secs = 10\n").is_empty());
    assert_eq!(
        parse("[periodic]\nfile = \"now.prom\"\ninterval_secs = 9\n"),
        ["metrics.periodic.file", "metrics.periodic.interval_secs"]
    );
    let same = "[periodic]\nfile = \"/run/agentrun/metrics/exit.prom\"\n";
    assert_eq!(parse(same), ["metrics.periodic.file"]);
    // With the exit snapshot off its file is free.
    assert!(parse(&format!("exit_snapshot = false\n{same}")).is_empty());
    assert!(toml::from_str::<MetricsSettings>("listen = \"127.0.0.1:1\"").is_err());
}
