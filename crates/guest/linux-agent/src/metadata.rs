//! The SDK daemon's metadata address. The node gives the agent the metadata document
//! (`ServeMetadata`) at each start of the daemon; the agent answers `PUT /latest/api/token` and
//! `GET /` for `169.254.169.254:80` from a port of the guest's loopback the kernel picks. Two
//! programs on the root of the guest's hierarchy (`cgroup/connect4` and `cgroup/connect6`) rewrite
//! a connect to that address into a connect to the port, so the agent holds no socket on port 80
//! (which would refuse a tenant's wildcard bind) and the guest needs no NIC to reach it.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::AbortHandle;

/// The metadata address, as a connect names it.
pub const METADATA_ADDRESS: [u8; 4] = [169, 254, 169, 254];
/// The metadata port.
pub const METADATA_PORT: u16 = 80;
/// The longest request head the server reads.
const HEAD_MAX: usize = 8 * 1024;
/// The most connections the server holds. Any process of the guest may connect: one more ends
/// the oldest, so that connections that say nothing never keep the daemon's own out.
const CONNECTIONS_MAX: usize = 8;
/// How long a connection has, from its accept to the end of its answer.
const CONNECTION_TIME: Duration = Duration::from_secs(2);
/// The pause after an accept that failed: a guest with no descriptor left fails each at once.
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);

/// One answer of the metadata server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpAnswer {
    /// The status line's code.
    pub status: u16,
    /// The content type.
    pub content_type: &'static str,
    /// The body.
    pub body: String,
}

impl HttpAnswer {
    fn bytes(&self) -> Vec<u8> {
        let reason = match self.status {
            200 => "OK",
            404 => "Not Found",
            405 => "Method Not Allowed",
            _ => "Bad Request",
        };
        let mut out = format!(
            "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            self.status,
            self.content_type,
            self.body.len()
        )
        .into_bytes();
        out.extend_from_slice(self.body.as_bytes());
        out
    }
}

/// Answers one request head: a token for `PUT /latest/api/token`, the document for `GET /`.
pub fn answer(head: &str, document: &str, token: &str) -> HttpAnswer {
    let line = head.lines().next().unwrap_or_default();
    let mut words = line.split(' ');
    let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let path = path.split('?').next().unwrap_or(path);
    match (method, path) {
        ("PUT", "/latest/api/token") => HttpAnswer {
            status: 200,
            content_type: "text/plain",
            body: token.to_string(),
        },
        ("GET", "/") => HttpAnswer {
            status: 200,
            content_type: "application/json",
            body: document.to_string(),
        },
        (_, "/" | "/latest/api/token") => HttpAnswer {
            status: 405,
            content_type: "text/plain",
            body: String::new(),
        },
        _ => HttpAnswer {
            status: 404,
            content_type: "text/plain",
            body: String::new(),
        },
    }
}

/// The metadata server: its port and the document it serves.
#[derive(Debug)]
pub struct MetadataServer {
    port: u16,
    document: Arc<Mutex<String>>,
}

impl MetadataServer {
    /// Binds a port of the loopback the kernel picks and serves `document` there.
    pub async fn start(document: String, token: String) -> std::io::Result<MetadataServer> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let document = Arc::new(Mutex::new(document));
        let served = Arc::clone(&document);
        tokio::spawn(async move {
            let mut held: VecDeque<AbortHandle> = VecDeque::with_capacity(CONNECTIONS_MAX);
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    tokio::time::sleep(ACCEPT_PAUSE).await;
                    continue;
                };
                held.retain(|connection| !connection.is_finished());
                if held.len() >= CONNECTIONS_MAX
                    && let Some(oldest) = held.pop_front()
                {
                    oldest.abort();
                }
                let document = served.lock().clone();
                let serving = serve_one(stream, document, token.clone());
                let served = tokio::spawn(tokio::time::timeout(CONNECTION_TIME, serving));
                held.push_back(served.abort_handle());
            }
        });
        Ok(MetadataServer { port, document })
    }

    /// The port the kernel picked.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Serves `document` from now on.
    pub fn replace(&self, document: String) {
        *self.document.lock() = document;
    }
}

async fn serve_one(mut stream: TcpStream, document: String, token: String) {
    let mut head = Vec::with_capacity(512);
    let mut buffer = [0u8; 1024];
    let complete = loop {
        if head.windows(4).any(|window| window == b"\r\n\r\n") {
            break true;
        }
        if head.len() >= HEAD_MAX {
            break false;
        }
        match stream.read(&mut buffer).await {
            Ok(0) | Err(_) => break false,
            Ok(read) => head.extend_from_slice(&buffer[..read]),
        }
    };
    let reply = if complete {
        answer(&String::from_utf8_lossy(&head), &document, &token)
    } else {
        HttpAnswer {
            status: 400,
            content_type: "text/plain",
            body: String::new(),
        }
    };
    let _ = stream.write_all(&reply.bytes()).await;
    let _ = stream.shutdown().await;
}

/// One eBPF instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instruction {
    /// The opcode.
    pub code: u8,
    /// The destination register (low nibble) and the source register (high nibble).
    pub registers: u8,
    /// The offset.
    pub offset: i16,
    /// The immediate.
    pub immediate: i32,
}

impl Instruction {
    /// The instruction's eight bytes in the host's byte order.
    pub fn bytes(self) -> [u8; 8] {
        let mut out = [0u8; 8];
        out[0] = self.code;
        out[1] = self.registers;
        out[2..4].copy_from_slice(&self.offset.to_ne_bytes());
        out[4..8].copy_from_slice(&self.immediate.to_ne_bytes());
        out
    }
}

const LDX_W: u8 = 0x61; // BPF_LDX | BPF_MEM | BPF_W
const ST_W: u8 = 0x62; // BPF_ST | BPF_MEM | BPF_W
const JNE32_K: u8 = 0x56; // BPF_JMP32 | BPF_JNE | BPF_K
const MOV64_K: u8 = 0xb7; // BPF_ALU64 | BPF_MOV | BPF_K
const EXIT: u8 = 0x95; // BPF_JMP | BPF_EXIT
/// `struct bpf_sock_addr`: `user_ip4`, the four words of `user_ip6` and `user_port`, all in network
/// order.
const USER_IP4: i16 = 4;
const USER_IP6: [i16; 4] = [8, 12, 16, 20];
const USER_PORT: i16 = 24;

/// A network-order value as the kernel reads its bytes into a native `u32`.
fn network_u32(bytes: [u8; 4]) -> i32 {
    i32::from_ne_bytes(bytes)
}

fn network_port(port: u16) -> i32 {
    let bytes = port.to_be_bytes();
    network_u32([bytes[0], bytes[1], 0, 0])
}

/// What a program compares and writes: a field of `struct bpf_sock_addr`, and its value in network
/// order.
type Field = (i16, i32);

/// The redirect of an IPv4 socket (`cgroup/connect4`) and of an IPv6 one (`cgroup/connect6`): a
/// connect to the metadata address's port 80 goes to `port` on the loopback; every other connect is
/// left alone. A socket that serves both families names the address as `::ffff:169.254.169.254`,
/// and the kernel asks the second program alone about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Redirects {
    /// The program of `AF_INET` sockets.
    pub connect4: Vec<Instruction>,
    /// The program of `AF_INET6` sockets.
    pub connect6: Vec<Instruction>,
}

/// The programs of a redirect to `port`.
pub fn redirect_programs(port: u16) -> Redirects {
    let metadata = network_u32(METADATA_ADDRESS);
    let loopback = network_u32([127, 0, 0, 1]);
    let from_port = (USER_PORT, network_port(METADATA_PORT));
    let to_port = (USER_PORT, network_port(port));
    let [first, second, third, last] = USER_IP6;
    Redirects {
        connect4: rewrite(
            &[(USER_IP4, metadata), from_port],
            &[(USER_IP4, loopback), to_port],
        ),
        connect6: rewrite(
            &[
                (first, 0),
                (second, 0),
                (third, network_u32([0, 0, 0xff, 0xff])),
                (last, metadata),
                from_port,
            ],
            &[(last, loopback), to_port],
        ),
    }
}

/// A program that writes `into` where every field of `of` holds, and allows every connect.
fn rewrite(of: &[Field], into: &[Field]) -> Vec<Instruction> {
    let mut program = Vec::with_capacity(2 * of.len() + into.len() + 2);
    for (index, (offset, value)) in of.iter().enumerate() {
        // Past the comparisons that follow, two instructions each, and the writes.
        let past = 2 * (of.len() - index - 1) + into.len();
        program.push(Instruction {
            code: LDX_W,
            registers: 0x12, // to r2, from r1
            offset: *offset,
            immediate: 0,
        });
        program.push(Instruction {
            code: JNE32_K,
            registers: 0x02,
            offset: past as i16,
            immediate: *value,
        });
    }
    program.extend(into.iter().map(|(offset, value)| Instruction {
        code: ST_W,
        registers: 0x01,
        offset: *offset,
        immediate: *value,
    }));
    program.push(Instruction {
        code: MOV64_K,
        registers: 0x00,
        offset: 0,
        immediate: 1,
    });
    program.push(Instruction {
        code: EXIT,
        registers: 0x00,
        offset: 0,
        immediate: 0,
    });
    program
}

#[cfg(target_os = "linux")]
pub use linux::attach_redirect;

#[cfg(target_os = "linux")]
mod linux {
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    use super::{Instruction, redirect_programs};

    const BPF_PROG_LOAD: libc::c_long = 5;
    const BPF_PROG_ATTACH: libc::c_long = 8;
    const BPF_PROG_TYPE_CGROUP_SOCK_ADDR: u32 = 18;
    const BPF_CGROUP_INET4_CONNECT: u32 = 10;
    const BPF_CGROUP_INET6_CONNECT: u32 = 11;
    const BPF_F_ALLOW_MULTI: u32 = 2;

    #[allow(unsafe_code)]
    fn bpf(command: libc::c_long, attr: &mut [u8; 128]) -> io::Result<libc::c_long> {
        // SAFETY: `attr` is a zeroed `union bpf_attr` of 128 bytes, filled with the fields the
        // command reads at their offsets; the kernel reads at most its size, which is passed.
        let result = unsafe {
            libc::syscall(
                libc::SYS_bpf,
                command,
                attr.as_mut_ptr(),
                attr.len() as libc::c_uint,
            )
        };
        if result < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(result)
        }
    }

    /// Loads the redirects to `port` and attaches them to the cgroup at `cgroup` (the root of the
    /// guest's hierarchy). Answers the programs. Both load before either is attached; where the
    /// second does not attach, the first stays and does no harm beside the next call's.
    pub fn attach_redirect(cgroup: &str, port: u16) -> io::Result<[OwnedFd; 2]> {
        let programs = redirect_programs(port);
        let loaded = [
            load(&programs.connect4, BPF_CGROUP_INET4_CONNECT)?,
            load(&programs.connect6, BPF_CGROUP_INET6_CONNECT)?,
        ];
        let directory = std::fs::File::open(cgroup)?;
        let [connect4, connect6] = &loaded;
        attach(&directory, connect4, BPF_CGROUP_INET4_CONNECT)?;
        attach(&directory, connect6, BPF_CGROUP_INET6_CONNECT)?;
        Ok(loaded)
    }

    #[allow(unsafe_code)]
    fn load(program: &[Instruction], attach_type: u32) -> io::Result<OwnedFd> {
        let program: Vec<u8> = (program.iter())
            .flat_map(|instruction| instruction.bytes())
            .collect();
        let license = c"GPL";
        let mut attr = [0u8; 128];
        attr[0..4].copy_from_slice(&BPF_PROG_TYPE_CGROUP_SOCK_ADDR.to_ne_bytes());
        attr[4..8].copy_from_slice(&((program.len() / 8) as u32).to_ne_bytes());
        attr[8..16].copy_from_slice(&(program.as_ptr() as u64).to_ne_bytes());
        attr[16..24].copy_from_slice(&(license.as_ptr() as u64).to_ne_bytes());
        attr[68..72].copy_from_slice(&attach_type.to_ne_bytes());
        let raw = bpf(BPF_PROG_LOAD, &mut attr)?;
        // SAFETY: the load answered a new descriptor nothing else owns.
        Ok(unsafe { OwnedFd::from_raw_fd(raw as i32) })
    }

    fn attach(cgroup: &std::fs::File, program: &OwnedFd, attach_type: u32) -> io::Result<()> {
        let mut attr = [0u8; 128];
        attr[0..4].copy_from_slice(&(cgroup.as_raw_fd() as u32).to_ne_bytes());
        attr[4..8].copy_from_slice(&(program.as_raw_fd() as u32).to_ne_bytes());
        attr[8..12].copy_from_slice(&attach_type.to_ne_bytes());
        attr[12..16].copy_from_slice(&BPF_F_ALLOW_MULTI.to_ne_bytes());
        bpf(BPF_PROG_ATTACH, &mut attr).map(drop)
    }
}

#[cfg(test)]
#[path = "metadata.test.rs"]
mod tests;
