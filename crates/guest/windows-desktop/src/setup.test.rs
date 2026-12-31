use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::Duration;

use agentrun_desktop_protocol::DesktopPassword;
use agentrun_desktop_protocol::bounds::MAX_REVOKED_GRANTS;

use super::*;
use crate::store::{LOCK_WAIT, RecordStore};
use crate::system::Clock;

/// The account of a scripted system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Account {
    pub(crate) mark: String,
    pub(crate) password: String,
    pub(crate) is_enabled: bool,
}

/// A system that records its calls and keeps what they leave: the account, its session, the
/// listener and the certificate it makes at a start that finds none.
#[derive(Default)]
pub(crate) struct FakeSystem {
    calls: RefCell<Vec<String>>,
    /// The calls that fail, by their first word.
    failing: RefCell<Vec<&'static str>>,
    marker: Option<u32>,
    pub(crate) account: RefCell<Option<Account>>,
    /// Whether the account has a session with the user's programs.
    has_session: Cell<bool>,
    is_connected: Cell<bool>,
    allows_sessions: Cell<bool>,
    is_running: Cell<bool>,
    certificate: Cell<Option<CertificatePin>>,
    certificates_made: Cell<u8>,
    /// How often the listener is asked after a start before it takes a connection.
    probes_until_ready: Cell<u32>,
    probes: Cell<u32>,
    elapsed: Cell<Duration>,
}

impl FakeSystem {
    pub(crate) fn prepared() -> FakeSystem {
        FakeSystem {
            marker: Some(IMAGE_MARKER),
            ..FakeSystem::default()
        }
    }

    fn call(&self, call: &str) -> Result<(), Error> {
        self.calls.borrow_mut().push(call.to_string());
        let verb = call.split(' ').next().unwrap_or_default();
        if self.failing.borrow().contains(&verb) {
            return Err(refused(format!("{verb} failed")));
        }
        Ok(())
    }

    fn take_calls(&self) -> Vec<String> {
        std::mem::take(&mut *self.calls.borrow_mut())
    }

    fn fail(&self, verbs: &[&'static str]) {
        *self.failing.borrow_mut() = verbs.to_vec();
    }

    /// The user of the account logs on.
    fn log_on(&self) {
        assert!(self.is_reachable(), "nobody can log on");
        self.has_session.set(true);
        self.is_connected.set(true);
    }

    fn is_reachable(&self) -> bool {
        self.allows_sessions.get()
            && self.is_running.get()
            && self.account.borrow().as_ref().is_some_and(|a| a.is_enabled)
    }

    fn change(&self, change: impl FnOnce(&mut Account)) {
        change(self.account.borrow_mut().as_mut().expect("an account"));
    }

    fn mark(&self) -> Option<String> {
        self.account.borrow().as_ref().map(|a| a.mark.clone())
    }
}

impl Clock for FakeSystem {
    fn elapsed(&self) -> Duration {
        self.elapsed.get()
    }

    fn pause(&self, interval: Duration) {
        self.elapsed.set(self.elapsed.get() + interval);
    }
}

impl DesktopSystem for FakeSystem {
    fn image_marker(&self) -> Result<Option<u32>, Error> {
        Ok(self.marker)
    }

    fn account_mark(&self, _username: &str) -> Result<Option<String>, Error> {
        Ok(self.mark())
    }

    fn create_account(
        &self,
        username: &str,
        mark: &str,
        password: &DesktopPassword,
    ) -> Result<(), Error> {
        self.call(&format!("create {username}"))?;
        assert!(self.account.borrow().is_none());
        *self.account.borrow_mut() = Some(Account {
            mark: mark.to_string(),
            password: password.expose().to_string(),
            is_enabled: false,
        });
        Ok(())
    }

    fn mark_account(&self, _username: &str, mark: &str) -> Result<(), Error> {
        self.call("mark")?;
        self.change(|account| account.mark = mark.to_string());
        Ok(())
    }

    fn set_password(&self, _username: &str, password: &DesktopPassword) -> Result<(), Error> {
        self.call("password")?;
        self.change(|account| account.password = password.expose().to_string());
        Ok(())
    }

    fn join_groups(&self, _username: &str) -> Result<(), Error> {
        self.call("groups")
    }

    fn enable_account(&self, _username: &str) -> Result<(), Error> {
        self.call("enable")?;
        self.change(|account| account.is_enabled = true);
        Ok(())
    }

    fn disable_account(&self, _username: &str) -> Result<(), Error> {
        self.call("disable")?;
        self.change(|account| account.is_enabled = false);
        Ok(())
    }

    fn delete_account(&self, username: &str) -> Result<(), Error> {
        self.call(&format!("delete {username}"))?;
        *self.account.borrow_mut() = None;
        self.has_session.set(false);
        Ok(())
    }

    fn deny_sessions(&self) -> Result<(), Error> {
        self.call("deny")?;
        self.allows_sessions.set(false);
        Ok(())
    }

    fn stop_listener(&self) -> Result<(), Error> {
        self.call("stop")?;
        self.is_running.set(false);
        self.is_connected.set(false);
        Ok(())
    }

    fn clear_certificates(&self) -> Result<(), Error> {
        self.call("clear")?;
        self.certificate.set(None);
        Ok(())
    }

    fn configure_listener(&self) -> Result<(), Error> {
        self.call("configure")?;
        self.allows_sessions.set(true);
        Ok(())
    }

    fn start_listener(&self) -> Result<(), Error> {
        self.call("start")?;
        self.is_running.set(true);
        self.probes.set(0);
        if self.certificate.get().is_none() {
            let made = self.certificates_made.get() + 1;
            self.certificates_made.set(made);
            self.certificate.set(Some(CertificatePin::from([made; 32])));
        }
        Ok(())
    }

    fn listener_pin(&self) -> Result<Option<CertificatePin>, Error> {
        self.probes.set(self.probes.get() + 1);
        let answers = self.allows_sessions.get()
            && self.is_running.get()
            && self.probes.get() > self.probes_until_ready.get();
        Ok(self.certificate.get().filter(|_| answers))
    }

    fn disconnect(&self, _username: &str) -> Result<(), Error> {
        self.call("disconnect")?;
        self.is_connected.set(false);
        Ok(())
    }

    fn log_off(&self, _username: &str, _wait: Duration) -> Result<(), Error> {
        self.call("logoff")?;
        self.has_session.set(false);
        self.is_connected.set(false);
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

fn grant_of(sandbox_id: &str, n: u8) -> DesktopGrant {
    DesktopGrant {
        sandbox_id: sandbox_id.to_string(),
        ..grant(n, n)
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

/// A desktop's record and its system, removed when the test ends.
struct Desktop {
    lock: RecordLock,
    system: FakeSystem,
    dir: PathBuf,
}

impl Desktop {
    fn new(name: &str) -> Desktop {
        let (store, dir) = store(name);
        Desktop {
            lock: store.lock(LOCK_WAIT).unwrap(),
            system: FakeSystem::prepared(),
            dir,
        }
    }

    fn ask(&self, request: &DesktopRequest) -> Result<CertificateDescriptor, Error> {
        handle(request, &self.lock, &self.system)
    }

    fn open(&self, grant: &DesktopGrant) -> Result<CertificateDescriptor, Error> {
        self.ask(&DesktopRequest::Open {
            grant: grant.clone(),
        })
    }

    fn close(&self, grant: &DesktopGrant) -> Result<CertificateDescriptor, Error> {
        self.ask(&DesktopRequest::Close {
            grant_id: grant.grant_id.clone(),
        })
    }

    fn inspect(&self, grant: &DesktopGrant) -> Result<CertificateDescriptor, Error> {
        self.ask(&DesktopRequest::Inspect {
            grant_id: grant.grant_id.clone(),
        })
    }

    fn fork(&self, sandbox_id: &str) -> Result<CertificateDescriptor, Error> {
        self.ask(&DesktopRequest::Fork {
            sandbox_id: sandbox_id.to_string(),
        })
    }

    fn record(&self) -> OwnershipRecord {
        self.lock.read().unwrap().unwrap()
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn an_open_makes_the_desktop_reachable_last_and_answers_once_it_is() {
    let desktop = Desktop::new("open");
    desktop.system.probes_until_ready.set(2);
    let first = grant(1, 1);
    let ready = desktop.open(&first).unwrap();
    assert_eq!(ready.state, DesktopState::Ready);
    assert_eq!(ready.username, DESKTOP_ACCOUNT);
    assert_eq!(ready.port.get(), 3389);
    assert_eq!(
        ready.certificate_sha256,
        Some(CertificatePin::from([1; 32]))
    );
    assert_eq!(
        desktop.system.take_calls(),
        [
            "deny",
            "stop",
            "clear",
            "create agentrun-desktop",
            "groups",
            "configure",
            "enable",
            "start",
        ]
    );
    // Two refused connections, and the one that was taken.
    assert_eq!(desktop.system.elapsed(), LISTENER_POLL * 2);
    let record = desktop.record();
    assert_eq!(record.state, RecordState::Ready);
    assert_eq!(record.password_sha256, password_digest(&first.password));
    assert_eq!(desktop.system.mark(), Some(owner_mark(&first.grant_id)));
    // A retry is answered the same desktop and changes nothing.
    desktop.system.probes_until_ready.set(0);
    assert_eq!(desktop.open(&first).unwrap(), ready);
    assert_eq!(desktop.inspect(&first).unwrap(), ready);
    assert!(desktop.system.take_calls().is_empty());
}

#[test]
fn an_open_needs_the_marker_and_the_saved_grant() {
    let mut desktop = Desktop::new("marker");
    desktop.system.marker = None;
    assert!(desktop.open(&grant(1, 1)).is_err());
    assert!(desktop.lock.read().unwrap().is_none());
    desktop.system.marker = Some(IMAGE_MARKER);
    desktop.open(&grant(1, 1)).unwrap();
    desktop.system.take_calls();
    // The same grant ID with another password, or for another sandbox, is not the saved grant.
    assert!(desktop.open(&grant(1, 2)).is_err());
    assert!(desktop.open(&grant_of("other", 1)).is_err());
    assert!(desktop.system.take_calls().is_empty());
}

/// A new password ends no session that is connected: who was cut off would go on in the same
/// session as the new holder.
#[test]
fn a_second_grant_waits_until_the_first_is_closed() {
    let desktop = Desktop::new("second");
    let (first, second) = (grant(1, 1), grant(2, 2));
    desktop.open(&first).unwrap();
    desktop.system.log_on();
    desktop.system.take_calls();
    let refusal = desktop.open(&second).unwrap_err();
    assert!(refusal.to_string().contains("close that grant first"));
    assert!(desktop.system.take_calls().is_empty());
    assert!(desktop.system.is_connected.get());

    desktop.close(&first).unwrap();
    desktop.open(&second).unwrap();
    assert_eq!(
        desktop.record().revoked,
        std::slice::from_ref(&first.grant_id)
    );
    assert!(desktop.open(&first).is_err());
    assert!(desktop.close(&first).is_err());
    assert_eq!(desktop.inspect(&second).unwrap().state, DesktopState::Ready);
}

#[test]
fn a_desktop_whose_listener_changed_is_not_ready() {
    let desktop = Desktop::new("listener");
    let first = grant(1, 1);
    desktop.open(&first).unwrap();
    let certificate = desktop.system.certificate.take();
    assert!(desktop.open(&first).is_err());
    assert!(desktop.inspect(&first).is_err());
    desktop.system.certificate.set(certificate);
    desktop.inspect(&first).unwrap();
    // The service ended: the record alone would still say that it answers.
    desktop.system.is_running.set(false);
    assert!(desktop.inspect(&first).is_err());
}

#[test]
fn an_account_that_somebody_else_made_is_left_as_it_is() {
    let desktop = Desktop::new("foreign");
    let foreign = Account {
        mark: "the tenant's".to_string(),
        password: "secret".to_string(),
        is_enabled: true,
    };
    *desktop.system.account.borrow_mut() = Some(foreign.clone());
    let error = desktop.open(&grant(1, 1)).unwrap_err();
    assert!(
        error.to_string().contains("not made for this desktop"),
        "{error}"
    );
    assert_eq!(*desktop.system.account.borrow(), Some(foreign));
    assert!(!desktop.system.allows_sessions.get() && !desktop.system.is_running.get());
}

#[test]
fn a_failed_setup_cleans_up_and_only_the_exact_grant_retries() {
    for verb in ["create", "groups", "configure", "enable", "start"] {
        let desktop = Desktop::new(&format!("failure-{verb}"));
        let first = grant(1, 1);
        desktop.system.fail(&[verb]);
        let error = desktop.open(&first).unwrap_err();
        assert_eq!(error.message(), refused(format!("{verb} failed")).message());
        assert!(desktop.system.account.borrow().is_none(), "{verb}");
        assert!(!desktop.system.is_running.get() && !desktop.system.allows_sessions.get());
        assert_eq!(desktop.record().state, RecordState::Preparing);
        desktop.system.fail(&[]);
        assert!(desktop.open(&grant(2, 2)).is_err());
        desktop.open(&first).unwrap();
    }
}

#[test]
fn a_listener_that_takes_no_connection_fails_the_open() {
    let desktop = Desktop::new("silent");
    desktop.system.probes_until_ready.set(u32::MAX);
    assert!(desktop.open(&grant(1, 1)).is_err());
    assert_eq!(desktop.system.elapsed(), LISTENER_WAIT);
    assert!(desktop.system.account.borrow().is_none());
    assert_eq!(desktop.record().state, RecordState::Preparing);
}

#[test]
fn a_cleanup_that_fails_is_told_with_the_failure_before_it() {
    let desktop = Desktop::new("cleanup");
    desktop.system.fail(&["start", "disable"]);
    let error = desktop.open(&grant(1, 1)).unwrap_err().message();
    assert!(error.contains("start failed") && error.contains("disable failed"));
    // The account stays for the next try, which finds it by its mark.
    assert!(desktop.system.account.borrow().is_some());
    desktop.system.fail(&[]);
    desktop.open(&grant(1, 1)).unwrap();
}

#[test]
fn a_close_tears_down_in_order_and_is_idempotent() {
    let desktop = Desktop::new("close");
    let first = grant(1, 1);
    desktop.open(&first).unwrap();
    desktop.system.log_on();
    desktop.system.take_calls();
    let closed = desktop.close(&first).unwrap();
    assert_eq!(closed.state, DesktopState::Closed);
    assert_eq!(closed.certificate_sha256, None);
    assert_eq!(
        desktop.system.take_calls(),
        [
            "deny",
            "disable",
            "logoff",
            "stop",
            "clear",
            "delete agentrun-desktop",
        ]
    );
    assert_eq!(desktop.close(&first).unwrap(), closed);
    assert_eq!(desktop.inspect(&first).unwrap(), closed);
    assert!(desktop.system.take_calls().is_empty());
    assert!(desktop.open(&first).is_err(), "a closed grant is over");
}

/// A session that is slow to log off must not leave a listener that answers.
#[test]
fn a_close_goes_on_past_a_step_that_fails_and_a_repeat_ends_it() {
    let desktop = Desktop::new("close-failure");
    let first = grant(1, 1);
    desktop.open(&first).unwrap();
    desktop.system.log_on();
    desktop.system.take_calls();
    desktop.system.fail(&["logoff"]);
    let error = desktop.close(&first).unwrap_err();
    assert!(error.to_string().contains("logoff failed"), "{error}");
    assert_eq!(
        desktop.system.take_calls(),
        ["deny", "disable", "logoff", "stop", "clear"]
    );
    assert_eq!(desktop.record().state, RecordState::Closing);
    assert!(desktop.open(&first).is_err());
    assert!(desktop.inspect(&first).is_err());
    desktop.system.fail(&[]);
    assert_eq!(desktop.close(&first).unwrap().state, DesktopState::Closed);
    assert!(desktop.system.account.borrow().is_none());
}

/// The parent's desktop, open and in use, as its clone finds it.
fn captured(name: &str) -> (Desktop, DesktopGrant) {
    let desktop = Desktop::new(name);
    let parent = grant(1, 1);
    desktop.open(&parent).unwrap();
    desktop.system.log_on();
    desktop.system.take_calls();
    (desktop, parent)
}

#[test]
fn a_fork_takes_the_captured_access_away_and_keeps_what_runs() {
    let (desktop, parent) = captured("fork");
    let revoked = desktop.fork("child").unwrap();
    assert_eq!(revoked.state, DesktopState::Unclaimed);
    assert_eq!(revoked.grant_id, parent.grant_id);
    assert_eq!(revoked.certificate_sha256, None);
    assert_eq!(
        desktop.system.take_calls(),
        ["deny", "disable", "mark", "disconnect", "stop", "clear"]
    );
    assert!(!desktop.system.is_reachable() && !desktop.system.is_connected.get());
    assert!(desktop.system.has_session.get());
    // The captured grant is over, and a repeat changes nothing.
    assert!(desktop.open(&parent).is_err());
    assert!(desktop.close(&parent).is_err());
    assert_eq!(
        desktop.fork("child").unwrap().state,
        DesktopState::Unclaimed
    );
    assert!(desktop.system.take_calls().is_empty());
    // A grant made for the parent's sandbox is none of the clone's.
    assert!(desktop.open(&grant(2, 2)).is_err());

    let child = grant_of("child", 3);
    let ready = desktop.open(&child).unwrap();
    assert_eq!(
        ready.certificate_sha256,
        Some(CertificatePin::from([2; 32]))
    );
    assert!(desktop.system.has_session.get());
    let account = desktop.system.account.borrow().clone().unwrap();
    assert_eq!(account.password, child.password.expose());
    assert_eq!(account.mark, owner_mark(&child.grant_id));
    let record = desktop.record();
    assert_eq!(record.captured_from, None);
    assert_eq!(record.revoked, [parent.grant_id]);
}

#[test]
fn a_fork_that_fails_a_step_says_so_and_is_repeated() {
    for verb in ["deny", "disable", "disconnect", "stop", "clear"] {
        let (desktop, _) = captured(&format!("fork-{verb}"));
        desktop.system.fail(&[verb]);
        assert!(desktop.fork("child").is_err(), "{verb}");
        // Whatever failed, the others were done.
        assert_eq!(desktop.system.take_calls().len(), 6, "{verb}");
        assert_eq!(desktop.record().state, RecordState::Ready);
        desktop.system.fail(&[]);
        desktop.fork("child").unwrap();
        assert!(!desktop.system.is_reachable() && !desktop.system.is_connected.get());
    }
}

/// One slow start of a service in a clone must not end the programs the fork was to keep.
#[test]
fn a_failed_claim_of_a_clone_keeps_the_captured_account_and_its_session() {
    let (desktop, _) = captured("claim");
    desktop.fork("child").unwrap();
    let child = grant_of("child", 2);
    // Before the account changed hands, and after it.
    for verb in ["mark", "start"] {
        desktop.system.fail(&[verb]);
        assert!(desktop.open(&child).is_err());
        assert!(desktop.system.has_session.get(), "{verb}");
        assert!(!desktop.system.is_reachable());
        let calls = desktop.system.take_calls();
        assert!(
            !calls
                .iter()
                .any(|call| call == "logoff" || call.starts_with("delete")),
            "{calls:?}"
        );
        assert_eq!(desktop.record().state, RecordState::Preparing);
    }
    desktop.system.fail(&[]);
    desktop.open(&child).unwrap();
    assert!(desktop.system.has_session.get());
    // From here on it is the clone's own, and a close ends it.
    desktop.close(&child).unwrap();
    assert!(!desktop.system.has_session.get());
}

/// A clone taken while its parent had not finished a claim: the account may carry either mark.
#[test]
fn a_clone_of_a_half_claimed_clone_can_be_claimed() {
    let (desktop, _) = captured("half");
    desktop.fork("child").unwrap();
    desktop.system.fail(&["mark"]);
    assert!(desktop.open(&grant_of("child", 2)).is_err());
    desktop.system.fail(&[]);
    desktop.fork("grandchild").unwrap();
    assert!(desktop.open(&grant_of("child", 2)).is_err());
    desktop.open(&grant_of("grandchild", 3)).unwrap();
    assert!(desktop.system.has_session.get());
}

#[test]
fn a_clone_of_a_closed_desktop_opens_with_its_own_grant() {
    let desktop = Desktop::new("fork-closed");
    let parent = grant(1, 1);
    desktop.open(&parent).unwrap();
    desktop.close(&parent).unwrap();
    desktop.system.take_calls();
    assert_eq!(desktop.fork("child").unwrap().state, DesktopState::Closed);
    assert!(desktop.system.take_calls().is_empty());
    assert!(desktop.open(&grant(2, 2)).is_err());
    desktop.open(&grant_of("child", 2)).unwrap();
}

/// Each generation of clones begins its history anew: a grant names its sandbox, so none of an
/// older generation can come here.
#[test]
fn a_desktop_that_is_cloned_again_and_again_still_opens() {
    let desktop = Desktop::new("generations");
    let mut sandbox = "sbx".to_string();
    for generation in 0..70u8 {
        desktop
            .open(&grant_of(&sandbox, generation))
            .unwrap_or_else(|error| panic!("generation {generation}: {error}"));
        sandbox = format!("child-{generation}");
        desktop.fork(&sandbox).unwrap();
        assert_eq!(desktop.record().revoked.len(), 1);
    }
}

#[test]
fn a_full_revocation_history_takes_no_new_grant() {
    let desktop = Desktop::new("history");
    for n in 0..=MAX_REVOKED_GRANTS as u8 {
        desktop.open(&grant(n, n)).unwrap();
        desktop.close(&grant(n, n)).unwrap();
    }
    assert_eq!(desktop.record().revoked.len(), MAX_REVOKED_GRANTS);
    let error = desktop.open(&grant(200, 200)).unwrap_err();
    assert!(error.to_string().contains("history is full"), "{error}");
    assert_eq!(
        desktop.record().grant_id,
        grant(MAX_REVOKED_GRANTS as u8, 0).grant_id
    );
}

#[test]
fn requests_for_other_grants_are_refused() {
    let desktop = Desktop::new("others");
    assert!(desktop.inspect(&grant(1, 1)).is_err());
    assert!(desktop.close(&grant(1, 1)).is_err());
    assert!(desktop.fork("child").is_err(), "nothing was opened");
    desktop.open(&grant(1, 1)).unwrap();
    assert!(desktop.inspect(&grant(2, 2)).is_err());
    assert!(desktop.close(&grant(2, 2)).is_err());
}

#[test]
fn the_message_of_a_system_error_says_the_systems_reason() {
    let error = crate::error::system("stop the service")(std::io::Error::other("access denied"));
    assert_eq!(error.message(), "cannot stop the service: access denied");
}
