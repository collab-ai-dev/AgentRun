//! The checks the core makes of the operations it runs itself, past what the operation schema
//! holds: no NUL in what becomes a process's arguments, environment or paths, an atomic upload
//! that replaces the whole file, and a supervision this agent does not run yet. Every request
//! reached the core through the schema's check, so its lengths, bounds and counts hold.

use std::collections::BTreeMap;

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    AgentRequest, CreateSessionRequest, ExecRequest, OpenTransferRequest, RunAs, TransferCommit,
    TransferDirection,
};

use crate::error::{invalid, unsupported};

/// Checks a request the core runs itself; every other request is the platform's to check.
pub(crate) fn check(request: &AgentRequest) -> Result<(), AgentError> {
    match request {
        AgentRequest::Execute(exec) => check_exec(exec),
        AgentRequest::CreateSession(session) => check_session(session),
        AgentRequest::OpenTransfer(open) => check_transfer(open),
        AgentRequest::StatFile(stat) => check_path(&stat.path),
        _ => Ok(()),
    }
}

fn check_exec(request: &ExecRequest) -> Result<(), AgentError> {
    check_process(&request.argv, request.cwd.as_deref(), &request.env)?;
    check_user(&request.run_as)?;
    if request.supervision.is_some() {
        if request.name.is_none() {
            return Err(invalid("a supervision needs a name"));
        }
        return Err(unsupported("this agent supervises no execution"));
    }
    Ok(())
}

fn check_session(request: &CreateSessionRequest) -> Result<(), AgentError> {
    check_process(&request.argv, request.cwd.as_deref(), &request.env)?;
    check_user(&request.run_as)
}

fn check_process(
    argv: &[String],
    cwd: Option<&str>,
    env: &Option<BTreeMap<String, String>>,
) -> Result<(), AgentError> {
    if argv.iter().any(|arg| arg.contains('\0')) {
        return Err(invalid("an argument holds a NUL"));
    }
    if cwd.is_some_and(|cwd| cwd.contains('\0')) {
        return Err(invalid("a working directory holds a NUL"));
    }
    for (name, value) in env.iter().flatten() {
        if name.is_empty() || name.contains('=') || name.contains('\0') || value.contains('\0') {
            return Err(invalid(format!(
                "the environment entry `{name}` is invalid"
            )));
        }
    }
    Ok(())
}

fn check_user(run_as: &Option<RunAs>) -> Result<(), AgentError> {
    if let Some(RunAs::User(user)) = run_as
        && user.name.contains('\0')
    {
        return Err(invalid("a user name holds a NUL"));
    }
    Ok(())
}

fn check_path(path: &str) -> Result<(), AgentError> {
    if path.contains('\0') {
        return Err(invalid("a path holds a NUL"));
    }
    Ok(())
}

fn check_transfer(request: &OpenTransferRequest) -> Result<(), AgentError> {
    check_path(&request.path)?;
    if let TransferDirection::Upload(upload) = &request.direction
        && upload.commit == TransferCommit::Atomic
        && upload.truncate == Some(false)
    {
        return Err(invalid("an atomic upload replaces the whole file"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "operations.test.rs"]
mod tests;
