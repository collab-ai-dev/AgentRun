use std::sync::Arc;

use super::*;
use crate::io::file::BufSink;
use crate::platform::Host;
use crate::testhost::World;

fn terminal() -> (World, Arc<Terminal>) {
    let world = World::new();
    let host: Arc<dyn Host> = Arc::clone(&world.host) as Arc<dyn Host>;
    let t = Terminal::new(&host, 0, 0, (0, 5, 0o620)).unwrap();
    t.set_locked(false);
    t.opened(Side::Master);
    t.opened(Side::Slave);
    (world, t)
}

/// One slave read's take of at most `count` bytes.
fn take(t: &Terminal, count: usize) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    let mut sink = BufSink {
        buf: &mut buf,
        limit: count,
    };
    t.slave_take(&mut sink, count).unwrap().map(|_| buf)
}

/// Everything the master may read now.
fn output(t: &Terminal) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut sink = BufSink {
        buf: &mut buf,
        limit: 1 << 20,
    };
    match t.master_read(&mut sink, 1 << 20) {
        Ok(_) => buf,
        Err(e) if e == Errno::EAGAIN => Vec::new(),
        Err(e) => panic!("master read: {e}"),
    }
}

fn set_lflag(t: &Terminal, on: u32, off: u32) {
    let mut tio = t.lock().termios;
    tio.lflag = (tio.lflag | on) & !off;
    t.set_termios(tio, false);
}

#[test]
fn the_default_termios() {
    let t = Termios::default();
    assert_eq!(
        (t.iflag, t.oflag, t.cflag, t.lflag, t.line),
        (0x500, 0x5, 0xbf, 0x8a3b, 0)
    );
    assert_eq!(
        t.cc[..17],
        [
            3, 0x1c, 0x7f, 0x15, 4, 0, 1, 0, 0x11, 0x13, 0x1a, 0, 0x12, 0x0f, 0x17, 0x16, 0
        ]
    );
    assert_eq!(t.to_bytes(false).len(), 36);
    assert_eq!(t.to_bytes(true).len(), 44);
    assert_eq!(Termios::from_bytes(&t.to_bytes(true), &t), t);
}

#[test]
fn canonical_input_waits_for_a_line_and_echoes() {
    let (_w, t) = terminal();
    let (n, signals) = t.master_write(b"ls -l");
    assert_eq!((n, signals.len()), (5, 0));
    assert_eq!(take(&t, 100), None);
    assert_eq!(output(&t), b"ls -l");
    t.master_write(b"\r");
    assert_eq!(take(&t, 100).unwrap(), b"ls -l\n");
    assert_eq!(output(&t), b"\r\n");
}

#[test]
fn erase_kill_and_word_erase_echo_their_erasures() {
    let (_w, t) = terminal();
    t.master_write(b"abc\x7f");
    assert_eq!(output(&t), b"abc\x08 \x08");
    t.master_write(b"foo bar\x17");
    assert_eq!(output(&t), b"foo bar\x08 \x08\x08 \x08\x08 \x08");
    t.master_write(b"\x15");
    // `VKILL` erases each byte of the line: "abfoo " is six bytes.
    assert_eq!(output(&t), b"\x08 \x08".repeat(6));
    t.master_write(b"ok\n");
    assert_eq!(take(&t, 100).unwrap(), b"ok\n");
}

#[test]
fn a_utf8_erase_takes_a_whole_character() {
    let (_w, t) = terminal();
    let mut tio = t.lock().termios;
    tio.iflag |= IUTF8;
    t.set_termios(tio, false);
    t.master_write("aé".as_bytes());
    t.master_write(b"\x7f\n");
    assert_eq!(take(&t, 100).unwrap(), b"a\n");
    // A lone continuation byte stays.
    t.master_write(&[0x80, 0x7f, b'\n']);
    assert_eq!(take(&t, 100).unwrap(), [0x80, b'\n']);
}

#[test]
fn control_characters_raise_their_signals_and_flush() {
    let (_w, t) = terminal();
    t.set_foreground(77);
    t.master_write(b"partial");
    let (_, signals) = t.master_write(b"\x03");
    assert_eq!(signals, [crate::signals::SIGINT]);
    assert!(t.lock().line.is_empty());
    assert_eq!(output(&t), b"partial^C");
    let (_, signals) = t.master_write(b"\x1c\x1a");
    assert_eq!(signals, [crate::signals::SIGQUIT, crate::signals::SIGTSTP]);
    // A foreground group that left gets no signal.
    t.foreground_gone();
    let (_, signals) = t.master_write(b"\x03");
    assert!(signals.is_empty());
}

#[test]
fn veof_ends_a_line_without_a_newline_and_answers_0_on_an_empty_one() {
    let (_w, t) = terminal();
    t.master_write(b"abc\x04");
    assert_eq!(take(&t, 100).unwrap(), b"abc");
    // The mark of that line is consumed with it; an empty line answers 0.
    t.master_write(b"\x04");
    assert_eq!(take(&t, 100).unwrap(), b"");
    assert_eq!(take(&t, 100), None);
}

#[test]
fn every_byte_value_reaches_the_reader() {
    let (_w, t) = terminal();
    t.master_write(&[0xff, 0x00, b'\n']);
    assert_eq!(take(&t, 100).unwrap(), [0xff, 0x00, b'\n']);
}

#[test]
fn a_read_that_fills_its_room_before_a_mark_consumes_the_mark() {
    let (_w, t) = terminal();
    t.master_write(b"abcd\x04efg\n");
    assert_eq!(take(&t, 4).unwrap(), b"abcd");
    // The mark went with it: the next read takes the next line.
    assert_eq!(take(&t, 100).unwrap(), b"efg\n");
}

#[test]
fn raw_mode_passes_bytes_at_once_and_releases_the_line() {
    let (_w, t) = terminal();
    t.master_write(b"half");
    set_lflag(&t, 0, ICANON | ECHO);
    // Leaving canonical mode releases the line.
    assert_eq!(take(&t, 100).unwrap(), b"half");
    t.master_write(b"x\x7f");
    assert_eq!(take(&t, 100).unwrap(), b"x\x7f");
    assert_eq!(output(&t), b"half");
}

#[test]
fn output_processing() {
    let (_w, t) = terminal();
    t.slave_write(b"a\tb\n").unwrap();
    assert_eq!(output(&t), b"a\tb\r\n");
    let mut tio = t.lock().termios;
    tio.oflag |= XTABS | OLCUC;
    t.set_termios(tio, false);
    t.slave_write(b"ab\tc").unwrap();
    assert_eq!(output(&t), b"AB      C");
    tio.oflag = 0;
    t.set_termios(tio, false);
    t.slave_write(b"\n").unwrap();
    assert_eq!(output(&t), b"\n");
}

#[test]
fn a_slave_writes_65536_bytes_then_takes_none() {
    let (_w, t) = terminal();
    let mut tio = t.lock().termios;
    tio.oflag = 0;
    t.set_termios(tio, false);
    let data = vec![b'x'; OUTPUT_MAX + 10];
    assert_eq!(t.slave_write(&data).unwrap(), OUTPUT_MAX);
    assert_eq!(t.slave_write(b"y").unwrap(), 0);
}

#[test]
fn an_echo_with_no_room_is_dropped() {
    let (_w, t) = terminal();
    let mut tio = t.lock().termios;
    tio.oflag = 0;
    t.set_termios(tio, false);
    t.slave_write(&vec![b'x'; OUTPUT_MAX - 4]).unwrap();
    t.master_write(b"abc\n");
    assert_eq!(output(&t).len(), OUTPUT_MAX - 4);
    // The input still took the line.
    assert_eq!(take(&t, 100).unwrap(), b"abc\n");
}

#[test]
fn a_full_terminal_takes_4095_and_65536_bytes() {
    let (_w, t) = terminal();
    set_lflag(&t, 0, ICANON | ECHO);
    let data = vec![b'z'; INPUT_MAX + FLIP_MAX + 100];
    let (n, _) = t.master_write(&data);
    assert_eq!(n, INPUT_MAX + FLIP_MAX);
    let (n, _) = t.master_write(b"more");
    assert_eq!(n, 0);
    // Input past 4,095 enters as reads make room.
    assert_eq!(take(&t, 1000).unwrap().len(), 1000);
    assert_eq!(t.lock().input.len(), INPUT_MAX);
    assert_eq!(t.lock().flip.len(), FLIP_MAX - 1000);
}

#[test]
fn the_last_slave_close_ends_master_reads() {
    let (_w, t) = terminal();
    t.slave_write(b"bye").unwrap();
    assert!(!t.closed(Side::Slave));
    assert_eq!(output(&t), b"bye");
    let mut buf = Vec::new();
    let mut sink = BufSink {
        buf: &mut buf,
        limit: 10,
    };
    assert_eq!(t.master_read(&mut sink, 10), Err(Errno::EIO));
}

#[test]
fn the_masters_close_hangs_up_once() {
    let (_w, t) = terminal();
    t.opened(Side::Master);
    assert!(!t.closed(Side::Master));
    assert!(t.closed(Side::Master));
    assert!(!t.closed(Side::Master));
    assert_eq!(t.slave_write(b"x"), Err(Errno::EIO));
    assert!(t.lock().master_closed);
}

#[test]
fn packet_mode_prefixes_data_and_gives_a_status_alone() {
    let (_w, t) = terminal();
    t.change(|s| s.packet = true);
    t.slave_write(b"hi").unwrap();
    assert_eq!(output(&t), b"\0hi");
    t.flush(Side::Slave, 2).unwrap();
    assert_eq!(output(&t), [TIOCPKT_FLUSHREAD | TIOCPKT_FLUSHWRITE]);
}

#[test]
fn the_mirrors_follow_the_state() {
    let (world, t) = terminal();
    let host: Arc<dyn Host> = Arc::clone(&world.host) as Arc<dyn Host>;
    let ready = |fd: i32| {
        let mut p = [crate::platform::PollEntry {
            fd,
            events: crate::platform::POLLIN,
            revents: 0,
        }];
        host.poll(&mut p, Some(0)).unwrap();
        p[0].revents != 0
    };
    let (slave_read, slave_room) = t.mirrors_of(Side::Slave);
    let (master_read, master_room) = t.mirrors_of(Side::Master);
    assert!(!ready(slave_read));
    assert!(ready(slave_room));
    assert!(ready(master_room));
    assert!(!ready(master_read));
    t.master_write(b"x\n");
    assert!(ready(slave_read));
    assert!(ready(master_read), "the echo waits for the master");
    take(&t, 10);
    output(&t);
    assert!(!ready(slave_read));
    assert!(!ready(master_read));
}
