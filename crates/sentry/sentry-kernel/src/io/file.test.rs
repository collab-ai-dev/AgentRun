use super::*;

#[test]
fn the_kinds_with_a_position_a_read_and_a_write() {
    for k in [
        FileKind::Regular,
        FileKind::MemFd,
        FileKind::Device,
        FileKind::Pseudo,
    ] {
        assert!(has_read(k) && has_write(k));
    }
    for k in [FileKind::Epoll, FileKind::PidFd, FileKind::Namespace] {
        assert!(!has_read(k) && !has_write(k));
    }
    for k in [
        FileKind::SignalFd,
        FileKind::Inotify,
        FileKind::TimerFd,
        FileKind::MessageQueue,
    ] {
        assert!(has_read(k) && !has_write(k));
    }
    assert!(direct(FileKind::Pipe) && direct(FileKind::Socket) && !direct(FileKind::EventFd));
    assert!(pipe_like(FileKind::Fifo) && !pipe_like(FileKind::Socket));
}

#[test]
fn a_buffer_sink_takes_up_to_its_limit() {
    let mut buf = Vec::new();
    let mut sink = BufSink {
        buf: &mut buf,
        limit: 3,
    };
    assert_eq!(sink.take(b"ab"), Ok(2));
    assert_eq!(sink.room(), 1);
    assert_eq!(sink.take(b"cd"), Ok(1));
    assert_eq!(buf, b"abc");
}
