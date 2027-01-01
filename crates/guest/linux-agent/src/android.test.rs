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

const V4: &str = "agentrun_net_v1_ipv4=10.0.0.2/30,10.0.0.1 \
                  agentrun_net_v1_gateway_mac=02:00:00:00:00:01 agentrun_net_v1_mtu=1500";
const V6: &str = "agentrun_net_v1_ipv6=2001:db8::2/126,2001:db8::1 \
                  agentrun_net_v1_gateway_mac=02:00:00:00:00:01 agentrun_net_v1_mtu=1500";
const BOTH: &str = "agentrun_net_v1_ipv4=10.0.0.2/30,10.0.0.1 \
                    agentrun_net_v1_ipv6=2001:db8::2/126,2001:db8::1 \
                    agentrun_net_v1_gateway_mac=02:00:00:00:00:01 agentrun_net_v1_mtu=1500";

#[test]
fn android_s_init_takes_the_fixed_arguments_then_an_ipv4_resolver() {
    let net = network(&format!("{V4} agentrun_net_v1_dns=10.0.0.1"));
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
    // Android's static network refuses an IPv6 resolver, and a count of none names nothing.
    for cmdline in [
        String::new(),
        V4.to_string(),
        format!("{BOTH} agentrun_net_v1_dns=2001:db8::53"),
        format!("{V6} agentrun_net_v1_dns=2001:db8::53"),
    ] {
        let args = init_arguments(network(&cmdline).as_ref());
        assert_eq!(args, FIXED_ARGUMENTS.map(String::from), "{cmdline}");
    }
}

#[test]
fn a_command_in_android_has_its_init_s_environment_under_the_exports() {
    let own = b"PATH=/system/bin\0FIRST_STAGE=1\0ANDROID_ROOT=/old\0no value\0EMPTY=\0";
    let export = |name: &str, value: &str| (name.to_string(), value.to_string());
    let environment = environment(
        own,
        &[
            export("ANDROID_ROOT", "/first"),
            export("ANDROID_DATA", "/data"),
            export("ANDROID_ROOT", "/system"),
        ],
    );
    let expected = [
        ("PATH", "/system/bin"),
        ("FIRST_STAGE", "1"),
        ("ANDROID_ROOT", "/system"),
        ("EMPTY", ""),
        ("ANDROID_DATA", "/data"),
    ]
    .map(|(name, value)| (OsString::from(name), OsString::from(value)));
    assert_eq!(environment, expected);
}

#[test]
fn a_record_names_a_process_by_its_pid_and_its_start() {
    let record = InitRecord {
        pid: 412,
        started: 1_890,
    };
    assert_eq!(InitRecord::parse(&record.text()), Some(record));
    for text in ["", "\n", "412\n", "412 soon\n", "412 1890 3\n"] {
        assert_eq!(InitRecord::parse(text), None, "{text:?}");
    }
    // The program's name may hold blanks and brackets.
    let stat = "412 (init (second) x) S 1 412 0 0 -1 4194560 2 0 0 0 5 6 0 0 20 0 1 0 1890 9 3";
    assert_eq!(started_at(stat), Some(1_890));
    assert_eq!(started_at("412 (init) S 1"), None);
    assert_eq!(started_at(""), None);
    assert_eq!(ended_text(1, 7), "exit code 7");
    // A reboot that Android asks for ends its init by a signal.
    assert_eq!(ended_text(2, 1), "signal 1");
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

/// A look at an Android that has booted.
fn booted(link: LinkKind) -> Look {
    Look {
        init_running: true,
        missing_for: Duration::ZERO,
        boot_completed: true,
        link,
        ipv6_restarted: false,
        solicited: false,
        default_route: false,
        serving: true,
    }
}

#[test]
fn a_boot_ends_with_its_init_and_is_not_over_before_android_says_so() {
    for link in [LinkKind::None, LinkKind::Ipv4, LinkKind::Ipv6Only] {
        let booting = Look {
            boot_completed: false,
            ipv6_restarted: true,
            default_route: true,
            ..booted(link)
        };
        assert_eq!(next_step(&booting), Step::Again);
        let missing = |missing_for| Look {
            init_running: false,
            missing_for,
            ..booting
        };
        assert_eq!(
            next_step(&missing(INIT_GRACE - Duration::from_millis(1))),
            Step::Again
        );
        assert_eq!(
            next_step(&missing(INIT_GRACE)),
            Step::End(Verdict::NeverCompletes)
        );
    }
    assert_eq!(
        next_step(&booted(LinkKind::None)),
        Step::End(Verdict::Ready)
    );
    assert_eq!(Verdict::Failed as u8, 3);
}

#[test]
fn an_ipv4_guest_is_written_to_once_android_s_own_setup_is_over() {
    assert_eq!(LinkKind::of(network(BOTH).as_ref()), LinkKind::Ipv4);
    assert_eq!(LinkKind::of(network(V4).as_ref()), LinkKind::Ipv4);
    assert_eq!(next_step(&booted(LinkKind::Ipv4)), Step::Again);
    let over = Look {
        default_route: true,
        ..booted(LinkKind::Ipv4)
    };
    assert_eq!(next_step(&over), Step::Restore);
}

#[test]
fn an_android_that_says_booted_is_not_ready_without_its_services() {
    for link in [LinkKind::None, LinkKind::Ipv4] {
        let look = Look {
            default_route: true,
            serving: false,
            ..booted(link)
        };
        assert_eq!(next_step(&look), Step::Again, "{link:?}");
    }
    assert!(is_registered("Service input: found\n", "input"));
    // The tool exits with 0 for these too.
    for answer in [
        "Service input: not found\n",
        "",
        "Service activity: found\n",
    ] {
        assert!(!is_registered(answer, "input"), "{answer:?}");
    }
}

#[test]
fn an_android_reads_the_guest_s_properties_before_the_image_s() {
    let image = b"ro.build.id=X\nservice.sf.prime_shader_cache=1\n";
    let text = String::from_utf8(properties(image, Some("angle"))).unwrap();
    // The image's line of the same name comes later, and wins.
    assert_eq!(
        text,
        "service.sf.prime_shader_cache=0\nro.hardware.egl=angle\nro.build.id=X\n\
         service.sf.prime_shader_cache=1\n"
    );
    // Where no driver is known, none is named.
    assert_eq!(
        properties(b"a=b\n", None),
        b"service.sf.prime_shader_cache=0\na=b\n"
    );
}

#[test]
fn the_opengl_driver_is_the_one_that_the_image_s_script_takes() {
    let named = |files: &[&str]| egl_driver(|path| files.contains(&path));
    let angle = "/vendor/lib64/egl/libEGL_angle.so";
    let swiftshader = "/vendor/lib64/egl/libEGL_swiftshader.so";
    assert_eq!(named(&[swiftshader, angle]), Some("angle"));
    let in_system = "/system/lib64/libEGL_angle.so";
    assert_eq!(named(&[swiftshader, in_system]), Some("angle"));
    assert_eq!(named(&[swiftshader]), Some("swiftshader"));
    assert_eq!(named(&["/vendor/lib64/egl/libEGL_emulation.so"]), None);
}

#[test]
fn an_ipv6_only_guest_asks_a_router_before_it_waits_for_the_route() {
    assert_eq!(LinkKind::of(network(V6).as_ref()), LinkKind::Ipv6Only);
    let look = booted(LinkKind::Ipv6Only);
    // Android clears what it is told before it has turned IPv6 off and on.
    assert_eq!(next_step(&look), Step::Again);
    let restarted = Look {
        ipv6_restarted: true,
        ..look
    };
    assert_eq!(next_step(&restarted), Step::Solicit);
    // It asks as soon as it can: its services take no less time for that.
    let unserved = |look: Look| Look {
        serving: false,
        ..look
    };
    assert_eq!(next_step(&unserved(restarted)), Step::Solicit);
    let solicited = Look {
        solicited: true,
        ..restarted
    };
    assert_eq!(next_step(&solicited), Step::Again);
    let routed = Look {
        default_route: true,
        ..solicited
    };
    assert_eq!(next_step(&routed), Step::End(Verdict::Ready));
    assert_eq!(next_step(&unserved(routed)), Step::Again);
    // A route from before the question is not Android's answer to it.
    let early = Look {
        solicited: false,
        ..routed
    };
    assert_eq!(next_step(&early), Step::Solicit);
}

#[test]
fn ipv6_is_back_once_the_link_takes_advertisements() {
    assert!(ipv6_restarted("2\n", "0\n"));
    assert!(!ipv6_restarted("0\n", "0\n"));
    assert!(!ipv6_restarted("2\n", "1\n"));
    assert!(!ipv6_restarted("", ""));
}

#[test]
fn a_solicitation_comes_from_no_address_under_a_right_checksum() {
    let packet = router_solicitation();
    // Version 6, eight bytes of ICMPv6, 255 hops, from `::` to every router; no option.
    assert_eq!(packet[..8], [0x60, 0, 0, 0, 0, 8, 58, 255]);
    assert_eq!(packet[8..24], [0; 16]);
    assert_eq!(packet[24..40], ALL_ROUTERS.octets());
    assert_eq!(packet[40..42], [133, 0]);
    assert_eq!(packet[44..], [0; 4]);
    // ff02 + 2 + 8 + 58 + 8500 is 1_8446, whose carry folds to 8447: its complement.
    assert_eq!(packet[42..44], 0x7bb8_u16.to_be_bytes());
    // Over a message that carries its sum, the sum is all ones.
    assert_eq!(icmpv6_checksum(&packet[8..40], &packet[40..]), 0);
}
