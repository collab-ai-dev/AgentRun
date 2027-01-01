#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_guest_wire::operations::{
    HardenedConfinement, KernelConfinement, NoConfinement, SandboxConfinement, SandboxNetwork,
};

use super::*;

fn user(uid: u32, gid: u32, groups: &[u32]) -> Identity {
    Identity {
        name: format!("u{uid}"),
        uid,
        gid,
        groups: groups.to_vec(),
        home: format!("/home/u{uid}"),
    }
}

fn spec(kind: LaunchKind, argv: &[&str]) -> LaunchSpec {
    LaunchSpec {
        kind,
        argv: argv.iter().map(ToString::to_string).collect(),
        env: Vec::new(),
        cwd: None,
        run_as: None,
        confinement: None,
        oom_score_adj: None,
        whole_tree: WholeTree::Unasked,
    }
}

#[test]
fn only_no_confinement_or_the_kernel_runs_in_the_sentry() {
    assert!(check_confinement(None).is_ok());
    assert!(check_confinement(Some(&Confinement::None(NoConfinement {}))).is_ok());
    assert!(check_confinement(Some(&Confinement::Kernel(KernelConfinement {}))).is_ok());
    let hardened = check_confinement(Some(&Confinement::Hardened(HardenedConfinement {})));
    let refusal = hardened.unwrap_err();
    assert_eq!(
        refusal.message,
        "this guest runs every process inside its sentry; no other confinement applies"
    );
    let sandbox = Confinement::Sandbox(SandboxConfinement {
        network: SandboxNetwork::Private,
        timeout_ms: 1000,
        workspace_id: None,
    });
    assert!(check_confinement(Some(&sandbox)).is_err());
    assert!(check_tree(WholeTree::Unasked).is_ok());
    assert!(check_tree(WholeTree::Preferred).is_ok());
    assert!(check_tree(WholeTree::Required).is_err());
}

#[test]
fn a_tenant_with_no_root_runs_only_its_one_user() {
    let root = user(0, 0, &[0]);
    assert!(
        check_tenant(None, &root)
            .unwrap_err()
            .message
            .contains("no root, and the process is root's")
    );
    let first = check_tenant(None, &user(1000, 1000, &[1000, 27])).unwrap();
    assert_eq!(first, TenantUser::new(1000, 1000, &[27, 1000]));
    // The same user, its groups in another order.
    assert!(check_tenant(Some(&first), &user(1000, 1000, &[27, 1000, 27])).is_ok());
    let other = check_tenant(Some(&first), &user(1001, 1000, &[1000])).unwrap_err();
    assert_eq!(
        other.message,
        "the template's start gives the tenant one user, 1000:1000, and the process is of 1001:1000"
    );
}

#[test]
fn a_program_is_searched_within_the_tree() {
    let files = ["/opt/bin/tool", "/usr/bin/tool", "/bin/sh"];
    let is_file = |path: &str| files.contains(&path);
    let env = |path: &str| vec![("PATH".to_string(), path.to_string())];
    assert_eq!(
        find_program("./run", &[], None, is_file).as_deref(),
        Some("./run")
    );
    // The environment's last PATH wins.
    let twice = vec![
        ("PATH".to_string(), "/usr/bin".to_string()),
        ("PATH".to_string(), "/opt/bin:/usr/bin".to_string()),
    ];
    assert_eq!(
        find_program("tool", &twice, None, is_file).as_deref(),
        Some("/opt/bin/tool")
    );
    assert_eq!(
        find_program("tool", &env("/nowhere:/usr/bin/"), None, is_file).as_deref(),
        Some("/usr/bin/tool")
    );
    // Else the agent's own, else the default.
    assert_eq!(
        find_program("tool", &[], Some("/opt/bin"), is_file).as_deref(),
        Some("/opt/bin/tool")
    );
    assert_eq!(
        find_program("sh", &[], None, is_file).as_deref(),
        Some("/bin/sh")
    );
    assert_eq!(find_program("absent", &[], None, is_file), None);
    assert_eq!(find_program("", &[], None, is_file), None);
}

#[test]
fn the_spawn_carries_the_found_program_the_ids_and_the_streams() {
    let mut pipes = spec(LaunchKind::Pipes, &["tool", "-x"]);
    pipes.oom_score_adj = Some(500);
    let env = vec![("A".to_string(), "1".to_string())];
    let spawn = spawn_request(&pipes, "/usr/bin/tool", &user(1000, 100, &[100, 27]), &env);
    assert_eq!(spawn.argv, [b"/usr/bin/tool".to_vec(), b"-x".to_vec()]);
    assert_eq!(spawn.envp, [b"A=1".to_vec()]);
    assert_eq!(spawn.cwd, "/");
    assert_eq!((spawn.uid, spawn.gid), (1000, 100));
    assert_eq!(spawn.groups, [100, 27]);
    assert_eq!(spawn.targets, [0, 1, 2]);
    assert_eq!(spawn.terminal, None);
    assert!(spawn.new_session);
    assert_eq!(spawn.oom_score_adj, Some(500));
    assert_eq!(spawn.descriptors(), 3);

    let mut terminal = spec(
        LaunchKind::Pty {
            rows: 24,
            columns: 80,
        },
        &["/bin/sh"],
    );
    terminal.cwd = Some("/work".to_string());
    terminal.oom_score_adj = Some(2000);
    let spawn = spawn_request(&terminal, "/bin/sh", &user(0, 0, &[0]), &[]);
    // Root is 0, 0 and no group.
    assert_eq!((spawn.uid, spawn.gid, spawn.groups.len()), (0, 0, 0));
    assert_eq!(spawn.cwd, "/work");
    assert_eq!(
        spawn.terminal,
        Some(TerminalSize {
            rows: 24,
            columns: 80
        })
    );
    assert_eq!(spawn.descriptors(), 2);
    // A score outside -1000 to 1000 is not sent.
    assert_eq!(spawn.oom_score_adj, None);
    assert_eq!(oom_score(Some(-1000)), Some(-1000));
    assert_eq!(oom_score(Some(-1001)), None);
}

#[test]
fn a_refused_start_names_its_kind() {
    assert_eq!(
        refusal_of(2, "x").code,
        agentrun_agent_core::invalid("").code
    );
    assert_eq!(
        refusal_of(12, "x").code,
        agentrun_agent_core::exhausted("").code
    );
    assert_eq!(
        refusal_of(5, "x").code,
        agentrun_agent_core::internal("").code
    );
}

#[test]
fn a_file_of_the_tree_is_read_within_it() {
    let tree = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tree.path().join("etc")).unwrap();
    std::fs::write(
        tree.path().join("etc/passwd"),
        "root:x:0:0::/root:/bin/sh\n",
    )
    .unwrap();
    assert_eq!(
        tree_read(tree.path(), "/etc/passwd").unwrap(),
        b"root:x:0:0::/root:/bin/sh\n"
    );
    assert!(tree_is_file(tree.path(), "/etc/passwd"));
    assert!(!tree_is_file(tree.path(), "/etc"));
    assert!(!tree_is_file(tree.path(), "/etc/group"));
}

/// A link that leaves the tree resolves within it, as the tree's root would see it.
#[cfg(target_os = "linux")]
#[test]
fn a_link_cannot_leave_the_tree() {
    let tree = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret"), "x").unwrap();
    std::os::unix::fs::symlink(outside.path().join("secret"), tree.path().join("link")).unwrap();
    assert!(!tree_is_file(tree.path(), "/link"));
    assert!(tree_read(tree.path(), "/link").is_err());
}

// A drill: the agent's start of an execution in a real sentry, the one in the guest's image, run
// by a guest as root with the switcher kernel and `--ignored`.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "a drill: root, the switcher kernel and the sentry's binary in the image"]
async fn a_launch_into_the_sentry_keeps_its_oom_score_adj() {
    use agentrun_guest_wire::operations::{OutputStream, RunAs, RunAsRoot};
    use tokio::io::AsyncReadExt as _;

    let agent = std::env::current_exe().unwrap();
    let binary = std::path::PathBuf::from(crate::sentry::args::sentry_binary(&agent));
    let drill = crate::sentry::drill::drill(binary, true);
    let spec = LaunchSpec {
        kind: LaunchKind::Pipes,
        argv: vec![
            "/bin/cat".to_string(),
            "/proc/self/oom_score_adj".to_string(),
        ],
        env: Vec::new(),
        cwd: Some("/".to_string()),
        run_as: Some(RunAs::Root(RunAsRoot {})),
        confinement: Some(Confinement::Kernel(KernelConfinement {})),
        oom_score_adj: Some(-500),
        whole_tree: WholeTree::Unasked,
    };
    let sentry = drill.sentry.clone();
    let asked = tokio::task::spawn_blocking(move || sentry.ask_start(&spec))
        .await
        .unwrap()
        .unwrap_or_else(|error| panic!("the start was refused: {error:?}\n{}", drill.log()));
    let mut spawned = asked
        .started()
        .await
        .unwrap_or_else(|error| panic!("the start failed: {error:?}"));
    println!("drill: cat runs in the sentry");
    let at = spawned
        .outputs
        .iter()
        .position(|(stream, _)| *stream == OutputStream::Stdout)
        .expect("no standard output");
    let (_, mut stdout) = spawned.outputs.remove(at);
    let mut out = Vec::new();
    stdout.read_to_end(&mut out).await.unwrap();
    let info = spawned.control.exited().await;
    let text = String::from_utf8_lossy(&out);
    assert_eq!((text.trim(), info.code), ("-500", 0));
    println!("DRILL PASSES");
}
