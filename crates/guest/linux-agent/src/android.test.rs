use std::time::Duration;

use agentrun_guest_wire::BootArguments;

use super::*;

fn network(cmdline: &str) -> Option<NetworkArguments> {
    BootArguments::parse(&format!(
        "agentrun_root=block:/dev/vdb agentrun_lower=/dev/vdc agentrun_android=1 {cmdline}"
    ))
    .unwrap()
    .network
}

#[test]
fn android_s_init_takes_the_fixed_arguments_then_the_resolvers() {
    let net = network(
        "agentrun_net_v1_ipv4=10.0.0.2/30,10.0.0.1 agentrun_net_v1_gateway_mac=02:00:00:00:00:01 \
         agentrun_net_v1_mtu=1500 agentrun_net_v1_dns=10.0.0.1",
    );
    let args = init_arguments(net.as_ref());
    assert_eq!(&args[..9], &FIXED_ARGUMENTS.map(String::from));
    assert_eq!(
        &args[9..],
        &[
            "androidboot.redroid_net_ndns=1",
            "androidboot.redroid_net_dns1=10.0.0.1"
        ]
        .map(String::from)
    );
    let none = init_arguments(None);
    assert_eq!(none.last().unwrap(), "androidboot.redroid_net_ndns=0");
    assert_eq!(none.len(), 10);
}

#[test]
fn exports_are_read_from_init_scripts_and_environ_files() {
    let rc = "# set up the global environment\non early-init\n    export ANDROID_BOOTLOGO 1\n    \
              export ANDROID_ROOT /system\n    export PATH /product/bin:/apex/com.android.runtime/bin\n\
              \n    exportnot this\n    setprop x y\n";
    assert_eq!(
        parse_exports(rc),
        vec![
            ("ANDROID_BOOTLOGO".to_string(), "1".to_string()),
            ("ANDROID_ROOT".to_string(), "/system".to_string()),
            (
                "PATH".to_string(),
                "/product/bin:/apex/com.android.runtime/bin".to_string()
            ),
        ]
    );
    let classpath = "export BOOTCLASSPATH /apex/a.jar:/apex/b.jar\nexport SYSTEMSERVERCLASSPATH /system/framework/services.jar\n";
    assert_eq!(parse_exports(classpath).len(), 2);
}

#[test]
fn only_a_default_route_in_the_link_s_own_table_counts() {
    let main_only = "default via 10.0.0.1 dev eth0\n10.0.0.0/30 dev eth0 proto kernel scope link src 10.0.0.2\n";
    assert!(!table_has_default(main_only, "eth0"));
    let main_named = "default via 10.0.0.1 dev eth0 table main\n";
    assert!(!table_has_default(main_named, "eth0"));
    let android = "default via 10.0.0.1 dev eth0 table eth0 proto static\nlocal 10.0.0.2 dev eth0 table local\n";
    assert!(table_has_default(android, "eth0"));
    let other_link = "default via 10.1.0.1 dev wlan0 table wlan0\n";
    assert!(!table_has_default(other_link, "eth0"));
}

#[test]
fn the_window_and_the_command_are_parsed() {
    assert_eq!(parse_ready_args(&[]).unwrap(), DEFAULT_WINDOW);
    assert_eq!(
        parse_ready_args(&["--for-ms".to_string(), "1500".to_string()]).unwrap(),
        Duration::from_millis(1500)
    );
    assert!(parse_ready_args(&["--for-ms".to_string(), "soon".to_string()]).is_err());
    assert!(parse_ready_args(&["--other".to_string()]).is_err());
    assert_eq!(
        parse_exec_args(&["--".to_string(), "getprop".to_string(), "x".to_string()]).unwrap(),
        vec!["getprop".to_string(), "x".to_string()]
    );
    assert!(parse_exec_args(&["getprop".to_string()]).is_err());
    assert!(parse_exec_args(&["--".to_string()]).is_err());
}

#[test]
fn the_verdict_follows_the_init_the_boot_and_the_route() {
    let look = Look {
        init_running: true,
        missing_for: Duration::ZERO,
        boot_completed: false,
        networked: true,
        default_route: false,
    };
    assert_eq!(judge(&look), None);
    assert_eq!(
        judge(&Look {
            boot_completed: true,
            ..look
        }),
        None
    );
    assert_eq!(
        judge(&Look {
            boot_completed: true,
            default_route: true,
            ..look
        }),
        Some(Verdict::Ready)
    );
    assert_eq!(
        judge(&Look {
            boot_completed: true,
            networked: false,
            ..look
        }),
        Some(Verdict::Ready)
    );
    let missing = Look {
        init_running: false,
        ..look
    };
    assert_eq!(
        judge(&Look {
            missing_for: Duration::from_secs(4),
            ..missing
        }),
        None
    );
    assert_eq!(
        judge(&Look {
            missing_for: INIT_GRACE,
            ..missing
        }),
        Some(Verdict::NeverCompletes)
    );
    assert_eq!(Verdict::Failed as u8, 3);
}

#[test]
fn a_router_solicitation_is_type_133() {
    assert_eq!(ROUTER_SOLICITATION[0], 133);
    assert_eq!(ROUTER_SOLICITATION.len(), 8);
}
