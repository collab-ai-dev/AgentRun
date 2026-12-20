use super::*;

#[test]
fn a_proc_field_is_read_in_kib() {
    let text = "MemTotal:       16303428 kB\nMemAvailable:    9000000 kB\nThreads:\t12\n";
    assert_eq!(field_kib(text, "MemTotal"), Some(16_303_428));
    assert_eq!(field_kib(text, "MemAvailable"), Some(9_000_000));
    assert_eq!(field_kib(text, "Threads"), Some(12));
    assert_eq!(
        field_kib(text, "Mem"),
        None,
        "a prefix of a key is not the key"
    );
}

#[test]
fn a_node_process_is_named_by_its_form() {
    assert_eq!(
        form_of(&["/usr/bin/agentrund", "--config", "/etc/agentrun/node.toml"]).as_deref(),
        Some("control")
    );
    assert_eq!(
        form_of(&["agentrund", "remote", "--config", "/c"]).as_deref(),
        Some("remote")
    );
    assert_eq!(
        form_of(&["agentrund", "--config", "/c", "--listen", "0.0.0.0:2666"]).as_deref(),
        Some("control")
    );
    assert_eq!(form_of(&["/usr/bin/agentrun", "remote"]), None);
}

#[test]
fn the_tlb_shootdowns_are_summed_over_the_cpus() {
    let text = "           CPU0       CPU1\n\
                 0:         36          0   IO-APIC   2-edge      timer\n\
                TLB:      1200        34   TLB shootdowns\n\
                ERR:          0\n";
    assert_eq!(tlb_shootdowns(text), Some(1234));
    assert_eq!(tlb_shootdowns("ERR: 0\n"), None);
}

#[test]
fn threads_count_together_by_their_name_less_its_number() {
    assert_eq!(thread_class("tokio-runtime-w"), "tokio-runtime-w");
    assert_eq!(thread_class("ublk-queue-12"), "ublk-queue");
    assert_eq!(thread_class("fault_loop_3"), "fault_loop");
    assert_eq!(thread_class("42"), "42", "a name of digits alone is kept");
    assert!(is_vcpu_thread("fc_vcpu 1"));
    assert!(is_vcpu_thread("vcpu0"));
    assert!(!is_vcpu_thread("fc_api"));
}

#[test]
fn a_vmm_is_known_by_the_program_it_was_started_as() {
    let argv = |words: &[&str]| {
        words
            .iter()
            .map(|word| (*word).to_owned())
            .collect::<Vec<_>>()
    };
    assert!(is_vmm(&argv(&[
        "/usr/local/bin/firecracker",
        "--api-sock",
        "/s"
    ])));
    assert!(is_vmm(&argv(&["cloud-hypervisor", "--api-socket", "/s"])));
    assert!(!is_vmm(&argv(&["/usr/bin/agentrund", "--firecracker"])));
    assert!(!is_vmm(&[]));
}
