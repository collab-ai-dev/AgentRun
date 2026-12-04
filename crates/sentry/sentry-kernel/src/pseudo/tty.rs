//! Terminals: a pair of a master (`/dev/ptmx`) and a slave (`/dev/pts/N`) with the line
//! discipline between them.
//!
//! A terminal holds its state under one lock (termios, window size, the input, the canonical line,
//! the end-of-file marks and the count of bytes ever taken from the input, the output, the flip
//! buffer, the open counts of each side, the column, packet mode and status, and the signals its
//! input raised) and four semaphore eventfds that mirror it for waits: master and slave readable,
//! master and slave room. Each change drains each mirror and writes it again where it holds, so an
//! edge-triggered waiter sees a new edge each time.
//!
//! The line discipline serves canonical and non-canonical input with `VMIN` and `VTIME`, echo,
//! output processing and packet mode. There is no flow control: `IXON`, `IXOFF` and `IXANY` are
//! stored and ignored; `ECHOKE` and `ECHOPRT` are not served.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use crate::lock::Lock;
use crate::platform::{Errno, Host, HostFd, SysResult};
use crate::signals::{SIGINT, SIGQUIT, SIGTSTP};

// c_iflag.
pub const IGNCR: u32 = 0o200;
pub const INLCR: u32 = 0o100;
pub const ICRNL: u32 = 0o400;
pub const IXON: u32 = 0o2000;
pub const IUTF8: u32 = 0o40000;
// c_oflag.
pub const OPOST: u32 = 0o1;
pub const OLCUC: u32 = 0o2;
pub const ONLCR: u32 = 0o4;
pub const OCRNL: u32 = 0o10;
pub const ONOCR: u32 = 0o20;
pub const ONLRET: u32 = 0o40;
pub const XTABS: u32 = 0o14000;
// c_cflag.
pub const B38400: u32 = 0o17;
pub const CS8: u32 = 0o60;
pub const CREAD: u32 = 0o200;
pub const HUPCL: u32 = 0o2000;
// c_lflag.
pub const ISIG: u32 = 0o1;
pub const ICANON: u32 = 0o2;
pub const ECHO: u32 = 0o10;
pub const ECHOE: u32 = 0o20;
pub const ECHOK: u32 = 0o40;
pub const ECHONL: u32 = 0o100;
pub const NOFLSH: u32 = 0o200;
pub const TOSTOP: u32 = 0o400;
pub const ECHOCTL: u32 = 0o1000;
pub const ECHOKE: u32 = 0o4000;
pub const IEXTEN: u32 = 0o100000;

// Control characters.
pub const VINTR: usize = 0;
pub const VQUIT: usize = 1;
pub const VERASE: usize = 2;
pub const VKILL: usize = 3;
pub const VEOF: usize = 4;
pub const VTIME: usize = 5;
pub const VMIN: usize = 6;
pub const VSUSP: usize = 10;
pub const VEOL: usize = 11;
pub const VWERASE: usize = 14;
pub const VEOL2: usize = 16;
/// The control characters of a termios.
pub const NCCS: usize = 19;

/// The input's bound: input bytes and end-of-file marks.
pub const INPUT_MAX: usize = 4095;
/// The flip buffer's and the output's bound.
pub const FLIP_MAX: usize = 65_536;
pub const OUTPUT_MAX: usize = 65_536;
/// Room one byte's echo needs (a tab's spaces).
pub const ECHO_ROOM: usize = 8;
/// The default speed.
pub const SPEED: u32 = 38_400;

/// Packet mode's status bits.
pub const TIOCPKT_FLUSHREAD: u8 = 1;
pub const TIOCPKT_FLUSHWRITE: u8 = 2;

/// A `struct termios` with the speeds of a `termios2`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Termios {
    pub iflag: u32,
    pub oflag: u32,
    pub cflag: u32,
    pub lflag: u32,
    pub line: u8,
    pub cc: [u8; NCCS],
    pub ispeed: u32,
    pub ospeed: u32,
}

impl Default for Termios {
    fn default() -> Termios {
        let mut cc = [0u8; NCCS];
        cc[VINTR] = 0x03;
        cc[VQUIT] = 0x1c;
        cc[VERASE] = 0x7f;
        cc[VKILL] = 0x15;
        cc[VEOF] = 0x04;
        cc[VMIN] = 1;
        cc[VSUSP] = 0x1a;
        cc[VWERASE] = 0x17;
        cc[15] = 0x16;
        // The Linux pty's own: `VSTART` ^Q, `VSTOP` ^S, `VREPRINT` ^R, `VDISCARD` ^O.
        cc[8] = 0x11;
        cc[9] = 0x13;
        cc[12] = 0x12;
        cc[13] = 0x0f;
        Termios {
            iflag: ICRNL | IXON,
            oflag: OPOST | ONLCR,
            cflag: B38400 | CS8 | CREAD,
            lflag: ISIG | ICANON | ECHO | ECHOE | ECHOK | ECHOCTL | ECHOKE | IEXTEN,
            line: 0,
            cc,
            ispeed: SPEED,
            ospeed: SPEED,
        }
    }
}

impl Termios {
    /// The 36-byte `struct termios`, or the 44-byte `struct termios2` with `speeds`.
    pub fn to_bytes(&self, speeds: bool) -> Vec<u8> {
        let mut b = Vec::with_capacity(44);
        for v in [self.iflag, self.oflag, self.cflag, self.lflag] {
            b.extend_from_slice(&v.to_ne_bytes());
        }
        b.push(self.line);
        b.extend_from_slice(&self.cc);
        if speeds {
            b.extend_from_slice(&self.ispeed.to_ne_bytes());
            b.extend_from_slice(&self.ospeed.to_ne_bytes());
        }
        b
    }

    /// Reads a termios of 36 bytes (or 44 with the speeds); the speeds stay unless given.
    pub fn from_bytes(b: &[u8], keep: &Termios) -> Termios {
        let word = |i: usize| u32::from_ne_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let mut cc = [0u8; NCCS];
        cc.copy_from_slice(&b[17..17 + NCCS]);
        let (ispeed, ospeed) = if b.len() >= 44 {
            (word(36), word(40))
        } else {
            (keep.ispeed, keep.ospeed)
        };
        Termios {
            iflag: word(0),
            oflag: word(4),
            cflag: word(8),
            lflag: word(12),
            line: b[16],
            cc,
            ispeed,
            ospeed,
        }
    }

    fn l(&self, flag: u32) -> bool {
        self.lflag & flag != 0
    }

    fn canonical(&self) -> bool {
        self.l(ICANON)
    }
}

/// Which side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Master,
    Slave,
}

/// The four mirrors.
const MASTER_READ: usize = 0;
const SLAVE_READ: usize = 1;
const MASTER_ROOM: usize = 2;
const SLAVE_ROOM: usize = 3;

/// A terminal's state under its lock.
#[derive(Debug)]
pub struct State {
    pub termios: Termios,
    /// Rows, columns, x pixels, y pixels.
    pub winsize: [u16; 4],
    /// Bytes a reader may take.
    pub input: VecDeque<u8>,
    /// The canonical line being edited.
    pub line: Vec<u8>,
    /// End-of-file marks: positions in "taken" units.
    pub marks: VecDeque<u64>,
    /// Bytes ever taken from the input's front.
    pub taken: u64,
    /// The slave's output the master reads.
    pub output: VecDeque<u8>,
    /// Master writes the input had no room for.
    pub flip: VecDeque<u8>,
    pub master_opens: usize,
    pub slave_opens: usize,
    /// The master's last close came.
    pub master_closed: bool,
    /// A slave opened once and every slave closed since.
    pub slave_closed: bool,
    pub column: usize,
    pub packet: bool,
    pub status: u8,
    /// Signals the input raised, for the foreground group, sent after the lock.
    pub signals: Vec<u32>,
    /// The last state of each mirror.
    mirrored: [Option<bool>; 4],
}

impl State {
    fn new() -> State {
        State {
            termios: Termios::default(),
            winsize: [0; 4],
            input: VecDeque::new(),
            line: Vec::new(),
            marks: VecDeque::new(),
            taken: 0,
            output: VecDeque::new(),
            flip: VecDeque::new(),
            master_opens: 0,
            slave_opens: 0,
            master_closed: false,
            slave_closed: false,
            column: 0,
            packet: false,
            status: 0,
            signals: Vec::new(),
            mirrored: [None; 4],
        }
    }

    /// The input's used slots: its bytes and its marks.
    fn used(&self) -> usize {
        self.input.len() + self.marks.len()
    }

    /// Whether the input takes no byte now.
    fn input_full(&self) -> bool {
        let used = self.used();
        if self.termios.canonical() {
            used > 0 && used + self.line.len() >= INPUT_MAX
        } else {
            used >= INPUT_MAX
        }
    }

    /// Whether a slave read has something: input, or a mark.
    pub fn slave_ready(&self) -> bool {
        !self.input.is_empty() || !self.marks.is_empty()
    }

    /// The count `FIONREAD` answers on the slave.
    pub fn ready_count(&self) -> usize {
        self.input.len()
    }

    /// Whether the output takes another byte (8 for a tab with output processing).
    pub fn output_room(&self) -> bool {
        let need = if self.termios.oflag & OPOST != 0 {
            ECHO_ROOM
        } else {
            1
        };
        self.output.len() + need <= OUTPUT_MAX
    }

    /// Echo room: one byte's echo needs room for 8 bytes.
    fn echo_room(&self, n: usize) -> bool {
        self.output.len() + n.max(ECHO_ROOM) <= OUTPUT_MAX
    }

    fn mirrors(&self) -> [bool; 4] {
        let mut m = [false; 4];
        m[SLAVE_READ] = self.slave_ready() || self.master_closed;
        m[MASTER_READ] =
            !self.output.is_empty() || self.slave_closed || (self.packet && self.status != 0);
        m[SLAVE_ROOM] = self.output_room() || self.master_closed;
        m[MASTER_ROOM] = self.flip.len() < FLIP_MAX;
        m
    }

    /// Writes one byte through output processing; answers false when the output had no room.
    fn put_output(&mut self, b: u8) -> bool {
        let t = self.termios;
        if t.oflag & OPOST == 0 {
            if self.output.len() >= OUTPUT_MAX {
                return false;
            }
            self.output.push_back(b);
            return true;
        }
        let mut out: [u8; 8] = [0; 8];
        let mut n = 0;
        match b {
            b'\n' if t.oflag & ONLCR != 0 => {
                out[..2].copy_from_slice(b"\r\n");
                n = 2;
                self.column = 0;
            }
            b'\n' => {
                out[0] = b'\n';
                n = 1;
                if t.oflag & ONLRET != 0 {
                    self.column = 0;
                }
            }
            b'\r' if t.oflag & ONOCR != 0 && self.column == 0 => {}
            b'\r' if t.oflag & OCRNL != 0 => {
                out[0] = b'\n';
                n = 1;
                if t.oflag & ONLRET != 0 {
                    self.column = 0;
                }
            }
            b'\r' => {
                out[0] = b'\r';
                n = 1;
                self.column = 0;
            }
            b'\t' => {
                let spaces = 8 - self.column % 8;
                if t.oflag & XTABS == XTABS {
                    out[..spaces].fill(b' ');
                    n = spaces;
                } else {
                    out[0] = b'\t';
                    n = 1;
                }
                self.column += spaces;
            }
            0x08 => {
                out[0] = b;
                n = 1;
                self.column = self.column.saturating_sub(1);
            }
            _ => {
                out[0] = if t.oflag & OLCUC != 0 {
                    b.to_ascii_uppercase()
                } else {
                    b
                };
                n = 1;
                if !b.is_ascii_control() {
                    self.column += 1;
                }
            }
        }
        if self.output.len() + n > OUTPUT_MAX {
            return false;
        }
        self.output.extend(&out[..n]);
        true
    }

    /// Echoes one input byte, when the output has room for its longest form; else drops it.
    fn echo_byte(&mut self, b: u8) {
        if !self.echo_room(1) {
            return;
        }
        let t = self.termios;
        if t.l(ECHOCTL) && b < 0x20 && b != b'\t' && b != b'\n' {
            self.output.push_back(b'^');
            self.output.push_back(b + 0x40);
            self.column += 2;
        } else {
            self.put_output(b);
        }
    }

    /// Echoes `\b \b`, whole or not at all.
    fn echo_erase(&mut self) {
        if !self.echo_room(3) {
            return;
        }
        self.output.extend(b"\x08 \x08");
        self.column = self.column.saturating_sub(1);
    }

    /// Clears the input, the line and the marks.
    fn flush_input(&mut self) {
        self.taken += self.input.len() as u64;
        self.input.clear();
        self.line.clear();
        self.marks.clear();
    }

    /// Moves the canonical line to the input.
    fn commit_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        self.input.extend(line);
    }

    /// Receives one byte of a master write.
    fn receive(&mut self, b: u8, fg: bool) {
        let t = self.termios;
        let mut b = b;
        if b == b'\r' {
            if t.iflag & IGNCR != 0 {
                return;
            }
            if t.iflag & ICRNL != 0 {
                b = b'\n';
            }
        } else if b == b'\n' && t.iflag & INLCR != 0 {
            b = b'\r';
        }
        let is = |i: usize| t.cc[i] != 0 && t.cc[i] == b;
        if t.l(ISIG) {
            let signal = if is(VINTR) {
                Some(SIGINT)
            } else if is(VQUIT) {
                Some(SIGQUIT)
            } else if is(VSUSP) {
                Some(SIGTSTP)
            } else {
                None
            };
            if let Some(signo) = signal {
                if t.l(ECHO) {
                    self.echo_byte(b);
                }
                if !t.l(NOFLSH) {
                    self.flush_input();
                }
                if fg {
                    self.signals.push(signo);
                }
                return;
            }
        }
        if t.canonical() {
            if is(VERASE) {
                self.erase_char();
                return;
            }
            if is(VWERASE) && t.l(IEXTEN) {
                self.erase_word();
                return;
            }
            if is(VKILL) {
                let n = self.line.len();
                self.line.clear();
                if t.l(ECHOK) {
                    for _ in 0..n {
                        self.echo_erase();
                    }
                }
                return;
            }
            if is(VEOF) {
                self.commit_line();
                self.marks.push_back(self.taken + self.input.len() as u64);
                return;
            }
            let eol = b == b'\n' || is(VEOL) || is(VEOL2);
            if self.line.len() < INPUT_MAX || eol {
                self.line.push(b);
                if t.l(ECHO) || (eol && b == b'\n' && t.l(ECHONL)) {
                    self.echo_byte(b);
                }
                if eol {
                    self.commit_line();
                }
            }
            return;
        }
        if self.input.len() < INPUT_MAX {
            self.input.push_back(b);
            if t.l(ECHO) {
                self.echo_byte(b);
            }
        }
    }

    /// `VERASE`: one character (with `IUTF8` a whole character; a lone continuation byte stays).
    fn erase_char(&mut self) {
        let t = self.termios;
        if self.line.is_empty() {
            return;
        }
        let mut at = self.line.len() - 1;
        if t.iflag & IUTF8 != 0 {
            let cont = |b: u8| b & 0xc0 == 0x80;
            while at > 0 && cont(self.line[at]) {
                at -= 1;
            }
            if cont(self.line[at]) {
                return;
            }
        }
        self.line.truncate(at);
        if t.l(ECHO) {
            if t.l(ECHOE) {
                self.echo_erase();
            } else {
                self.echo_byte(t.cc[VERASE]);
            }
        }
    }

    /// `VWERASE`: the trailing blanks, then the word of alphanumerics and `_`; each erased byte
    /// echoes `\b \b`.
    fn erase_word(&mut self) {
        let echo = self.termios.l(ECHO);
        let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        while let Some(&b) = self.line.last() {
            if word(b) {
                break;
            }
            self.line.pop();
            if echo {
                self.echo_erase();
            }
        }
        while let Some(&b) = self.line.last() {
            if !word(b) {
                break;
            }
            self.line.pop();
            if echo {
                self.echo_erase();
            }
        }
    }

    /// Drains the flip buffer into the input while the input takes bytes.
    fn drain_flip(&mut self, fg: bool) {
        while !self.input_full() {
            let Some(b) = self.flip.pop_front() else {
                break;
            };
            self.receive(b, fg);
        }
    }

    /// Leaves canonical mode: the line goes to the input and the marks clear.
    fn set_termios(&mut self, new: Termios) {
        let was = self.termios.canonical();
        self.termios = new;
        if was && !new.canonical() {
            self.commit_line();
            self.marks.clear();
        }
    }
}

/// A terminal.
#[derive(Debug)]
pub struct Terminal {
    /// Its index in its devpts instance.
    index: u32,
    /// The ID of its devpts instance.
    instance: u64,
    state: Lock<State>,
    /// Master read, slave read, master room, slave room.
    mirrors: [HostFd; 4],
    host: Arc<dyn Host>,
    /// The foreground group, 0 for none.
    fg: AtomicI32,
    /// The last member of the foreground group left.
    fg_gone: AtomicBool,
    /// The session that holds it as its controlling terminal, 0 for none.
    session: AtomicI32,
    /// The slave's lock: set at the open of `ptmx`.
    locked: AtomicBool,
    /// The slave node's owner, group and mode.
    pub node: Lock<(u32, u32, u32)>,
    /// The agent's input and output pipes of a spawned terminal, until its pump takes them.
    pub agent_pipes: Lock<Option<(HostFd, HostFd)>>,
}

impl Terminal {
    /// A terminal of `index`, its mirrors made, its slave locked.
    pub fn new(
        host: &Arc<dyn Host>,
        instance: u64,
        index: u32,
        node: (u32, u32, u32),
    ) -> SysResult<Arc<Terminal>> {
        let mut mirrors = Vec::with_capacity(4);
        for _ in 0..4 {
            let raw = host.eventfd(0, true)?;
            mirrors.push(HostFd::new(raw, Arc::clone(host)));
        }
        let mirrors: [HostFd; 4] = match mirrors.try_into() {
            Ok(m) => m,
            Err(_) => return Err(Errno::ENOMEM),
        };
        let t = Arc::new(Terminal {
            index,
            instance,
            state: Lock::with_class(State::new(), "pseudo::tty state"),
            mirrors,
            host: Arc::clone(host),
            fg: AtomicI32::new(0),
            fg_gone: AtomicBool::new(false),
            session: AtomicI32::new(0),
            locked: AtomicBool::new(true),
            node: Lock::with_class(node, "pseudo::tty node"),
            agent_pipes: Lock::with_class(None, "pseudo::tty agent pipes"),
        });
        {
            let mut s = t.state.lock();
            t.mirror(&mut s);
        }
        Ok(t)
    }

    pub fn index(&self) -> u32 {
        self.index
    }

    pub fn instance(&self) -> u64 {
        self.instance
    }

    /// The read mirror and the room mirror of a side.
    pub fn mirrors_of(&self, side: Side) -> (i32, i32) {
        match side {
            Side::Master => (
                self.mirrors[MASTER_READ].raw(),
                self.mirrors[MASTER_ROOM].raw(),
            ),
            Side::Slave => (
                self.mirrors[SLAVE_READ].raw(),
                self.mirrors[SLAVE_ROOM].raw(),
            ),
        }
    }

    /// The state, locked.
    #[track_caller]
    pub fn lock(&self) -> crate::lock::Guard<'_, State> {
        self.state.lock()
    }

    /// Drains and writes again each mirror whose state holds, so each change makes a new edge;
    /// drains each that no longer holds.
    fn mirror(&self, s: &mut State) {
        let want = s.mirrors();
        let mut drain = [0u8; 8];
        for (i, &on) in want.iter().enumerate() {
            let fd = self.mirrors[i].raw();
            if s.mirrored[i] != Some(false) {
                let _ = self.host.read(fd, &mut drain);
            }
            if on {
                let _ = self.host.write(fd, &1u64.to_ne_bytes());
            }
            s.mirrored[i] = Some(on);
        }
    }

    /// Runs `f` on the state, then sets the mirrors.
    #[track_caller]
    pub fn change<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        let mut s = self.state.lock();
        let v = f(&mut s);
        self.mirror(&mut s);
        v
    }

    pub fn foreground(&self) -> i32 {
        self.fg.load(Ordering::Acquire)
    }

    /// Sets the foreground group; clears the "group gone" mark.
    pub fn set_foreground(&self, pgid: i32) {
        self.fg.store(pgid, Ordering::Release);
        self.fg_gone.store(false, Ordering::Release);
    }

    /// The last member of the foreground group left: its signals reach nobody now.
    pub fn foreground_gone(&self) {
        self.fg_gone.store(true, Ordering::Release);
    }

    /// The live foreground group a signal from input reaches, 0 for none.
    pub fn live_foreground(&self) -> i32 {
        if self.fg_gone.load(Ordering::Acquire) {
            0
        } else {
            self.foreground()
        }
    }

    pub fn session(&self) -> i32 {
        self.session.load(Ordering::Acquire)
    }

    pub fn set_session(&self, sid: i32) {
        self.session.store(sid, Ordering::Release);
    }

    pub fn is_locked(&self) -> bool {
        self.locked.load(Ordering::Acquire)
    }

    pub fn set_locked(&self, on: bool) {
        self.locked.store(on, Ordering::Release);
    }

    /// A side opened.
    pub fn opened(&self, side: Side) {
        self.change(|s| match side {
            Side::Master => s.master_opens += 1,
            Side::Slave => {
                s.slave_opens += 1;
                s.slave_closed = false;
            }
        });
    }

    /// A side's open file ended. The master's last close answers true: the caller queues the
    /// hang-up of the foreground group.
    pub fn closed(&self, side: Side) -> bool {
        self.change(|s| match side {
            Side::Master => {
                s.master_opens = s.master_opens.saturating_sub(1);
                if s.master_opens == 0 && !s.master_closed {
                    s.master_closed = true;
                    return true;
                }
                false
            }
            Side::Slave => {
                s.slave_opens = s.slave_opens.saturating_sub(1);
                if s.slave_opens == 0 {
                    s.slave_closed = true;
                }
                false
            }
        })
    }

    /// Whether nothing holds the terminal any more: its master closed and no slave is open.
    pub fn idle(&self) -> bool {
        let s = self.state.lock();
        s.master_closed && s.slave_opens == 0
    }

    /// A master write: bytes go to the flip buffer while it holds bytes or the input is full (a
    /// full flip buffer stops the write); otherwise each byte is received. Answers the bytes
    /// taken and the signals the input raised, for the live foreground group.
    pub fn master_write(&self, data: &[u8]) -> (usize, Vec<u32>) {
        let fg = self.live_foreground() > 0;
        self.change(|s| {
            let mut n = 0;
            for &b in data {
                if !s.flip.is_empty() || s.input_full() {
                    if s.flip.len() >= FLIP_MAX {
                        break;
                    }
                    s.flip.push_back(b);
                } else {
                    s.receive(b, fg);
                }
                n += 1;
            }
            (n, std::mem::take(&mut s.signals))
        })
    }

    /// A slave write through output processing: `EIO` once the master closed; stops at the
    /// first byte the output has no room for. Answers the bytes taken, 0 when none.
    pub fn slave_write(&self, data: &[u8]) -> SysResult<usize> {
        self.change(|s| {
            if s.master_closed {
                return Err(Errno::EIO);
            }
            let mut n = 0;
            for &b in data {
                if !s.put_output(b) {
                    break;
                }
                n += 1;
            }
            Ok(n)
        })
    }

    /// A master read into `sink` of at most `count` bytes: a status byte alone in packet mode;
    /// with no output and a closed slave `EIO`; `EAGAIN` with nothing. Packet mode prefixes data
    /// with a 0 byte. Only the bytes the sink takes leave the output.
    pub fn master_read(&self, sink: &mut dyn crate::io::Sink, count: usize) -> SysResult<usize> {
        self.change(|s| {
            if s.packet && s.status != 0 {
                let status = [s.status];
                let n = sink.take(&status)?;
                if n == 1 {
                    s.status = 0;
                }
                return Ok(n);
            }
            if s.output.is_empty() {
                return if s.slave_closed {
                    Err(Errno::EIO)
                } else {
                    Err(Errno::EAGAIN)
                };
            }
            let mut room = count.min(sink.room());
            let mut taken = 0;
            if s.packet {
                if room == 0 || sink.take(&[0])? == 0 {
                    return Ok(0);
                }
                taken = 1;
                room -= 1;
            }
            let n = room.min(s.output.len());
            let bytes: Vec<u8> = s.output.iter().take(n).copied().collect();
            let took = sink.take(&bytes)?;
            s.output.drain(..took);
            Ok(taken + took)
        })
    }

    /// One slave read's take into `sink`, under the lock: canonical input up to a mark at the
    /// current position (consumed), the room, or a `\n` (taken); non-canonical input as it is.
    /// `None` when nothing is ready.
    pub fn slave_take(
        &self,
        sink: &mut dyn crate::io::Sink,
        count: usize,
    ) -> SysResult<Option<usize>> {
        let fg = self.live_foreground() > 0;
        self.change(|s| {
            if !s.slave_ready() {
                return Ok(None);
            }
            let room = count.min(sink.room());
            let mut out = Vec::new();
            let mut mark = false;
            if s.termios.canonical() {
                loop {
                    let at = s.taken + out.len() as u64;
                    if s.marks.front() == Some(&at) {
                        mark = true;
                        break;
                    }
                    if out.len() >= room {
                        break;
                    }
                    let Some(&b) = s.input.get(out.len()) else {
                        break;
                    };
                    out.push(b);
                    if b == b'\n' {
                        break;
                    }
                }
            } else {
                out.extend(s.input.iter().take(room));
            }
            let took = sink.take(&out)?;
            s.input.drain(..took);
            s.taken += took as u64;
            if took == out.len() && mark {
                s.marks.pop_front();
            }
            s.drain_flip(fg);
            Ok(Some(took))
        })
    }

    /// The bytes the master's read sees now, and whether the slave closed.
    pub fn output_len(&self) -> usize {
        self.state.lock().output.len()
    }

    /// Sets a termios (the speeds too when given); `flush` drops the input first (`TCSETSF`).
    pub fn set_termios(&self, t: Termios, flush: bool) {
        let fg = self.live_foreground() > 0;
        self.change(|s| {
            if flush {
                s.flush_input();
            }
            s.set_termios(t);
            s.drain_flip(fg);
        });
    }

    /// `TCFLSH` of `queue` (0 input, 1 output, 2 both) as the side sees them: the master's input
    /// is the slave's output. A slave flush in packet mode sets the status.
    pub fn flush(&self, side: Side, queue: u32) -> SysResult<()> {
        if queue > 2 {
            return Err(Errno::EINVAL);
        }
        self.change(|s| {
            let (input, output) = match (side, queue) {
                (Side::Slave, 0) | (Side::Master, 1) => (true, false),
                (Side::Slave, 1) | (Side::Master, 0) => (false, true),
                _ => (true, true),
            };
            if input {
                s.flush_input();
                s.flip.clear();
            }
            if output {
                s.output.clear();
            }
            if side == Side::Slave && s.packet {
                if input {
                    s.status |= TIOCPKT_FLUSHREAD;
                }
                if output {
                    s.status |= TIOCPKT_FLUSHWRITE;
                }
            }
        });
        Ok(())
    }
}

#[cfg(test)]
#[path = "tty.test.rs"]
mod tests;
