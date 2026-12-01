use super::*;

#[test]
fn the_system_text_drops_the_os_error_number() {
    let error = std::io::Error::from_raw_os_error(2);
    assert_eq!(system_text(&error), "No such file or directory");
    assert_eq!(errno_text(20), "Not a directory");
    let custom = std::io::Error::other("plain");
    assert_eq!(system_text(&custom), "plain");
}

#[test]
fn each_kind_writes_its_message_alone() {
    assert_eq!(usage("bad").to_string(), "bad");
    assert_eq!(missing("c1").to_string(), "container c1 does not exist");
    assert_eq!(sentry("closed").to_string(), "the sentry: closed");
    let e = io("open /dev/aspace", std::io::Error::from_raw_os_error(2));
    assert_eq!(e.to_string(), "open /dev/aspace: No such file or directory");
    assert!(!usage("x").reaches_log());
    assert!(refused("x").reaches_log());
}
