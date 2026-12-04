use std::fs;
use std::path::Path;
use std::time::Duration;

use agentrun_guest_wire::operations::SetOnlineVcpusRequest;

use super::{Cpus, parse_list};

/// A CPUs' directory of `possible` CPUs, `online` of them online. No kernel applies a write of a
/// CPU's `online` to the mask here.
fn cpus_dir(dir: &Path, possible: u32, online: &[u32]) {
    fs::write(dir.join("possible"), format!("0-{}\n", possible - 1)).unwrap();
    let list: Vec<String> = online.iter().map(u32::to_string).collect();
    fs::write(dir.join("online"), format!("{}\n", list.join(","))).unwrap();
    for cpu in 0..possible {
        fs::create_dir_all(dir.join(format!("cpu{cpu}"))).unwrap();
    }
}

#[test]
fn a_cpu_list_parses_ranges_and_single_cpus() {
    assert_eq!(
        parse_list("0-2,4\n")
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 4]
    );
    assert!(parse_list("").unwrap().is_empty());
    assert!(parse_list("3-1").is_err());
    assert!(parse_list("x").is_err());
}

#[test]
fn a_count_online_already_writes_nothing_and_answers_the_mask() {
    let dir = tempfile::tempdir().unwrap();
    cpus_dir(dir.path(), 4, &[0, 1]);
    let answer = Cpus::new(dir.path(), Duration::from_secs(1))
        .set_online(&SetOnlineVcpusRequest { count: 2 })
        .unwrap();
    assert_eq!((answer.online, answer.possible), (2, 4));
    assert!(!dir.path().join("cpu2").join("online").exists());
}

#[test]
fn a_write_that_the_kernel_never_applies_fails_rather_than_loops() {
    // The test's files take the write but the mask never changes, as a kernel that refused it.
    let dir = tempfile::tempdir().unwrap();
    cpus_dir(dir.path(), 4, &[0]);
    let error = Cpus::new(dir.path(), Duration::from_secs(1))
        .set_online(&SetOnlineVcpusRequest { count: 3 })
        .unwrap_err();
    assert!(error.message.contains("did not reach"), "{error:?}");
    // It onlined the lowest offline CPU first, never CPU 0.
    assert_eq!(
        fs::read_to_string(dir.path().join("cpu1").join("online")).unwrap(),
        "1"
    );
    assert!(!dir.path().join("cpu0").join("online").exists());
}

#[test]
fn a_count_outside_one_to_the_cpus_the_guest_has_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    cpus_dir(dir.path(), 2, &[0, 1]);
    let cpus = Cpus::new(dir.path(), Duration::from_secs(1));
    assert!(
        cpus.set_online(&SetOnlineVcpusRequest { count: 0 })
            .is_err()
    );
    assert!(
        cpus.set_online(&SetOnlineVcpusRequest { count: 3 })
            .is_err()
    );
    assert!(
        cpus.set_online(&SetOnlineVcpusRequest { count: 33 })
            .is_err()
    );
}
