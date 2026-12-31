//! A desktop's setup, inspection, close and fork: one request against the ownership record,
//! under its lock.
//!
//! | Request | What it does |
//! |---|---|
//! | Open | One grant holds the desktop at a time: another is refused until the holder's is closed, since a new password ends no session that is connected. The exact grant retries a desktop being prepared, and is answered a ready one once its listener still answers with the certificate of the record. The record is published before the account or the listener changes; the answer waits until the listener takes connections |
//! | Failed open | Access goes and the account is deleted, and the same grant may try again. An account a clone captured is kept, disabled, with the programs that run in it |
//! | Inspect | The grant's desktop as it is; a listener that does not answer with its certificate is refused |
//! | Close | Denies new sessions, disables the account, logs its session off with a bounded wait, stops the redirector before the terminal service, deletes the certificate and the account. Each step runs whatever became of the one before, and the first failure is answered; a repeat goes on from there |
//! | Fork | A clone's captured grant is revoked: sessions are denied, the account disabled, the copied transport disconnected, the services stopped and the copied certificate and key deleted; the account, its SID and its processes stay for a grant of the clone |
//!
//! Windows makes the listener's certificate itself when the terminal service starts and finds
//! none. So an open deletes those that are there: each desktop, and each clone, has its own.
//!
//! The account carries the ID of the grant that owns it. An account of that name that a tenant's
//! program or the image made is refused, and nothing of it changes.

use std::num::NonZeroU16;
use std::time::Duration;

use agentrun_desktop_protocol::{
    CertificateDescriptor, CertificatePin, DesktopGrant, DesktopRequest, DesktopState, GrantId,
    RDP_PORT,
};

use crate::error::{CleanupSnafu, Error, refused};
use crate::record::{DESKTOP_ACCOUNT, OwnershipRecord, RECORD_VERSION, RecordState};
use crate::record::{owner_mark, password_digest};
use crate::store::{Durability, RecordLock};
use crate::system::{DesktopSystem, IMAGE_MARKER, LOGOFF_WAIT};

/// How long the listener may take from its service's start to its first connection.
const LISTENER_WAIT: Duration = Duration::from_secs(30);

/// How often the listener is asked.
const LISTENER_POLL: Duration = Duration::from_millis(100);

/// The RDP port a descriptor names.
fn rdp_port() -> NonZeroU16 {
    NonZeroU16::new(RDP_PORT).unwrap_or(NonZeroU16::MIN)
}

fn descriptor(record: &OwnershipRecord, state: DesktopState) -> CertificateDescriptor {
    CertificateDescriptor {
        grant_id: record.grant_id.clone(),
        username: record.username.clone(),
        state,
        port: rdp_port(),
        certificate_sha256: match state {
            DesktopState::Ready => record.certificate_sha256,
            DesktopState::Closed | DesktopState::Unclaimed => None,
        },
    }
}

/// Runs one request under the record's lock: the descriptor it answers.
pub fn handle(
    request: &DesktopRequest,
    lock: &RecordLock,
    system: &dyn DesktopSystem,
) -> Result<CertificateDescriptor, Error> {
    let record = lock.read()?;
    match request {
        DesktopRequest::Open { grant } => open(grant, record, lock, system),
        DesktopRequest::Inspect { grant_id } => inspect(grant_id, record, system),
        DesktopRequest::Close { grant_id } => close(grant_id, record, lock, system),
        DesktopRequest::Fork { sandbox_id } => fork(sandbox_id, record, lock, system),
    }
}

/// Steps that all run, whatever becomes of one of them, and the first failure.
#[derive(Default)]
struct Steps(Option<Error>);

impl Steps {
    fn run(&mut self, step: Result<(), Error>) {
        if let Err(error) = step {
            self.0.get_or_insert(error);
        }
    }

    fn end(self) -> Result<(), Error> {
        self.0.map_or(Ok(()), Err)
    }
}

/// Refuses a listener that does not answer with the certificate the record retained.
fn check_listener(record: &OwnershipRecord, system: &dyn DesktopSystem) -> Result<(), Error> {
    let presented = system.listener_pin()?;
    if presented.is_none() || presented != record.certificate_sha256 {
        return Err(refused(
            "the listener does not answer with the certificate of this grant: close the grant",
        ));
    }
    Ok(())
}

fn first_record(grant: &DesktopGrant) -> OwnershipRecord {
    OwnershipRecord {
        version: RECORD_VERSION,
        grant_id: grant.grant_id.clone(),
        sandbox_id: grant.sandbox_id.clone(),
        username: DESKTOP_ACCOUNT.to_string(),
        password_sha256: password_digest(&grant.password),
        state: RecordState::Preparing,
        certificate_sha256: None,
        captured_from: None,
        revoked: Vec::new(),
    }
}

/// The record `grant` opens the desktop under, given the one that is held.
fn admit(grant: &DesktopGrant, held: Option<OwnershipRecord>) -> Result<OwnershipRecord, Error> {
    let Some(mut record) = held else {
        return Ok(first_record(grant));
    };
    if record.revoked(&grant.grant_id) {
        return Err(refused("the grant was revoked"));
    }
    if record.sandbox_id != grant.sandbox_id {
        return Err(refused("the grant is another sandbox's"));
    }
    if record.grant_id == grant.grant_id {
        if record.password_sha256 != password_digest(&grant.password) {
            return Err(refused("a retry carries the grant the client saved"));
        }
        return match record.state {
            RecordState::Preparing | RecordState::Ready => Ok(record),
            RecordState::Closing => Err(refused("the desktop is closing")),
            RecordState::Closed => Err(refused("the grant's desktop closed; it cannot open again")),
            RecordState::Unclaimed => Err(refused("the grant was revoked")),
        };
    }
    let captured_from = match record.state {
        RecordState::Preparing | RecordState::Ready | RecordState::Closing => {
            return Err(refused(
                "another grant holds the desktop: close that grant first",
            ));
        }
        RecordState::Closed => None,
        RecordState::Unclaimed => Some(record.grant_id.clone()),
    };
    if !record.revoke_owner() {
        return Err(refused(
            "the revocation history is full: this desktop opens for no new grant",
        ));
    }
    Ok(OwnershipRecord {
        username: record.username,
        captured_from,
        revoked: record.revoked,
        ..first_record(grant)
    })
}

fn open(
    grant: &DesktopGrant,
    held: Option<OwnershipRecord>,
    lock: &RecordLock,
    system: &dyn DesktopSystem,
) -> Result<CertificateDescriptor, Error> {
    if system.image_marker()? != Some(IMAGE_MARKER) {
        return Err(refused(
            "the image carries no desktop marker: it was not prepared for a desktop",
        ));
    }
    let record = admit(grant, held)?;
    if record.state == RecordState::Ready {
        check_listener(&record, system)?;
        return Ok(descriptor(&record, DesktopState::Ready));
    }
    // The record is published before the account or the listener changes.
    lock.write(&record, Durability::Synced)?;
    let opened = set_up(grant, &record, system).and_then(|pin| {
        let ready = OwnershipRecord {
            certificate_sha256: Some(pin),
            captured_from: None,
            state: RecordState::Ready,
            ..record.clone()
        };
        lock.write(&ready, Durability::Synced)?;
        Ok(ready)
    });
    match opened {
        Ok(ready) => Ok(descriptor(&ready, DesktopState::Ready)),
        // The record stays as it is, so that this grant can try again.
        Err(error) => {
            let cleaned = if record.captured_from.is_some() {
                revoke_access(&record, system)
            } else {
                tear_down(&record, system)
            };
            Err(match cleaned {
                Ok(()) => error,
                Err(cleanup) => CleanupSnafu {
                    reason: error.message(),
                    cleanup: cleanup.message(),
                }
                .build(),
            })
        }
    }
}

/// Sets the desktop up for the record's grant: the pin its listener answers with. Until the
/// account is the grant's and the listener has the desktop's settings, nobody can log on.
fn set_up(
    grant: &DesktopGrant,
    record: &OwnershipRecord,
    system: &dyn DesktopSystem,
) -> Result<CertificatePin, Error> {
    system.deny_sessions()?;
    system.stop_listener()?;
    system.clear_certificates()?;
    claim_account(grant, record, system)?;
    system.configure_listener()?;
    system.enable_account(&record.username)?;
    system.start_listener()?;
    let started = system.elapsed();
    loop {
        if let Some(pin) = system.listener_pin()? {
            return Ok(pin);
        }
        if system.elapsed().saturating_sub(started) >= LISTENER_WAIT {
            return Err(refused(format!(
                "the listener takes no connection {} s after its start",
                LISTENER_WAIT.as_secs()
            )));
        }
        system.pause(LISTENER_POLL);
    }
}

/// Makes the account the grant's, disabled: a new one, the one an earlier try made, or the one
/// this clone captured.
fn claim_account(
    grant: &DesktopGrant,
    record: &OwnershipRecord,
    system: &dyn DesktopSystem,
) -> Result<(), Error> {
    let username = &record.username;
    let mark = owner_mark(&record.grant_id);
    if owns_account(record, system)? {
        system.disable_account(username)?;
        system.mark_account(username, &mark)?;
        system.set_password(username, &grant.password)?;
    } else {
        system.create_account(username, &mark, &grant.password)?;
    }
    system.join_groups(username)
}

/// Whether the record's account is there; one that somebody else made is refused.
fn owns_account(record: &OwnershipRecord, system: &dyn DesktopSystem) -> Result<bool, Error> {
    let Some(mark) = system.account_mark(&record.username)? else {
        return Ok(false);
    };
    let owners = [Some(&record.grant_id), record.captured_from.as_ref()];
    if owners
        .into_iter()
        .flatten()
        .any(|owner| mark == owner_mark(owner))
    {
        return Ok(true);
    }
    Err(refused(format!(
        "the account {} was not made for this desktop",
        record.username
    )))
}

/// Takes all access away and keeps the account with its session: for a clone's captured desktop.
fn revoke_access(record: &OwnershipRecord, system: &dyn DesktopSystem) -> Result<(), Error> {
    let mut steps = Steps::default();
    steps.run(system.deny_sessions());
    match owns_account(record, system) {
        Ok(true) => {
            steps.run(system.disable_account(&record.username));
            // One mark is left, the record's: the next capture knows no older one.
            steps.run(system.mark_account(&record.username, &owner_mark(&record.grant_id)));
            steps.run(system.disconnect(&record.username));
        }
        Ok(false) => {}
        Err(error) => steps.run(Err(error)),
    }
    steps.run(system.stop_listener());
    steps.run(system.clear_certificates());
    steps.end()
}

/// Takes all access away and deletes the account with what runs in it.
fn tear_down(record: &OwnershipRecord, system: &dyn DesktopSystem) -> Result<(), Error> {
    let mut steps = Steps::default();
    steps.run(system.deny_sessions());
    let owned = owns_account(record, system);
    if matches!(owned, Ok(true)) {
        steps.run(system.disable_account(&record.username));
        steps.run(system.log_off(&record.username, LOGOFF_WAIT));
    }
    steps.run(system.stop_listener());
    steps.run(system.clear_certificates());
    let is_owned = match owned {
        Ok(is_owned) => is_owned,
        Err(error) => {
            steps.run(Err(error));
            false
        }
    };
    // An account whose session goes on is deleted by the next try, once the session ended.
    steps.end()?;
    if is_owned {
        system.delete_account(&record.username)?;
    }
    Ok(())
}

fn owned_by(record: Option<OwnershipRecord>, grant_id: &GrantId) -> Result<OwnershipRecord, Error> {
    match record {
        None => Err(refused("no desktop was opened")),
        Some(record) if &record.grant_id == grant_id => Ok(record),
        Some(record) if record.revoked(grant_id) => Err(refused("the grant was revoked")),
        Some(_) => Err(refused("another grant owns the desktop")),
    }
}

fn inspect(
    grant_id: &GrantId,
    record: Option<OwnershipRecord>,
    system: &dyn DesktopSystem,
) -> Result<CertificateDescriptor, Error> {
    let record = owned_by(record, grant_id)?;
    match record.state {
        RecordState::Ready => {
            check_listener(&record, system)?;
            Ok(descriptor(&record, DesktopState::Ready))
        }
        RecordState::Closed => Ok(descriptor(&record, DesktopState::Closed)),
        RecordState::Preparing => Err(refused("the desktop is being prepared")),
        RecordState::Closing => Err(refused("the desktop is closing")),
        RecordState::Unclaimed => Err(refused("the grant was revoked")),
    }
}

fn close(
    grant_id: &GrantId,
    record: Option<OwnershipRecord>,
    lock: &RecordLock,
    system: &dyn DesktopSystem,
) -> Result<CertificateDescriptor, Error> {
    let mut record = owned_by(record, grant_id)?;
    match record.state {
        RecordState::Closed => return Ok(descriptor(&record, DesktopState::Closed)),
        RecordState::Unclaimed => return Err(refused("the grant was revoked")),
        RecordState::Preparing | RecordState::Ready | RecordState::Closing => {}
    }
    record.state = RecordState::Closing;
    lock.write(&record, Durability::Synced)?;
    tear_down(&record, system)?;
    record.certificate_sha256 = None;
    record.captured_from = None;
    record.state = RecordState::Closed;
    lock.write(&record, Durability::Synced)?;
    Ok(descriptor(&record, DesktopState::Closed))
}

/// Revokes what a clone captured. The agent takes no work before this succeeded, and starts it
/// again where it failed, so every step can be repeated. Nothing is synced: a clone that dies
/// here starts again from its checkpoint.
fn fork(
    sandbox_id: &str,
    record: Option<OwnershipRecord>,
    lock: &RecordLock,
    system: &dyn DesktopSystem,
) -> Result<CertificateDescriptor, Error> {
    let Some(mut record) = record else {
        return Err(refused(
            "no desktop was opened: there is no access to revoke",
        ));
    };
    // A grant names its sandbox, so none that the captured one had revoked can come here: its
    // own is the one to remember.
    record.sandbox_id = sandbox_id.to_string();
    record.revoked = vec![record.grant_id.clone()];
    let state = match record.state {
        RecordState::Closed => DesktopState::Closed,
        RecordState::Unclaimed => DesktopState::Unclaimed,
        RecordState::Preparing | RecordState::Ready | RecordState::Closing => {
            revoke_access(&record, system)?;
            record.captured_from = None;
            record.certificate_sha256 = None;
            record.state = RecordState::Unclaimed;
            DesktopState::Unclaimed
        }
    };
    lock.write(&record, Durability::Unsynced)?;
    Ok(descriptor(&record, state))
}

#[cfg(test)]
#[path = "setup.test.rs"]
pub(crate) mod tests;
