//! The socket `ioctl`s on sockets of the guest's own namespace. These run on any Linux: they need
//! no switcher and no privilege.

use super::*;

const SIOCGIFFLAGS: u32 = 0x8913;
const SIOCGIFINDEX: u32 = 0x8933;
const IFF_UP: u16 = 0x1;
const IFF_LOOPBACK: u16 = 0x8;

fn udp() -> i32 {
    plain(
        libc::SYS_socket,
        args(&[
            libc::AF_INET as u64,
            (libc::SOCK_DGRAM | libc::SOCK_CLOEXEC) as u64,
            0,
        ]),
    )
    .unwrap() as i32
}

fn ifreq(name: &[u8]) -> [u8; IFREQ_SIZE] {
    let mut r = [0u8; IFREQ_SIZE];
    r[..name.len()].copy_from_slice(name);
    r
}

#[test]
fn the_device_reads_answer_the_loopback_device() {
    let s = udp();
    let mut r = ifreq(b"lo");
    socket_ioctl(s, SIOCGIFINDEX, &mut r).unwrap();
    assert!(i32::from_ne_bytes(r[16..20].try_into().unwrap()) > 0);
    let mut r = ifreq(b"lo");
    socket_ioctl(s, SIOCGIFFLAGS, &mut r).unwrap();
    let flags = u16::from_ne_bytes([r[16], r[17]]);
    assert_ne!(flags & IFF_LOOPBACK, 0);
    // A buffer too small for the request, and a request the host does not serve.
    let mut small = [0u8; 8];
    assert_eq!(
        socket_ioctl(s, SIOCGIFFLAGS, &mut small),
        Err(Errno::EINVAL)
    );
    assert_eq!(socket_ioctl(s, 0x8946, &mut r), Err(Errno::ENOTTY));
    let mut missing = ifreq(b"no-such-dev0");
    assert_eq!(
        socket_ioctl(s, SIOCGIFINDEX, &mut missing),
        Err(Errno::ENODEV)
    );
    let _ = sys::close(s);
}

#[test]
fn the_queue_and_stamp_reads_of_a_fresh_socket() {
    let s = udp();
    let mut q = [0xffu8; 4];
    socket_ioctl(s, TIOCOUTQ, &mut q).unwrap();
    assert_eq!(i32::from_ne_bytes(q), 0);
    let mut stamp = [0u8; 16];
    assert_eq!(socket_ioctl(s, SIOCGSTAMP, &mut stamp), Err(Errno::ENOENT));
    let _ = sys::close(s);
}

#[test]
fn ifconf_answers_the_length_then_the_records() {
    let s = udp();
    let need = ifconf(s, None).unwrap();
    assert!(
        need >= IFREQ_SIZE && need.is_multiple_of(IFREQ_SIZE),
        "{need}"
    );
    let mut buf = vec![0u8; need];
    let got = ifconf(s, Some(&mut buf)).unwrap();
    assert_eq!(got, need);
    let names: Vec<&[u8]> = buf[..got]
        .chunks_exact(IFREQ_SIZE)
        .map(|r| {
            let end = r[..16].iter().position(|&b| b == 0).unwrap_or(16);
            &r[..end]
        })
        .collect();
    assert!(names.contains(&&b"lo"[..]), "{names:?}");
    // A buffer of one record takes one.
    let mut one = vec![0u8; IFREQ_SIZE];
    assert_eq!(ifconf(s, Some(&mut one)).unwrap(), IFREQ_SIZE);
    let _ = sys::close(s);
}

#[test]
fn a_received_descriptor_keeps_the_status_it_was_opened_with() {
    let mut p = [0i32; 2];
    #[allow(unsafe_code)]
    // SAFETY: the call writes two descriptors into `p`, borrowed mutably for the call.
    unsafe {
        call(
            libc::SYS_pipe2,
            args(&[p.as_mut_ptr() as u64, libc::O_CLOEXEC as u64]),
        )
    }
    .unwrap();
    sys::fcntl(p[1], libc::F_SETFL, libc::O_APPEND as u64).unwrap();
    let fl = sys::fcntl(p[1], libc::F_GETFL, 0).unwrap() as u32;
    assert_eq!(fl & 3, libc::O_WRONLY as u32);
    assert_ne!(fl & libc::O_APPEND as u32, 0);
    let _ = sys::close(p[0]);
    let _ = sys::close(p[1]);
}

#[test]
fn the_loopback_is_up_in_the_guests_namespace() {
    let s = udp();
    let mut r = ifreq(b"lo");
    socket_ioctl(s, SIOCGIFFLAGS, &mut r).unwrap();
    assert_ne!(u16::from_ne_bytes([r[16], r[17]]) & IFF_UP, 0);
    let _ = sys::close(s);
}

#[test]
fn a_take_answers_every_ready_event_past_the_stack_buffer() {
    let epfd = plain(libc::SYS_epoll_create1, args(&[libc::EPOLL_CLOEXEC as u64])).unwrap() as i32;
    let mut fds = Vec::new();
    for i in 0..1_500u64 {
        let fd = plain(
            libc::SYS_eventfd2,
            args(&[1, (libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) as u64]),
        )
        .unwrap() as i32;
        let mut ev = libc::epoll_event {
            events: libc::EPOLLIN as u32,
            u64: i,
        };
        #[allow(unsafe_code)]
        // SAFETY: the call reads one `epoll_event` at `ev`, borrowed for the call.
        unsafe {
            call(
                libc::SYS_epoll_ctl,
                args(&[
                    epfd as u64,
                    libc::EPOLL_CTL_ADD as u64,
                    fd as u64,
                    std::ptr::from_mut(&mut ev) as u64,
                ]),
            )
        }
        .unwrap();
        fds.push(fd);
    }
    let mut out = Vec::new();
    assert_eq!(epoll_take(epfd, &mut out, 2_000), Ok(1_500));
    let mut data: Vec<u64> = out.iter().map(|e| e.1).collect();
    data.sort_unstable();
    data.dedup();
    assert_eq!(data.len(), 1_500);
    assert_eq!(epoll_take(epfd, &mut out, 10), Ok(10));
    assert_eq!(out.len(), 10);
    for fd in fds {
        let _ = sys::close(fd);
    }
    let _ = sys::close(epfd);
}

#[test]
fn the_flock_of_a_range_names_its_type_and_its_length() {
    let whole = flock(Some(true), 0, i64::MAX as u64);
    assert_eq!(i32::from(whole.l_type), libc::F_WRLCK);
    assert_eq!(i32::from(whole.l_whence), libc::SEEK_SET);
    // To the end of the file: the length the kernel reads as "the rest".
    assert_eq!((whole.l_start, whole.l_len), (0, 0));
    let part = flock(Some(false), 4, 9);
    assert_eq!(i32::from(part.l_type), libc::F_RDLCK);
    assert_eq!((part.l_start, part.l_len), (4, 6));
    assert_eq!(i32::from(flock(None, 0, 0).l_type), libc::F_UNLCK);
    assert_eq!(flock(None, 7, 7).l_len, 1);
}

#[test]
fn a_record_lock_of_the_guest_takes_the_bytes_and_hides_them_from_its_own_look() {
    let fd = plain(
        libc::SYS_memfd_create,
        args(&[c"locks".as_ptr() as u64, libc::MFD_CLOEXEC as u64]),
    )
    .unwrap() as i32;
    let record = |cmd: i32, lock: &mut libc::flock| {
        #[allow(unsafe_code)]
        // SAFETY: the kernel reads one `struct flock` at the pointer and, with `F_GETLK`, writes
        // the conflict it found back into it; it is borrowed mutably for the call.
        unsafe {
            call(
                libc::SYS_fcntl,
                args(&[fd as u64, cmd as u64, std::ptr::from_mut(lock) as u64]),
            )
        }
    };
    assert_eq!(record(libc::F_SETLK, &mut flock(Some(true), 0, 9)), Ok(0));
    // The kernel never answers the caller's own lock, which is why a holder it does answer is
    // always one outside the sentry.
    let mut look = flock(Some(true), 0, 9);
    assert_eq!(record(libc::F_GETLK, &mut look), Ok(0));
    assert_eq!(i32::from(look.l_type), libc::F_UNLCK);
    assert_eq!(record(libc::F_SETLK, &mut flock(None, 0, 9)), Ok(0));
    let _ = sys::close(fd);
}
