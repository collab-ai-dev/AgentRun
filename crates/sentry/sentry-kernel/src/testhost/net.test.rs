use super::*;
use crate::platform::{HostCore, POLLERR, PollEntry};

/// What a poll that does not wait answers for number `fd`, asked for `POLLOUT`.
fn ready(host: &TestHost, fd: i32) -> i16 {
    let mut e = [PollEntry {
        fd,
        events: POLLOUT | POLLIN,
        revents: 0,
    }];
    host.poll(&mut e, Some(0)).unwrap();
    e[0].revents
}

fn send(host: &TestHost, fd: i32, data: &[u8]) -> SysResult<usize> {
    let msg = OutMsg {
        data,
        ..OutMsg::default()
    };
    host.net_sendmsg(fd, &msg)
}

#[test]
fn a_send_takes_what_its_room_leaves_and_a_full_room_answers_eagain() {
    let host = TestHost::new();
    let (a, b) = host.net_socketpair(1, 1, 0).unwrap();
    assert_eq!(host.set_room(a, Some(1000)), Ok(()));
    assert_eq!(ready(&host, a), POLLOUT);
    assert_eq!(send(&host, a, &[7; 8192]), Ok(1000));
    // No room: no `POLLOUT`, and a send answers `EAGAIN`.
    assert_eq!(ready(&host, a), 0);
    assert_eq!(send(&host, a, &[7; 10]), Err(Errno::EAGAIN));
    let (n, m) = host.net_recvmsg(b, 8192, 0, 0).unwrap();
    assert_eq!((n, m.data.len()), (1000, 1000));
    // A room of its own: what the peer read gives none back.
    assert_eq!(ready(&host, a), 0);
    assert_eq!(host.set_room(a, None), Ok(()));
    assert_eq!(ready(&host, a), POLLOUT);
    assert_eq!(send(&host, a, &[7; 8192]), Ok(8192));
    assert_eq!(host.set_room(99_999, Some(1)), Err(Errno::EBADF));
}

#[test]
fn a_pending_error_answers_once_then_every_send_answers_epipe() {
    let host = TestHost::new();
    let (a, b) = host.net_socketpair(1, 1, 0).unwrap();
    assert_eq!(host.set_room(a, Some(0)), Ok(()));
    assert_eq!(host.plant_error(a, Errno::ECONNRESET), Ok(()));
    assert_eq!(ready(&host, a), POLLERR);
    // The world's readiness: another call of the world publishes it again, as it was.
    assert!(host.net_getsockname(b).is_ok());
    assert_eq!(ready(&host, a), POLLERR);
    assert_eq!(send(&host, a, b"x"), Err(Errno::ECONNRESET));
    assert_eq!(ready(&host, a), POLLOUT | POLLHUP);
    assert_eq!(send(&host, a, b"x"), Err(Errno::EPIPE));
    assert_eq!(send(&host, a, b"x"), Err(Errno::EPIPE));
    assert_eq!(
        host.plant_error(99_999, Errno::ECONNRESET),
        Err(Errno::EBADF)
    );
}

#[test]
fn an_accept_is_logged_with_the_number_it_made() {
    let host = TestHost::new();
    let l = host.net_socket(1, 1, 0).unwrap();
    let name = [1u8, 0, 0, b'l'];
    host.net_bind(l, &name).unwrap();
    host.net_listen(l, 8).unwrap();
    let c = host.net_socket(1, 1, 0).unwrap();
    host.net_connect(c, &name).unwrap();
    let (n, _) = host.net_accept(l).unwrap();
    assert_eq!(host.net.accepts(), [(l, n)]);
    // An accept with nothing queued logs nothing.
    assert_eq!(host.net_accept(l).map(|x| x.0), Err(Errno::EAGAIN));
    assert_eq!(host.net.accepts(), [(l, n)]);
}
