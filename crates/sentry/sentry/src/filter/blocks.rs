//! The block forms every program is built from. An argument check starts with the call number in
//! the accumulator and leaves it there when the number does not match; an argument is read as its
//! low 32-bit word.

use super::bpf::{ALLOW, Builder, JEQ, JSET, To, off_arg};

/// `SOCK_NONBLOCK | SOCK_CLOEXEC`, the only flags a socket's type may carry.
pub const SOCK_FLAGS: u32 = 0x800 | 0x8_0000;

/// "One of": `JEQ number` (else skip the body); load the argument; `AND mask`; one `JEQ value` for
/// each value, each jumping to the allow; refuse; allow. Size: 5 + values.
pub fn one_of(b: &mut Builder, nr: u32, arg: u32, mask: u32, values: &[u32], refuse: u32) {
    let skip = b.label();
    b.jump(JEQ, nr, To::Next, To::Label(skip));
    one_of_body(b, arg, mask, values, refuse);
    b.place(skip);
}

/// The body of a one-of, with no head: load; `AND`; the values; refuse; allow. Size: 4 + values.
pub fn one_of_body(b: &mut Builder, arg: u32, mask: u32, values: &[u32], refuse: u32) {
    let allow = b.label();
    b.load(off_arg(arg));
    b.and(mask);
    for &v in values {
        b.jump(JEQ, v, To::Label(allow), To::Next);
    }
    b.ret(refuse);
    b.place(allow);
    b.ret(ALLOW);
}

/// "No bit of": `JEQ number`; load the argument; `JSET forbidden` to refuse, else allow; refuse;
/// allow. Size: 5.
pub fn no_bit_of(b: &mut Builder, nr: u32, arg: u32, forbidden: u32, refuse: u32) {
    let skip = b.label();
    let allow = b.label();
    b.jump(JEQ, nr, To::Next, To::Label(skip));
    b.load(off_arg(arg));
    b.jump(JSET, forbidden, To::Next, To::Label(allow));
    b.ret(refuse);
    b.place(allow);
    b.ret(ALLOW);
    b.place(skip);
}

/// One kind of socket: a family, a type, and its protocols (`None`: any protocol).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SocketKind {
    pub family: u32,
    pub ty: u32,
    pub protocols: Option<&'static [u32]>,
}

/// The `socket` form: `JEQ number`; for each kind: load argument 0, `JEQ family` (else the next
/// kind), load argument 1, `AND` away the two flags, `JEQ type` (else the next kind), then allow,
/// or a one-of body on argument 2 over the kind's protocols; a final refuse.
pub fn socket(b: &mut Builder, nr: u32, kinds: &[SocketKind], refuse: u32) {
    let skip = b.label();
    b.jump(JEQ, nr, To::Next, To::Label(skip));
    for kind in kinds {
        let next = b.label();
        b.load(off_arg(0));
        b.jump(JEQ, kind.family, To::Next, To::Label(next));
        b.load(off_arg(1));
        b.and(!SOCK_FLAGS);
        b.jump(JEQ, kind.ty, To::Next, To::Label(next));
        match kind.protocols {
            None => b.ret(ALLOW),
            Some(p) => one_of_body(b, 2, u32::MAX, p, refuse),
        }
        b.place(next);
    }
    b.ret(refuse);
    b.place(skip);
}

/// The options form: `JEQ number`; for each level in rising order: load argument 1, `JEQ level`
/// (else the next level), a one-of body on argument 2 over the level's names; a final refuse.
pub fn options(b: &mut Builder, nr: u32, levels: &[(i32, Vec<i32>)], refuse: u32) {
    let skip = b.label();
    b.jump(JEQ, nr, To::Next, To::Label(skip));
    for (level, names) in levels {
        let next = b.label();
        b.load(off_arg(1));
        b.jump(JEQ, *level as u32, To::Next, To::Label(next));
        let names: Vec<u32> = names.iter().map(|&n| n as u32).collect();
        one_of_body(b, 2, u32::MAX, &names, refuse);
        b.place(next);
    }
    b.ret(refuse);
    b.place(skip);
}
