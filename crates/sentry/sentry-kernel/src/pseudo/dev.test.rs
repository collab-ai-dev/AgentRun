use super::*;
use crate::fs::trees::Tree;
use crate::io::file::{O_RDONLY, O_RDWR};
use crate::sys::nr;
use crate::testhost::io::{call, io_world, open_tree, peek, poke};

const BUF: u64 = 0x90_0000;

#[test]
fn the_devices_read_and_write_as_the_kernels() {
    let (_world, mut ctx) = io_world();
    let null = open_tree(&mut ctx, Tree::Dev, b"/null", O_RDWR).unwrap();
    let zero = open_tree(&mut ctx, Tree::Dev, b"/zero", O_RDWR).unwrap();
    let full = open_tree(&mut ctx, Tree::Dev, b"/full", O_RDWR).unwrap();
    let urandom = open_tree(&mut ctx, Tree::Dev, b"/urandom", O_RDONLY).unwrap();
    assert_eq!(call(&mut ctx, nr::READ, &[null as u64, BUF, 10]), Ok(0));
    // `/dev/null` takes the count and reads no byte, even of a buffer that would fault.
    let top = agentrun_aspace_sys::abi::USER_TOP;
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[null as u64, top - 100, 100]),
        Ok(100)
    );
    poke(&ctx, BUF, &[7; 16]);
    assert_eq!(call(&mut ctx, nr::READ, &[zero as u64, BUF, 16]), Ok(16));
    assert_eq!(peek(&ctx, BUF, 16), [0; 16]);
    assert_eq!(call(&mut ctx, nr::WRITE, &[zero as u64, BUF, 16]), Ok(16));
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[full as u64, BUF, 1]),
        Err(Errno::ENOSPC)
    );
    assert_eq!(call(&mut ctx, nr::READ, &[full as u64, BUF, 4]), Ok(4));
    // A read past the first piece fills the whole count.
    let big = (1 << 20) + 5;
    assert_eq!(
        call(&mut ctx, nr::READ, &[urandom as u64, BUF, big]),
        Ok(big)
    );
}

#[test]
fn a_device_is_a_character_device_of_major_1() {
    let d = DevFile::new(Device::Urandom);
    let st = d.stat().unwrap();
    assert_eq!(st.mode, S_IFCHR | 0o666);
    assert_eq!(st.rdev, make_dev(1, 9));
    assert_eq!(d.link(3), b"/dev/urandom");
    assert!(d.gives_splice() && d.takes_splice());
    assert!(!DevFile::new(Device::Null).gives_splice());
    assert!(!DevFile::new(Device::Full).takes_splice());
}
