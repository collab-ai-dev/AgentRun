use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_desktop_protocol::{CertificatePin, DesktopPassword};

use super::*;
use crate::store::RecordStore;
use crate::system::ListenerCertificate;

/// A system that records its calls and holds certificates by thumbprint.
#[derive(Default)]
pub(crate) struct FakeSystem {
    pub(crate) calls: RefCell<Vec<String>>,
    pub(crate) certificates: RefCell<Vec<(String, CertificatePin)>>,
    pub(crate) marker: Option<u32>,
    pub(crate) fail_listener: bool,
    next: RefCell<u8>,
}

impl FakeSystem {
    pub(crate) fn prepared() -> FakeSystem {
        FakeSystem {
            marker: Some(IMAGE_MARKER),
            ..FakeSystem::default()
        }
    }

    fn call(&self, call: impl Into<String>) {
        self.calls.borrow_mut().push(call.into());
    }

    pub(crate) fn take_calls(&self) -> Vec<String> {
        std::mem::take(&mut *self.calls.borrow_mut())
    }
}

impl DesktopSystem for FakeSystem {
    fn image_marker(&self) -> Result<Option<u32>, Error> {
        Ok(self.marker)
    }

    fn ensure_account(&self, username: &str, password: &DesktopPassword) -> Result<(), Error> {
        self.call(format!("account {username} {}", &password.expose()[..8]));
        Ok(())
    }

    fn disable_account(&self, username: &str) -> Result<(), Error> {
        self.call(format!("disable {username}"));
        Ok(())
    }

    fn delete_account(&self, username: &str) -> Result<(), Error> {
        self.call(format!("delete {username}"));
        Ok(())
    }

    fn create_certificate(&self, previous: Option<&str>) -> Result<ListenerCertificate, Error> {
        if let Some(previous) = previous {
            self.certificates
                .borrow_mut()
                .retain(|(thumbprint, _)| thumbprint != previous);
        }
        let mut next = self.next.borrow_mut();
        *next += 1;
        let certificate = ListenerCertificate {
            pin: CertificatePin::from([*next; 32]),
            thumbprint: format!("{:040x}", *next),
        };
        self.certificates
            .borrow_mut()
            .push((certificate.thumbprint.clone(), certificate.pin));
        self.call(format!("certificate {}", *next));
        Ok(certificate)
    }

    fn certificate_pin(&self, thumbprint: &str) -> Result<Option<CertificatePin>, Error> {
        Ok(self
            .certificates
            .borrow()
            .iter()
            .find(|(held, _)| held == thumbprint)
            .map(|(_, pin)| *pin))
    }

    fn delete_certificate(&self, thumbprint: &str) -> Result<(), Error> {
        self.certificates
            .borrow_mut()
            .retain(|(held, _)| held != thumbprint);
        self.call("delete certificate");
        Ok(())
    }

    fn open_listener(&self) -> Result<(), Error> {
        if self.fail_listener {
            return Err(refused("the listener did not open"));
        }
        self.call("open listener");
        Ok(())
    }

    fn deny_sessions(&self) -> Result<(), Error> {
        self.call("deny sessions");
        Ok(())
    }

    fn disconnect(&self, username: &str) -> Result<(), Error> {
        self.call(format!("disconnect {username}"));
        Ok(())
    }

    fn log_off(&self, username: &str, _wait: Duration) -> Result<(), Error> {
        self.call(format!("log off {username}"));
        Ok(())
    }

    fn stop_listener(&self) -> Result<(), Error> {
        self.call("stop listener");
        Ok(())
    }
}

pub(crate) fn grant(n: u8, password: u8) -> DesktopGrant {
    DesktopGrant {
        sandbox_id: "sbx".to_string(),
        grant_id: GrantId::from_bytes([n; 16]),
        password: DesktopPassword::from_entropy([password; 32]),
    }
}

pub(crate) fn store(name: &str) -> (RecordStore, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "agentrun-desktop-setup-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    (RecordStore::new(&dir), dir)
}

fn open_request(grant: &DesktopGrant) -> DesktopRequest {
    DesktopRequest::Open {
        grant: grant.clone(),
    }
}

#[test]
fn an_open_publishes_the_record_first_then_sets_up_and_is_ready() {
    let (store, dir) = store("open");
    let lock = store.lock().unwrap();
    let system = FakeSystem::prepared();
    let first = grant(1, 1);
    let ready = handle(&open_request(&first), &lock, &system).unwrap();
    assert_eq!(ready.state, DesktopState::Ready);
    assert_eq!(ready.username, DESKTOP_ACCOUNT);
    assert_eq!(ready.port.get(), 3389);
    assert_eq!(
        ready.certificate_sha256,
        Some(CertificatePin::from([1; 32]))
    );
    assert_eq!(
        system.take_calls(),
        [
            "account agentrun-desktop Aa1!0101",
            "certificate 1",
            "open listener"
        ]
    );
    let record = lock.read().unwrap().unwrap();
    assert_eq!(record.state, RecordState::Ready);
    assert_eq!(record.password_sha256, password_digest(&first.password));
    // A retry keeps the credentials and checks the retained certificate.
    assert_eq!(
        handle(&open_request(&first), &lock, &system).unwrap(),
        ready
    );
    assert!(system.take_calls().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_open_needs_the_marker_and_the_saved_grant() {
    let (store, dir) = store("marker");
    let lock = store.lock().unwrap();
    let bare = FakeSystem::default();
    assert!(handle(&open_request(&grant(1, 1)), &lock, &bare).is_err());
    assert!(lock.read().unwrap().is_none());
    let system = FakeSystem::prepared();
    handle(&open_request(&grant(1, 1)), &lock, &system).unwrap();
    // The same grant ID with another password is not the saved grant.
    assert!(handle(&open_request(&grant(1, 2)), &lock, &system).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_changed_certificate_is_refused() {
    let (store, dir) = store("certificate");
    let lock = store.lock().unwrap();
    let system = FakeSystem::prepared();
    let first = grant(1, 1);
    handle(&open_request(&first), &lock, &system).unwrap();
    system.certificates.borrow_mut().clear();
    assert!(handle(&open_request(&first), &lock, &system).is_err());
    let inspect = DesktopRequest::Inspect {
        grant_id: first.grant_id.clone(),
    };
    assert!(handle(&inspect, &lock, &system).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_failed_setup_cleans_up_and_only_the_exact_grant_retries() {
    let (store, dir) = store("failure");
    let lock = store.lock().unwrap();
    let failing = FakeSystem {
        fail_listener: true,
        ..FakeSystem::prepared()
    };
    let first = grant(1, 1);
    assert!(handle(&open_request(&first), &lock, &failing).is_err());
    let calls = failing.take_calls();
    assert_eq!(
        calls[calls.len() - 2..],
        ["deny sessions", "delete agentrun-desktop"]
    );
    assert_eq!(lock.read().unwrap().unwrap().state, RecordState::Preparing);
    let system = FakeSystem::prepared();
    assert!(handle(&open_request(&grant(2, 2)), &lock, &system).is_err());
    assert!(handle(&open_request(&first), &lock, &system).is_ok());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_close_tears_down_in_order_and_is_idempotent() {
    let (store, dir) = store("close");
    let lock = store.lock().unwrap();
    let system = FakeSystem::prepared();
    let first = grant(1, 1);
    handle(&open_request(&first), &lock, &system).unwrap();
    system.take_calls();
    let close = DesktopRequest::Close {
        grant_id: first.grant_id.clone(),
    };
    let closed = handle(&close, &lock, &system).unwrap();
    assert_eq!(closed.state, DesktopState::Closed);
    assert_eq!(closed.certificate_sha256, None);
    assert_eq!(
        system.take_calls(),
        [
            "deny sessions",
            "disable agentrun-desktop",
            "log off agentrun-desktop",
            "stop listener",
            "delete agentrun-desktop",
            "delete certificate",
        ]
    );
    assert_eq!(handle(&close, &lock, &system).unwrap(), closed);
    assert!(system.take_calls().is_empty());
    // A closed grant cannot open again; a new grant can, and the old one is revoked.
    assert!(handle(&open_request(&first), &lock, &system).is_err());
    let second = grant(2, 2);
    assert!(handle(&open_request(&second), &lock, &system).is_ok());
    assert!(lock.read().unwrap().unwrap().revoked(&first.grant_id));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_fork_revokes_the_captured_grant_and_a_child_grant_reuses_the_account() {
    let (store, dir) = store("fork");
    let lock = store.lock().unwrap();
    let system = FakeSystem::prepared();
    let parent = grant(1, 1);
    handle(&open_request(&parent), &lock, &system).unwrap();
    system.take_calls();
    let fork = DesktopRequest::Fork {
        sandbox_id: "child".to_string(),
    };
    let revoked = handle(&fork, &lock, &system).unwrap();
    assert_eq!(revoked.state, DesktopState::Unclaimed);
    assert_eq!(revoked.grant_id, parent.grant_id);
    assert_eq!(
        system.take_calls(),
        [
            "disable agentrun-desktop",
            "disconnect agentrun-desktop",
            "delete certificate",
        ]
    );
    // The captured grant cannot open; a repeated fork changes nothing.
    assert!(handle(&open_request(&parent), &lock, &system).is_err());
    assert_eq!(
        handle(&fork, &lock, &system).unwrap().state,
        DesktopState::Unclaimed
    );
    let child = DesktopGrant {
        sandbox_id: "child".to_string(),
        ..grant(2, 2)
    };
    let ready = handle(&open_request(&child), &lock, &system).unwrap();
    assert_eq!(ready.state, DesktopState::Ready);
    let calls = system.take_calls();
    assert_eq!(calls[0], "account agentrun-desktop Aa1!0202");
    let record = lock.read().unwrap().unwrap();
    assert_eq!(record.sandbox_id, "child");
    assert_eq!(record.revoked, vec![parent.grant_id]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_full_revocation_history_fails_rotation() {
    let (store, dir) = store("history");
    let lock = store.lock().unwrap();
    let system = FakeSystem::prepared();
    for n in 1..=65u8 {
        let result = handle(&open_request(&grant(n, n)), &lock, &system);
        assert!(result.is_ok(), "grant {n}");
    }
    let record = lock.read().unwrap().unwrap();
    assert_eq!(record.revoked.len(), 64);
    assert!(handle(&open_request(&grant(66, 66)), &lock, &system).is_err());
    assert_eq!(
        lock.read().unwrap().unwrap().grant_id,
        grant(65, 65).grant_id
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn requests_for_other_grants_are_refused() {
    let (store, dir) = store("others");
    let lock = store.lock().unwrap();
    let system = FakeSystem::prepared();
    let inspect = |n: u8| DesktopRequest::Inspect {
        grant_id: GrantId::from_bytes([n; 16]),
    };
    assert!(handle(&inspect(1), &lock, &system).is_err());
    assert!(
        handle(
            &DesktopRequest::Fork {
                sandbox_id: "c".to_string()
            },
            &lock,
            &system
        )
        .is_err()
    );
    handle(&open_request(&grant(1, 1)), &lock, &system).unwrap();
    assert_eq!(
        handle(&inspect(1), &lock, &system).unwrap().state,
        DesktopState::Ready
    );
    assert!(handle(&inspect(2), &lock, &system).is_err());
    assert!(
        handle(
            &DesktopRequest::Close {
                grant_id: GrantId::from_bytes([2; 16])
            },
            &lock,
            &system
        )
        .is_err()
    );
    std::fs::remove_dir_all(dir).unwrap();
}
