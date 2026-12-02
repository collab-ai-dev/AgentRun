use super::*;
use crate::net::addr::tag;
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

/// An abstract name as the guest's table shows it: `@`, then each NUL as `@`.
fn shown_abstract(name: &[u8]) -> Vec<u8> {
    let mut v = vec![b'@'];
    v.extend(name.iter().map(|&b| if b == 0 { b'@' } else { b }));
    v
}

#[test]
fn the_unix_table_shows_the_tenants_names_and_hides_every_other() {
    let registry = Registry::default();
    registry.add_path(
        b"/proc/self/fd/12/app.sock".to_vec(),
        b"/run/app.sock".to_vec(),
    );
    let mut first_tagged = tag(FIRST_ID).to_vec();
    first_tagged.extend_from_slice(b"marked");
    let mut made_tagged = tag(FIRST_ID + 5).to_vec();
    made_tagged.extend_from_slice(b"other");
    let mut text = HEADER.to_vec();
    text.extend(line(100, b""));
    text.extend(line(101, b"/proc/self/fd/12/app.sock"));
    text.extend(line(102, b"/run/agentrun/control.sock"));
    text.extend(line(103, b"@plain"));
    text.extend(line(104, &shown_abstract(&first_tagged)));
    text.extend(line(105, &shown_abstract(&made_tagged)));
    let out = rewrite_unix(&text, &registry);
    let mut want = HEADER.to_vec();
    want.extend(line(100, b""));
    want.extend(line(101, b"/run/app.sock"));
    want.extend(line(103, b"@plain"));
    want.extend(line(104, b"@marked"));
    assert_eq!(
        String::from_utf8_lossy(&out),
        String::from_utf8_lossy(&want)
    );
}

#[test]
fn a_path_with_spaces_stays_whole() {
    let registry = Registry::default();
    registry.add_path(b"/proc/self/fd/9/a b".to_vec(), b"/tmp/a b".to_vec());
    let mut text = HEADER.to_vec();
    text.extend(line(7, b"/proc/self/fd/9/a b"));
    let out = rewrite_unix(&text, &registry);
    assert!(
        out.ends_with(b" /tmp/a b\n"),
        "{}",
        String::from_utf8_lossy(&out)
    );
}

#[test]
fn a_made_namespace_has_no_net_file() {
    let world = World::new();
    let first = Arc::clone(&world.kernel.net.first);
    assert_eq!(names(&first).len(), PASSED.len() + 1);
    assert_eq!(find(&first, b"tcp"), Ok("tcp"));
    assert_eq!(find(&first, b"unix"), Ok(UNIX));
    assert_eq!(find(&first, b"ptype"), Err(Errno::ENOENT));
    let made = crate::net::new_namespace(&world.kernel).unwrap();
    assert!(names(&made).is_empty());
    assert_eq!(find(&made, b"tcp"), Err(Errno::ENOENT));
    assert_eq!(render(&world.kernel, &made, "tcp"), Err(Errno::ENOENT));
}

use std::sync::Arc;
