use super::*;

#[test]
fn a_failed_accept_is_retried_after_10_ms_doubled_up_to_1_s() {
    assert_eq!(accept_pause(1), Duration::from_millis(10));
    assert_eq!(accept_pause(2), Duration::from_millis(20));
    assert_eq!(accept_pause(5), Duration::from_millis(160));
    assert_eq!(accept_pause(8), Duration::from_millis(1000));
    assert_eq!(accept_pause(100), Duration::from_millis(1000));
    assert_eq!(accept_pause(0), Duration::from_millis(10));
}

#[test]
fn the_ports_and_the_host() {
    assert_eq!((AGENT_PORT, FORWARD_PORT, HOST_CID), (1024, 1025, 2));
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_listener_binds_where_the_kernel_has_vsock() {
    // Linux only: AF_VSOCK exists only there, and only with the transport loaded; a host
    // without it refuses the family, which is all this test can see there.
    match VsockListener::bind(54_321) {
        Ok(listener) => assert_eq!(listener.port(), 54_321),
        Err(error) => assert!(error.raw_os_error().is_some(), "{error}"),
    }
}
