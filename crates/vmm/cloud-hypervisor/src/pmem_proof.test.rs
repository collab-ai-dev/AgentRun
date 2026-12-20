use std::os::unix::fs::PermissionsExt;

use super::*;

/// A fake VMM of `body`, run once before it is handed out: a fork another test thread made
/// while the script was open for writing holds it until its own exec, and an exec meanwhile
/// fails with `ETXTBSY`; once one succeeds nothing holds it.
fn script(dir: &Path, name: &str, body: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    fs::write(
        &path,
        format!("#!/bin/sh\n[ \"$1\" = --ready ] && exit 0\n{body}\n"),
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match Command::new(&path).arg("--ready").status() {
            Ok(status) => {
                assert!(status.success());
                return path;
            }
            Err(error)
                if error.raw_os_error() == Some(26 /* ETXTBSY */) && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("{}: {error}", path.display()),
        }
    }
}

#[test]
fn the_guest_mounts_its_root_read_only_with_dax_and_halts_when_its_init_ends() {
    for word in [
        "root=/dev/pmem0",
        "ro",
        "rootfstype=erofs",
        "rootflags=dax=always",
        "panic=0",
        "console=ttyS0",
    ] {
        assert!(
            BOOT_ARGS.split_whitespace().any(|arg| arg == word),
            "{word}"
        );
    }
}

#[test]
fn a_vmm_that_does_not_start_fails_the_proof() {
    let dir = tempfile::tempdir().unwrap();
    let tools = dir.path().join("tools.erofs");
    fs::write(&tools, b"").unwrap();
    let why = pmem_device(
        Path::new("/nonexistent/cloud-hypervisor"),
        Path::new("/nonexistent/vmlinux"),
        &tools,
        &dir.path().join("work"),
    )
    .unwrap_err();
    assert!(why.contains("did not start"), "{why}");
}

#[test]
fn the_mark_is_computed_not_named() {
    assert!(marked("[    0.4] erofs: ...\nagentrun-pmem-42\n"));
    assert!(!marked("agentrun-pmem-$((6*7))"));
    // Only a shell that ran can print it: the command line holds no literal mark.
    assert!(!marked(BOOT_ARGS));
    assert!(BOOT_ARGS.contains("rootflags=dax=always"));
    assert!(BOOT_ARGS.contains("root=/dev/pmem0 ro"));
}

#[test]
fn the_proof_needs_its_binary_kernel_and_tools_drive() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file");
    fs::write(&file, b"x").unwrap();
    let inputs = |binary, kernel, tools| PmemInputs {
        binary,
        kernel,
        tools,
        dir: dir.path(),
    };
    let found = prove(&inputs(None, Some(&file), Some(&file)));
    assert!(!found.present);
    assert!(
        found.found.contains("vmm.cloud_hv.binary"),
        "{}",
        found.found
    );
    let found = prove(&inputs(Some(&file), None, Some(&file)));
    assert!(
        found.found.contains("vmm.cloud_hv.kernel"),
        "{}",
        found.found
    );
    let found = prove(&inputs(Some(&file), Some(&file), None));
    assert!(found.found.contains("vmm.tools_drive"), "{}", found.found);
    let missing = dir.path().join("missing");
    let found = prove(&inputs(Some(&missing), Some(&file), Some(&file)));
    assert!(found.found.contains("unreadable"), "{}", found.found);
    assert!(!dir.path().join(KEPT_FILE).exists());
}

#[test]
fn a_failed_boot_keeps_no_answer_and_a_marked_one_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let kernel = dir.path().join("vmlinux");
    let tools = dir.path().join("tools.erofs");
    fs::write(&kernel, b"kernel").unwrap();
    fs::write(&tools, b"tools").unwrap();
    let proofs = dir.path().join("proofs");
    // A VMM that ends at once: no mark, nothing kept, its work directory gone.
    let exits = script(dir.path(), "exits", "echo refused >&2; exit 3");
    let inputs = PmemInputs {
        binary: Some(&exits),
        kernel: Some(&kernel),
        tools: Some(&tools),
        dir: &proofs,
    };
    let found = prove(&inputs);
    assert!(!found.present);
    assert!(found.found.contains("ended"), "{}", found.found);
    assert!(!proofs.join(KEPT_FILE).exists());
    assert!(!proofs.join(WORK_DIR).exists());
    // A VMM whose guest prints the mark on the serial file it is given, then keeps running:
    // the proof reads it, ends the VMM, and keeps its answer.
    let prints = script(
        dir.path(),
        "prints",
        "for a in \"$@\"; do case \"$a\" in file=*serial.log) echo agentrun-pmem-$((6*7)) > \
         \"${a#file=}\";; esac; done; exec sleep 30",
    );
    let inputs = PmemInputs {
        binary: Some(&prints),
        ..inputs
    };
    let started = Instant::now();
    let found = prove(&inputs);
    assert!(found.present, "{}", found.found);
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "the VMM was ended"
    );
    assert!(proofs.join(KEPT_FILE).exists());
    let kept = prove(&inputs);
    assert!(kept.found.starts_with("kept: "), "{}", kept.found);
}
