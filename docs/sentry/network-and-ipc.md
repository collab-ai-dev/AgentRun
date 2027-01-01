# Sentry sockets, network namespaces and IPC

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How the sentry serves sockets (creation, Unix addresses and peer identity, sender identity and descriptor passing, the collection of files in flight, control messages, flags, the option table that the sentry's filter takes, connect, accept, send and receive, a write to a socket, socket ioctls), route netlink and device-event sockets, network namespaces with the broker and its helpers, their wire and the broker's mount requests, and System V IPC and POSIX message queues with their checks in order and their bounds |
| Owner area | sentry |
| Depends on | [sentry/architecture.md](architecture.md), [sentry/platform.md](platform.md), [sentry/confinement.md](confinement.md), [sentry/files-and-paths.md](files-and-paths.md) |

## Sockets

Networking goes through the guest kernel's own stack: the sentry checks, translates and keeps identity, and the guest moves the
packets. **Every real socket is non-blocking in the guest kernel** (`socket`, `socketpair`, `accept4`, the helper's sockets, and every
descriptor received from outside): the tenant's blocking mode is the open file's `O_NONBLOCK`, and `FIONBIO` changes only that.

`socket` checks in this order:

1. A type argument with bits outside the type (the low 4 bits), `SOCK_NONBLOCK` and `SOCK_CLOEXEC` answers `EINVAL`.

2. A family of 46 or more answers `EAFNOSUPPORT`.

3. A type of 11 or more answers `EINVAL`.

4. The family's row of the table decides.

| Family | Served | Refused |
|---|---|---|
| `AF_INET`, `AF_INET6` | Stream with protocol 0 or 6; datagram with 0 or 17; ICMP echo datagrams (protocol 1 for IPv4, 58 for IPv6) for a caller whose effective or a supplementary group lies in the namespace's ping range | A protocol of 263 or more (`EINVAL`, checked first); raw (`EPERM`); everything else, `SOCK_SEQPACKET`, ICMP on a stream, SCTP and MPTCP included (`EPROTONOSUPPORT`); ICMP outside the ping range (`EACCES`) |
| `AF_UNIX` | Stream, datagram, raw (made datagram), sequenced packet; the protocol is the guest's to check | Other types (`ESOCKTNOSUPPORT`) |
| `AF_NETLINK` | Raw or datagram, protocol `NETLINK_ROUTE`, or `NETLINK_KOBJECT_UEVENT` served as a route socket that joins no group | Another type (`ESOCKTNOSUPPORT`, before the protocol); another protocol, `NETLINK_SOCK_DIAG` and `NETLINK_AUDIT` included (`EPROTONOSUPPORT`) |
| Any other family below 46 (packet, vsock, alg) | — | `EAFNOSUPPORT` |

1. In a network namespace a process made, the namespace's **helper** makes every socket but Unix ones; otherwise the sentry makes it.
Unix sockets are always made by the sentry in the guest's own namespace.

2. The open file records the family, the namespace (Unix sockets too), the device-event mark, and a Unix half for Unix sockets.

3. The sentry sets every record of a socket **before** the socket takes a descriptor number, in `socket`, `socketpair`, `accept` and a
receive. Another thread that uses the number at once finds the socket whole: its sends pass the route rewrite, and its abstract names
take its namespace's tag.

**The socket of a call.** Every call on a socket descriptor (`bind`, `listen`, `accept`, `accept4`, `connect`, `getsockname`,
`getpeername`, `getsockopt`, `setsockopt`, `shutdown`, `sendto`, `recvfrom`, `sendmsg`, `recvmsg`, `sendmmsg`, `recvmmsg`) looks its
socket up at the step where Linux's `sockfd_lookup` does: a number not held `EBADF`; a descriptor that holds no socket of the guest
kernel (a regular file, a pipe, a pseudo file, a device, any sentry object) `ENOTSOCK`. The checks that Linux makes before the lookup
come first, as each call's row says: `setsockopt` answers a negative length `EINVAL`, then `EBADF`, then `ENOTSOCK`, then the
option's checks; the message calls answer `MSG_CMSG_COMPAT` `EINVAL` before the lookup; `accept4` its flags.

**The ping range**: the first namespace allows every group (`0 2147483647`), a namespace a process made allows none. The sentry widens
the guest's own range at start to include its group ([confinement.md](confinement.md#the-confinement)). `/proc/sys/net/ipv4/ping_group_range`
shows it through the reader's mapping and is not writable (`EACCES`).

**`socketpair`** serves Unix sockets only. Its checks in order:

1. Flag bits other than the type, `SOCK_NONBLOCK` and `SOCK_CLOEXEC`: `EINVAL`.

2. A family other than Unix answers as the kernel does after it made the first socket: a family of 46 or more `EAFNOSUPPORT`; a type of
11 or more `EINVAL`; a family other than IPv4, IPv6 and netlink `EAFNOSUPPORT`; an IP protocol of 263 or more `EINVAL`; then
`EOPNOTSUPP` for types 1 to 3 and `ESOCKTNOSUPPORT` for any other type.

3. For a Unix socket: a type of 11 or more `EINVAL`; a protocol other than 0 or 1 `EPROTONOSUPPORT`; a type other than the four served
`ESOCKTNOSUPPORT`.

4. Both ends are whole files, with the creator as peer and a pair of Unix halves, before either takes a number. A failed install of the
second end takes the first back, and a failed write of the two numbers takes both back: no descriptor is left.

### Unix addresses

1. An address above 128 bytes answers `EINVAL` before the address is read; a Unix address above 110 bytes too. `bind` reads its address
**once**: every check and the guest's `bind` take the same bytes.

2. A path is decoded ([files-and-paths.md](files-and-paths.md#names-that-are-not-utf-8)) and resolved in the view: the target must be
a real mount (`ECONNREFUSED` for a sentry tree); the directory part opens `O_PATH | O_DIRECTORY` under the bound; for a connect or a
send, the socket itself opens `O_PATH` and its device and inode become the **key**. A link that leaves its mount (`EXDEV`, `ELOOP`)
sends the path to the sentry's walk (bind does not follow the last name; connect and send do), and the resolution runs again.

3. The guest gets `/proc/self/fd/<socket>` for a connect or send, and `/proc/self/fd/<dir>/<name>` for a bind. A bind name too long for
the guest's 108 bytes takes a random short name `.agentrun-sentry-<16 hex>` in the directory (a given name that exists answers
`EADDRINUSE` before the short name is made). After the bind the short name is renamed to the given one with `RENAME_NOREPLACE`; a
file system without the flag (`EINVAL`) takes a plain rename. A failed rename removes the short name; `EEXIST` becomes `EADDRINUSE`.

4. A bind of a path with a nonzero umask sets the socket's mode less the umask around the guest's bind (the guest's own umask is 0) and
restores it after.

5. The sentry keeps a table from the guest's path to (directory, given name); getsockname, getpeername, accept and the receive calls
show the given name, and `/proc/net/unix` shows it ([The tables of `/proc/net`](#the-tables-of-procnet)).

6. **Abstract names** of a namespace a process made carry an 8-byte tag (`0xff 'n' 's' 0xff`, then the namespace's **tag number**
in four bytes of six bits each, the lowest first, each with bit 7 set), inserted after the leading NUL (a name past 110 bytes then
`EINVAL`); in the first namespace a name that starts with the mark is tagged too, with number 0. Every byte of a tag is 0x80 or above:
the guest prints a name's bytes as they are in its tables, so a tag holds no line end, no NUL and no `@`. A made namespace takes the
lowest free tag number and gives it back at its end. On output (getsockname, getpeername, accept, the receive calls) the tag goes
**whichever namespace it is of**: a name of another namespace shows as its owner gave it and names nothing here, as in the kernel. An
autobind in a made namespace gives the tag and 5 hex digits (the low 20 bits) of one global counter (1,024 tries past `EADDRINUSE`,
then `ENOSPC`).

**The last name of a bind** is made as given, as the kernel makes a new name:

| Path of a bind | Answer |
|---|---|
| The last name is a symbolic link | The link is not followed: the name exists, `EADDRINUSE` |
| The last name is `.` or `..`, or the path is only slashes | `ENOTDIR` when the part before it is not a directory, else `EADDRINUSE` |
| A trailing slash | `EADDRINUSE` when the name exists, else `ENOENT` (before the read-only check) |
| A name on a read-only mount of the view | `EADDRINUSE` when the name exists; another lookup error as it is; else `EROFS` |

A connect or a send whose path ends in a slash, `.` or `..` needs a directory there (`ENOTDIR`).

`sendto` with an address on a connection-oriented Unix socket (stream or sequenced packet) resolves nothing: it checks the length
(above 128 `EINVAL`), reads the address (`EFAULT`), and passes the family alone (no address for a length of 0), since the kernel only
asks whether there is one. `sendmsg` always resolves its address.

**Shared ports of a made namespace.** The helper makes every IP socket of a made namespace, so the guest kernel sees one owner of all
and would let any user join a port with `SO_REUSEPORT`. The sentry keeps the kernel's rule there itself:

1. A made namespace holds a list of shared ports: the socket type, the port, **what the socket covers**, the owner (the binder's
filesystem uid), and weak references to the sockets. One lock of the namespace guards it. A socket covers an IPv4 address, an IPv6
one, or both: the IPv6 wildcard covers both families' unless the socket has `IPV6_V6ONLY`, and a mapped address is IPv4's.

2. Every `bind` of an IPv4 or IPv6 socket of a made namespace runs under the lock. One without `SO_REUSEPORT` is the guest's alone:
no other socket can join its port.

3. A bind with `SO_REUSEPORT` and a port: an entry of the same type and port that covers one address with it (equal, or either the
wildcard) and has **another owner** answers `EADDRINUSE`. Otherwise the guest's `bind` runs, and the socket is entered.

4. A bind with `SO_REUSEPORT` and **port 0**: the guest could pick a port that another owner shares. The sentry clears the option for
the guest's `bind`, so the guest picks a port of the socket's own, sets it again and enters the socket.

5. A socket can also come to share its port later: `listen` of an unbound socket, and `SO_REUSEPORT` or `IPV6_V6ONLY` set on a bound
one. Each runs under the lock and enters the socket with what the guest answers for it.

The first namespace needs no list: its sockets have their own owners in the guest kernel.

### The tables of `/proc/net`

The first namespace's `/proc/<pid>/net` holds 22 files. 21 are the guest's text, read through the sentry's own process directory; the
Unix table is written anew. A tenant reads there no more than what it may know:

1. **No table shows where the guest kernel keeps a socket.** The address column of `tcp`, `tcp6`, `udp`, `udp6`, `raw`, `raw6`,
`netlink`, `packet` and `unix` reads as zeros of the same width. The kernel prints the lines of `netlink` and `packet` in the order of
a hash of its own over those addresses, so the sentry sorts them: by protocol, then by inode.

2. **The Unix table has a line for each socket the sentry knows** that the guest's table has too, in the guest's order: a socket of the
namespace that a process holds or that waits in a message. The name comes from the sentry's records (the given path, the name without its tag),
the counts, the flags and the state from the guest. A socket of the sentry's own, of a made namespace, or of a connection that no
`accept` took has no line.

3. **A name cannot write a line.** The guest prints a name's bytes as they are, line ends too. The sentry passes over the guest's text by
the length of each name it knows, and writes a line end in a shown name as `\012`.

### Peer identity

Every process shares one real user in the guest, so the guest's `SO_PEERCRED` would name the sentry. The sentry keeps identity itself:

1. `bind` (and the autobind of a made namespace) registers a **listener** keyed by the socket's (device, inode), or its abstract
name: its owner (PID, effective uid and gid) and a queue of (identity, server half). A first-namespace autobound socket has no key.
A connect or a send keys the socket it resolved (`O_PATH` open, then its device and inode), not the name, so a link or a rename
of the name cannot shift the key.

2. `listen` sets the owner again; a Unix listener is its own peer.

3. `connect` to a registered listener holds the listener's queue lock **around the guest's `connect`**, makes a server half (with
passcred on until accept), pairs it with the client's half, and pushes the client's identity; a datagram connect takes the listener's
half as peer. The client's peer is the listener's owner.

4. `accept` holds the same lock around the guest's `accept4`, pops the front entry, and gives the new socket that identity as peer, the
listener's family, namespace, passcred and bound name. A wait for a connection happens outside the lock. So the guest's accept queue and
the identity queue stay in the same order.

5. `SO_PEERCRED` answers the recorded peer: the PID as the reader sees it (0 for the sentry's process 1 or a PID outside the reader's
namespace), the IDs through the reader's mapping (65,534 when unmapped); with no peer `{0, -1, -1}`, as the kernel answers. A buffer
shorter than 12 bytes gets the first bytes. The guest is never asked.

### Sender identity

`SCM_CREDENTIALS` would also name the sentry, so a sender that names credentials, or sends to an end with `SO_PASSCRED`, attaches a
**credential token**: an empty memfd, one for each identity (PID, uid, gid), sent as the **last** `SCM_RIGHTS` descriptor of the message.

1. Named credentials, checked in this order: exactly 12 bytes, and a uid and gid the sender's user namespace maps (`EINVAL`); a PID
other than the sender's own (as its PID namespace sees it) needs `CAP_SYS_ADMIN` over the owner of the sender's PID namespace
(`EPERM`); a uid other than the sender's real, effective or saved one needs `CAP_SETUID`, a gid likewise `CAP_SETGID` (`EPERM`);
then another PID that names no process `ESRCH`. They never reach the guest.

2. With no named credentials and no passcred end in the sentry (one global count), a send pays one load.

3. On receive, a last descriptor that is a token is closed and names the sender; the `SCM_CREDENTIALS` the receiver reads is that
sender, else the sender of the unread rest of a token's part (below), else nobody where the guest's message says PID 0 (it carried no
identity), else the connection's recorded peer, else nobody (PID 0, IDs 65,534). The PID and IDs are shown as the reader sees them.

4. A stream read with a token sender, not a peek, that fits one request reads on (peeking 1 byte and up to 64 bytes of control first)
while the next write carries no descriptor and has the same sender, or any sender when the reader has no `SO_PASSCRED`. **A send to a
paired end of the sentry with a token records the part's length** (the bytes that call sent) at that end, in the stream's order; a
read that takes a token takes the next length, and the bytes of that part it did not read keep its sender, for that many bytes of the
next reads, whatever the guest shows of them. A part with no recorded length keeps its sender until a read of no token.

**The token table.** One table of the sentry maps a sender to its token and a token's (device, inode) to its sender. It holds 256
senders. A new sender past that moves the oldest to a list of 1,024 **former tokens**: a former token stays open, so no other file takes its
inode, and still names its sender to a receive, but its sender's next message takes a new token. The oldest former token is closed when
the list passes 1,024. A message in flight with a closed token delivers it as an extra empty regular-file descriptor, and its
`SCM_CREDENTIALS` shows the connection's peer (a stated limit).

### Descriptor passing

| Case | Rule |
|---|---|
| Sending to a peer in the sentry | Each file travels as a **file token**: the write end of a pipe whose read end the sentry keeps with the open file, keyed by the write end's device and inode; the receiver installs **the same open file**. A peek leaves the token, a receive takes it. The peer is in the sentry when the sender's socket is a Unix socket of the sentry and the address names a registered listener with a live half, or the socket has a paired half |
| Sending to a peer outside | The real descriptor; a file that is the sentry's own (a terminal, a signalfd) answers `EBADF` |
| Receiving | All descriptors join the first `SCM_RIGHTS` message; those beyond the room are closed and `MSG_CTRUNC` set. A real descriptor must pass the open type check (`EPERM`); a received socket must be a kind `socket` makes (Unix; TCP, UDP or ICMP of IPv4 and IPv6; a route socket joined only to the listed groups), else `EPERM`, counted. **It is installed non-blocking** in the guest kernel, so no sentry thread blocks inside the guest kernel on it: the sentry sets `O_NONBLOCK` on a received socket or FIFO, and the open file keeps the status its sender opened it with (the access mode, `O_APPEND`, `O_DIRECT`, `O_NOATIME`; never `O_NONBLOCK`). A received socket's family is recorded before its number exists |
| An install that fails | As the kernel's: the process gets the files installed before it, the rest are closed, `MSG_CTRUNC` is set, and the receive answers its data. A table with no free number is one cause |
| A refused kind | The receive answers `EPERM`. Each number already installed goes back, but only while it still holds the file this receive put there |
| A control buffer that faults | No file stays installed (each goes back while its number still holds it), `MSG_CTRUNC` is set where a file had been installed, the control length is 0, and the receive answers its data |
| A data buffer that faults (a message read through the sentry's buffer) | The sentry closes the message's descriptors and answers the fault |

**Limits.** One send carries at most 253 descriptors in all its `SCM_RIGHTS` messages (`EINVAL`), checked before the sentry takes a
file or makes a token. A message to a `SO_PASSCRED` end carries one more for the sender's credential token, so such a message holds at
most 252 of the application's descriptors (Linux 253: a known difference). A new file in flight of a real user is refused while that
user's count is above its `RLIMIT_NOFILE`, as the kernel's rule (`ETOOMANYREFS`, below).

### Files in flight

A file token holds its open file while its message waits in a queue. The guest kernel cannot collect a token that no process can
receive: it sees a pipe end, not the socket the token names. A Unix socket in flight in its own queue, or a network namespace's file in
flight in a message that its own socket holds, would stay until the sandbox ends; 64 such namespace files would refuse every later
network namespace. So the sentry collects them as the kernel collects its own files in flight.

**State**, under one lock of the sandbox:

| Item | Content |
|---|---|
| Token table | (device, inode) of the pipe's write end to: the open file, the pipe's read end, the sender's real uid, and a weak reference to the Unix half whose queue takes the message |
| User counts | The tokens of each real uid; an entry at 0 is removed |
| A Unix half's token count | The tokens that name this socket or wait in its queue (an atomic counter, changed only with the table) |
| The look flag | One atomic flag of the sentry: a look may find a token to drop |

**A new token** (one for each file of a send to a peer in the sentry):

1. If the look flag is set, or the sender's count is already above its limit, run a look first.

2. If the count is still above the limit, answer `ETOOMANYREFS`. The limit is the sender's `RLIMIT_NOFILE`; a sender with
`CAP_SYS_RESOURCE` or `CAP_SYS_ADMIN` has none.

3. Make the pipe, record the token, and raise the two counts.

**A send that does not go through** (the guest refuses it, or a later descriptor is bad) leaves its tokens in no message. The send
closes its write ends at its end and then polls the read ends of **its own** tokens: each that hung up is dropped at once. A token that
a message holds keeps a write end there and stays.

**A look** visits each token once:

1. Clear the look flag.

2. **Hung-up pass**: one `poll` with no wait over every read end. A read end that reports `POLLHUP` belongs to a message that ended
with its socket: drop those tokens.

3. **Unreachable pass**:

   1. Count the tokens that name each open file.

   2. A Unix socket is **unheld** when its open file has no holder but tokens (its holders equal the tokens that name it). If none is
unheld, the pass ends.

   3. For each token: when its queue's socket is unheld, list the token under that queue, with the unheld socket it names; otherwise
(a process holds the queue's socket, or the sentry does not know the holder) the unheld socket it names is **reached** and starts
the walk.

   4. Walk: each reached socket reaches the unheld sockets that the tokens of its queue name.

   5. Drop every token listed under a queue that was not reached. Each token is judged before any is dropped.

4. A dropped token gives back its counts and its hold of the file. A socket whose last file ends closes its real descriptor, and the
guest drops its queue.

5. If a dropped token named a socket that a token still touches, set the look flag: the tokens of that socket's queue hang up after
it, and the next look finds them.

**When a look runs.** A look costs one `poll` and one pass over all tokens, so it runs only where it may find a token to drop:

| Event | Effect |
|---|---|
| `close` of a descriptor of a Unix socket whose token count is above 0 | A look at once, after the close took the descriptor's hold |
| Any other end of such a descriptor (the end of a process, close-on-exec, `dup2` over it, `close_range`) | The look flag; the end of the descriptor's table entry sets it after it dropped its file |
| A reap of a process, and each new token | A look when the flag is set |
| A receive that dropped descriptors of a Unix socket (the guest set `MSG_CTRUNC`, a data fault, an install that failed, a file beyond the room) | The look flag, when a token may be left |
| A sender's count above its limit | A look before `ETOOMANYREFS` |
| No place for a new network namespace, while a token exists | One look, then one more try, before `ENOSPC`: a message that nobody can receive may hold a namespace |

A close of a socket that no token touches reads one counter and takes no lock. A socket that no process reads, with many tokens in its
queue, costs a later send or a close of another socket no walk. An earlier form walked every token for each socket it reached, at
every send, close and reap; with thousands of tokens that held the sandbox's lock for a quadratic time.

### Control messages and flags

| Item | Rule |
|---|---|
| Send control | At most 4,096 bytes (`ENOBUFS`); a message length below 16 or past the end `EINVAL`; allowed: `SCM_RIGHTS`, `SCM_CREDENTIALS`, `IP_TOS`, `IP_TTL`, `IP_PKTINFO`, `IPV6_PKTINFO`, `IPV6_HOPLIMIT`, `IPV6_TCLASS`, `IPV6_FLOWINFO`, `UDP_SEGMENT`; anything else `EINVAL`; more than 253 descriptors in all `EINVAL`; a descriptor that is not open `EBADF` |
| Receive control | The room is `min(controllen, 4,096)`, or 0 for a null buffer; the guest gets 56 bytes more for a token; messages are cut as the kernel cuts them |
| Name length | A negative length with a name answers `EINVAL`; a length past 128 is cut to 128; a null name has none |
| Vectors | More than 1,024 `EMSGSIZE`; then as `readv` checks them: a negative length `EINVAL`, a segment outside the user half `EFAULT` even with no bytes, and the total stops at `2^31 - 4,096` bytes |
| `sendmmsg`, `recvmmsg` | The count is 32 bits, cut at 1,024; a count of 0 still looks the descriptor up |
| Send flags | `MSG_DONTWAIT`, `MSG_NOSIGNAL`, `MSG_MORE`, `MSG_CONFIRM`, `MSG_OOB`, `MSG_EOR`; anything else `EOPNOTSUPP` (`MSG_ZEROCOPY` and `MSG_FASTOPEN` included). The guest always gets `MSG_DONTWAIT |
| Receive flags | `MSG_CTRUNC`, `MSG_OOB`, `MSG_ERRQUEUE`, `MSG_DONTWAIT`, `MSG_PEEK`, `MSG_TRUNC`, `MSG_WAITALL`, `MSG_CMSG_CLOEXEC`, `MSG_NOSIGNAL`, and `MSG_WAITFORONE` for `recvmmsg`; anything else `EOPNOTSUPP`. A peek keeps file tokens and strips credential tokens |
| `MSG_OOB` on a Unix socket | `EOPNOTSUPP`, send and receive: the guest's urgent data of Unix sockets stays out of reach. TCP keeps it |
| `MSG_CMSG_COMPAT` (`0x80000000`) | `EINVAL` before the descriptor, in `sendmsg`, `recvmsg`, `sendmmsg` and `recvmmsg` |

### Socket options

**One table** names every option the sentry passes to the guest, with the size of its value. `setsockopt`, `getsockopt` and the
sentry's own seccomp filter are all built from it, so the filter cannot lag the calls.

| Level (number) | Options (size in bytes) |
|---|---|
| `SOL_SOCKET` (1) | `SO_REUSEADDR`, `REUSEPORT`, `KEEPALIVE`, `RCVBUF`, `SNDBUF`, `ERROR`, `TYPE`, `BROADCAST`, `ACCEPTCONN`, `DOMAIN`, `PROTOCOL`, `PASSCRED`, `DEBUG`, `DONTROUTE`, `OOBINLINE`, `PRIORITY`, `RCVLOWAT`, `SNDLOWAT`, `TIMESTAMP`, `TIMESTAMPNS`, `NO_CHECK`, `DETACH_FILTER`, `LOCK_FILTER`, `DETACH_REUSEPORT_BPF`, `BINDTOIFINDEX`, `RXQ_OVFL`, `BPF_EXTENSIONS`, `MARK`, `TIMESTAMP_NEW`, `TIMESTAMPNS_NEW` (4 each); `MEMINFO` (36); `BINDTODEVICE` (16); `LINGER` (8); `RCVTIMEO`, `SNDTIMEO` (16) |
| `IPPROTO_TCP` (6) | `TCP_NODELAY`, `CORK`, `USER_TIMEOUT`, `KEEPIDLE`, `KEEPINTVL`, `KEEPCNT`, `MAXSEG`, `QUICKACK`, `SYNCNT`, `LINGER2`, `DEFER_ACCEPT`, `WINDOW_CLAMP`, `NOTSENT_LOWAT`, `INQ` (4 each); `INFO` (512); `CONGESTION` (16) |
| `IPPROTO_IP` (0) | `IP_RECVERR`, `TOS`, `TTL`, `MTU_DISCOVER`, `PKTINFO`, `RECVTTL`, `RECVTOS`, `MTU`, `RECVORIGDSTADDR`, `MULTICAST_TTL`, `MULTICAST_LOOP`, `FREEBIND`, `TRANSPARENT`, `BIND_ADDRESS_NO_PORT`, `MULTICAST_ALL` (4 each); `MULTICAST_IF`, `ADD_MEMBERSHIP`, `DROP_MEMBERSHIP`, `UNBLOCK_SOURCE`, `BLOCK_SOURCE`, `ADD_SOURCE_MEMBERSHIP`, `DROP_SOURCE_MEMBERSHIP` (12 each); `MCAST_JOIN_GROUP`, `MCAST_LEAVE_GROUP` (136); `MCAST_BLOCK_SOURCE`, `MCAST_UNBLOCK_SOURCE`, `MCAST_JOIN_SOURCE_GROUP`, `MCAST_LEAVE_SOURCE_GROUP` (264) |
| `IPPROTO_IPV6` (41) | `IPV6_V6ONLY`, `TCLASS`, `RECVERR`, `MTU_DISCOVER`, `UNICAST_HOPS`, `MULTICAST_IF`, `MULTICAST_HOPS`, `MULTICAST_LOOP`, `RECVPKTINFO`, `RECVHOPLIMIT`, `RECVTCLASS`, `RECVORIGDSTADDR`, `FLOWINFO`, `FREEBIND`, `TRANSPARENT`, `MULTICAST_ALL` (4 each); `JOIN_GROUP`, `LEAVE_GROUP`, `PKTINFO` (20 each); the six `MCAST_*` as for IPv4 |
| `SOL_NETLINK` (270) | `NETLINK_ADD_MEMBERSHIP`, `DROP_MEMBERSHIP`, `PKTINFO`, `BROADCAST_ERROR`, `NO_ENOBUFS`, `CAP_ACK`, `EXT_ACK`, `GET_STRICT_CHK` (4 each); `LIST_MEMBERSHIPS` (1,024) |
| `IPPROTO_UDP` (17) | `UDP_SEGMENT`, `UDP_GRO` (4 each) |

The table has 115 rows. Of UDP's options only the offloads are in it: the others open the guest's tunnels (`UDP_ENCAP`) or corking.
`SO_RCVTIMEO_NEW` and `SO_SNDTIMEO_NEW` (66 and 67) are the old options (20 and 21) to a 64-bit program, so both calls take them as those.

**The sentry's filter** allows `setsockopt` and `getsockopt` by level (argument 1) and option (argument 2): for each level, in
ascending order of its number, the options of that level; any other pair is refused, and a refused call ends the sentry
([confinement.md](confinement.md#the-sentrys-filter)). No tenant call reaches that refusal, because the calls below answer an option
off the table first. The filter's two lists are the table plus the option the sentry uses for itself:

| Call | Allowed beside the table | Use |
|---|---|---|
| `getsockopt` | `SOL_SOCKET` option 17 (`SO_PEERCRED`) | The peer of the sentry's control socket |

`setsockopt`, checked in order:

1. The descriptor (`EBADF`, `ENOTSOCK`), then a negative length: `EINVAL`.

2. A device-event socket's `NETLINK_ADD_MEMBERSHIP` or `DROP_MEMBERSHIP`: groups 1 to 32 (`EINVAL`; a value shorter than 4 bytes
reads as 0), kept by the sentry only.

3. **An option that needs `CAP_NET_ADMIN`**, which no sentry thread holds, answers `EPERM` after the checks the kernel makes first.
The nine options: `SO_RCVBUFFORCE`, `SO_SNDBUFFORCE`, `SO_PREFER_BUSY_POLL`; `TCP_REPAIR`; at `IPPROTO_IP` options 16 and 17 (the
IPsec and transform policies); at `IPPROTO_IPV6` options 34, 54 and 59 (the IPsec policy, the hop-by-hop and the destination
options). At `SOL_SOCKET` a length below 4 answers `EINVAL` and the value is read (`EFAULT`); `SO_PREFER_BUSY_POLL` with value 0
answers 0. `TCP_REPAIR` on a socket that is not a TCP stream answers as an unknown option (step 8); else a length below 4 `EINVAL`,
the value is read, then `EPERM`.

4. A route socket's `NETLINK_ADD_MEMBERSHIP`: a group that names none (0, a value shorter than 4 bytes, or above 39) answers `EINVAL`
from the sentry; a group outside 1, 5, 7, 9, 11 answers `EPERM`, counted. The value that the check read is the one that reaches
the guest.

5. `TCP_ULP`: `ENOENT`. **TCP Fast Open is not offered.** `TCP_FASTOPEN` of a TCP socket (a length below 4 `EINVAL`, the value is
read) answers 0 with no effect, counted: a listener's clients connect in full before they send. `TCP_FASTOPEN_CONNECT` answers
`EOPNOTSUPP`, since a delayed connect would hide that from its program. Both read as 0.

6. **Socket filters**: `SO_ATTACH_REUSEPORT_CBPF` on a device-event socket `ENOPROTOOPT`, counted; `SO_ATTACH_FILTER` on a socket other
than a device-event one answers `EPERM` on TCP and `ENOPROTOOPT` otherwise, counted, before its shape is read. Then the shape: 16 bytes,
1 to 4,096 instructions (`EINVAL`), and the instructions are read (`EFAULT`). A device-event socket takes the filter with no effect;
`SO_ATTACH_REUSEPORT_CBPF` elsewhere is **taken with no effect** and answers 0, counted (refusing it broke a QUIC server). No
program of a tenant reaches the guest's checker.

7. `SO_DETACH_FILTER` on a device-event socket: a length below 4 `EINVAL`; 0 when a filter was taken, else `ENOENT`.

8. Not in the table: `EOPNOTSUPP` at a level other than `SOL_SOCKET` on a Unix socket, else `ENOPROTOOPT`.

9. **What an IPv6 stream is asked to keep of each packet** (`IPV6_RECVPKTINFO`, `RECVHOPLIMIT`, `RECVTCLASS`, `RECVORIGDSTADDR`,
`FLOWINFO`): the sentry keeps the value and answers it to a read, and the guest is not asked. A stream has no packet to tell of, and
the guest's TCP would hold a copy of a header for each. A connection takes the values of its listener.

10. In the table: the bytes, cut to the option's size, go to the guest. The sentry keeps beside it what its own waits need: the receive
low mark as the guest took it (`SO_RCVLOWAT`), and whether `SO_LINGER` has a time above 0. `SO_PASSCRED` also sets the Unix half; `SO_RCVTIMEO` and
`SO_SNDTIMEO` are also kept by the sentry (fewer than 16 bytes `EINVAL`; microseconds outside 0 to 999,999 `EDOM`; `{0, 0}` none; a
negative second count expires at once).

`getsockopt`, checked in order:

1. The descriptor, then the caller's length: a negative length answers `EINVAL`. `SO_ERROR` first answers an error that a call left for
the next one (`recvmmsg`, below), once.

2. `SO_PEERCRED`: the sentry's record ([Peer identity](#peer-identity)).

3. A device-event socket's `SO_PROTOCOL` reads 15, cut to the buffer. Its `NETLINK_LIST_MEMBERSHIPS` is the sentry's: 4 bytes of
groups when any is joined and the buffer holds them, and the answered length is the room it needs (0 with no group).

4. Not in the table: the error of step 8 above, but `EOPNOTSUPP` for an IPv4 socket at a level of no protocol of its own, as the IP layer
refuses such a read. `SO_GET_FILTER` has the number of `SO_ATTACH_FILTER` and is not in the table.

5. In the table: the guest is asked with a buffer of `min(size, length)`, a length of 0 included. The sentry writes the bytes the
guest wrote, and the length the guest answered, which may exceed them (the list of memberships answers the room it needs, and is
written in whole 4-byte words only).

`SO_MARK`, `IP_TRANSPARENT` and `IPV6_TRANSPARENT` reach the guest, which refuses a set (`EPERM`): no sentry thread holds
`CAP_NET_ADMIN`; `SO_BINDTODEVICE` changes need `CAP_NET_RAW`, which none holds. Not served: `SO_ATTACH_BPF`,
`SO_ATTACH_REUSEPORT_EBPF`, `SO_PEERSEC`, `SO_PEERGROUPS`, `SO_PEERPIDFD`, `SO_TIMESTAMPING`, `SO_ZEROCOPY`, `SO_BUSY_POLL`,
`SO_COOKIE`, `SO_PEEK_OFF`, `SO_TXTIME`, `TCP_FASTOPEN_CONNECT`, `TCP_MD5SIG`, `IP_HDRINCL`, `IP_OPTIONS`, `IPV6_MTU`, `UDP_ENCAP`, `UDP_CORK` (a corked datagram grows in the guest over many calls, and its length
and pages are what the kernel's faults were in; `MSG_MORE` serves a program that gathers one),
and every option at `SOL_PACKET`, `SOL_TLS` and `SOL_ALG`.

### connect, accept, send and receive

A blocking wait on a socket uses the thread's primitive on one poll entry: with no timeout it answers `ERESTARTSYS` when interrupted;
with `SO_RCVTIMEO` or `SO_SNDTIMEO` it answers `EINTR`, and expiry `EAGAIN`. The timeout is read at the first wait of the call and
ends them all; a send on a Unix stream counts it anew after each part that went, as the kernel does.

**An unread entry of the error queue.** `poll` reports `POLLERR` for as long as an entry waits in the socket's error queue: an ICMP
error on a socket with `IP_RECVERR` or `IPV6_RECVERR`, or the one that refused a TCP `connect`, which needs no option. The entry is the
program's and the sentry never takes it. A blocking call sleeps beside it (receive, `read`, send, `write`, `connect`, `accept`,
`sendfile`, `splice`):

1. Wait with `poll`. Where it reports the wanted event or `POLLHUP`, try again.
2. Where it reports `POLLERR` alone, try once: an error of the socket itself looks the same, and the try takes it and answers it.
3. The try found nothing: make an `epoll` of the call's own with the wanted event and `EPOLLET`, take the first edge, which tells the
state of now, and try once more. No memory for the `epoll` answers `ENOMEM`.
4. From then on: look at the socket without waiting (one change may stand for two datagrams), else sleep on the `epoll`, which wakes
at a change alone. The `epoll` ends with the call.

**Whose the error is.** Where a call has moved bytes, `POLLERR` ends it only if the error is the socket's. For a socket that is not TCP
it always is. For TCP the sentry asks `FIONREAD`, which takes the socket's lock, so that what was under way is settled, then the state
of `TCP_INFO`: a closed connection has the error; an open one has it only where the program set `IP_RECVERR` or `IPV6_RECVERR`, and not
where the entry is that of a refused `connect`, which the sentry marks at the `connect`.

| Call | Rule |
|---|---|
| `bind` | The address rules above; a device-event socket and a route socket as [Route netlink](#route-netlink) says; a shared port of a made namespace as above |
| `connect` (no registered listener) | Call the guest; while blocking and the answer is `EINPROGRESS` or `EALREADY`, wait for `POLLOUT` (expiry of `SO_SNDTIMEO` answers `EINPROGRESS`) and call again, until the answer is another one; `EISCONN` after a wait is success |
| `connect` to a Unix listener whose queue is full | A non-blocking socket answers `EAGAIN`. A blocking one **waits in the listener's line**: it stands in the line, asks the guest again, and sleeps until an `accept` tells the first of the line, or for 1 ms, doubled up to 50 ms (the first look finds a place that a listener outside the sentry freed). `SO_SNDTIMEO` answers `EAGAIN`; a signal `ERESTARTSYS`, or `EINTR` with a timeout. A longer backlog (`listen` again) and the listener's end tell the whole line. A thread that leaves after it was told tells the next |
| `accept`, `accept4` | In this order: the descriptor (`EBADF`); flags other than `SOCK_NONBLOCK` and `SOCK_CLOEXEC` `EINVAL`; the lowest free number, held for the whole call ([files-and-paths.md](files-and-paths.md#the-processs-table)), `EMFILE` where there is none, before the wait and with the connection left in the queue; no socket `ENOTSOCK`; the identity rule above. The address length is read after the connection is taken: a negative length, or a fault of the address, closes the new socket and answers the error (`EINVAL`, `EFAULT`). A blocking `accept` of a socket shut for reading answers `EINVAL`: it is readable for ever and gives no connection. A TCP connection takes its listener's timeouts, low mark, linger and kept IPv6 values |
| `getsockname`, `getpeername` | The guest's answer with the given name of a bound path and without the tag of the socket's own namespace; a device-event socket shows the sentry's groups; a negative length `EINVAL`; the name is cut to the length, and the full length is answered |
| Send | A non-blocking `sendto` of one range with no address and no credential token is carried by the enter ([platform.md](platform.md#carried-calls)). Otherwise, in pieces of at most 64 ranges and 1 MiB from the process's pages (the address and control with the first piece), or one copy of at most 8 MiB for a message that does not fit one request (`sendmsg` above 8 MiB `EMSGSIZE`); `sendto` cuts its length at `2^31 - 4,096`; a blocking send that meets `EAGAIN` or `EINPROGRESS` (a Fast Open connect) waits for `POLLOUT`; `EFAULT` with nothing sent answers `EMSGSIZE` for an ICMP or IPv4 UDP datagram above 65,535 bytes, `EINVAL` for an echo below 8 bytes, else `EFAULT`; an error after a partial send answers the count |
| Receive | The guest gets `MSG_DONTWAIT` (and not `MSG_NOSIGNAL` or `MSG_WAITALL`). Blocking unless non-blocking, `MSG_DONTWAIT`, `MSG_ERRQUEUE` or `MSG_OOB`. A `recvfrom` of one range with no address, no control and only `MSG_DONTWAIT` or `MSG_NOSIGNAL` is carried by the enter; for a blocking socket its `EAGAIN` comes back to the sentry, which waits. A blocking `EAGAIN` waits for `POLLIN` (a datagram socket shut for reading answers 0). `MSG_WAITALL` on a blocking stream reads until full, end of file, an error or a failed wait; on TCP a receive that has a part asks again only where bytes wait (`FIONREAD`) or the stream has ended, so an error that ends the stream (`ECONNRESET`) stays for the next call and `SO_ERROR`. With `MSG_PEEK` it answers the bytes there are. **A stream's bytes go straight to the pages**, in as many requests of at most 1 MiB as they need: a fault answers what landed before it and loses nothing, and the next part is asked for only where bytes wait. A message, and a peek, is one request, or goes through a buffer of at most 8 MiB. **The low mark** (`SO_RCVLOWAT`): a blocking receive of a stream waits until the mark or the asked length is there, or the end, an error, a signal or the timeout; TCP's poll tells it, for a Unix stream the sentry reads on. A mark above 1 keeps the call from the enter. **The urgent mark**: a receive that moved bytes ends at the mark (`SIOCATMARK`), so no answer spans it. A part the space receives straight into the application's ranges stays there: each later part goes after the bytes already there, bytes the sentry holds are written after the part that landed, and the count is their sum |
| `shutdown` | A datagram socket shut for reading marks itself before the guest call (so a blocked receive wakes) and unmarks on a guest error other than `ENOTCONN` |
| `sendmmsg`, `recvmmsg` | `MSG_CMSG_COMPAT` first, then (`recvmmsg`) the timeout's errors (`EFAULT`; a negative second count or nanoseconds outside 0 to 999,999,999 `EINVAL`), then the descriptor. One message at a time; an error after the first, a failed write of a message's length included, answers the count. `MSG_WAITFORONE` adds `MSG_DONTWAIT` after the first; the timeout is checked after each message. `recvmmsg` also keeps the kernel's rest: a pending `SO_ERROR` of a stream answers before the first message; an error after the first, other than `EAGAIN` and a signal's, is the next receive's or `SO_ERROR`'s; it ends after a message with `MSG_OOB`; the time that is left is written back to the timeout (`EFAULT`) |
| A ping socket | A send goes through the sentry's copy, so its first byte is the one that was checked: an extended echo (type 42, for IPv6 160) answers `EINVAL`, since the guest's answer to it names its interfaces. `sendfile` and `splice` to it send a copy too |
| The last close of a TCP socket with a linger | `close` waits for the unsent bytes as long as the program asked. **At the end of a thread or a process it does not**: the sentry sets the linger off first, as the kernel ends a process's sockets, so no wait of a tenant's choice holds an ending thread. A linger of time 0 stays, since it is a reset |
| Device-event socket | A send is dropped and answers its length |

**A closed stream and a pending error.** The kernel's one send that moved a part answers the part and leaves the rest to the next
call. The sentry sends in several calls of the guest, so it keeps two rules, in every send loop (`send*` and `write` to a socket):

1. `EPIPE` raises `SIGPIPE` (unless `MSG_NOSIGNAL`) **only where no byte went**. After a partial send the call answers its count, and
the next call meets the closed stream. A pipe signals whatever went before.

2. A send that moved bytes **looks at its socket before it goes on**: one `poll` for `POLLOUT` that does not wait. `POLLERR` that is
the socket's own ends the send with its count, so the socket's error (`ECONNRESET` after a reset) stays for the next call and `SO_ERROR`. A wait for room
is followed by the same look. Without it, the sentry's second send would take the error and
drop it, and the process's next write would answer `EPIPE` with a signal where Linux answers the error.

The look costs one call of the guest before each further send of a blocking send that already moved bytes (design goal, not
measured). A send that moves its whole count, and one that moves nothing, make no call more.

### A write to a socket

| Write | Path |
|---|---|
| To a netlink socket (`write`, `writev`, `sendfile`, `splice`) | The sentry's copy and rewrite, as every netlink send ([Route netlink](#route-netlink)) |
| To a Unix socket whose end or peer has `SO_PASSCRED` | A send with a credential token; a datagram longer than one request keeps the copy. The guest's own `sendfile` and `splice` would attach the sentry's identity, so such a socket takes the sentry's copy |
| A non-blocking write | Carried by the enter as a write; `EAGAIN` is the application's answer |
| A **blocking write of one range** | Runs at the enter as `sendto` with `MSG_DONTWAIT |
| A blocking write of several ranges, or one the enter did not take | The sentry's loop: requests of at most 64 ranges and 1 MiB until every byte left, with the two rules above |
| A `write` of one range above 1 MiB | The sentry's copy, in pieces of at most 8 MiB, each a write of the guest, with the two rules above; a non-blocking socket ends after the first piece |
| A `writev` to a socket that is no byte stream, past one request | One copy and one write of the guest, so a message is not split; above 8 MiB `EMSGSIZE` before any byte goes |

Rules of the blocking write at the enter:

1. It is not used for a Unix socket that is no byte stream, or for a Unix socket the sentry did not make: the kernel's `write` ends a
record on a sequenced-packet socket, which a send with these flags does not.

2. When the enter moved a part, the sentry goes on from the bytes that moved, **only to the open file the enter wrote to**: the file
under the process's number must still be a socket whose real descriptor is the one the thread held for the enter, and its writes
must not need a credential token by now. Otherwise the write answers the bytes that moved, as a write that a signal stopped. No byte
goes out twice and none goes to another file.

3. `EAGAIN` at the enter is the sentry's: it waits for `POLLOUT` under `SO_SNDTIMEO` and sends again.

Evidence (sandbox-lab): historical measurement. A build for the lab that sent a blocking one-range write at the enter, and lacked
only the rule that the count is taken whole, took 16.0 % less time for a messaging bench of threads and 9.5 % less for one of
processes; one write of a ping-pong saves about 0.1 us of a round trip of 13 to 17 us. The built form is not measured apart
([provenance.md](../provenance.md#measurements), M-207).

### Paths of the guest's sockets that stay open

Four paths reach more of the guest kernel's socket code than a plain copy of bytes would. Each is open for a reason:

| Path | Decision | Reason |
|---|---|---|
| Pages of a file or of a pipe into a TCP or a Unix stream socket (`sendfile`, `splice`) | Open. A UDP and a ping socket take bytes alone | A server of files sends the pages of the cache; a copy through the sentry would cost it one more copy of every byte (not measured). A datagram is built in place around the pages it is given, which is where a fault of the guest's code would write into a file that its sender may only read |
| `UDP_SEGMENT` | Open, as an option and as a control message | Without it a sender of QUIC makes one call for each datagram. The bytes are copied, no page is lent |
| A TCP send whose buffer is a mapping of a file on a network filesystem | Open | The guest copies the bytes while it holds the socket, and the copy may wait for the file's server. The sentry would have to look every send's ranges up in the process's mappings to read such a range first; every send would pay for that |
| The guest's own error answer to a netlink request | Open for the reads on the list | Every other request is refused by an answer that the sentry writes. A listed read goes to the guest rebuilt from its shape, so the message that the guest's error quotes is one the sentry wrote |

### What a start closes

Five features of the sockets reach code of the guest kernel that few programs need. Each is open unless the template's start closes it
([integration.md](integration.md#registration-and-tools-releases)), and a closed one answers as a kernel that was built without it:

| Closed | Answers | No longer in the filter |
|---|---|---|
| `multicast` | A join of a group `ENODEV`; a leave `EADDRNOTAVAIL`; a change of a group's sources `EINVAL`; a read of any of these options `ENOPROTOOPT`; a send or a `connect` to a group, in an IPv4-mapped address too, `ENETUNREACH` | The 20 options of groups, for `setsockopt` and `getsockopt` |
| `urgent_data` | `MSG_OOB` of a send and of a receive `EOPNOTSUPP`; `SIOCATMARK` `ENOTTY` | `MSG_OOB` of a send |
| `congestion_control` | `TCP_CONGESTION` with another name than the one that the socket has `ENOENT`; with that one 0. The name may be read | `TCP_CONGESTION` for `setsockopt` |
| `socket_timestamps` | `SO_TIMESTAMP` and `SO_TIMESTAMPNS`, in both numbers of each, `ENOPROTOOPT`; `SIOCGSTAMP` `ENOTTY` | The four options and `SIOCGSTAMP` |
| `network_namespaces_max = 0` | A `clone` or an `unshare` with `CLONE_NEWNET` `EINVAL`, after the check of the caller's capability; with another number, `ENOSPC` while as many are held | `unshare` in the broker's filter |

**What only sets a field of a socket stays open** (`IP_MULTICAST_TTL`, `IP_MULTICAST_LOOP`, `IP_MULTICAST_IF`, `IP_MULTICAST_ALL` and their
IPv6 kin, `SO_OOBINLINE`): a language runtime sets such an option on every socket that it makes and fails on an error. `SIOCATMARK` stays in the
filter with urgent data closed, because a peer outside may send some all the same, and the sentry's own receive asks whether it stands at it.
Each use of what is closed counts as `closed-feature` in `refused_requests_total`, and the first is logged.

### Arguments from the switcher's copy

A socket call reads its small arguments from the copy the switcher makes at the call's exit
([platform.md](platform.md#argument-copies)), and writes a small answer as a result that lands at the enter
([platform.md](platform.md#results-that-land-at-the-enter)). The rule for each call:

| Call | From the copy | Written at the enter |
|---|---|---|
| `getsockopt` | The caller's 4-byte length | The value, then its length |
| `getsockname`, `getpeername` | The caller's 4-byte length | The name, then its length |
| `sendmsg`, `recvmsg` | The 56-byte message header | — |
| `sendmmsg`, `recvmmsg` | The first 56-byte header; `recvmmsg`'s 16-byte timeout | — |
| `connect`, `bind`, `setsockopt` | The address or the value, sized by the next argument | — |

`accept` and `recvfrom` read their address length with a request: Linux reads it after the wait. The array of buffers that a header
points at is read with a request too: the switcher copies an argument, not what an argument points at. A call writes at the enter only
when nothing is left to undo: the guest already answered a `getsockopt`, and a range that cannot take the answer makes the call answer
`EFAULT`. Evidence (sandbox-lab): historical measurement. `getsockopt` takes 1,023 ns for 1,653, `getsockname` 977 for 1,608,
`getpeername` 980 for 1,631, and a `sendmmsg` with its `recvmmsg` 4,134 for 4,621 (M-205); a `sendmsg` with its `recvmsg` 2,652 ns
for 3,025 (M-206) ([provenance.md](../provenance.md#measurements)).

**Socket ioctls**: `FIOSETOWN`, `SIOCSPGRP`, `FIOGETOWN`, `SIOCGPGRP`, `FIONREAD`, `TIOCOUTQ`, `SIOCATMARK` and `SIOCOUTQNSD` of a TCP
socket (`ENOTTY` elsewhere), `SIOCGSTAMP`, `SIOCGIFCONF` (a null buffer
answers the length; at most 64 KiB) and the 12 network device reads; a Unix socket of a made namespace asks its namespace's query socket
(an IPv4 datagram socket the helper makes once). `SIOCETHTOOL` answers `EOPNOTSUPP`; the private device requests and everything else
`ENOTTY` ([io-and-pseudo-files.md](io-and-pseudo-files.md#ioctl)).

## Route netlink

**Bind.** A route socket's `bind` checks in order:

1. An address shorter than 12 bytes, or of a family other than 16: `EINVAL`, before any port or group.

2. Groups with a bit outside `0x551` (groups 1, 5, 7, 9, 11): `EPERM`, counted; nothing is bound.

3. Port 0 on a socket without a port: the sentry binds `{family 16, port = the caller's PID as its PID namespace sees it, groups}`,
or port 0 (the guest picks) on `EADDRINUSE`, and the call answers 0. Any other bind reaches the guest with the bytes the checks
read. Whether a socket holds a port is a flag of the open file, set at the first bind or found by one `getsockname`.

**Port.** A route socket without a port takes the caller's PID the same way at a connect and at every send: the guest itself would
give the sentry's own ID. `NETLINK_ADD_MEMBERSHIP` takes groups 1, 5, 7, 9 and 11; the sentry answers `EINVAL` itself for 0 and for a
group above 39, the guest kernel's last, so a group that a later kernel adds is refused, not joined.

**Every send** to a route socket (`write`, `sendfile` and `splice` included) is copied and **written anew**: no message a tenant chose
reaches the guest as given. Before the rewrite:

1. The copy holds at most 8 MiB (`EMSGSIZE`).

2. In a made namespace, bubblewrap's two loopback requests become no-ops (below).

3. **The size bound.** The rewrite makes a smaller message, so the guest never sees the size the tenant sent. A send of more than
4,576 bytes (the smallest send buffer a socket can have, 4,608, less the 32 bytes the kernel keeps free) reads the socket's
`SO_SNDBUF`; a send larger than that buffer less 32 answers `EMSGSIZE`, as the kernel's. A smaller send fits every buffer and asks
the guest nothing.

The walk takes messages while 16 bytes remain, and stops at a length below 16 or past the end; the bytes from there never reach the
guest. Each message is written with its header and a new body, padded to 4 bytes:

| Header field | Written |
|---|---|
| `nlmsg_len` (`u32`) | 16 plus the new body's length |
| `nlmsg_type` (`u16`) | As given; `0xFFFF` for a refused read |
| `nlmsg_flags` (`u16`) | As given; for a read (listed or refused) reduced to `NLM_F_REQUEST`, `ACK`, `ECHO`, `ROOT`, `MATCH` (`0x30D`) |
| `nlmsg_seq`, `nlmsg_pid` (`u32` each) | As given |

| Message | Body sent | The guest answers |
|---|---|---|
| A control message (type below 16), a message without `NLM_F_REQUEST`, an empty body | None | Its acknowledgement; it reads nothing more |
| A change (a type whose low two bits past 16 are not 2: `NEW*`, `DEL*`, `SET*`) | Its family byte (17 bytes, padded to 20) | `EPERM`, before a handler reads the body: the sentry holds no `CAP_NET_ADMIN` |
| A listed read | Rebuilt from its shape | Its answer, which the sentry does not rewrite |
| Any other read | None, with type `0xFFFF` | `EOPNOTSUPP` |

| Read (type) | Fixed part, copied as given | Families | Attributes (a number or an address at most 32 bytes, a name at most 128) |
|---|---|---|---|
| `RTM_GETLINK` (18) | 16 bytes: family, pad, device type `u16`, index `i32`, flags `u32`, change mask `u32` | 0, 2, 10, 17 | `IFLA_IFNAME` (3) and `IFLA_ALT_IFNAME` (53), names; `IFLA_EXT_MASK` (29), `IFLA_MASTER` (10); `IFLA_LINKINFO` (18), nested |
| `RTM_GETADDR` (22) | 8 bytes: family, prefix length, flags, scope, index `u32` | 0, 2, 10 | 1 (`IFA_ADDRESS`), 2 (`IFA_LOCAL`) |
| `RTM_GETROUTE` (26) | 12 bytes: family, destination length, source length, TOS, table, protocol, scope, type, flags `u32` | 0, 2, 10 | 1 (destination), 2 (source), 4 (output interface), 15 (table), 16 (mark), 25 (uid), 27 (IP protocol), 28 (source port), 29 (destination port), 31 (flow label). No input interface (`RTA_IIF`, 3): the kernel would build a packet and run its input route |
| `RTM_GETNEIGH` (30) | 12 bytes: family, two pads, index `i32`, state `u16`, flags, type | 0, 2, 10 | 1 (destination), 8 (interface), 9 (master) |
| `RTM_GETRULE` (34) | 12 bytes | 0, 2, 10 | None |

Rules of a listed read:

1. A family outside the read's list refuses the read.

2. A body shorter than the fixed part is the older form of a dump: the output is the family byte and zero bytes up to 4 (no more
than the body held), and the attributes are taken from byte 4.

3. The attribute walk ends at a length below 4 or past the end, as the kernel's liberal parse. The type is compared without its two
flag bits (`0x3FFF`). A listed attribute within its bound is copied whole and padded to 4. An attribute outside the list, or a value
too long, refuses the read.

4. `IFLA_LINKINFO` is written anew: each inner attribute must be `IFLA_INFO_KIND` (1) with a value of at most 128 bytes, else the
read is refused. The nested attribute takes its new length; a length past 65,535 refuses the read.

5. No attribute names a target namespace: a read reaches its own namespace only.

One read refusal and one change refusal are counted a send. A cut message still answers the length the process asked.

**The loopback requests of a made namespace.** The helper set `lo` up when it made the namespace, and the process holds no right to
do it. A send that is one whole message with `NLM_F_REQUEST` becomes `NLMSG_NOOP` (type 1), which the guest acknowledges, when it is
one of bubblewrap's two requests:

| Request | Conditions, all of them |
|---|---|
| `RTM_NEWLINK` (16) | A body of at least 16 bytes; the change mask (0 reads as every flag) includes `IFF_UP`, and the flags under the mask are `IFF_UP` alone; no attribute and index 1, or one `IFLA_IFNAME` of `lo` and index 0 or 1 |
| `RTM_NEWADDR` (20) | Family 2, prefix length 8, flags within `IFA_F_PERMANENT`, scope host (254), index 1; at least one attribute, each `IFA_ADDRESS` or `IFA_LOCAL` of 127.0.0.1 or `IFA_LABEL` of `lo` |

**Device-event sockets** (`NETLINK_KOBJECT_UEVENT`): a route socket that joins nothing. A bind needs 12 bytes of family 16 (`EINVAL`),
and its groups stay in the sentry; a bind with a port reaches the guest with groups 0, and a bind of port 0 takes the caller's PID as
its port the same way. A connect address shorter than 12 bytes, or a
send address shorter than 12 bytes or of another family, answers `EINVAL`. A destination with a port or groups needs `CAP_NET_ADMIN`
(`EPERM`). A send is dropped and answers its length; getsockname shows the sentry's groups. No device event is ever delivered. A
device-event socket of the sentry is its own: a received netlink socket of that protocol is refused, since the guest's would carry the
guest's events.

## Network namespaces

A namespace holds an ID ([files-and-paths.md](files-and-paths.md#namespace-files)), the tag number of its abstract names, its owner user namespace, its list of
shared ports, and for a made one its **helper**: a channel and a cached query socket. `clone` or `unshare` with `CLONE_NEWNET` needs
`CAP_SYS_ADMIN`, unless with `CLONE_NEWUSER` (`EPERM`); the namespace is made before any other change, so a refusal changes nothing; only
the calling thread switches. `setns` needs `CAP_SYS_ADMIN` over the owner and the caller's own. A made namespace has no `/proc/net` (a
helper's private procfs let magic links reach the guest's files) and an empty ping range. A socket of it costs one round trip to its
helper, under the channel's lock; a helper that ended answers `ENETDOWN` for its namespace from then on.

**Holders.** The helper's channel closes when the last holder of the namespace drops it, and the helper exits. The holders are: a
thread in the namespace (which leaves its network, IPC, UTS and cgroup namespaces at its end, before its parent hears of it: a loop of
children that each make one never meets the bound), a socket of it, an open namespace file, a file token that names such a file, and **a bind of the namespace's
file**. A bind whose source is a namespace's file (`/proc/<pid>/ns/net`, or the descriptor link of an open namespace file) mounts the
namespace itself, as the kernel's bind holds the file's object: the path then names that namespace after its processes ended, and an
open of it gives a file `setns` takes ([files-and-paths.md](files-and-paths.md#namespace-files)). At most 64 helpers of one sentry live
at once, or as many as its start says ([What a start closes](#what-a-start-closes)); the next `CLONE_NEWNET` answers `ENOSPC` until a namespace ends and the broker reaps its helper, which the sentry waits for
up to 100 ms. A user without `CAP_SYS_ADMIN` over the sandbox holds at most 16 of them (`ENOSPC` past it), so no tenant user takes
the last place of the others.

### The broker

The sentry starts the **broker** (`agentrun-sentry --netns-broker 3`) before it confines itself, while it has one thread, as a fork
that re-executes the sentry's own binary with an empty environment. The child moves its channel to descriptor 3 and closes every
higher descriptor. A sentry whose launcher gave it a user namespace adds `--userns-fd 4`: the child moves that namespace's descriptor
to 4 and closes everything above 4. Once it is confined it sends a status, and the sentry waits for that word before it runs a program:
**a broker that does not start, or cannot confine itself, fails the start** with its errno. A
launcher may give its own maker channel instead (`--netns-factory-fd`), which sends no first word. On this page **the maker** is the
sentry's end of that channel, to its broker or to the launcher's factory: it makes network namespaces, tenant tmpfs mounts and the
guest copies of view mounts.

**The broker's confinement**, with one thread: as root, its bounding set, effective and permitted sets become `CAP_SYS_ADMIN`,
`CAP_NET_ADMIN` and `CAP_SYS_CHROOT` (`0x241000`), its groups none, its user and group 65533, ambient none; not root, no capability. Then
not dumpable, the parent-death signal (`SIGKILL`), and its filter (`TSYNC`). The broker stays in the guest's first user namespace: its
`CAP_SYS_ADMIN` there counts in every user namespace below it.

| Capability | What the broker or a helper does with it |
|---|---|
| `CAP_SYS_ADMIN` | A helper's `unshare(CLONE_NEWNET)` and its join of the sentry's user namespace; the join of the sentry's mount namespace; `fsopen`, `fsconfig` and `fsmount` of a tenant tmpfs; `mount_setattr` (attributes, a tmpfs's ID mapping, private propagation); `open_tree` of a copy; `move_mount`; `umount2`; `fspick` |
| `CAP_NET_ADMIN` | A helper sets `lo` up |
| `CAP_SYS_CHROOT` | The join of a mount namespace |

| Filter | Allowed |
|---|---|
| Broker | `clone` of `SIGCHLD` or a fork with child-TID flags; `unshare(CLONE_NEWNET)`, unless the start allows no network namespace; `socketpair` of `SOCK_SEQPACKET`; the sentry's 9 socket kinds; `ioctl` `SIOCGIFFLAGS` and `SIOCSIFFLAGS`; `prctl` parent-death and no-new-privs; `seccomp` filter mode; `setns(CLONE_NEWNS)`, and `setns(CLONE_NEWUSER)` only with a user namespace; `fsmount` with `nosuid`, `nodev`, one of six time modes and any of read-only and noexec (24 values); `move_mount` with an empty source path, or empty source and target paths; `open_tree` with exactly clone, close-on-exec and empty path; `mount_setattr` with exactly empty path; `statx` with exactly empty path or exactly no-follow; `umount2` with `MNT_DETACH` and `UMOUNT_NOFOLLOW`; `fcntl(F_GETFD)`; and `recvmsg`, `sendmsg`, `close`, `fork`, `set_tid_address`, `wait4`, `capset`, `write`, `gettid`, `getpid`, `set_robust_list`, `rt_sigprocmask`, `rt_sigreturn`, `mmap`, `munmap`, `brk`, `madvise`, `futex`, `exit`, `exit_group`, `fsopen`, `fsconfig`, `fspick`, `fstatfs` |
| Helper | `recvmsg`, `sendmsg`, `close`, `exit`, `exit_group`, the socket kinds, `fcntl(F_GETFD)` |

Both programs stay under 255 instructions, with and without a user namespace. The broker makes one `statx` that succeeds before it
installs its filter, so no later probe of its library meets the filter. A change of a mount goes by a descriptor alone, never by a path.

**A helper**: the broker forks; the child closes the broker's channel, sets the parent-death signal, **joins the sentry's user
namespace when the broker has one**, unshares a network namespace, brings `lo` up, drops every capability, installs its filter, and sends
a ready status. It then makes sockets on request: IPv4 and IPv6 stream (0 or 6) and datagram (0 or 17), netlink raw or datagram (0),
each close-on-exec and non-blocking; anything else `EAFNOSUPPORT`.

**With a user namespace**, the helper's network namespace belongs to the sentry's user namespace, as a container runtime makes one. The
sentry's capabilities in its user namespace then count over the network namespace, so a tenant binds a port below 1,024 there as it
does in the guest's namespace. Each tenant tmpfs takes the user namespace's ID mapping (`mount_setattr` with the ID-map attribute on
the detached mount), so the tmpfs holds the tenant's own IDs.

**The broker loop**:

1. Receive a request of at most 4,096 bytes with its descriptors (0 bytes or an error ends the broker; a request whose descriptors
found no number in the broker's table is answered `EMFILE`).

2. Reap ended helpers without waiting; each frees a place. It comes after the receive, so a helper that ended while the broker waited
frees its place for the request that came.

3. `MAKE`: with 64 helpers alive, or as many as the start says, answer `ENOSPC`, else start a helper and answer its channel.

4. A tmpfs request: exactly one descriptor, the sentry's mount namespace (`EINVAL`), which the broker joins at every request; the
path is `/scratch/<name>`.

   - Mount: `fsopen("tmpfs")`, each option, create, `fsmount` with `nosuid`, `nodev` and the request's attributes, the ID mapping,
`move_mount`; the mount's root is answered. The broker records the mount with an empty floor.

   - Unmount: the path must be the root of a mount the broker made, a tmpfs or a copy (`EPERM`); `MNT_DETACH | UMOUNT_NOFOLLOW`.

   - Reconfigure: the path must be the root of a tmpfs the broker made (`EPERM`); `fspick` (no-follow, no automount), the options,
reconfigure.

5. A mount request: the mount namespace and one descriptor for a change, two for a copy (`EINVAL`); see the floors below.

6. Anything else: `EINVAL`. The broker answers and goes on; a failed send of an answer ends it.

**Mount requests and floors.** Each mount of a tenant's view is a mount of the guest kernel of its own
([files-and-paths.md](files-and-paths.md#mount)), so the broker copies a mount and changes a mount's read-only and noexec attributes
for the sentry. It keeps a **floor** for every mount it knows: the attributes it never clears.

| Item | Rule |
|---|---|
| The floor table | The mount's unique ID to (floor, how the broker knows it: a tmpfs it made, a copy it made, or a mount it met). An ordered map: a hashed one would ask the guest for random bytes, which the filter refuses |
| A mount the broker meets first in a request | Its floor is the read-only and noexec flags it holds then (read with `fstatvfs`): a launcher's read-only bind stays read-only |
| A tmpfs the broker made | Floor empty: a tenant may clear what a tenant set |
| A copy | The floor of its source: a copy of a copy keeps the floor of the first mount of the chain |
| A request that clears a bit of the floor | `EPERM` |
| Every mount the broker makes or changes | `nosuid` and `nodev` are set beside the request's attributes: the sentry carries out a tenant's own `nosuid` and `nodev` |
| A change | `mount_setattr` on the mount root's descriptor with an empty path |
| A copy | The mount point must lie on the scratch tmpfs's own mount and must not be the root of a mount (`EPERM`): no copy covers the scratch tmpfs or a mount the broker made there. Then `open_tree` of the source with clone, `mount_setattr` with the attributes and **private** propagation, and `move_mount` onto the mount point's descriptor. The copy's root is answered |
| A guest kernel without unique mount IDs | `EOPNOTSUPP`: a reused ID could hand one mount's floor to another |
| A guest kernel without the mount-root attribute of `statx` | `EOPNOTSUPP` for a copy's mount point; an unmount or a reconfigure by name answers `EPERM`, since it cannot show that the name is the root of a mount the broker made |

**The wire** (little-endian; one message a request or answer; descriptors beside it with `SCM_RIGHTS`):

| Message | Bytes |
|---|---|
| `MAKE` (sentry to broker) | `"mkns"` (4 bytes), no descriptor |
| Status (every answer) | `i32`: 0 or a positive errno |
| `MAKE` answer | Status 0 and the helper's channel, or a status with no descriptor |
| Helper ready (helper to sentry, its first message) | Status |
| Socket request (sentry to helper) | 16 bytes: `1` (socket), family, type, protocol (`u32` each) |
| Socket answer | Status 0 and the socket, or a status |
| tmpfs request | Offset 0: the operation, 4 bytes, `"mktm"` (mount), `"umtm"` (unmount) or `"rctm"` (reconfigure). Offset 4: the attributes, `u32`. Offset 8: the name's length `n`, `u16`. Offset 10: the name, `n` bytes (1 to 64 of `[A-Za-z0-9_-]`, UTF-8). Offset `10 + n` to the end of the message: the options, with no length field and no NUL (UTF-8; comma-separated `key` or `key=value`, empty parts skipped; keys from a list of 18: `size`, `nr_blocks`, `nr_inodes`, `mode`, `uid`, `gid`, `huge`, `mpol`, `inode32`, `inode64`, `noswap`, `quota`, `usrquota`, `grpquota` and the four `usrquota_*_hardlimit` and `grpquota_*_hardlimit` keys; a reconfigure also takes `ro` or `rw` with no value). A message of fewer than 10 or more than 4,096 bytes, or one whose name runs past its end, is no request; a valid request has at least 11 bytes. The mount namespace descriptor goes beside it. Attributes of a mount: one time mode of 0, `0x10`, `0x20`, `0x80`, `0x90`, `0xA0`, with any of read-only (`0x1`) and noexec (`0x8`); an unmount's and a reconfigure's are 0. A sender encodes nothing that a receiver would refuse. Vectors (hexadecimal): a mount of `m12` with `size=1m`, `noatime` and read-only is `6d6b746d 11000000 0300 6d3132 73697a653d316d` (20 bytes); an unmount of `m12` is `756d746d 00000000 0300 6d3132` (13 bytes) |
| tmpfs answer | Status, and the mount's root beside a successful mount |
| Mount request | 12 bytes: offset 0 the operation `"cpmt"` (copy) or `"atmt"` (change); offset 4 the attributes to set, `u32`; offset 8 the attributes to clear, `u32`. Each is a subset of `0x9`, and no bit is in both. Beside it: the mount namespace, then the source place and the mount point of a copy, or the mount's root of a change. Vector: a copy that sets read-only is `63706d74 01000000 00000000` |
| Mount answer | Status, and the copy's root beside a successful copy |

A sender puts at most 3 descriptors beside a message. A receiver keeps room for 16 descriptors; a cut message answers `EMSGSIZE`, and
one whose descriptors did not all arrive `EMFILE`, with those that did closed; `EINTR` is retried.

**The sentry waits for an answer as long as its peer lives.** A guest whose vCPUs the host took away for a while makes each of its
processes late and none of them broken, so no time ends a wait: the answer does, or the channel's hang-up, which comes with the peer's
end. A wait that passes 10 s writes one record (`maker is late`) to the log. A request has one answer and is never given up, so an
answer always belongs to the request before it.

| Sentry-side event | Answer |
|---|---|
| The maker is gone | `ENOMEM` |
| `MAKE` answers a positive status with no descriptor | That errno; the maker stays |
| `MAKE` answers `ENOSPC` | Asked again every 10 ms, 10 times in all, then `ENOSPC` |
| The answer's descriptor finds no number in the sentry's table | `EMFILE`; the maker stays |
| Any other bad `MAKE` answer (end of file, wrong size, status 0 with no descriptor) | The maker is gone for good; `ENOMEM` |
| The helper's ready status is an errno | That errno; another failure `ENOMEM` |
| A helper ended, or its answer has a wrong size | `ENETDOWN` |
| A tmpfs or mount request that does not encode; a mount request with the wrong count of descriptors | `EINVAL` |
| No mount namespace | `ENODEV` |
| A tmpfs or mount request answers a positive status with no descriptor | That errno; the maker stays |
| A broken tmpfs or mount exchange | The maker is gone; `ENOMEM` |

The maker's lock covers a whole `MAKE` exchange (released before the helper's ready wait), a whole tmpfs exchange and a whole mount
exchange. Evidence (sandbox-lab): a namespace takes 1.1 to 1.6 ms to make; the broker and each helper hold 60 to 64 KiB; a socket of a
made namespace costs 12 to 24 us more (one guest of a shared host: an upper bound) ([provenance.md](../provenance.md#measurements), M-37).

## IPC

Objects live per IPC namespace, made at the first IPC call; a thread's IPC namespace changes by `clone`, `unshare(CLONE_NEWIPC)` or
`setns` (`CAP_SYS_ADMIN` over the owner and the caller's own). Nothing reaches the guest kernel's IPC: shared memory is a guest memfd,
and each POSIX queue holds an eventfd. An IPC namespace a process makes records its **creator uid**: the filesystem uid of that
process (0 for the first namespace), which owns the namespace's directory of POSIX queues. At most 1,024 made IPC namespaces live at once
(`ENOSPC`); an `unshare` makes each new namespace before it changes anything ([memory-and-processes.md](memory-and-processes.md#namespaces)).

**IDs**: `id = (seq << 15) + index`, the index the next free after the last (at most 32,768), the sequence raised (wrapping at 65,535)
when the indexes start over; a full table answers `ENOSPC`; a lookup by ID checks the whole ID (`EINVAL`). A `*_STAT` command takes an
index and uses its low 15 bits only, as the kernel masks it, and answers the object's whole ID. `IPC_INFO` and the `*_INFO` commands
answer the highest index in use, 0 when there is none.

**`get`** (`shmget`, `semget`, `msgget`), in the kernel's order:

1. `IPC_PRIVATE` makes an object.

2. A key that names none makes one with `IPC_CREAT`, and answers `ENOENT` without it.

3. An existing object with `IPC_CREAT | IPC_EXCL`: `EEXIST`.

4. The kind's own check of the existing object (a size): `EINVAL`.

5. The mode check, last: `EACCES` (the owner bits for the owner or creator, the group bits, then others; `CAP_IPC_OWNER` over the
owner passes).

A change (`IPC_SET`, `IPC_RMID`) needs the owner or creator, or `CAP_SYS_ADMIN` over the owner (`EPERM`). The 48-byte permission record
shows key, uid, gid, creator uid and gid (through the reader's mapping), mode and sequence; `IPC_SET` reads the whole record of its
kind first (`EFAULT`) and takes uid, gid and `mode & 0777` (unmapped `EINVAL`).

### Shared memory

| Call | Checks in order |
|---|---|
| `shmget` | The `get` steps, with an existing segment smaller than the size `EINVAL`. For a new one: a size outside 1 to `SHMMAX` `EINVAL`; the namespace's pages past `SHMALL` `ENOSPC`; `SHM_HUGETLB`: `EPERM` without `CAP_IPC_LOCK` and group 0, else `ENOMEM`, counted; a new memfd named `SYSV<key as 8 hex digits>` of the size; then the ID (4,096 segments, `ENOSPC`) |
| `shmat` | A negative ID `EINVAL`; an unaligned address without `SHM_RND` `EINVAL`; an address that rounds to 0 with `SHM_REMAP`, or an address of 0 with `SHM_REMAP`, `EINVAL`; the lookup (`EINVAL`); the access check (read, plus write unless `SHM_RDONLY`, plus execute with `SHM_EXEC`; `EACCES`); a removed segment `EIDRM`; an overlap of a given address without `SHM_REMAP`, or an end that wraps, `EINVAL`; then a shared mapping named `/SYSV<key as 8 hex digits> (deleted)`. An address the caller gives stays a fixed request, also where the rounding makes it 0: the sentry picks no address for it, and the guest answers a map at 0 as it answers a fixed `mmap` there |
| `shmdt` | Unaligned `EINVAL`; the first mapping of a segment whose distance from the address equals its offset, none `EINVAL`; unmaps it and every later part of the same segment within the segment's size |
| `shmctl` | A negative command or ID `EINVAL`, first. `IPC_INFO` (72 bytes: `shmmax`, `shmmin`, `shmmni`, `shmseg` 4,096, `shmall`) and `SHM_INFO` (48 bytes: segments in use, pages, resident pages) answer the highest index in use. `IPC_STAT` by ID, `SHM_STAT` and `SHM_STAT_ANY` by index: the lookup (`EINVAL`), read access unless `SHM_STAT_ANY` (`EACCES`), the 112-byte record. `IPC_SET` and `IPC_RMID`: the lookup, then the owner check (`EPERM`). `SHM_LOCK` and `SHM_UNLOCK`: the lookup; without `CAP_IPC_LOCK` over the owner, a caller that is not the owner or creator `EPERM`, and `SHM_LOCK` with an `RLIMIT_MEMLOCK` of 0 `EPERM`; they only set the mark, and the limit is read before the segment lock. Other commands `EINVAL` |

**Attachments are counted by mappings**: a fork or a split adds one, an unmap removes one. `IPC_RMID` with no attachment removes the
segment now; otherwise it takes `SHM_DEST`, its key becomes private, and the last detach removes it. The 112-byte record holds the
permission record, the size at 48, the attach, detach and change times at 56, 64 and 72, the creator's and the last PID at 80 and 84
(as the reader sees them), and the attach count at 88.

### Semaphores

| Call | Checks in order |
|---|---|
| `semget` | A count outside 0 to 32,000 `EINVAL`; the `get` steps, with an existing set smaller than asked `EINVAL`; a new set of 0 `EINVAL`; the namespace's semaphores past `SEMMNS` `ENOSPC`; the semaphores of **all namespaces** past `SEMMNS` `ENOSPC`; then the ID (32,000 sets, `ENOSPC`) |
| `semop`, `semtimedop` | `semtimedop` reads its timeout (`EFAULT`). The count of operations is 32 bits: fewer than 1, or a negative ID, `EINVAL`; above 500 `E2BIG`; the 6-byte operations are read (`EFAULT`); a timeout with negative seconds or nanoseconds outside 0 to 999,999,999 `EINVAL`; the lookup (`EINVAL`). Under the set lock: a number past the set `EFBIG`; the access check (write when any operation alters, else read) `EACCES`; a removed set `EIDRM`; then the operations |
| The operations | **All or nothing**, in order: a wait-for-zero on a nonzero value, or a value that would go negative, waits (`EAGAIN` with `IPC_NOWAIT`); a value above 32,767 `ERANGE`; an undo adjustment outside -32,768 to 32,767 `ERANGE`. A timeout answers `EAGAIN`, a signal `EINTR` (never restarted), a removal `EIDRM`. The timeout is relative; a wait whose end has passed before a sleep timed it, a timeout of 0 among them, still sleeps the thread's slack once, as Linux's `schedule_hrtimeout_range` arms it ([signals-and-time.md](signals-and-time.md#time)): a wake in that time lets the operations go. A successful call that alters a value wakes every waiter of the set; one made only of waits for zero wakes none. The order is not fair: a later operation that can go goes |
| `semctl` | A negative ID `EINVAL`, first. `SETVAL`: a value outside 0 to 32,767 `ERANGE` (before the lookup), the lookup, a number past the set `EINVAL`, write access `EACCES`, a removed set `EIDRM`. `GETALL`, `GETVAL`, `GETPID`, `GETNCNT`, `GETZCNT`, `SETALL`: the lookup, the access check (write for `SETALL`, else read), then for `GETALL` a removed set `EIDRM`; for `SETALL` the values are read (`EFAULT`), a value above 32,767 `ERANGE`, then a removed set `EIDRM`; for the others a number past the set `EINVAL`. `IPC_STAT` by ID, `SEM_STAT` and `SEM_STAT_ANY` by index: the lookup (`EINVAL`), read access unless `SEM_STAT_ANY` (`EACCES`), the 104-byte record (the last operation's time at 48, the change time at 64, the count at 80). `IPC_SET`, `IPC_RMID`, `IPC_INFO`, `SEM_INFO` (40 bytes, ten `i32`); others `EINVAL`. `SETVAL`, `SETALL` and `IPC_RMID` wake every waiter; `SETVAL` and `SETALL` clear the adjustments of what they set in every undo record. `GETNCNT` and `GETZCNT` count the recorded blocked operations |

**The undo record.** A process has one record: the sets it changed with `SEM_UNDO`, each set holding that record's adjustments. A
`clone` with `CLONE_SYSVSEM` shares it; a child without the flag starts with none. A `clone` with both `CLONE_NEWIPC` and
`CLONE_SYSVSEM` answers `EINVAL`, as the kernel's: the new namespace cannot reach the shared record's sets. The record is **applied when
its last holder lets it go**, where the kernel's ends:

| Event | Effect |
|---|---|
| The end of a process | It lets the record go |
| `unshare(CLONE_NEWIPC)`, `unshare(CLONE_SYSVSEM)`, `setns` into an IPC namespace | A process of one thread lets the record go before it changes namespace: the record's sets belong to the namespace it leaves. A process with another thread keeps it |
| Applying | For each set still alive: each nonzero adjustment is added to its semaphore, clamped to 0 to 32,767, and the record's process becomes the semaphore's last PID; every waiter of the set wakes |

### Messages

| Call | Checks in order |
|---|---|
| `msgget` | The `get` steps (no check of its own); then the ID (32,000 queues, `ENOSPC`) |
| `msgsnd` | Reads the type first (`EFAULT`); a length above 8,192 or a negative ID `EINVAL`; a type below 1 `EINVAL`; **room among the messages of all namespaces** (`ENOMEM`, below); the text is read (`EFAULT`); the lookup (`EINVAL`). Under the queue lock: write access `EACCES`; a removed queue `EIDRM`; the message fits when bytes plus length stay within the queue's byte limit **and** the count stays below that limit; else `EAGAIN` with `IPC_NOWAIT`, or a wait with no timeout (`ERESTARTNOHAND` on a signal, `EIDRM` on a removal) |
| `msgrcv` | A negative ID or length `EINVAL`; `MSG_COPY` needs `IPC_NOWAIT` and no `MSG_EXCEPT` (`EINVAL`), cuts the length at 8,192 and picks by index (a negative index names no message); type 0 the first message, a positive type that type (any other with `MSG_EXCEPT`), a negative type the lowest type up to its absolute value; the lookup (`EINVAL`). Under the queue lock: read access `EACCES`; a removed queue `EIDRM`; a message too long for the buffer `E2BIG` unless `MSG_NOERROR`, and a too-long `MSG_COPY` with `MSG_NOERROR` `EINVAL` (a copy takes no cut); none `ENOMSG` with `IPC_NOWAIT`, else a wait; interrupted, `ERESTARTNOHAND` |
| `msgctl` | A negative ID or command `EINVAL`, first. `IPC_INFO` and `MSG_INFO` (32 bytes) answer the highest index in use. `IPC_STAT` by ID, `MSG_STAT` and `MSG_STAT_ANY` by index: the lookup (`EINVAL`), read access unless `MSG_STAT_ANY` (`EACCES`), the 120-byte record (the send, receive and change times at 48, 56 and 64, the bytes at 72, the count at 80, the byte limit at 88, the last sender's and receiver's PID at 96 and 100). `IPC_SET`: the owner check (`EPERM`), then a byte limit above 16,384 without `CAP_SYS_RESOURCE` `EPERM`; a new limit wakes the waiters. `IPC_RMID` wakes every waiter (`EIDRM`) and gives the queue's room back. Others `EINVAL` |

**One room for all namespaces.** Every message of every IPC namespace takes room in one count of the sentry: its text plus 48 bytes
for its record. The count holds at most `MSGMNI * MSGMNB` = 524,288,000 bytes, what one namespace's queues hold at their limits. A
`msgsnd` takes the room before it reads the text and holds it while it waits; the room passes to the queue with the message and comes
back at the receive or at the queue's removal. A message of no text still costs its record. So a new namespace brings no new room in
the sentry's memory; the semaphores of all namespaces share one `SEMMNS` for the same reason.

### Bounds

`/proc/sys/kernel/shmmax`, `shmall`, `shmmni`, `sem`, `msgmax`, `msgmnb` and `msgmni` show the limits read-only. All are compile-time.

| Bound | Value | Scope | Past it |
|---|---|---|---|
| Indexes of a kind | 32,768 | A namespace | `ENOSPC` |
| `SHMMIN`, `SHMMAX` | 1, `2^64 - 2^24 - 1` bytes | A segment | `EINVAL` |
| `SHMALL` | `2^64 - 2^24 - 1` pages | A namespace | `ENOSPC` |
| `SHMMNI` | 4,096 segments | A namespace | `ENOSPC` |
| `SEMMSL` | 32,000 semaphores | A set | `EINVAL` |
| `SEMMNI` | 32,000 sets | A namespace | `ENOSPC` |
| `SEMMNS` | 1,024,000,000 semaphores | A namespace, and all namespaces together | `ENOSPC` |
| `SEMOPM` | 500 operations | A call | `E2BIG` |
| `SEMVMX`; the undo adjustment | 32,767; -32,768 to 32,767 | A semaphore | `ERANGE` |
| `MSGMAX` | 8,192 bytes | A message | `EINVAL` |
| `MSGMNB` | 16,384: the bytes and the count of messages | A queue (`IPC_SET` changes it) | A wait or `EAGAIN` |
| `MSGMNI` | 32,000 queues | A namespace | `ENOSPC` |
| Messages of all namespaces | 524,288,000 bytes, 48 a message included | The sentry | `ENOMEM` |
| POSIX queues | 256 | A namespace, without `CAP_SYS_RESOURCE` | `ENOSPC` |
| POSIX queue charge | `RLIMIT_MSGQUEUE` | A real uid, in every namespace | `EMFILE` |
| Made IPC namespaces | 1,024 | The sentry | `ENOSPC` |

### POSIX message queues

| Call | Checks in order |
|---|---|
| `mq_open` | The 64-byte attributes are read when given (`EFAULT`), then the name. An empty name `ENOENT`. **A descriptor table with no free number under `RLIMIT_NOFILE` answers `EMFILE` before the name is looked up**: a full table makes no queue. The name: `.`, `..` or with `/` `EACCES`; above 255 bytes `ENAMETOOLONG`; not UTF-8 `EINVAL`. An existing queue: `O_CREAT |
| `mq_timedsend` | A real-time deadline converted once (`EFAULT`; negative seconds or bad nanoseconds `EINVAL`); the priority is 32 bits, and 32,768 or more answers `EINVAL`; not a queue `EBADF`; not open for writing `EBADF`; a message above the queue's size `EMSGSIZE`; the data is read (`EFAULT`); a full queue answers `EAGAIN` when non-blocking, else a wait (`ETIMEDOUT`, `ERESTARTSYS`) |
| `mq_timedreceive` | The deadline as above; not a queue or not open for reading `EBADF`; a buffer below the queue's size `EMSGSIZE`; an empty queue answers `EAGAIN` when non-blocking, else a wait (`ETIMEDOUT`, `ERESTARTSYS`). Higher priority first, first-in first-out within one |
| `mq_notify` | The whole 64-byte event is copied when given (`EFAULT`), though only its first 16 bytes are read. Kinds `SIGEV_NONE`, `SIGEV_SIGNAL` (a signal outside 0 to 64 `EINVAL`), `SIGEV_THREAD` `EOPNOTSUPP`, another kind `EINVAL`; then the descriptor (`EBADF`); a registration of an ended owner is pruned; a second registration `EBUSY`; a null event removes the caller's own |
| `mq_unlink` | An empty name `ENOENT`; `.`, `..` or with `/` `EACCES`; above 255 bytes `ENAMETOOLONG`; not UTF-8 or missing `ENOENT`. The caller's filesystem uid must be the queue's owner or the namespace's creator uid, or the caller holds `CAP_FOWNER`; else `EPERM`, as the kernel's sticky directory refuses |
| `mq_getsetattr` | New attributes with a flag other than `O_NONBLOCK` `EINVAL`, before the descriptor (`EBADF`) |

**A notification** goes only on an empty-to-one change with no receiver waiting. The registration leaves the queue under the queue's
lock, and the signal is sent after the lock is free, with `SI_MESGQ`, the sender's PID and real uid, and the value. `SIGEV_NONE` and a
signal of 0 send nothing. The registration records the owner's count of execs: a process that took a new image since is not told, as
the kernel tells only the program that asked.

**A registration ends at every end of a descriptor of the queue by the process that registered**, as the kernel flushes the file at
each close: `close`, a `dup2` or `dup3` over the number, `close_range`, the close-on-exec of an `exec`, and the end of the process's
descriptor table. Another process may then register.

A queue's eventfd holds 0 when empty, 1 when not empty, and `2^64 - 2` when full; reading the queue's file gives the kernel's status line
(`QSIZE`, `NOTIFY`, `SIGNO`, `NOTIFY_PID`). `/proc/sys/fs/mqueue`: `msg_default` 10, `msg_max` 10, `msgsize_default` 8,192,
`msgsize_max` 8,192, `queues_max` 256.

## Known differences

| Difference | Reason |
|---|---|
| A message to a `SO_PASSCRED` end holds at most 252 descriptors (Linux 253) | The credential token travels as one more descriptor |
| A TCP receive with `MSG_PEEK` and `MSG_WAITALL` answers the bytes there are (Linux waits for the whole length) | The sentry makes each receive without waiting, and a peek leaves its bytes where the next look finds them again: only a second threshold of the socket, which the program owns, would tell more bytes from the same ones |
| On an open TCP connection whose program set `IP_RECVERR`, a blocking send that moved bytes and meets an ICMP error in its next step may take that error, and answers its count | The look before the step and the step are two calls of the guest |
| `NETLINK_SOCK_DIAG` answers `EPROTONOSUPPORT`; a made namespace has no `/proc/net`; no `/sys/class/net` | `ss` reads `/proc/net`; a helper's procfs let magic links escape |
| Raw IP, UDP-Lite, MPTCP, SCTP, vsock and packet sockets; `SIOCDEVPRIVATE`; device events | Not served (the known-failure lists of [gates.md](gates.md) name the tests) |
| `SIGEV_THREAD` notification of a message queue answers `EOPNOTSUPP` | It needs a netlink socket of the kernel's queues |
| A blocking Unix `connect` to the full backlog of a listener outside the sentry finds a free place up to 50 ms later | No `accept` of the sentry tells it |
| TCP Fast Open: a listener takes the option with no effect, a client's `TCP_FASTOPEN_CONNECT` answers `EOPNOTSUPP` | The guest's code for it stays out of a tenant's reach; the data goes after a full handshake |
| `MSG_OOB` on a Unix socket answers `EOPNOTSUPP` (a Linux built with urgent data of Unix sockets serves it) | The guest's code for it stays out of a tenant's reach |
| A send flag other than `MSG_DONTWAIT`, `MSG_NOSIGNAL`, `MSG_MORE`, `MSG_CONFIRM`, `MSG_OOB`, `MSG_EOR`, or a receive flag other than `MSG_CTRUNC`, `MSG_OOB`, `MSG_ERRQUEUE`, `MSG_DONTWAIT`, `MSG_PEEK`, `MSG_TRUNC`, `MSG_WAITALL`, `MSG_CMSG_CLOEXEC`, `MSG_NOSIGNAL`, answers `EOPNOTSUPP` (`MSG_FASTOPEN` and `MSG_ZEROCOPY` included) | Only the common paths of the guest's socket code are reached; the risk lies in its less common features |
| `SO_ATTACH_FILTER` is refused and `SO_ATTACH_REUSEPORT_CBPF` has no effect; nine options answer `EPERM` | No tenant program reaches the guest's checker; no sentry thread holds `CAP_NET_ADMIN` |
| A route group above 39 answers `EINVAL` from the sentry, also on a later guest kernel that has it | A group a later kernel adds is refused, not joined |
| A message whose credential token was closed delivers it as an extra descriptor and shows the connection's peer | 256 senders and 1,024 former tokens |
| An identity of a connection from outside the sentry to a tenant listener would shift the identity queue | Every tenant connection goes through the sentry |
| A file received from a sender outside the sentry has none of the sentry's state: no network namespace, no mount of its open | The message carried a real descriptor; such a file gives no set-ID identity at an exec |
| A received descriptor of a kind the sentry refuses answers `EPERM` after the guest consumed the message | The sentry's rule; Linux has no refused kind |
| The `O_NONBLOCK` that the sentry sets on a received socket or FIFO is a flag of the shared open file: a sender outside the sentry sees its own descriptor become non-blocking | No sentry thread may block inside the guest kernel on a tenant's descriptor |
| The owner of a shared port in a made namespace is the binder's filesystem uid (Linux takes the socket creator's) | The helper makes every socket there |
| A thread of a process with other threads keeps the process's semaphore undo record when it changes its IPC namespace or unshares `CLONE_SYSVSEM` (Linux drops the thread's) | The sentry keeps one record for each process |
| The semaphores and the messages of all IPC namespaces share one bound (Linux bounds each namespace alone) | Each is a record in the sentry's memory |
| A segment's times and last PID do not change at a fork, a split or an unmap of an attachment | A lock and a clock read on each fork and teardown |
| `SHM_LOCK` sets the mark only and charges nothing to `RLIMIT_MEMLOCK` | A table of locked pages of each user is not built |
| `sendto` of a large non-stream message is cut to 8 MiB where `sendmsg` answers `EMSGSIZE` | — |

## Tests

| Test | Checks |
|---|---|
| Sockets | The `socket` errno table with the family, type and protocol bounds; `socketpair` errnos and its unknown flags; a failed `socketpair` leaves no descriptor; the connect loop, `SO_SNDTIMEO` answering `EINPROGRESS`, a non-blocking connect; shutdown; the umask at bind; a 108-byte path with the short name and rename; a bind follows no link at its last name, binds nothing at a trailing slash or dot, reads its address once and answers `EROFS` in a read-only bind; a link into another mount (two link reads); a connected `sendto` resolves nothing; batching, the 8 MiB copy and `EMSGSIZE`; Fast Open waits; ICMP and the ping range; the send-fault order; the flag lists; urgent data of a Unix socket; negative lengths and 254 descriptors; the control list; `SO_PEERCRED`; timeouts; device ioctls and `SIOCGIFCONF`; address bounds; tokens and control cuts; `MSG_ERRQUEUE` never waits; a socket link opens only `O_PATH`; a name and an option read their copied length and answer at the return |
| Names and ports of a made namespace | A tag has no line end, no NUL and no `@`; a name of another namespace shows without its tag; two owners never share a port, through the wildcard of IPv6, port 0, a `listen` that binds and an option set after the bind |
| Waits | A `connect` to a full listener is served in the order of its line, within its timeout and through a signal, and a leaving thread tells the next; a receive waits for the low mark; the end of a process does not wait for a linger; a receive ends at the urgent mark; a fault answers what landed and leaves the rest in the stream |
| `recvmmsg` | The longest timeout there is does not pass; the time left is written back; an error after a message is the next call's |
| The tables of `/proc/net` | No address of the guest; the lines of `netlink` and `packet` in an order of their own; a name with a line end writes no line |
| Options | The table's options reach the guest; a stream keeps what an IPv6 socket asks of each packet; the two numbers of a timeout are one option; Fast Open has no effect at a listener and is refused at a client; an option that needs `CAP_NET_ADMIN` answers `EPERM` after its length check; a socket filter never reaches the guest, and answers the kernel's refusal on TCP; a device-event socket keeps its filter as a fact; the filter's program allows the table's pairs and the sentry's own |
| Write and send | A blocking one-range write is left to the enter whole; a write to a sequenced-packet socket is not the enter's send; a non-blocking write is the enter's write; a write whose file changed after the enter sent a part ends with the part; a write that moved bytes ends at an error of its socket; `SIGPIPE` only where nothing went; a vectored write of no bytes sends no datagram |
| Files in flight | A token names its file until a receive takes it; a user's files in flight keep to its limit; a token that no process can receive goes; a walk of 4,000 tokens keeps a chain of 2,000 that a held socket reaches and drops a cycle of 2,000; a close of a socket that no token touches looks at no token; a send of a descriptor that fails leaves no token; a received socket is non-blocking in the guest and shows its sender's status; a received socket of a refused kind, or a route socket that joined another group, never reaches the tenant; the oldest credential token names its sender for a while after the bound |
| Namespaces and netlink | `CAP_SYS_ADMIN` or `CLONE_NEWUSER`; a refusing maker changes nothing; helper sockets and a lasting `ENETDOWN`; abstract tags, autobind and passcred naming; a shared port keeps one owner while its sockets live; a bind of a namespace file holds the namespace; the bubblewrap no-ops; a change cut, `write` equal to `sendto`; `sendfile` into netlink; a netlink send past the send buffer; one query socket; ports; a route socket binds a netlink address alone; device events; `/proc/net/unix` filtering; memberships and the five groups; listed reads pass byte for byte (with family-only bodies); off-list reads, families, attributes and `RTA_IIF` refused |
| Broker (root) | `lo` up at index 1, the only `SIOCGIFCONF` entry; another namespace; IPv6 stream and netlink raw sockets work; Unix answers `EAFNOSUPPORT`; a bad message `EINVAL` and the channel goes on; closing the channel ends the broker; the broker's identity and capabilities (`0x241000`), no-new-privs and filter; a helper with no capability and two filters; with a user namespace, a helper's network namespace is owned by it; 64 namespaces, the 65th `ENOSPC`, and one more after a release; the filters under 255 instructions; the wire's round trips and refusals. Mounts: a copy onto the scratch tmpfs takes `nosuid` and `nodev`; a change clears what the source did not hold; a mount the broker met keeps its flags, and so does its copy (`EPERM`); no copy outside the scratch tmpfs or onto its root; a reconfigure or an unmount by name reaches only a mount the broker made |
| IPC | ID and sequence cycling, `ENOSPC`, modes and capabilities, `get` outcomes and their order; shared memory attach counting, `SHM_RDONLY`, `SHM_RND` of a small address, keys and sizes, `SHM_HUGETLB`, the lock order; `semop` all or nothing, a 32-bit count, waits for zero, `ERANGE`, undo arithmetic, a change of IPC namespace applies the undo record, one room for the semaphores of all namespaces; message picks, `MSG_EXCEPT`, `MSG_COPY` and its negative index, limits, one room for the messages of all namespaces; separate numbering per namespace; queue ceilings, names, priority order and a 32-bit priority; `mq_open` at a full table makes no queue and counts the queues before the attributes; a queue charges the real user in every namespace; an unlink by another user answers `EPERM` but to the directory's owner; one registration, the whole event copied, each end of a descriptor ends it, a later image is not told, the signal goes with the queue's lock free; sysctls read-only |
