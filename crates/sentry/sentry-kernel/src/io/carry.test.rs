use std::sync::atomic::Ordering;

use crate::sys::nr;
use crate::testhost::io::{call, io_world, make_pipe};

#[test]
fn a_read_and_a_write_of_a_pipe_are_left_to_the_enter() {
    let (world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, 0);
    let space = world.space_of(&ctx);
    // A space that carries nothing: the sentry serves the write.
    assert_eq!(call(&mut ctx, nr::WRITE, &[w as u64, 0x10_0000, 4]), Ok(4));
    assert!(!ctx.carry.armed);
    space.carries.store(true, Ordering::SeqCst);
    assert_eq!(call(&mut ctx, nr::READ, &[r as u64, 0x10_0000, 4]), Ok(0));
    assert!(ctx.carry.armed);
    let armed = space.armed.lock().unwrap().clone();
    let real = crate::fs::fd::file(&mut ctx, r).unwrap().raw().unwrap() as u64;
    assert_eq!(armed, [(nr::READ, [real, 0x10_0000, 4, 0, 0, 0], 0, 0)]);
    // A redo serves the call itself.
    ctx.carry.armed = false;
    ctx.carry.serve_yourself = true;
    assert_eq!(call(&mut ctx, nr::READ, &[r as u64, 0x10_0000, 4]), Ok(4));
    assert!(!ctx.carry.armed);
    // A blocking write past `PIPE_BUF` stays in the sentry.
    ctx.carry.serve_yourself = false;
    assert!(call(&mut ctx, nr::WRITE, &[w as u64, 0x10_0000, 8192]).is_ok());
    assert!(!ctx.carry.armed);
}
