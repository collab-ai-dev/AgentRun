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
