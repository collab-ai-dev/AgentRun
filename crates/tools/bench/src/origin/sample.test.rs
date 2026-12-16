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
