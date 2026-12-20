use super::super::{Request, RequestOp, World};
use super::*;

const AT: u64 = 0x1000;

fn request(op: u32, asked: u64, answer: SysResult<u64>) -> Request {
    Request {
        op: RequestOp::Io(op),
        asked,
        answer,
    }
}

#[test]
fn each_request_of_a_registry_number_is_logged_under_it() {
    let host = TestHost::new();
    let space = TestSpace::new();
    let (r, w) = host.io_pipe(false).unwrap();
    space.poke(AT, b"abc");
    assert_eq!(space.io(IO_WRITE, w, &[(AT, 3)], 0), Ok(3));
    assert_eq!(space.io(IO_READ, r, &[(AT + 8, 1), (AT + 16, 7)], 0), Ok(3));
    let mut b = [0u8; 3];
    SpaceCore::read(&space, AT + 8, &mut b[..1]).unwrap();
    SpaceCore::read(&space, AT + 16, &mut b[1..]).unwrap();
    assert_eq!(&b, b"abc");
    assert_eq!(space.io(IO_READ, r, &[(AT, 8)], 0), Err(Errno::EAGAIN));
    // A request that is not positioned names no offset.
    assert_eq!(space.io(IO_WRITE, w, &[(AT, 3)], 5), Err(Errno::EINVAL));
    assert_eq!(
        space.requests(w),
        [
            request(IO_WRITE, 3, Ok(3)),
            request(IO_WRITE, 3, Err(Errno::EINVAL))
        ]
    );
    assert_eq!(
        space.requests(r),
        [
            request(IO_READ, 8, Ok(3)),
            request(IO_READ, 8, Err(Errno::EAGAIN))
        ]
    );
}

#[test]
fn a_number_outside_the_registry_is_a_socket_of_a_space_that_moves_sockets() {
    use crate::net::HostNet;
    let world = World::new();
    let ctx = world.context();
    let space = world.space_of(&ctx);
    let (a, b) = world.host.net_socketpair(1, 1, 0).unwrap();
    space.poke(AT, b"hello");
    // A space that offers no socket request knows no such number.
    assert_eq!(space.io(IO_WRITE, a, &[(AT, 5)], 0), Err(Errno::EBADF));
    world.space_moves_sockets(&ctx);
    assert_eq!(space.io(IO_WRITE, a, &[(AT, 2), (AT + 2, 3)], 0), Ok(5));
    let (data, _, flags) = world.host.net.last_send().unwrap();
    assert_eq!(data, b"hello");
    assert_eq!(flags & MSG_DONTWAIT, MSG_DONTWAIT);
    assert_eq!(
        space.io(IO_READ, b, &[(AT + 0x100, 2), (AT + 0x200, 8)], 0),
        Ok(5)
    );
    let mut got = [0u8; 5];
    SpaceCore::read(&*space, AT + 0x100, &mut got[..2]).unwrap();
    SpaceCore::read(&*space, AT + 0x200, &mut got[2..]).unwrap();
    assert_eq!(&got, b"hello");
    assert_eq!(space.io(IO_READ, b, &[(AT, 8)], 0), Err(Errno::EAGAIN));
    // A socket has no position.
    assert_eq!(space.io(IO_PWRITE, a, &[(AT, 5)], 0), Err(Errno::ESPIPE));
    assert_eq!(space.io(IO_WRITE, a, &[(AT, 5)], 9), Err(Errno::EINVAL));
    assert_eq!(
        space.requests(a),
        [
            request(IO_WRITE, 5, Err(Errno::EBADF)),
            request(IO_WRITE, 5, Ok(5)),
            request(IO_PWRITE, 5, Err(Errno::ESPIPE)),
            request(IO_WRITE, 5, Err(Errno::EINVAL)),
        ]
    );
    assert_eq!(
        space.requests(b),
        [
            request(IO_READ, 10, Ok(5)),
            request(IO_READ, 8, Err(Errno::EAGAIN))
        ]
    );
}

#[test]
fn the_direct_socket_requests_are_logged_under_their_number() {
    use crate::net::HostNet;
    let world = World::new();
    let ctx = world.context();
    let space = world.space_of(&ctx);
    world.space_moves_sockets(&ctx);
    let (a, b) = world.host.net_socketpair(1, 1, 0).unwrap();
    space.poke(AT, b"ping");
    assert_eq!(space.net_send(a, &[(AT, 4)], &[], &[], 0), Some(Ok(4)));
    let got = space.net_recv(b, &[(AT + 0x100, 16)], &mut [], &mut [], 0);
    assert_eq!(got.map(|r| r.map(|r| r.bytes)), Some(Ok(4)));
    assert_eq!(
        space.requests(a),
        [Request {
            op: RequestOp::Send,
            asked: 4,
            answer: Ok(4)
        }]
    );
    assert_eq!(
        space.requests(b),
        [Request {
            op: RequestOp::Recv,
            asked: 16,
            answer: Ok(4)
        }]
    );
}
