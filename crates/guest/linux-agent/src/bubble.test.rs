use super::*;

fn asked(workspace: Option<&'static str>) -> Asked<'static> {
    Asked {
        network: SandboxNetwork::Private,
        workspace,
        pty: false,
        directory: "/home/user",
    }
}

/// Whether `words` stand together in `options`.
fn has(options: &[String], words: &[&str]) -> bool {
    options.windows(words.len()).any(|found| found == words)
}

#[test]
fn a_sandbox_sees_the_guest_s_root_read_only_and_has_what_it_writes_to_itself() {
    let options = options(&asked(None), 7, 8, &[]);
    for words in [
        &["--unshare-user"][..],
        &["--disable-userns"],
        &["--unshare-pid"],
        &["--unshare-ipc"],
        &["--unshare-uts"],
        &["--unshare-cgroup"],
        &["--unshare-net"],
        &["--die-with-parent"],
        &["--new-session"],
        &["--cap-drop", "ALL"],
        &["--ro-bind", "/", "/"],
        &["--proc", "/proc"],
        &["--dev", "/dev"],
        &["--tmpfs", "/run"],
        &["--perms", "1777", "--tmpfs", "/tmp"],
        &["--seccomp", "7"],
        &["--json-status-fd", "8"],
        &["--chdir", "/home/user"],
    ] {
        assert!(has(&options, words), "{words:?} in {options:?}");
    }
    // What the process has of its own covers the guest's, and so comes after it.
    let at = |word: &str| options.iter().position(|option| option == word).unwrap();
    assert!(at("--ro-bind") < at("--proc"));
    assert!(!options.iter().any(|option| option == "--bind"));
}

#[test]
fn a_shared_network_and_a_terminal_s_session_are_kept() {
    let options = options(
        &Asked {
            network: SandboxNetwork::Shared,
            pty: true,
            ..asked(None)
        },
        7,
        8,
        &[],
    );
    assert!(!has(&options, &["--unshare-net"]));
    assert!(!has(&options, &["--new-session"]));
}

#[test]
fn a_workspace_lies_on_a_root_of_bubblewrap_s_own() {
    let root = [
        Entry::Link {
            name: "bin".to_owned(),
            target: "usr/bin".to_owned(),
        },
        Entry::Place("proc".to_owned()),
        Entry::Place("run".to_owned()),
        Entry::Place("usr".to_owned()),
        Entry::Place("workspace".to_owned()),
    ];
    let options = options(&asked(Some("/run/views/w1")), 7, 8, &root);
    assert!(!has(&options, &["--ro-bind", "/", "/"]));
    assert!(has(&options, &["--symlink", "usr/bin", "/bin"]));
    assert!(has(&options, &["--ro-bind-try", "/usr", "/usr"]));
    for own in ["/proc", "/run", "/workspace"] {
        assert!(!has(&options, &["--ro-bind-try", own, own]), "{own}");
    }
    // The root takes no more entries once everything lies on it.
    assert!(has(
        &options,
        &["--bind", "/run/views/w1", "/workspace", "--remount-ro", "/"]
    ));
}

#[test]
fn the_entries_of_a_root_are_its_places_and_links_by_name() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("usr")).unwrap();
    std::fs::write(dir.path().join("file"), "").unwrap();
    std::os::unix::fs::symlink("usr/lib", dir.path().join("lib")).unwrap();
    assert_eq!(
        entries(dir.path()).unwrap(),
        [
            Entry::Place("file".to_owned()),
            Entry::Link {
                name: "lib".to_owned(),
                target: "usr/lib".to_owned()
            },
            Entry::Place("usr".to_owned()),
        ]
    );
}

#[test]
fn only_a_command_that_ran_has_an_exit_code() {
    let started = "{ \"child-pid\": 12, \"net-namespace\": 4026532000 }\n";
    assert_eq!(reported(started), None);
    assert_eq!(reported(""), None);
    assert_eq!(
        reported(&format!("{started}{{ \"exit-code\": 3 }}\n")),
        Some(3)
    );
    assert_eq!(reported("{ \"exit-code\": 0 }\n"), Some(0));
}
