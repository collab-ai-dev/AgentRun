use super::*;

fn run(flags: &[&str]) -> Result<RunArgs, String> {
    let mut argv = vec!["density", "run", "--token-file", "/token"];
    argv.extend(flags);
    let args = DensityArgs::try_parse_from(argv).map_err(|error| error.to_string())?;
    let Command::Run(run) = args.command else {
        return Err("no run".to_owned());
    };
    run.check()?;
    Ok(*run)
}

#[test]
fn a_run_has_the_defaults_of_a_burst_of_restored_sandboxes() {
    let run = run(&["--creates", "10", "--template", "app-1=17"]).unwrap();
    assert_eq!((run.start, run.shell), (Start::Restore, Shell::Service));
    assert_eq!(
        (run.idle_secs, run.quiet_secs, run.settle_secs),
        (120, 120, 30)
    );
    assert!(run.gaps_secs.is_empty());
    assert_eq!(run.lives(), Ok(None));
    assert_eq!(run.call_timeout(), Duration::from_secs(120));
    let (templates, gateway, business) = run.templates().unwrap();
    assert_eq!(
        (templates[0].name.as_str(), templates[0].id.as_str()),
        ("app-1", "17")
    );
    assert_eq!((gateway, business), (8080, 9900));
    let settings = serde_json::to_value(&run).unwrap();
    assert_eq!(settings["mix"], "walks");
    assert_eq!(settings.get("token_file"), None);
}

#[test]
fn a_replay_gives_its_commands_more_time_and_takes_no_pauses() {
    let args = [
        "--creates",
        "1",
        "--template",
        "a=1",
        "--replay",
        "/recordings",
    ];
    assert_eq!(run(&args).unwrap().call_timeout(), Duration::from_secs(360));
    let mut both = args.to_vec();
    both.extend(["--gaps-secs", "10"]);
    assert!(run(&both).is_err());
}

#[test]
fn a_bad_mix_of_flags_is_refused() {
    for flags in [
        vec!["--creates", "0"],
        vec!["--creates", "1", "--working-percent", "0"],
        vec!["--creates", "1", "--working-percent", "101"],
        vec!["--creates", "1", "--gaps-secs", "10,0"],
        vec!["--creates", "1", "--window-secs", "0"],
        vec!["--creates", "1", "--life-median-secs", "930"],
        vec![
            "--creates",
            "1",
            "--life-median-secs",
            "930",
            "--life-p99-secs",
            "900",
        ],
        vec!["--creates", "1", "--mix", "busy"],
        vec!["--creates", "1", "--replay", "/r", "--shell", "agent"],
        vec!["--creates", "1", "--min-available-percent", "0"],
        vec!["--creates", "1", "--template", "a=1", "--kit", "/kit"],
    ] {
        assert!(run(&flags).is_err(), "{flags:?}");
    }
}

#[test]
fn a_template_names_its_id_unless_the_agent_runs_the_commands() {
    let named = |flags: &[&str]| run(flags).unwrap().templates();
    assert!(named(&["--creates", "1", "--template", "a"]).is_err());
    assert!(named(&["--creates", "1"]).is_err());
    assert!(named(&["--creates", "1", "--template", "a", "--shell", "agent"]).is_ok());
}
