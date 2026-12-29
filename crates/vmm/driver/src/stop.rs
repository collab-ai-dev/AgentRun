//! The resume after a stop of the vCPUs that a cut of several disks holds.

/// How often the resume after a stop is tried.
pub const RESUME_TRIES: u32 = 3;

/// Runs the vCPUs again after a stop, with `resume`: tried up to [`RESUME_TRIES`] times, since a
/// guest that stays stopped is worse than any cut that failed. Answers the try that worked, or
/// the last error.
pub fn resume_after_stop<E>(mut resume: impl FnMut() -> Result<(), E>) -> Result<u32, E> {
    let mut tries = 1;
    loop {
        match resume() {
            Ok(()) => return Ok(tries),
            Err(error) if tries >= RESUME_TRIES => return Err(error),
            Err(_) => tries += 1,
        }
    }
}

#[cfg(test)]
#[path = "stop.test.rs"]
mod tests;
