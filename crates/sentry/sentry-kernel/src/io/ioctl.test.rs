use super::*;
use crate::fs::trees::Tree;
use crate::io::file::{O_RDONLY, lookup};
use crate::testhost::io::{call, io_world, make_pipe, open_tree, peek_i32, poke};

const ARG: u64 = 0x80_0000;

#[test]
fn the_generic_requests() {
    let (world, mut ctx) = io_world();
    // The arm of O_ASYNC starts the watcher, whose thread the test host drops.
    world.host.set_spawn(crate::testhost::SpawnMode::Answer(0));
    let (r, w) = make_pipe(&mut ctx, 0);
    call(&mut ctx, nr::IOCTL, &[r as u64, u64::from(FIOCLEX), 0]).unwrap();
    assert_eq!(crate::fs::fd::table(&mut ctx).cloexec(r), Ok(true));
    call(&mut ctx, nr::IOCTL, &[r as u64, u64::from(FIONCLEX), 0]).unwrap();
    assert_eq!(crate::fs::fd::table(&mut ctx).cloexec(r), Ok(false));
    poke(&ctx, ARG, &1i32.to_ne_bytes());
    call(&mut ctx, nr::IOCTL, &[r as u64, u64::from(FIONBIO), ARG]).unwrap();
    assert_ne!(lookup(&mut ctx, r).unwrap().status() & O_NONBLOCK, 0);
    // FIONREAD of a real descriptor.
    poke(&ctx, ARG + 8, b"abc");
    call(&mut ctx, nr::WRITE, &[w as u64, ARG + 8, 3]).unwrap();
    call(&mut ctx, nr::IOCTL, &[r as u64, u64::from(FIONREAD), ARG]).unwrap();
    assert_eq!(peek_i32(&ctx, ARG), 3);
    // Socket requests on a pipe, terminal requests on a pipe.
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[r as u64, u64::from(FIOGETOWN), ARG]),
        Err(Errno::ENOTTY)
    );
    assert_eq!(
        call(
            &mut ctx,
            nr::IOCTL,
            &[r as u64, u64::from(crate::pseudo::pty::TCGETS), ARG]
        ),
        Err(Errno::ENOTTY)
    );
    // FIOASYNC on a pipe arms it; on a pseudo file it is no request.
    poke(&ctx, ARG, &1i32.to_ne_bytes());
    call(&mut ctx, nr::IOCTL, &[r as u64, u64::from(FIOASYNC), ARG]).unwrap();
    assert!(ctx.kernel.io.asyncio.armed());
    let raw = lookup(&mut ctx, r).unwrap().raw().unwrap();
    assert_eq!(world.host.signals.armed(), [raw]);
    let version = open_tree(&mut ctx, Tree::Proc, b"/version", O_RDONLY).unwrap();
    assert_eq!(
        call(
            &mut ctx,
            nr::IOCTL,
            &[version as u64, u64::from(FIOASYNC), ARG]
        ),
        Err(Errno::ENOTTY)
    );
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[999, u64::from(FIOCLEX), 0]),
        Err(Errno::EBADF)
    );
}

#[test]
fn a_pseudo_file_answers_fionread_and_a_random_device_einval() {
    let (_world, mut ctx) = io_world();
    let version = open_tree(&mut ctx, Tree::Proc, b"/version", O_RDONLY).unwrap();
    call(
        &mut ctx,
        nr::IOCTL,
        &[version as u64, u64::from(FIONREAD), ARG],
    )
    .unwrap();
    // The inode's size less the position: a `/proc` file has size 0.
    assert_eq!(peek_i32(&ctx, ARG), 0);
    call(&mut ctx, nr::READ, &[version as u64, ARG + 64, 5]).unwrap();
    call(
        &mut ctx,
        nr::IOCTL,
        &[version as u64, u64::from(FIONREAD), ARG],
    )
    .unwrap();
    assert_eq!(peek_i32(&ctx, ARG), -5);
    let random = open_tree(&mut ctx, Tree::Dev, b"/random", O_RDONLY).unwrap();
    assert_eq!(
        call(
            &mut ctx,
            nr::IOCTL,
            &[random as u64, u64::from(FIONREAD), ARG]
        ),
        Err(Errno::EINVAL)
    );
    let null = open_tree(&mut ctx, Tree::Dev, b"/null", O_RDONLY).unwrap();
    assert_eq!(
        call(
            &mut ctx,
            nr::IOCTL,
            &[null as u64, u64::from(FIONREAD), ARG]
        ),
        Err(Errno::ENOTTY)
    );
}
