use std::cell::RefCell;
use std::collections::VecDeque;

use super::*;

/// A socket that answers a script of outcomes and records what the writer did.
#[derive(Default)]
struct Scripted {
    outcomes: RefCell<VecDeque<Option<usize>>>,
    writable: RefCell<VecDeque<bool>>,
    log: RefCell<Vec<String>>,
}

impl Scripted {
    fn new(outcomes: &[Option<usize>], writable: &[bool]) -> Scripted {
        Scripted {
            outcomes: RefCell::new(outcomes.iter().copied().collect()),
            writable: RefCell::new(writable.iter().copied().collect()),
            log: RefCell::default(),
        }
    }
}

impl RawSend for Scripted {
    fn send(&self, bytes: &[u8]) -> SendOutcome {
        let next = self.outcomes.borrow_mut().pop_front();
        match next {
            Some(Some(n)) => {
                let n = n.min(bytes.len());
                self.log.borrow_mut().push(format!("send {n}"));
                SendOutcome::Sent(n)
            }
            Some(None) => {
                self.log.borrow_mut().push("no credit".to_string());
                SendOutcome::NoCredit
            }
            None => SendOutcome::Failed(io::Error::from(io::ErrorKind::ConnectionReset)),
        }
    }

    fn clear_notifications(&self) -> io::Result<()> {
        self.log.borrow_mut().push("clear".to_string());
        Ok(())
    }

    fn wait_writable(&self, _timeout: Duration) -> io::Result<bool> {
        self.log.borrow_mut().push("wait".to_string());
        Ok(self.writable.borrow_mut().pop_front().unwrap_or(false))
    }
}

#[test]
fn bytes_go_out_in_as_many_sends_as_it_takes() {
    let socket = Scripted::new(&[Some(3), Some(7)], &[]);
    send_all(&socket, &[0; 10], Duration::from_secs(1)).unwrap();
    assert_eq!(*socket.log.borrow(), ["send 3", "send 7"]);
}

#[test]
fn a_stall_clears_then_retries_before_it_waits() {
    // The retry after the clear catches a credit update that raced the first send.
    let socket = Scripted::new(&[None, Some(4)], &[]);
    send_all(&socket, &[0; 4], Duration::from_secs(1)).unwrap();
    assert_eq!(*socket.log.borrow(), ["no credit", "clear", "send 4"]);

    let socket = Scripted::new(&[None, None, Some(4)], &[true]);
    send_all(&socket, &[0; 4], Duration::from_secs(1)).unwrap();
    assert_eq!(
        *socket.log.borrow(),
        ["no credit", "clear", "no credit", "wait", "send 4"]
    );
}

#[test]
fn a_send_without_credit_is_told_from_a_broken_socket() {
    for code in [-1_073_741_789, 10_035] {
        assert!(matches!(SendOutcome::of_error(code), SendOutcome::NoCredit));
    }
    // No buffer space, a reset and an abort end the stream.
    for code in [10_055, 10_054, 10_053] {
        let SendOutcome::Failed(error) = SendOutcome::of_error(code) else {
            panic!("{code} is taken for back-pressure");
        };
        assert_eq!(error.raw_os_error(), Some(code));
    }
}

#[test]
fn a_stall_past_the_deadline_ends_the_stream() {
    let socket = Scripted::new(&[None, None], &[false]);
    let error = send_all(&socket, &[0; 4], Duration::from_secs(1)).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
}

#[test]
fn another_send_error_ends_the_stream_at_once() {
    let socket = Scripted::new(&[Some(1)], &[]);
    let error = send_all(&socket, &[0; 4], Duration::from_secs(1)).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ConnectionReset);
    assert_eq!(*socket.log.borrow(), ["send 1"]);
}
