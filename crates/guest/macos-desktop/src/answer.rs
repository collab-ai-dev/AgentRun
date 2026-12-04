//! The answer, encoded within its 8 MiB bound. A tree read whose elements do not fit keeps the
//! first of them in depth-first order and says there was more; any other answer that does not
//! fit is refused.

use agentrun_desktop_protocol::{AccessibilityAnswer, HelperAnswer};
use snafu::ResultExt;

use crate::error::{AnswerSnafu, Error};

/// Encodes `answer` for standard output.
pub fn encode(answer: AccessibilityAnswer) -> Result<Vec<u8>, Error> {
    let mut answer = answer;
    loop {
        let wrapped = HelperAnswer::Accessibility(answer);
        let refusal = match wrapped.encode() {
            Ok(bytes) => return Ok(bytes),
            Err(error) => error,
        };
        let (limit, actual) = match &refusal {
            agentrun_desktop_protocol::Error::TooLarge { limit, actual, .. } => (*limit, *actual),
            _ => return Err(refusal).context(AnswerSnafu),
        };
        answer = match wrapped {
            HelperAnswer::Accessibility(answer) => answer,
            HelperAnswer::Descriptor(_) => return Err(refusal).context(AnswerSnafu),
        };
        match &mut answer {
            AccessibilityAnswer::Tree {
                elements,
                truncated,
                ..
            } if !elements.is_empty() => {
                // Keep the share of the elements that fits, with a sixteenth to spare; at least
                // one goes each round.
                let share =
                    (elements.len() as u128 * limit as u128 / actual.max(1) as u128) as usize;
                let keep = (share - share / 16).min(elements.len() - 1);
                elements.truncate(keep);
                *truncated = true;
            }
            _ => return Err(refusal).context(AnswerSnafu),
        }
    }
}

#[cfg(test)]
#[path = "answer.test.rs"]
mod tests;
