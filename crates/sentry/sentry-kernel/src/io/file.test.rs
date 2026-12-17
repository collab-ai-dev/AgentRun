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

#[test]
fn a_buffer_sink_takes_zeros_up_to_its_limit() {
    let mut buf = vec![7u8];
    let mut sink = BufSink {
        buf: &mut buf,
        limit: 5,
    };
    assert_eq!(sink.take_zeros(3), Ok(3));
    assert_eq!(sink.take_zeros(3), Ok(1));
    assert_eq!(sink.take_zeros(3), Ok(0));
    assert_eq!(buf, [7, 0, 0, 0, 0]);
}

#[test]
fn a_slice_sink_takes_bytes_and_zeros_up_to_its_length() {
    let mut room = [9u8; 5];
    let mut sink = SliceSink {
        buf: &mut room,
        len: 0,
    };
    assert_eq!(sink.room(), 5);
    assert_eq!(sink.take(b"ab"), Ok(2));
    assert_eq!(sink.take_zeros(2), Ok(2));
    assert_eq!(sink.room(), 1);
    assert_eq!(sink.take(b"cd"), Ok(1));
    assert_eq!(sink.take_zeros(1), Ok(0));
    assert_eq!(sink.len, 5);
    assert_eq!(&room, b"ab\0\0c");
}

/// An object of neither typed kind.
#[derive(Debug)]
struct Plain;

impl FileObject for Plain {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn file_of(kind: FileKind, object: Option<Arc<dyn FileObject>>) -> Arc<OpenFile> {
    OpenFile::new(crate::fs::fd::OpenFileInit {
        kind,
        status: 0,
        real: None,
        path: None,
        mount: 0,
        id: crate::fs::types::FileId::default(),
        object,
    })
}

#[test]
fn a_file_keeps_its_object_typed_from_its_making() {
    let null = crate::pseudo::dev::open(Device::Null, 2);
    assert!(null.io_object().is_some());
    assert!(null.socket().is_none());
    let ops = sentry_of(&null).map(|o| o.kind());
    assert_eq!(ops, Some(SentryKind::Device(Device::Null)));
    // A second file of the same object, as a reopen through `/proc/<pid>/fd` makes it.
    let again = file_of(FileKind::Device, null.object.clone());
    let (first, second) = (sentry_of(&null).unwrap(), sentry_of(&again).unwrap());
    assert!(Arc::ptr_eq(first, second));
    // Neither kind, and no object.
    for f in [
        file_of(FileKind::Pseudo, Some(Arc::new(Plain))),
        file_of(FileKind::Pipe, None),
    ] {
        assert!(f.io_object().is_none() && f.socket().is_none());
        assert!(sentry_of(&f).is_none());
    }
    // The typed count goes with the file.
    let object = Arc::downgrade(null.object.as_ref().unwrap());
    drop(null);
    drop(again);
    assert!(object.upgrade().is_none());
}
