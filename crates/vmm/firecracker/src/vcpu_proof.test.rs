use super::ThreadPlacement;

fn placement(vcpus: &[u32], others: &[u32], child: &[u32]) -> ThreadPlacement {
    ThreadPlacement {
        vcpus: vcpus.iter().copied().collect(),
        others: others.iter().copied().collect(),
        child: child.iter().copied().collect(),
    }
}

#[test]
fn both_vcpu_threads_in_the_child_and_no_other_prove_it() {
    let found = placement(&[11, 12], &[10, 13], &[11, 12]).verdict(2);
    assert!(found.is_ok(), "{found:?}");
    // A kernel worker KVM starts from a vCPU thread may share the child.
    assert!(
        placement(&[11, 12], &[10], &[11, 12, 40])
            .verdict(2)
            .is_ok()
    );
}

#[test]
fn a_vcpu_outside_the_child_or_another_vmm_thread_in_it_fails_it() {
    let outside = placement(&[11, 12], &[10], &[11]).verdict(2).unwrap_err();
    assert!(outside.contains("outside"), "{outside}");
    let stray = placement(&[11, 12], &[10], &[10, 11, 12])
        .verdict(2)
        .unwrap_err();
    assert!(stray.contains("no vCPU"), "{stray}");
    let missing = placement(&[11], &[10], &[11]).verdict(2).unwrap_err();
    assert!(missing.contains("1 vCPU threads"), "{missing}");
}
