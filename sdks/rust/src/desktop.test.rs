use super::*;

const SANDBOX: &str = "ar1-t0a1b2c3-0000000000000000000000001-n0000001";

#[test]
fn a_new_grant_is_random_and_shows_no_password() {
    let sandbox = SandboxId::parse(SANDBOX).unwrap();
    let one = new_desktop_grant(&sandbox).unwrap();
    let two = new_desktop_grant(&sandbox).unwrap();
    assert_eq!(one.sandbox_id, SANDBOX);
    assert_ne!(one.grant_id, two.grant_id);
    assert_ne!(one.password, two.password);
    let shown = format!("{one:?}");
    assert!(!shown.contains(one.password.expose()), "{shown}");
}

#[test]
fn a_guest_s_words_are_one_line_without_terminal_controls() {
    assert_eq!(
        one_line("agentrun: no\r\n  such\tgrant\u{1b}[2J\u{7} \n"),
        "agentrun: no such grant[2J"
    );
}
