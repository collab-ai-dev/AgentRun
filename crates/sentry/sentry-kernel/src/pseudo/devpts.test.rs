use super::*;
use crate::io::file::O_RDWR;
use crate::pseudo::pty::TIOCGPTN;
use crate::sys::nr;
use crate::testhost::io::{call, io_world, open_tree, peek_i32};

const ARG: u64 = 0x30_0000;

fn ptn(ctx: &mut ThreadContext, fd: i32) -> i32 {
    call(ctx, nr::IOCTL, &[fd as u64, u64::from(TIOCGPTN), ARG]).unwrap();
    peek_i32(ctx, ARG)
}

#[test]
fn a_new_instance_numbers_apart_from_the_first() {
    let (_world, mut ctx) = io_world();
    let first = open_tree(&mut ctx, Tree::Dev, b"/ptmx", O_RDWR).unwrap();
    assert_eq!(ptn(&mut ctx, first), 0);
    let (tree, held) = new_mount(&ctx, b"newinstance,ptmxmode=0666,mode=0620,rw").unwrap();
    let Tree::Devpts(n) = tree else {
        panic!("not a devpts tree");
    };
    assert_ne!(n, 0);
    assert_eq!(held.options.ptmxmode, 0o666);
    // Its `ptmx` numbers from 0 again, and its node is its own.
    let m = open_tree(&mut ctx, tree, b"/ptmx", O_RDWR).unwrap();
    assert_eq!(ptn(&mut ctx, m), 0);
    assert_eq!(held.indexes(), [0]);
    assert_eq!(ctx.kernel.pseudo.devpts.indexes(), [0]);
    let st = crate::pseudo::trees::resolve(&ctx, tree, b"/0").unwrap();
    assert!(matches!(
        st,
        crate::pseudo::trees::Node::Device(crate::pseudo::trees::DevNode::Pts {
            instance,
            index: 0
        }) if instance == n
    ));
    // The instance lives while its mount holds it.
    drop(held);
    assert_eq!(instance(&ctx, n).map(|_| ()), Err(Errno::ENOENT));
    assert_eq!(
        open_tree(&mut ctx, tree, b"/ptmx", O_RDWR).map(|_| ()),
        Err(Errno::ENOENT)
    );
}

#[test]
fn mount_options_refuse_a_bad_key_and_take_the_generic_ones() {
    let (_world, ctx) = io_world();
    assert_eq!(
        mount_options(&ctx, b"bogus=1").map(|_| ()),
        Err(Errno::EINVAL)
    );
    let o = mount_options(&ctx, b"rw,nomand,uid=7,gid=8,max=3").unwrap();
    assert_eq!((o.uid, o.gid, o.max), (Some(7), Some(8), 3));
}

#[test]
fn ptmx_opens_the_instance_beside_it() {
    let (_world, ctx) = io_world();
    // No mount at the `pts` beside `/dev`: the first.
    assert_eq!(beside(&ctx, b"/dev"), 0);
}
