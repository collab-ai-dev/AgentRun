#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn the_ruleset_attribute_grows_with_the_abi() {
    assert_eq!(attr_size(3), 8);
    assert_eq!(attr_size(4), 16);
    assert_eq!(attr_size(5), 16);
    assert_eq!(attr_size(6), 24);
    assert_eq!(attr_size(7), 24);
    assert_eq!(std::mem::size_of::<RulesetAttr>(), 24);
    assert_eq!(std::mem::size_of::<PathBeneath>(), 12);
}

#[test]
fn every_step_of_the_child_has_a_name() {
    for step in STEP_MASK..=STEP_EXEC {
        assert_ne!(step_name(step), "an unknown step", "{step}");
    }
    assert_eq!(step_name(0), "an unknown step");
}

/// The ruleset is this thread's alone, and it ends with it.
#[test]
fn a_vmm_s_ruleset_leaves_it_its_unix_sockets_and_no_tcp() {
    use std::io::ErrorKind::PermissionDenied;
    use std::net::{TcpListener, TcpStream};
    use std::os::unix::net::{UnixListener, UnixStream};

    use crate::jail::ruleset::{RulesetInputs, negotiate};

    let Some(abi) = landlock_abi().ok().and_then(|abi| negotiate(abi).ok()) else {
        eprintln!("skipped: the kernel has no Landlock of ABI 4");
        return;
    };
    let run = tempfile::tempdir().unwrap();
    std::fs::create_dir(run.path().join("vmm")).unwrap();
    let plan = RulesetPlan::new(
        abi,
        &RulesetInputs {
            run_dir: run.path().to_path_buf(),
            ..RulesetInputs::default()
        },
    );
    let outside = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let outside = outside.local_addr().unwrap();
    let socket = run.path().join("vmm/api.sock");
    let held = std::thread::spawn(move || {
        restrict_self(&plan).unwrap();
        for denied in [
            TcpStream::connect(outside).unwrap_err(),
            TcpListener::bind(("127.0.0.1", 0)).unwrap_err(),
        ] {
            assert_eq!(denied.kind(), PermissionDenied, "{denied}");
        }
        let _listener = UnixListener::bind(&socket).unwrap();
        UnixStream::connect(&socket).unwrap();
    });
    held.join().unwrap();
}
