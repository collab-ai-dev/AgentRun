use super::*;

#[test]
fn a_program_is_looked_for_by_its_name() {
    for (program, what) in [
        ("agentrund", Some("node")),
        ("cloud-hypervisor", Some("vmm")),
        ("rustc", Some("build")),
        ("agentrun-bench-density", Some("bench")),
        ("bash", None),
        ("agentrun", None),
    ] {
        assert_eq!(foreign_kind(program), what, "{program}");
    }
}

#[test]
fn compilers_count_by_what_they_used_since_the_last_reading() {
    let before = AHashMap::from([(1, 5_000), (2, 100)]);
    // One stood still, one ran for eight seconds, one came and ran for four.
    let now = AHashMap::from([(1, 5_000), (2, 900), (3, 400)]);
    assert_eq!(cpus_used(&before, &now, 10.0), 1.2);
    assert_eq!(cpus_used(&now, &now, 10.0), 0.0);
}

#[test]
fn a_wait_is_the_growth_of_the_wait_over_the_growth_of_the_run() {
    assert_eq!(schedstat("1000 20 3\n"), Some((1_000, 20)));
    assert_eq!(schedstat(""), None);
    let second = 1_000_000_000;
    let before = VcpuTimes(BTreeMap::from([(7, (1_000, 500)), (8, (0, 0))]), 0);
    let now = VcpuTimes(
        BTreeMap::from([
            (7, (1_000 + second, 500 + second / 10)),
            (8, (0, 0)),
            // A vCPU that came since has no growth yet.
            (9, (5 * second, 5 * second)),
        ]),
        2 * second,
    );
    let wait = now.since(&before);
    assert_eq!(
        (wait.vcpus, wait.ran_cpus, wait.waited_cpus),
        (1, 0.5, 0.05)
    );
    assert_eq!(wait.wait_percent, Some(10.0));
    assert_eq!(wait.wait_percent_p99, Some(10.0));
}

#[test]
fn a_kernel_that_does_not_count_the_wait_is_no_wait_of_zero() {
    let none = VcpuTimes(BTreeMap::from([(7, (0, 0))]), 1);
    assert_eq!(none.since(&none).wait_percent, None);
}
