use super::*;
use crate::testhost::World;

fn line(s: &[u8]) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
    shebang(s)
        .unwrap_or_else(|e| panic!("{e}"))
        .map(|l| (l.interp, l.arg))
}

#[test]
fn shebang_parsing() {
    assert_eq!(line(b"\x7fELF"), None);
    assert_eq!(line(b"#!/bin/sh\n"), Some((b"/bin/sh".to_vec(), None)));
    assert_eq!(
        line(b"#!  /usr/bin/env  python3 -u \t\nprint()"),
        Some((b"/usr/bin/env".to_vec(), Some(b"python3 -u".to_vec())))
    );
    // A carriage return is part of the name.
    assert_eq!(line(b"#!/bin/sh\r\n"), Some((b"/bin/sh\r".to_vec(), None)));
    // Only spaces: a bad line.
    assert_eq!(shebang(b"#!   \n").map(|_| ()), Err(Errno::ENOEXEC));
    assert_eq!(shebang(b"#!\n").map(|_| ()), Err(Errno::ENOEXEC));
    // A short file with no newline: its end ends the name.
    assert_eq!(line(b"#!/bin/true"), Some((b"/bin/true".to_vec(), None)));
}

#[test]
fn a_line_past_256_bytes() {
    // No newline in the bytes: the name must end inside them.
    let mut head = b"#!/bin/sh ".to_vec();
    head.resize(SCRIPT_HEAD, b'x');
    assert_eq!(line(&head).map(|(i, _)| i), Some(b"/bin/sh".to_vec()));
    let mut long = b"#!/".to_vec();
    long.resize(SCRIPT_HEAD, b'a');
    assert_eq!(shebang(&long).map(|_| ()), Err(Errno::ENOEXEC));
    // A short file without a newline: the name ends at the file's end.
    assert_eq!(
        line(b"#!/bin/true\0\0"),
        Some((b"/bin/true".to_vec(), None))
    );
}

#[test]
fn the_budget_is_a_quarter_of_the_stack_within_its_bounds() {
    assert_eq!(budget(8 << 20), 2 << 20);
    assert_eq!(budget(64 << 20), 2 << 20);
    assert_eq!(budget(1 << 20), 256 << 10);
    assert_eq!(budget(64 << 10), 128 << 10);
    assert_eq!(budget(u64::MAX), 2 << 20);
}

#[test]
fn strings_across_pages_and_the_vector() {
    let world = World::new();
    let ctx = world.context();
    let space = world.space_of(&ctx);
    // A string that crosses a page.
    let at = 0x10_0ffa;
    space.poke(at, b"crossing\0");
    let mut r = UserReader::new(&ctx);
    assert_eq!(
        r.string(at, STRING_MAX, Errno::E2BIG).unwrap_or_default(),
        b"crossing"
    );
    // Too long for its bound.
    assert_eq!(
        r.string(at, 4, Errno::ENAMETOOLONG),
        Err(Errno::ENAMETOOLONG)
    );
    // A vector of two, with its costs.
    space.poke(0x20_0000, b"a\0bc\0");
    let mut v = Vec::new();
    v.extend_from_slice(&0x20_0000u64.to_le_bytes());
    v.extend_from_slice(&0x20_0002u64.to_le_bytes());
    v.extend_from_slice(&0u64.to_le_bytes());
    space.poke(0x30_0000, &v);
    let mut room = 100;
    let mut r = UserReader::new(&ctx);
    let got = r.vector(0x30_0000, &mut room).unwrap_or_default();
    assert_eq!(got, [b"a".to_vec(), b"bc".to_vec()]);
    assert_eq!(room, 100 - 10 - 11);
    let mut tight = 15;
    assert_eq!(r.vector(0x30_0000, &mut tight), Err(Errno::E2BIG));
    // A fault.
    space.fault_at(0x40_0000);
    assert_eq!(r.word(0x40_0000), Err(Errno::EFAULT));
}
