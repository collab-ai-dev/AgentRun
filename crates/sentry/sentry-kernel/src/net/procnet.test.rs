use super::*;
use crate::net::addr::MARK;
use crate::testhost::World;

const HEADER: &[u8] = b"Num       RefCount Protocol Flags    Type St Inode Path\n";

fn line(inode: u32, path: &[u8]) -> Vec<u8> {
    let mut l =
        format!("0000000000000000: 00000002 00000000 00010000 0001 01 {inode:5}").into_bytes();
    if !path.is_empty() {
        l.push(b' ');
        l.extend_from_slice(path);
    }
    l.push(b'\n');
    l
}

/// The guest address of a path, and of an abstract name.
fn path(p: &[u8]) -> Vec<u8> {
    crate::net::addr::path_address(p)
}

fn abstract_name(name: &[u8], ns_tag: u32, made: bool) -> Vec<u8> {
    crate::net::addr::guest_abstract(name, ns_tag, made).unwrap()
}

/// The guest's line of a socket, with an address of the kernel's.
fn guest_line(inode: u32, name: &[u8], registry: &Registry) -> Vec<u8> {
    let mut l = line(inode, &unix_socket(name, registry).printed);
    l[..16].copy_from_slice(b"00000000c0ffee01");
    l
}

#[test]
fn the_unix_table_shows_the_tenants_names_and_hides_every_other() {
    let registry = Registry::default();
    let given = b"/proc/self/fd/12/app.sock";
    registry.add_path(given.to_vec(), b"/run/app.sock".to_vec());
    let sockets: [(u32, Vec<u8>, bool); 7] = [
        (100, vec![1, 0], true),
        (101, path(given), true),
        // The sentry's own.
        (102, path(b"/run/agentrun/control.sock"), false),
        (103, abstract_name(b"plain", 0, false), true),
        (
            104,
            abstract_name(&[&MARK[..], b"x"].concat(), 0, false),
            true,
        ),
        // Of a namespace a process made.
        (105, abstract_name(b"other", 5, true), false),
        // Carried in by the launcher, which gave no name for its path.
        (106, path(b"/host/secret.sock"), true),
    ];
    let mut text = HEADER.to_vec();
    let mut held = BTreeMap::new();
    for (inode, name, known) in &sockets {
        text.extend(guest_line(*inode, name, &registry));
        if *known {
            held.insert(u64::from(*inode), unix_socket(name, &registry));
        }
    }
    // A record the guest's table does not have.
    held.insert(999, UnixSocket::default());
    let mut want = HEADER.to_vec();
    want.extend(line(100, b""));
    want.extend(line(101, b"/run/app.sock"));
    want.extend(line(103, b"@plain"));
    want.extend(line(104, &[&b"@"[..], &MARK, b"x"].concat()));
    let out = unix_table(&text, &held);
    assert_eq!(
        String::from_utf8_lossy(&out),
        String::from_utf8_lossy(&want)
    );
    assert!(unix_table(b"", &held).is_empty());
}

#[test]
fn a_name_with_line_ends_makes_no_line_of_its_own() {
    let registry = Registry::default();
    let forged = [
        b"x\n".to_vec(),
        line(7, b"/run/docker.sock"),
        line(8, b"/run/other.sock"),
    ]
    .concat();
    let name = abstract_name(&forged[..80], 0, false);
    let other = abstract_name(b"other", 0, false);
    let mut held = BTreeMap::new();
    let mut text = HEADER.to_vec();
    for (inode, name) in [(5, &name), (7, &other)] {
        text.extend(guest_line(inode, name, &registry));
        held.insert(u64::from(inode), unix_socket(name, &registry));
    }
    // A connection of the first that nobody accepted shows its name too, and has no record.
    text.extend(guest_line(6, &name, &registry));
    let out = String::from_utf8(unix_table(&text, &held)).unwrap();
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 3, "{out}");
    assert!(lines[1].contains("@x\\012"), "{out}");
    assert!(lines[2].ends_with(" 7 @other"), "{out}");
}

#[test]
fn a_path_with_spaces_stays_whole() {
    let registry = Registry::default();
    registry.add_path(b"/proc/self/fd/9/a b".to_vec(), b"/tmp/a b".to_vec());
    let name = path(b"/proc/self/fd/9/a b");
    let mut text = HEADER.to_vec();
    text.extend(guest_line(7, &name, &registry));
    let held = BTreeMap::from([(7, unix_socket(&name, &registry))]);
    assert!(unix_table(&text, &held).ends_with(b" /tmp/a b\n"));
}

#[test]
fn the_records_are_the_sockets_processes_hold_in_the_namespace() {
    use crate::net::{calls, set_namespace};
    let world = World::new();
    let mut ctx = world.context();
    let mut made = world.context();
    let socket = |ctx: &mut crate::context::ThreadContext, family: i32| {
        ctx.regs.set_args([family as u64, 1, 0, 0, 0, 0]);
        calls::socket(ctx).unwrap()
    };
    socket(&mut ctx, AF_UNIX);
    socket(&mut ctx, crate::net::consts::AF_INET);
    let ns = crate::net::new_namespace(&world.kernel, None).unwrap();
    drop(set_namespace(&made.thread, Arc::clone(&ns)));
    socket(&mut made, AF_UNIX);
    socket(&mut made, AF_UNIX);
    let count = |ns| unix_sockets(&world.kernel, ns).len();
    assert_eq!((count(&world.kernel.net.first), count(&ns)), (1, 2));
}

#[test]
fn the_tables_in_a_hash_s_order_are_sorted_and_show_no_address() {
    let netlink = "sk               Eth Pid        Groups   Rmem     Wmem     Dump  Locks    Drops    Inode\n\
         00000000deadbeef 15  7          00000000 0        0        0     2        0        900     \n\
         0000000012345678 0   9          00000000 0        0        0     2        0        1200    \n\
         a line of another shape\n\
         00000000feedface 0   8          00000000 0        0        0     2        0        300     \n";
    let out = String::from_utf8(sorted(netlink.as_bytes(), 1, 9)).unwrap();
    let rows: Vec<Vec<&str>> = out
        .lines()
        .skip(1)
        .map(|l| l.split_whitespace().collect())
        .collect();
    let zeros = "0000000000000000";
    assert_eq!((rows[0][0], rows[0][2]), (zeros, "8"));
    assert_eq!((rows[1][0], rows[1][2]), (zeros, "9"));
    assert_eq!((rows[2][0], rows[2][2]), (zeros, "7"));
    assert_eq!(rows[3][1], "line");
    assert_eq!(out.len(), netlink.len());
    // The protocol of a packet socket is hexadecimal.
    let packet = "sk       RefCnt Type Proto  Iface R Rmem   User   Inode\n\
         00000000deadbeef 3      3    88cc   2     1 0      0      50    \n\
         0000000012345678 3      3    0003   2     1 0      0      70    \n";
    let out = String::from_utf8(sorted(packet.as_bytes(), 3, 8)).unwrap();
    let kinds: Vec<&str> = out
        .lines()
        .skip(1)
        .filter_map(|l| l.split_whitespace().nth(3))
        .collect();
    assert_eq!(kinds, ["0003", "88cc"]);
    assert!(!out.contains("deadbeef") && !out.contains("12345678"));
}

#[test]
fn a_socket_table_shows_no_address() {
    let tcp = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
         \x20  0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 4242 1 00000000abcdef01 100 0 0 10 0\n\
         \x20  1: 0100007F:1F91 0100007F:9C40 06 00000000:00000000 03:00000F9F 00000000     0        0 0 3 00000000abcdef02\n";
    let mut out = tcp.as_bytes().to_vec();
    zero_addresses(&mut out, 11);
    let want = tcp
        .replace("00000000abcdef01", "0000000000000000")
        .replace("00000000abcdef02", "0000000000000000");
    assert_eq!(String::from_utf8(out).unwrap(), want);
}

#[test]
fn a_made_namespace_has_no_net_file() {
    let world = World::new();
    let first = Arc::clone(&world.kernel.net.first);
    assert_eq!(names(&first).len(), PASSED.len() + 1);
    assert_eq!(find(&first, b"tcp"), Ok("tcp"));
    assert_eq!(find(&first, b"unix"), Ok(UNIX));
    assert_eq!(find(&first, b"ptype"), Err(Errno::ENOENT));
    let made = crate::net::new_namespace(&world.kernel, None).unwrap();
    assert!(names(&made).is_empty());
    assert_eq!(find(&made, b"tcp"), Err(Errno::ENOENT));
    assert_eq!(render(&world.kernel, &made, "tcp"), Err(Errno::ENOENT));
}
