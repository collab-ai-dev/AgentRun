//! A desktop's setup, inspection, close and fork: one request against the ownership record,
//! under its lock.
//!
//! | Request | What it does |
//! |---|---|
//! | Open | Only the exact grant retries a desktop being prepared; a ready one answers as it is once its retained certificate checks; a closed grant, a revoked grant and a closing desktop are refused; a new grant puts the old one in the revocation history (a full history fails) and reuses the account with a new password and certificate. The record is published before the account or listener changes; a setup that fails denies access and cleans the owned account before it answers |
//! | Inspect | The grant's desktop as it is; a changed certificate is refused |
//! | Close | Denies new sessions, disables the account, logs its session off with a bounded wait, stops the redirector before the terminal service, deletes the account and the certificate; idempotent |
//! | Fork | A clone's captured grant is revoked: the account is disabled, the copied transport disconnected, the copied certificate and key deleted; the account and its SID stay |

use std::num::NonZeroU16;

use agentrun_desktop_protocol::{
    CertificateDescriptor, DesktopGrant, DesktopRequest, DesktopState, GrantId, RDP_PORT,
};

use crate::error::{Error, refused};
use crate::record::{
    DESKTOP_ACCOUNT, OwnershipRecord, RECORD_VERSION, RecordState, password_digest,
};
use crate::store::RecordLock;
use crate::system::{DesktopSystem, IMAGE_MARKER, LOGOFF_WAIT};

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

/// Refuses a certificate that is not the one the record retained.
fn check_certificate(record: &OwnershipRecord, system: &dyn DesktopSystem) -> Result<(), Error> {
    let held = match &record.certificate_thumbprint {
        Some(thumbprint) => system.certificate_pin(thumbprint)?,
        None => None,
    };
    if held.is_none() || held != record.certificate_sha256 {
        return Err(refused("the listener certificate changed"));
    }
    Ok(())
}

fn open(
    grant: &DesktopGrant,
    record: Option<OwnershipRecord>,
    lock: &RecordLock,
    system: &dyn DesktopSystem,
) -> Result<CertificateDescriptor, Error> {
    if system.image_marker()? != Some(IMAGE_MARKER) {
        return Err(refused(
            "the image carries no desktop marker: it was not prepared for a desktop",
        ));
    }
    let digest = password_digest(&grant.password);
    let mut next = match record {
        None => OwnershipRecord {
            version: RECORD_VERSION,
            grant_id: grant.grant_id.clone(),
            sandbox_id: grant.sandbox_id.clone(),
            username: DESKTOP_ACCOUNT.to_string(),
            password_sha256: digest.clone(),
            state: RecordState::Preparing,
            certificate_sha256: None,
            certificate_thumbprint: None,
            revoked: Vec::new(),
        },
        Some(record) if record.revoked(&grant.grant_id) => {
            return Err(refused("the grant was revoked"));
        }
        Some(record) if record.grant_id == grant.grant_id => {
            if record.password_sha256 != digest {
                return Err(refused("a retry carries the grant the client saved"));
            }
            match record.state {
                RecordState::Ready => {
                    check_certificate(&record, system)?;
                    return Ok(descriptor(&record, DesktopState::Ready));
                }
                RecordState::Preparing => record,
                RecordState::Closing => return Err(refused("the desktop is closing")),
                RecordState::Closed => {
                    return Err(refused("the grant's desktop closed; it cannot open again"));
                }
                RecordState::Unclaimed => return Err(refused("the grant was revoked")),
            }
        }
        Some(mut record) => {
            match record.state {
                RecordState::Preparing => {
                    return Err(refused(
                        "another grant's desktop is being prepared; only that grant can retry",
                    ));
                }
                RecordState::Closing => return Err(refused("the desktop is closing")),
                RecordState::Ready | RecordState::Closed | RecordState::Unclaimed => {}
            }
            if !record.revoke_owner() {
                return Err(refused(
                    "the revocation history is full: the grant cannot rotate",
                ));
            }
            record.grant_id = grant.grant_id.clone();
            record.sandbox_id = grant.sandbox_id.clone();
            record.password_sha256 = digest.clone();
            record.state = RecordState::Preparing;
            record
        }
    };
    // The record is published before the account or the listener changes.
    lock.write(&next)?;
    match set_up(grant, &next, system) {
        Ok(certificate) => {
            next.certificate_sha256 = Some(certificate.pin);
            next.certificate_thumbprint = Some(certificate.thumbprint);
            next.state = RecordState::Ready;
            lock.write(&next)?;
            Ok(descriptor(&next, DesktopState::Ready))
        }
        Err(error) => {
            // A failed setup denies access and cleans the owned account before it answers;
            // only the exact grant can retry.
            let _ = system.deny_sessions();
            let _ = system.delete_account(&next.username);
            Err(error)
        }
    }
}

fn set_up(
    grant: &DesktopGrant,
    record: &OwnershipRecord,
    system: &dyn DesktopSystem,
) -> Result<crate::system::ListenerCertificate, Error> {
    system.ensure_account(&record.username, &grant.password)?;
    let certificate = system.create_certificate(record.certificate_thumbprint.as_deref())?;
    system.open_listener()?;
    Ok(certificate)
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
            check_certificate(&record, system)?;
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
    lock.write(&record)?;
    system.deny_sessions()?;
    system.disable_account(&record.username)?;
    system.log_off(&record.username, LOGOFF_WAIT)?;
    system.stop_listener()?;
    system.delete_account(&record.username)?;
    if let Some(thumbprint) = &record.certificate_thumbprint {
        system.delete_certificate(thumbprint)?;
    }
    record.certificate_sha256 = None;
    record.certificate_thumbprint = None;
    record.state = RecordState::Closed;
    lock.write(&record)?;
    Ok(descriptor(&record, DesktopState::Closed))
}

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
    record.sandbox_id = sandbox_id.to_string();
    match record.state {
        RecordState::Closed => {
            lock.write(&record)?;
            return Ok(descriptor(&record, DesktopState::Closed));
        }
        RecordState::Unclaimed => {
            lock.write(&record)?;
            return Ok(descriptor(&record, DesktopState::Unclaimed));
        }
        RecordState::Preparing | RecordState::Ready | RecordState::Closing => {}
    }
    // Access goes first: the account stays, with its SID and its interactive processes.
    system.disable_account(&record.username)?;
    system.disconnect(&record.username)?;
    if let Some(thumbprint) = &record.certificate_thumbprint {
        system.delete_certificate(thumbprint)?;
    }
    let recorded = record.revoke_owner();
    record.certificate_sha256 = None;
    record.certificate_thumbprint = None;
    record.state = RecordState::Unclaimed;
    lock.write(&record)?;
    if !recorded {
        return Err(refused(
            "the access was revoked, but the revocation history is full",
        ));
    }
    Ok(descriptor(&record, DesktopState::Unclaimed))
}

#[cfg(test)]
#[path = "setup.test.rs"]
pub(crate) mod tests;
