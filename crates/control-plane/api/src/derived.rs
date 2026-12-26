//! The derived state a replica holds: Redis where `[redis]` is configured, its own view alone
//! otherwise. Either way it is a weak dependency: a failed read falls through to the tag node.

use agentrun_cp_derived::DerivedState;

pub use agentrun_cp_derived::AnyBackend;

/// This replica's derived state.
pub type Derived = DerivedState<AnyBackend>;
