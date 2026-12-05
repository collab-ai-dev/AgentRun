use std::os::unix::fs::PermissionsExt;

use super::*;

use HostCapability as C;

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

/// A binary that exits at once: every proof it is asked fails.
fn exiting_binary(dir: &Path) -> std::path::PathBuf {
    let path = dir.join("fc");
    fs::write(&path, "#!/bin/sh\nexit 3\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn present(_: HostCapability) -> ProbeOutcome {
    ProbeOutcome::present("no kernel precondition")
}

#[test]
fn a_setting_of_off_asks_no_proof_and_a_required_capability_always_one() {
    // Required: no setting turns its proof off.
    assert!(asks_proof(
        &[(C::FirecrackerMemoryRuns, None)],
        C::FirecrackerMemoryRuns
    ));
    assert!(asks_proof(
        &[(C::FirecrackerMemoryRuns, Some(Setting::Off))],
        C::FirecrackerMemoryRuns
    ));
    // Optional: `auto` and `on` ask it, `off` does not; no setting takes the default.
    for setting in [Setting::Auto, Setting::On] {
        assert!(asks_proof(
            &[(C::FirecrackerRounds, Some(setting))],
            C::FirecrackerRounds
        ));
    }
    assert!(!asks_proof(
        &[(C::FirecrackerRounds, Some(Setting::Off))],
        C::FirecrackerRounds
    ));
    assert!(asks_proof(
        &[(C::FirecrackerRounds, None)],
        C::FirecrackerRounds
    ));
    assert!(asks_proof(
        &[(C::FirecrackerDirectIo, None)],
        C::FirecrackerDirectIo
    ));
    // A capability not wanted is not proved.
    assert!(!asks_proof(
        &[(C::FirecrackerRounds, None)],
        C::FirecrackerPagemap
    ));
}

#[test]
fn every_start_proof_decides_a_capability_of_the_control_process_whose_answer_is_a_proof() {
    for capability in START_PROOFS {
        let spec = capability.spec();
        assert!(
            spec.processes
                .contains(&agentrun_capability::Process::Control),
            "{capability:?}"
        );
        assert!(
            matches!(
                spec.source,
                agentrun_capability::ProbeSource::Proof
                    | agentrun_capability::ProbeSource::KernelAndProof
            ),
            "{capability:?}"
        );
        assert!(
            Proof::ALL
                .iter()
                .any(|proof| proof.capabilities().contains(&capability)),
            "{capability:?} has no proof"
        );
    }
}

#[test]
fn only_the_proofs_asked_run_and_each_answers_its_capabilities() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = runtime();
    let binary = exiting_binary(dir.path());
    let proofs_dir = dir.path().join("p");
    let inputs = ProofInputs {
        binary: &binary,
        kernel: None,
        tools: None,
        dir: &proofs_dir,
        runtime: runtime.handle(),
        tap_queue: None,
    };
    let off = [
        (C::FirecrackerRounds, Some(Setting::Off)),
        (C::FirecrackerDiscard, Some(Setting::Off)),
    ];
    assert!(prove(&inputs, &off, &present).is_empty());
    let wanted = [
        (C::FirecrackerMemoryRuns, None),
        (C::FirecrackerRounds, Some(Setting::Auto)),
        (C::FirecrackerPmemDevice, None),
        (C::LowerDax, Some(Setting::Off)),
    ];
    let answers = prove(&inputs, &wanted, &present);
    let capabilities: Vec<_> = answers.iter().map(|(capability, _)| *capability).collect();
    assert_eq!(
        capabilities,
        vec![
            C::FirecrackerMemoryRuns,
            C::FirecrackerRounds,
            C::FirecrackerPmemDevice
        ]
    );
    // A binary that never listens fails the proof; a proof that boots a guest needs a kernel.
    let found = |capability| {
        answers
            .iter()
            .find(|(named, _)| *named == capability)
            .map(|(_, found)| found.clone())
            .unwrap()
    };
    let runs = found(C::FirecrackerMemoryRuns);
    assert!(!runs.present);
    assert!(runs.found.contains("did not listen"), "{runs}");
    for capability in [C::FirecrackerRounds, C::FirecrackerPmemDevice] {
        let booted = found(capability);
        assert!(!booted.present);
        assert!(booted.found.contains("names no kernel"), "{booted}");
    }
    // A failed answer is not kept, and the proofs' directories are gone.
    assert!(!proofs_dir.join("memory-runs.json").exists());
    assert!(!proofs_dir.join("memory-runs").exists());
}

#[test]
fn an_absent_kernel_precondition_answers_without_the_proof() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = runtime();
    let binary = exiting_binary(dir.path());
    let kernel = dir.path().join("vmlinux");
    fs::write(&kernel, b"kernel").unwrap();
    let proofs_dir = dir.path().join("p");
    let inputs = ProofInputs {
        binary: &binary,
        kernel: Some(&kernel),
        tools: None,
        dir: &proofs_dir,
        runtime: runtime.handle(),
        tap_queue: None,
    };
    let precondition = |capability: HostCapability| {
        if capability == C::FirecrackerPagemap {
            ProbeOutcome::absent("PAGEMAP_SCAN: Inappropriate ioctl for device")
        } else {
            ProbeOutcome::present("no kernel precondition")
        }
    };
    let answers = prove(&inputs, &[(C::FirecrackerPagemap, None)], &precondition);
    assert_eq!(
        answers,
        vec![(
            C::FirecrackerPagemap,
            ProbeOutcome::absent("PAGEMAP_SCAN: Inappropriate ioctl for device")
        )]
    );
    assert!(!proofs_dir.join("pagemap").exists(), "no proof ran");
}

#[test]
fn an_answer_that_held_is_kept_for_the_same_files_and_proved_again_for_others() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = runtime();
    let binary = exiting_binary(dir.path());
    let kernel = dir.path().join("vmlinux");
    let tools = dir.path().join("tools.erofs");
    fs::write(&kernel, b"kernel").unwrap();
    fs::write(&tools, b"tools").unwrap();
    let proofs_dir = dir.path().join("p");
    let inputs = ProofInputs {
        binary: &binary,
        kernel: Some(&kernel),
        tools: Some(&tools),
        dir: &proofs_dir,
        runtime: runtime.handle(),
        tap_queue: None,
    };
    // A proof that boots a guest keys its answer by the kernel and the tools drive too.
    let key = answer_key(&inputs, Some(&kernel)).unwrap();
    assert!(
        key.contains("vmlinux") && key.contains("tools.erofs"),
        "{key}"
    );
    assert!(!answer_key(&inputs, None).unwrap().contains("vmlinux"));
    proofs::keep_answer(
        &proofs_dir.join("rounds.json"),
        &KeptProof {
            key: key.clone(),
            proved: true,
            found: "two harvests read back".into(),
        },
    )
    .unwrap();
    let answers = prove(&inputs, &[(C::FirecrackerRounds, None)], &present);
    assert_eq!(
        answers,
        vec![(
            C::FirecrackerRounds,
            ProbeOutcome::present("kept: two harvests read back")
        )]
    );
    // A kept failure is not taken: the proof runs again.
    proofs::keep_answer(
        &proofs_dir.join("rounds.json"),
        &KeptProof {
            key: key.clone(),
            proved: false,
            found: "no written page".into(),
        },
    )
    .unwrap();
    let answers = prove(&inputs, &[(C::FirecrackerRounds, None)], &present);
    assert!(!answers[0].1.present);
    assert!(
        answers[0].1.found.contains("did not start"),
        "{}",
        answers[0].1
    );
    // Another kernel is another key: its answer is proved again.
    fs::write(&kernel, b"another kernel").unwrap();
    assert_ne!(answer_key(&inputs, Some(&kernel)).unwrap(), key);
    // An unreadable binary runs no proof.
    let missing = dir.path().join("missing");
    let inputs = ProofInputs {
        binary: &missing,
        ..inputs
    };
    let answers = prove(&inputs, &[(C::FirecrackerDiscard, None)], &present);
    assert!(
        answers[0].1.found.contains("unreadable"),
        "{}",
        answers[0].1
    );
}

#[test]
fn the_tap_queue_proof_needs_a_queue_and_fails_on_a_queue_that_cannot_be_made() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = runtime();
    let binary = exiting_binary(dir.path());
    let kernel = dir.path().join("vmlinux");
    fs::write(&kernel, b"kernel").unwrap();
    let proofs_dir = dir.path().join("p");
    let wanted = [(C::FirecrackerTapQueue, None)];
    let answer = |kernel: Option<&Path>, tap_queue: Option<TapQueueMaker>| {
        let inputs = ProofInputs {
            binary: &binary,
            kernel,
            tools: None,
            dir: &proofs_dir,
            runtime: runtime.handle(),
            tap_queue,
        };
        let answers = prove(&inputs, &wanted, &present);
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0].0, C::FirecrackerTapQueue);
        answers[0].1.clone()
    };
    let found = answer(None, None);
    assert!(!found.present);
    assert!(found.found.contains("makes no TAP queue"), "{found}");
    let found = answer(Some(&kernel), None);
    assert!(!found.present);
    assert!(found.found.contains("makes no TAP queue"), "{found}");
    let found = answer(
        Some(&kernel),
        Some(|_| Err("TAP devices are not supported".to_owned())),
    );
    assert!(!found.present);
    assert!(found.found.contains("not supported"), "{found}");
    // A queue the binary never takes: its VMM does not listen.
    let found = answer(
        Some(&kernel),
        Some(|_| {
            fs::File::open("/dev/null")
                .map(std::os::fd::OwnedFd::from)
                .map_err(|error| error.to_string())
        }),
    );
    assert!(!found.present);
    assert!(found.found.contains("did not listen"), "{found}");
    assert!(!proofs_dir.join("tap-queue.json").exists());
}
