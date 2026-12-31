use super::*;
use crate::capability::HostCapability as C;

#[test]
fn a_kernel_or_binary_probe_is_its_own_answer() {
    let kernel = ProbeOutcome::present("tun opens");
    let proof = ProbeOutcome::absent("ignored");
    assert_eq!(
        combine(C::Tun, ProbeSource::Kernel, kernel.clone(), Some(&proof)),
        kernel
    );
    assert_eq!(
        combine(C::Firecracker, ProbeSource::Binary, kernel.clone(), None),
        kernel
    );
}

#[test]
fn a_proof_backed_probe_needs_its_proof() {
    let precondition = ProbeOutcome::present("no kernel precondition");
    let missing = combine(
        C::FirecrackerMemoryRuns,
        ProbeSource::Proof,
        precondition.clone(),
        None,
    );
    assert!(!missing.present);
    assert!(
        missing.found.starts_with("no proof ran: "),
        "{}",
        missing.found
    );
    let proof = ProbeOutcome::present("the VMM refused the file, not the field");
    assert_eq!(
        combine(
            C::FirecrackerMemoryRuns,
            ProbeSource::Proof,
            precondition,
            Some(&proof)
        ),
        proof
    );

    let tun = ProbeOutcome::present("/dev/net/tun opens");
    let started = ProbeOutcome::present("a VM started with an inherited TAP");
    assert_eq!(
        combine(
            C::FirecrackerTapQueue,
            ProbeSource::KernelAndProof,
            tun.clone(),
            Some(&started)
        ),
        ProbeOutcome::present("/dev/net/tun opens; a VM started with an inherited TAP")
    );
    let no_tun = ProbeOutcome::absent("/dev/net/tun: No such file or directory");
    assert_eq!(
        combine(
            C::FirecrackerTapQueue,
            ProbeSource::KernelAndProof,
            no_tun.clone(),
            Some(&started)
        ),
        no_tun
    );
    assert!(
        !combine(
            C::FirecrackerTapQueue,
            ProbeSource::KernelAndProof,
            tun,
            None
        )
        .present
    );
}

#[test]
fn the_context_defaults_name_the_usual_binaries() {
    let context = ProbeContext::default();
    assert_eq!(context.firecracker, PathBuf::from("firecracker"));
    assert_eq!(context.cgroup_root, PathBuf::from("/sys/fs/cgroup"));
    assert!(context.ipv4 && context.ipv6);
    let prober = HostProber::new(context.clone())
        .with_proof(C::FirecrackerRounds, ProbeOutcome::present("one harvest"));
    assert_eq!(prober.context(), &context);
    assert!(format!("{prober:?}").contains("FirecrackerRounds"));
}

#[cfg(not(target_os = "linux"))]
#[test]
fn off_linux_every_probe_answers_not_linux() {
    let prober = HostProber::new(ProbeContext::default())
        .with_proof(C::FirecrackerRounds, ProbeOutcome::present("one harvest"));
    for &capability in HostCapability::ALL {
        assert_eq!(
            prober.probe(capability),
            ProbeOutcome::not_linux(),
            "{capability}"
        );
    }
    assert!(prober.warnings().is_empty());
    let report = crate::DoctorReport::run(&prober, &[(C::Kvm, None)], &[]);
    assert!(!report.passed());
    assert!(report.row(C::Kvm).unwrap().refused);
    // No precondition holds off Linux, so no proof runs.
    assert_eq!(
        prober.precondition(C::FirecrackerPagemap),
        ProbeOutcome::not_linux()
    );
}

/// On Linux a capability whose answer is its proof alone has nothing to probe first, and one
/// whose answer needs a kernel precondition first gives that precondition whatever proof it
/// was handed.
#[cfg(target_os = "linux")]
#[test]
fn a_precondition_is_the_kernel_part_alone() {
    let prober = HostProber::new(ProbeContext::default())
        .with_proof(C::FirecrackerRounds, ProbeOutcome::absent("no harvest"))
        .with_proof(C::FirecrackerPagemap, ProbeOutcome::present("one harvest"));
    assert_eq!(
        prober.precondition(C::FirecrackerRounds),
        ProbeOutcome::present("no kernel precondition")
    );
    let pagemap = prober.precondition(C::FirecrackerPagemap);
    assert!(
        pagemap.found.to_ascii_lowercase().contains("pagemap"),
        "{pagemap}"
    );
    assert!(!pagemap.found.contains("one harvest"), "{pagemap}");
}
