//! The spawn of a Firecracker VMM: its plan ([`plan`]), run by the spawn every backend shares
//! (the driver crate's spawn block and executor).

pub mod plan;

pub use agentrun_vmm_driver::jail::spawn::{Given, SpawnBlock, SpawnPlan, Spawned, execute};
pub use plan::SpawnInputs;
