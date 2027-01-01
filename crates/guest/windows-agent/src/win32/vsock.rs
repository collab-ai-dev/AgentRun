//! The VirtIO Winsock provider: its listeners and connections in blocking mode, with socket
//! deadlines. The service never sets `FIONBIO` (the provider sets nonblocking mode even for a
//! zero argument); a read waits in `recv` and observes the peer's shutdown, and a send with zero
//! peer credit follows the crate's send policy.

use std::io;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use windows_sys::Win32::Networking::WinSock::{
    FD_SET, INVALID_SOCKET, SD_BOTH, SD_SEND, SO_RCVTIMEO, SO_SNDTIMEO, SOCK_STREAM, SOCKET,
    SOCKET_ERROR, SOL_SOCKET, TIMEVAL, WSADATA, WSAETIMEDOUT, WSAEnumNetworkEvents,
    WSAEnumProtocolsW, WSAGetLastError, WSANETWORKEVENTS, WSAPROTOCOL_INFOW, WSAStartup, accept,
    bind, closesocket, listen, recv, select, send, setsockopt, shutdown,
};

use crate::listen::AttemptError;
use crate::send::{RawSend, SendOutcome, send_all};
use crate::sockaddr::{DEFAULT_FAMILY, SOCKADDR_VM_BYTES, VsockAddress, is_vsock_provider};
use crate::transport::Transport;

/// The backlog of each listener.
const BACKLOG: i32 = 64;

#[allow(unsafe_code)]
fn last_code() -> i32 {
    // SAFETY: takes no arguments and reads this thread's last Winsock error.
    unsafe { WSAGetLastError() }
}

/// Starts Winsock once for the process.
#[allow(unsafe_code)]
pub fn startup() -> Result<(), AttemptError> {
    static STARTED: OnceLock<i32> = OnceLock::new();
    let code = *STARTED.get_or_init(|| {
        let mut data = WSADATA::default();
        // SAFETY: `data` is a valid out pointer; version 2.2.
        unsafe { WSAStartup(0x0202, &mut data) }
    });
    if code != 0 {
        return Err(AttemptError {
            action: "start Winsock".to_string(),
            code,
        });
    }
    Ok(())
}

/// The provider's address family: the one whose protocol names a VirtIO socket, else Linux's.
#[allow(unsafe_code)]
pub fn provider_family() -> u16 {
    let mut size = 0u32;
    // SAFETY: a null buffer asks only for the size; this call is expected to fail.
    unsafe { WSAEnumProtocolsW(std::ptr::null(), std::ptr::null_mut(), &mut size) };
    let count = size as usize / size_of::<WSAPROTOCOL_INFOW>() + 1;
    let mut entries = vec![WSAPROTOCOL_INFOW::default(); count];
    let mut size = (count * size_of::<WSAPROTOCOL_INFOW>()) as u32;
    // SAFETY: the buffer holds `size` bytes of entries.
    let found = unsafe { WSAEnumProtocolsW(std::ptr::null(), entries.as_mut_ptr(), &mut size) };
    if found == SOCKET_ERROR {
        return DEFAULT_FAMILY;
    }
    entries
        .iter()
        .take(usize::try_from(found).unwrap_or(0))
        .find_map(|entry| {
            let end = entry
                .szProtocol
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(entry.szProtocol.len());
            let name = String::from_utf16_lossy(&entry.szProtocol[..end]);
            is_vsock_provider(&name)
                .then(|| u16::try_from(entry.iAddressFamily).ok())
                .flatten()
        })
        .unwrap_or(DEFAULT_FAMILY)
}

/// A socket, closed once.
#[derive(Debug)]
struct Socket(AtomicUsize);

impl Socket {
    fn raw(&self) -> SOCKET {
        self.0.load(Ordering::Acquire)
    }

    #[allow(unsafe_code)]
    fn close(&self) {
        let socket = self.0.swap(INVALID_SOCKET, Ordering::AcqRel);
        if socket != INVALID_SOCKET {
            // SAFETY: the socket was open and is closed once: the swap took it.
            unsafe { closesocket(socket) };
        }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        self.close();
    }
}

/// An address buffer aligned for any socket address.
#[repr(C, align(8))]
struct AddressBuffer([u8; 32]);

/// A listener on one vsock port.
#[derive(Debug)]
pub struct VsockListener {
    socket: Socket,
    family: u16,
}

impl VsockListener {
    /// Binds and listens on `port` of family `family`.
    #[allow(unsafe_code)]
    pub fn bind(family: u16, port: u32) -> Result<VsockListener, AttemptError> {
        let error = |action: &str| AttemptError {
            action: action.to_string(),
            code: last_code(),
        };
        // SAFETY: plain arguments; a failure answers INVALID_SOCKET.
        let raw = unsafe {
            windows_sys::Win32::Networking::WinSock::socket(i32::from(family), SOCK_STREAM, 0)
        };
        if raw == INVALID_SOCKET {
            return Err(error("create a vsock socket"));
        }
        let listener = VsockListener {
            socket: Socket(AtomicUsize::new(raw)),
            family,
        };
        let mut address = AddressBuffer([0; 32]);
        address.0[..SOCKADDR_VM_BYTES]
            .copy_from_slice(&VsockAddress::listener(family, port).encode());
        // SAFETY: the buffer holds the 12-byte address it is said to, aligned.
        if unsafe { bind(raw, address.0.as_ptr().cast(), SOCKADDR_VM_BYTES as i32) } == SOCKET_ERROR
        {
            return Err(error("bind a vsock port"));
        }
        // SAFETY: the socket is bound.
        if unsafe { listen(raw, BACKLOG) } == SOCKET_ERROR {
            return Err(error("listen on a vsock port"));
        }
        Ok(listener)
    }

    /// Accepts a connection and its peer's address, or answers the Winsock error.
    #[allow(unsafe_code)]
    pub fn accept(&self, io_timeout: Duration) -> Result<(VsockStream, Option<VsockAddress>), i32> {
        let mut address = AddressBuffer([0; 32]);
        let mut length = address.0.len() as i32;
        // SAFETY: the buffer holds `length` bytes, aligned; `length` is a valid in-out pointer.
        let raw = unsafe {
            accept(
                self.socket.raw(),
                address.0.as_mut_ptr().cast(),
                &mut length,
            )
        };
        if raw == INVALID_SOCKET {
            return Err(last_code());
        }
        let stream = VsockStream {
            socket: Socket(AtomicUsize::new(raw)),
            io_timeout,
        };
        let length = usize::try_from(length).unwrap_or(0).min(address.0.len());
        let peer = VsockAddress::decode(self.family, &address.0[..length]);
        Ok((stream, peer))
    }

    /// Closes the listener: a blocked accept fails.
    pub fn close(&self) {
        self.socket.close();
    }
}

/// One vsock connection.
#[derive(Debug)]
pub struct VsockStream {
    socket: Socket,
    io_timeout: Duration,
}

impl VsockStream {
    #[allow(unsafe_code)]
    fn set_timeout(&self, option: i32, timeout: Option<Duration>) -> io::Result<()> {
        let millis: u32 = timeout.map_or(0, |timeout| {
            u32::try_from(timeout.as_millis())
                .unwrap_or(u32::MAX)
                .max(1)
        });
        // SAFETY: the value is a DWORD passed with its size.
        let set = unsafe {
            setsockopt(
                self.socket.raw(),
                SOL_SOCKET,
                option,
                (&raw const millis).cast(),
                size_of::<u32>() as i32,
            )
        };
        if set == SOCKET_ERROR {
            return Err(io::Error::from_raw_os_error(last_code()));
        }
        Ok(())
    }

    /// Sets the send deadline the provider applies to each send.
    pub fn set_write_deadline(&self, deadline: Option<Duration>) -> io::Result<()> {
        self.set_timeout(SO_SNDTIMEO, deadline)
    }
}

impl RawSend for VsockStream {
    #[allow(unsafe_code)]
    fn send(&self, bytes: &[u8]) -> SendOutcome {
        let length = i32::try_from(bytes.len()).unwrap_or(i32::MAX);
        // SAFETY: `bytes` holds at least `length` bytes.
        let sent = unsafe { send(self.socket.raw(), bytes.as_ptr(), length, 0) };
        if sent == SOCKET_ERROR {
            return SendOutcome::of_error(last_code());
        }
        SendOutcome::Sent(usize::try_from(sent).unwrap_or(0))
    }

    // No event is ever selected for the socket: that would make it nonblocking. The reader waits
    // in `recv` and uses no notification.
    #[allow(unsafe_code)]
    fn clear_notifications(&self) -> io::Result<()> {
        let mut events = WSANETWORKEVENTS::default();
        // SAFETY: the output is writable, and with no event handle the call resets only what the
        // provider recorded for this socket.
        let read = unsafe { WSAEnumNetworkEvents(self.socket.raw(), 0, &mut events) };
        if read == SOCKET_ERROR {
            return Err(io::Error::from_raw_os_error(last_code()));
        }
        Ok(())
    }

    #[allow(unsafe_code)]
    fn wait_writable(&self, timeout: Duration) -> io::Result<bool> {
        // Some of the provider's versions take a timeout of nothing for one without an end.
        let timeout = timeout.max(Duration::from_micros(1));
        let timeout = TIMEVAL {
            tv_sec: i32::try_from(timeout.as_secs()).unwrap_or(i32::MAX),
            tv_usec: timeout.subsec_micros().cast_signed(),
        };
        let mut writable = FD_SET {
            fd_count: 1,
            ..FD_SET::default()
        };
        writable.fd_array[0] = self.socket.raw();
        // SAFETY: the set of one socket and the timeout live through the call; the other sets
        // may be null.
        let ready = unsafe {
            select(
                0,
                std::ptr::null_mut(),
                &mut writable,
                std::ptr::null_mut(),
                &timeout,
            )
        };
        if ready == SOCKET_ERROR {
            return Err(io::Error::from_raw_os_error(last_code()));
        }
        Ok(ready > 0)
    }
}

impl Transport for VsockStream {
    #[allow(unsafe_code)]
    fn receive(&self, buf: &mut [u8]) -> io::Result<usize> {
        let length = i32::try_from(buf.len()).unwrap_or(i32::MAX);
        // SAFETY: `buf` holds at least `length` bytes.
        let read = unsafe { recv(self.socket.raw(), buf.as_mut_ptr(), length, 0) };
        if read == SOCKET_ERROR {
            let code = last_code();
            if code == WSAETIMEDOUT {
                return Err(io::ErrorKind::TimedOut.into());
            }
            return Err(io::Error::from_raw_os_error(code));
        }
        Ok(usize::try_from(read).unwrap_or(0))
    }

    fn send_all(&self, bytes: &[u8]) -> io::Result<()> {
        send_all(self, bytes, self.io_timeout)
    }

    fn set_read_deadline(&self, deadline: Option<Duration>) -> io::Result<()> {
        self.set_timeout(SO_RCVTIMEO, deadline)
    }

    #[allow(unsafe_code)]
    fn shutdown_write(&self) {
        // SAFETY: the socket is open or invalid; either way the call only answers an error.
        unsafe { shutdown(self.socket.raw(), SD_SEND) };
    }

    #[allow(unsafe_code)]
    fn close(&self) {
        // SAFETY: as above; a blocked recv on another thread returns.
        unsafe { shutdown(self.socket.raw(), SD_BOTH) };
    }
}
