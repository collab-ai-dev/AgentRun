use std::collections::VecDeque;

use parking_lot::Mutex;

use super::*;

/// A side of a forward that reads what it is given and records how it ended.
#[derive(Default)]
struct Side {
    reads: Mutex<VecDeque<io::Result<&'static [u8]>>>,
    refuses_writes: bool,
    written: Mutex<Vec<u8>>,
    ends: Mutex<Vec<&'static str>>,
}

impl Side {
    fn reading(reads: impl IntoIterator<Item = io::Result<&'static [u8]>>) -> Side {
        Side {
            reads: Mutex::new(reads.into_iter().collect()),
            ..Side::default()
        }
    }

    fn ends(&self) -> Vec<&'static str> {
        self.ends.lock().clone()
    }
}

impl Transport for Side {
    fn receive(&self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(read) = self.reads.lock().pop_front() else {
            return Ok(0);
        };
        let bytes = read?;
        buf[..bytes.len()].copy_from_slice(bytes);
        Ok(bytes.len())
    }

    fn send_all(&self, bytes: &[u8]) -> io::Result<()> {
        if self.refuses_writes {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        self.written.lock().extend_from_slice(bytes);
        Ok(())
    }

    fn set_read_deadline(&self, _deadline: Option<Duration>) -> io::Result<()> {
        Ok(())
    }

    fn shutdown_write(&self) {
        self.ends.lock().push("half");
    }

    fn close(&self) {
        self.ends.lock().push("close");
    }

    fn abort(&self) {
        self.ends.lock().push("abort");
    }
}

#[test]
fn a_direction_that_ends_half_closes_the_other_side() {
    let from = Side::reading([Ok(&b"one"[..]), Err(io::ErrorKind::Interrupted.into())]);
    let to = Side::default();
    assert_eq!(copy(&from, &to, &mut [0u8; 16]).unwrap(), 3);
    assert_eq!(*to.written.lock(), b"one");
    assert_eq!((from.ends(), to.ends()), (vec![], vec!["half"]));
}

/// A database's connection that breaks in the middle of its answer must not read as a short but
/// whole answer.
#[test]
fn a_direction_that_breaks_aborts_both_sides() {
    let from = Side::reading([Ok(&b"part"[..]), Err(io::ErrorKind::ConnectionReset.into())]);
    let to = Side::default();
    assert!(copy(&from, &to, &mut [0u8; 16]).is_err());
    assert_eq!((from.ends(), to.ends()), (vec!["abort"], vec!["abort"]));

    let from = Side::reading([Ok(&b"lost"[..])]);
    let to = Side {
        refuses_writes: true,
        ..Side::default()
    };
    assert!(copy(&from, &to, &mut [0u8; 16]).is_err());
    assert_eq!((from.ends(), to.ends()), (vec!["abort"], vec!["abort"]));
}
