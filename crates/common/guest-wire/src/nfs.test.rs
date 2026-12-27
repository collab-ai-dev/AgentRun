use super::*;

#[test]
fn a_cached_mount_s_options_follow_its_bound() {
    let mut bounded = NfsMount {
        name: "work".into(),
        guest_path: "/work".into(),
        server: "169.254.0.21".into(),
        port: 2049,
        read_only: false,
        cache: true,
        cache_secs: None,
        cache_lookups: None,
    };
    assert!(
        live_options(&bounded).ends_with(LIVE_CACHED),
        "no bound keeps the defaults"
    );
    bounded.cache_secs = Some(600);
    bounded.cache_lookups = Some(NfsCacheLookups::Positive);
    assert!(
        live_options(&bounded).ends_with(
            "acregmin=3,acregmax=600,acdirmin=30,acdirmax=600,lookupcache=positive,nocto"
        )
    );
    bounded.cache_secs = Some(2);
    bounded.cache_lookups = None;
    assert!(
        live_options(&bounded)
            .ends_with("acregmin=2,acregmax=2,acdirmin=2,acdirmax=2,lookupcache=all,nocto")
    );
}

#[test]
fn the_data_names_the_server_for_both_protocols() {
    let data = nfs_data("169.254.0.21".parse().unwrap(), 2050, "hard");
    assert_eq!(
        data,
        "vers=3,addr=169.254.0.21,proto=tcp,port=2050,mountaddr=169.254.0.21,mountvers=3,mountproto=tcp,mountport=2050,hard"
    );
    let six: IpAddr = "fd00::1".parse().unwrap();
    assert!(nfs_data(six, 2050, "hard").contains("proto=tcp6"));
    assert_eq!(nfs_source(six, "/exports"), "[fd00::1]:/exports");
}
