//! The guest agent's protocol state, with no I/O and no runtime. Everything here lives in guest
//! memory, so a memory snapshot carries it to every guest restored from it:
//!
//! - [`AgentBounds`]: every bound a client can make an agent hold;
//! - [`ByteBudget`]: one budget shared by many holders;
//! - [`OutputRing`]: a stream's last bytes, addressed by offset, under one budget;
//! - [`InputLedger`]: input taken once, by offset;
//! - [`IdempotencyTable`]: keys claimed, outcomes remembered ([`RememberedAnswer`]) or left
//!   indeterminate for the life of the sandbox;
//! - [`ProcessTable`]: executions and sessions, which belong to the sandbox, and their names;
//! - [`UploadLedger`]: uploads, which belong to the sandbox under their key;
//! - [`UploadCredit`], [`DownloadCredit`], [`InputCredit`]: the credit of transfers and of a
//!   process's input;
//! - [`SeedLedger`]: what a restore seed asks of the guest, once for each seed.

#![forbid(unsafe_code)]

mod bounds;
mod budget;
mod credit;
mod error;
mod idempotency;
mod input;
mod processes;
mod ring;
mod seed;
mod uploads;

pub use bounds::AgentBounds;
pub use budget::ByteBudget;
pub use credit::{CreditError, DownloadCredit, InputCredit, InputLimits, UploadCredit};
pub use error::Error;
pub use idempotency::{
    Claim, ClaimTicket, IdempotencyLimits, IdempotencyTable, Outcome, RememberedAnswer,
    RequestDigest, Resolution,
};
pub use input::{InputLedger, InputOffer, InputTake};
pub use processes::{ProcessKind, ProcessRef, ProcessTable, Refusal};
pub use ring::{OutputRing, RingLimits};
pub use seed::{SeedLedger, SeedPlan};
pub use uploads::{UploadLedger, UploadLookup};
