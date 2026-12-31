use std::net::Ipv4Addr;

use agentrun_guest_wire::BootArguments;
use agentrun_guest_wire::boot::NetworkAddress;

use super::*;

fn dual() -> NetworkArguments {
    NetworkArguments {
        mtu: 1500,
        gateway_mac: [2, 0, 0, 0, 0, 1],
        ipv4: Some(NetworkAddress {
            address: IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2)),
            prefix: 30,
            gateway: IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
        }),
        ipv6: Some(NetworkAddress {
            address: "fd00::2".parse().unwrap(),
            prefix: 64,
            gateway: "fd00::1".parse().unwrap(),
        }),
        dns: Some(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))),
    }
}

#[test]
fn with_no_network_only_the_host_name_and_loopback() {
    assert_eq!(
        plan(None),
        vec![
            NetStep::HostName("sandbox"),
            NetStep::Link("lo", LinkChange::Up)
        ]
    );
}

#[test]
fn the_steps_follow_their_fixed_order() {
    let network = dual();
    let v4 = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2));
    let v4_gateway = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
    let v6: IpAddr = "fd00::2".parse().unwrap();
    let v6_gateway: IpAddr = "fd00::1".parse().unwrap();
    assert_eq!(
        plan(Some(&network)),
        vec![
            NetStep::HostName("sandbox"),
            NetStep::Link("lo", LinkChange::Up),
            NetStep::Link("eth0", LinkChange::Mtu(1500)),
            // What the kernel reads as the link comes up is set before: the link-local address
            // follows the MAC and is not looked for, and no router is asked for.
            NetStep::Link("eth0", LinkChange::Eui64),
            NetStep::Sysctl("net/ipv6/conf/eth0/accept_dad".to_string(), "0"),
            NetStep::Sysctl("net/ipv6/conf/eth0/accept_ra".to_string(), "0"),
            NetStep::Link("eth0", LinkChange::Up),
            NetStep::Address(v4, 30, false),
            NetStep::Neighbour(v4_gateway, [2, 0, 0, 0, 0, 1]),
            NetStep::DefaultRoute(v4_gateway),
            NetStep::Address(v6, 64, true),
            NetStep::Neighbour(v6_gateway, [2, 0, 0, 0, 0, 1]),
            NetStep::DefaultRoute(v6_gateway),
            NetStep::Resolver("nameserver 10.0.0.1\noptions attempts:2 timeout:2\n".to_string()),
        ]
    );
}

#[test]
fn an_ipv4_network_takes_no_ipv6_step() {
    let boot = BootArguments::parse(
        "agentrun_root=/dev/vda agentrun_lower=/dev/vdb agentrun_net_v1_mtu=9000 \
         agentrun_net_v1_gateway_mac=02:00:00:00:00:01 agentrun_net_v1_ipv4=10.0.0.2/30,10.0.0.1",
    )
    .unwrap();
    let steps = plan(boot.network.as_ref());
    assert!(!steps.iter().any(|step| matches!(
        step,
        NetStep::Sysctl(..) | NetStep::Link(_, LinkChange::Eui64) | NetStep::Resolver(_)
    )));
    assert!(steps.contains(&NetStep::Link("eth0", LinkChange::Mtu(9000))));
}

/// The capabilities of a sentry in the tenant's user namespace do not count in the guest's network
/// namespace, with a network or without one.
#[test]
fn a_tenant_in_a_user_namespace_may_bind_low_ports_and_ping() {
    let steps = |cmdline: &str| plan_of(&booted_with(cmdline));
    let granted = [
        NetStep::Sysctl("net/ipv4/ip_unprivileged_port_start".into(), "0"),
        NetStep::Sysctl("net/ipv4/ping_group_range".into(), "0 2147483647"),
    ];
    let with = steps("aspace=on agentrun_sentry_userns=on");
    assert_eq!(with[..2], plan(None));
    assert_eq!(with[2..], granted);
    for without in ["aspace=on", ""] {
        assert_eq!(steps(without), plan(None), "{without}");
    }
}

#[test]
fn link_changes_become_their_requests() {
    assert_eq!(link_request(2, LinkChange::Up).up, Some(true));
    assert_eq!(link_request(2, LinkChange::Mtu(1280)).mtu, Some(1280));
    assert_eq!(
        link_request(2, LinkChange::Eui64).ipv6_addr_gen_mode,
        Some(Ipv6AddrGenMode::Eui64)
    );
    assert_eq!(
        resolver("fd00::53".parse().unwrap()),
        "nameserver fd00::53\noptions attempts:2 timeout:2\n"
    );
}

#[cfg(not(target_os = "linux"))]
#[test]
fn the_network_init_is_refused_off_linux() {
    assert!(run(&plan(None), ResolverFile::default()).is_err());
}

#[test]
fn an_android_guest_is_given_back_its_neighbours_and_its_ipv6() {
    let both = dual();
    let mac = [2, 0, 0, 0, 0, 1];
    let neighbour = NetStep::Neighbour("10.0.0.1".parse().unwrap(), mac);
    // The address, final at once; the gateway; and a route that says it is a router's.
    let v6 = [
        NetStep::Address("fd00::2".parse().unwrap(), 64, true),
        NetStep::Neighbour("fd00::1".parse().unwrap(), mac),
        NetStep::AdvertisedDefaultRoute("fd00::1".parse().unwrap()),
    ];
    let mut all = vec![neighbour.clone()];
    all.extend(v6.clone());
    assert_eq!(restoration(&both), all);
    let v4_only = NetworkArguments { ipv6: None, ..both };
    assert_eq!(restoration(&v4_only), [neighbour]);
    let v6_only = NetworkArguments { ipv4: None, ..both };
    assert_eq!(restoration(&v6_only), v6);
    // Android tells whose a route is by its protocol: a router's is 9.
    let mut socket = kernel(|_| 0);
    run_over(&mut socket, &mut FakeSystem::default(), &v6).unwrap();
    let route = socket.transport().sent.last().unwrap();
    assert_eq!((route[4], route[16 + 5]), (24, 9));
}

/// The kernel's rtnetlink socket stood in for: link queries answer the index of a known link
/// (else `ENODEV`); every other request is acknowledged, or refused with the errno `refuse`
/// gives its message type.
struct FakeKernel {
    links: Vec<(&'static str, i32)>,
    refuse: fn(u16) -> i32,
    sent: Vec<Vec<u8>>,
    waiting: std::collections::VecDeque<Vec<u8>>,
}

fn reply(kind: u16, sequence: u32, body: &[u8]) -> Vec<u8> {
    let mut bytes = ((16 + body.len()) as u32).to_ne_bytes().to_vec();
    bytes.extend_from_slice(&kind.to_ne_bytes());
    bytes.extend_from_slice(&0u16.to_ne_bytes());
    bytes.extend_from_slice(&sequence.to_ne_bytes());
    bytes.extend_from_slice(&0u32.to_ne_bytes());
    bytes.extend_from_slice(body);
    bytes
}

impl agentrun_rtnl::Datagrams for FakeKernel {
    fn send(&mut self, message: &[u8]) -> std::io::Result<usize> {
        self.sent.push(message.to_vec());
        let kind = u16::from_ne_bytes([message[4], message[5]]);
        let sequence = u32::from_ne_bytes([message[8], message[9], message[10], message[11]]);
        let answer = if kind == 18 {
            // The query's name: the IFLA_IFNAME attribute after the 16-byte ifinfomsg.
            let name = &message[32 + 4..message.len()];
            let name = std::str::from_utf8(name).unwrap().trim_end_matches('\0');
            match self.links.iter().find(|(n, _)| *n == name) {
                Some((_, index)) => {
                    let mut body = vec![0u8; 4];
                    body.extend_from_slice(&index.to_ne_bytes());
                    body.extend_from_slice(&[0u8; 8]);
                    reply(16, sequence, &body)
                }
                None => reply(2, sequence, &(-19i32).to_ne_bytes()),
            }
        } else {
            reply(2, sequence, &(-(self.refuse)(kind)).to_ne_bytes())
        };
        self.waiting.push_back(answer);
        Ok(message.len())
    }

    fn receive(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let datagram = self
            .waiting
            .pop_front()
            .ok_or(std::io::ErrorKind::WouldBlock)?;
        buffer[..datagram.len()].copy_from_slice(&datagram);
        Ok(datagram.len())
    }
}

fn kernel(refuse: fn(u16) -> i32) -> agentrun_rtnl::NetlinkSocket<FakeKernel> {
    agentrun_rtnl::NetlinkSocket::over(FakeKernel {
        links: vec![("lo", 1), ("eth0", 2)],
        refuse,
        sent: Vec::new(),
        waiting: std::collections::VecDeque::new(),
    })
}

/// The host name, sysctls and resolver the init wrote, in order.
#[derive(Default)]
struct FakeSystem {
    wrote: Vec<String>,
    refuse_sysctls: bool,
}

impl NetSystem for FakeSystem {
    fn set_host_name(&mut self, name: &str) -> std::io::Result<()> {
        self.wrote.push(format!("hostname {name}"));
        Ok(())
    }

    fn write_sysctl(&mut self, key: &str, value: &str) -> std::io::Result<()> {
        if self.refuse_sysctls {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        self.wrote.push(format!("{key}={value}"));
        Ok(())
    }

    fn write_resolver(&mut self, text: &str) -> std::io::Result<()> {
        self.wrote.push(text.to_string());
        Ok(())
    }
}

/// The message types the socket sent, in order.
fn kinds(socket: &mut agentrun_rtnl::NetlinkSocket<FakeKernel>) -> Vec<u16> {
    socket
        .transport()
        .sent
        .iter()
        .map(|m| u16::from_ne_bytes([m[4], m[5]]))
        .collect()
}

#[test]
fn a_dual_stack_boot_runs_every_step_in_order_with_one_lookup_of_the_native_link() {
    let mut socket = kernel(|_| 0);
    let mut system = FakeSystem::default();
    run_over(&mut socket, &mut system, &plan(Some(&dual()))).unwrap();
    // RTM_GETLINK (18), RTM_NEWLINK (16), RTM_NEWADDR (20), RTM_NEWNEIGH (28), RTM_NEWROUTE (24).
    assert_eq!(
        kinds(&mut socket),
        [
            18, 16, // lo up
            18, 16, // eth0 MTU
            18, 16, // eth0 EUI-64
            18, 16, // eth0 up
            20, 28, 24, // IPv4: no new lookup
            20, 28, 24, // IPv6
        ]
    );
    assert_eq!(
        system.wrote,
        [
            "hostname sandbox".to_string(),
            "net/ipv6/conf/eth0/accept_dad=0".to_string(),
            "net/ipv6/conf/eth0/accept_ra=0".to_string(),
            resolver(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))),
        ]
    );
}

#[test]
fn the_address_steps_look_the_native_link_up_once_where_no_link_step_did() {
    let mut socket = kernel(|_| 0);
    let mut system = FakeSystem::default();
    run_over(&mut socket, &mut system, &restoration(&dual())).unwrap();
    assert_eq!(kinds(&mut socket), [18, 28, 20, 28, 24]);
}

#[test]
fn the_first_failed_step_stops_the_rest_and_names_itself() {
    // The neighbour is refused.
    let mut socket = kernel(|kind| if kind == 28 { 22 } else { 0 });
    let mut system = FakeSystem::default();
    let error = run_over(&mut socket, &mut system, &plan(Some(&dual()))).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("the gateway 10.0.0.1 as a neighbour"),
        "{error}"
    );
    assert_eq!(kinds(&mut socket).last(), Some(&28));
    assert_eq!(
        system.wrote,
        [
            "hostname sandbox",
            "net/ipv6/conf/eth0/accept_dad=0",
            "net/ipv6/conf/eth0/accept_ra=0",
        ],
        "no resolver after the failure"
    );

    // A missing link.
    let mut socket = kernel(|_| 0);
    socket.transport_mut().links.retain(|(n, _)| *n != "eth0");
    let error = run_over(
        &mut socket,
        &mut FakeSystem::default(),
        &plan(Some(&dual())),
    )
    .unwrap_err();
    assert!(error.to_string().contains("the index of eth0"), "{error}");

    // A sysctl that cannot be written.
    let mut system = FakeSystem {
        refuse_sysctls: true,
        ..FakeSystem::default()
    };
    let error = run_over(&mut kernel(|_| 0), &mut system, &plan(Some(&dual()))).unwrap_err();
    assert!(error.to_string().contains("accept_dad"), "{error}");
}

#[test]
fn the_resolver_file_replaces_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("elsewhere");
    std::fs::write(&target, "old").unwrap();
    let file = dir.path().join("resolv.conf");
    std::os::unix::fs::symlink(&target, &file).unwrap();
    replace_file(&file, b"nameserver 10.0.0.1\n").unwrap();
    assert!(
        !std::fs::symlink_metadata(&file)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(std::fs::read(&file).unwrap(), b"nameserver 10.0.0.1\n");
    assert_eq!(
        std::fs::read(&target).unwrap(),
        b"old",
        "the link's target is kept"
    );
}

/// The resolver file of the guest that `cmdline` boots.
fn booted_with(cmdline: &str) -> BootArguments {
    let boot = format!(
        "init=/agentrun/init agentrun_root=block:/dev/vdb agentrun_lower=/dev/vdc {cmdline}"
    );
    BootArguments::parse(&boot).unwrap()
}

fn resolver_of(cmdline: &str) -> ResolverFile {
    ResolverFile::of(&booted_with(cmdline))
}

/// A sentry guest's own root is read-only and has no `/etc`: a file written there would fail its
/// boot, and its workload would not see it.
#[test]
fn a_sentry_guest_s_resolver_file_is_in_the_tenant_s_tree() {
    assert_eq!(resolver_of(""), ResolverFile::default());
    let tree = |owner| ResolverFile {
        root: "/run/agentrun-tenant".to_owned(),
        owner,
    };
    assert_eq!(resolver_of("aspace=on"), tree(None));
    assert_eq!(
        resolver_of("aspace=on agentrun_sentry_userns=on"),
        tree(Some(100_000))
    );
}

#[test]
fn the_tree_s_resolver_file_is_written_within_the_tree() {
    use std::os::unix::fs::{MetadataExt, symlink};

    let dir = tempfile::tempdir().unwrap();
    let at = |path: &str| dir.path().join(path);
    // As the tests' own user, who may give a file to itself.
    let me = std::fs::metadata(dir.path()).unwrap().uid();
    let tree = |name: &str| ResolverFile {
        root: at(name).to_str().unwrap().to_owned(),
        owner: None,
    };
    for name in ["bare", "shipped", "linked", "outward"] {
        std::fs::create_dir(at(name)).unwrap();
    }

    // An image with no /etc gets one.
    tree("bare").write("one").unwrap();
    assert_eq!(std::fs::read(at("bare/etc/resolv.conf")).unwrap(), b"one");
    assert_eq!(std::fs::metadata(at("bare/etc")).unwrap().uid(), me);
    tree("bare").write("two").unwrap();
    assert_eq!(std::fs::read(at("bare/etc/resolv.conf")).unwrap(), b"two");

    // The file of an image is written, a link in its place is replaced.
    std::fs::create_dir(at("shipped/etc")).unwrap();
    std::fs::write(at("shipped/etc/resolv.conf"), "longer than the new text").unwrap();
    tree("shipped").write("new").unwrap();
    assert_eq!(
        std::fs::read(at("shipped/etc/resolv.conf")).unwrap(),
        b"new"
    );
    std::fs::create_dir(at("linked/etc")).unwrap();
    std::fs::write(at("secret"), "kept").unwrap();
    symlink(at("secret"), at("linked/etc/resolv.conf")).unwrap();
    tree("linked").write("new").unwrap();
    assert_eq!(std::fs::read(at("linked/etc/resolv.conf")).unwrap(), b"new");
    assert_eq!(std::fs::read(at("secret")).unwrap(), b"kept");

    // An /etc that is a link could lead out of the tree: nothing is written.
    std::fs::create_dir(at("host-etc")).unwrap();
    symlink(at("host-etc"), at("outward/etc")).unwrap();
    tree("outward").write("new").unwrap();
    assert!(!at("host-etc/resolv.conf").exists());
}
