//! A placed sandbox on its way to its caller.

use std::ops::Deref;
use std::sync::Arc;

use crate::engine::{Born, Placed, Unplaceable};
use crate::metrics::PLACEMENT_METRICS;
use crate::worker::Strays;

/// What the placement step answers a caller.
pub type Delivery = std::result::Result<Delivered, Unplaceable>;

/// A placed sandbox nobody has accepted yet. The sandbox runs, and only its caller's complete
/// answer names it: dropped before it is accepted (its caller left, or its record is of no use),
/// it is a stray, and is killed at its node.
///
/// Its drop calls [`Strays::stray`], so it is not dropped under a lock.
pub struct Delivered {
    placed: Placed,
    /// Who hears of it if it is dropped; none once it was accepted.
    strays: Option<Arc<dyn Strays>>,
}

impl Delivered {
    /// `placed`, which `strays` hears of unless it is accepted. Stock built for later takes needs
    /// no caller: its node reports it, and whoever takes it first has it.
    pub fn new(placed: Placed, strays: Option<Arc<dyn Strays>>) -> Self {
        let strays = strays.filter(|_| placed.born != Born::Build);
        Delivered { placed, strays }
    }

    /// The caller has its answer, or the sandbox is not this create's to end.
    pub fn accept(mut self) {
        self.strays = None;
    }
}

impl Deref for Delivered {
    type Target = Placed;

    fn deref(&self) -> &Placed {
        &self.placed
    }
}

impl std::fmt::Debug for Delivered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Delivered")
            .field("placed", &self.placed)
            .field("accepted", &self.strays.is_none())
            .finish()
    }
}

impl Drop for Delivered {
    fn drop(&mut self) {
        let Some(strays) = self.strays.take() else {
            return;
        };
        let Placed {
            node,
            operation,
            sandbox,
            ..
        } = &self.placed;
        PLACEMENT_METRICS.undelivered_total.inc();
        tracing::info!(%node, %operation, %sandbox, "a placed sandbox reached no caller");
        strays.stray(node, *operation, *sandbox);
    }
}

#[cfg(test)]
#[path = "delivered.test.rs"]
mod tests;
