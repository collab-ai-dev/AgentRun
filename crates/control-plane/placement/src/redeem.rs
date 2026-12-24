//! What redeems an offer: a create for one of room, a take for one that names a sandbox of idle
//! stock.

use agentrun_identity::OperationId;
use agentrun_placement_wire::convert::Offer;
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::UnixMs;

/// What redeems the offers of one dispatch.
#[derive(Clone, Debug, PartialEq)]
pub struct Redeem {
    /// The operation.
    pub operation: OperationId,
    /// The create, which each offer of room completes.
    pub create: wire::CreateWithOfferRequest,
    /// The encoded take of a create idle stock may serve.
    pub take: Option<Vec<u8>>,
}

/// The request that redeems one offer.
#[derive(Clone, Debug, PartialEq)]
pub enum Redemption {
    /// A create in the room the offer holds.
    Create(Box<wire::CreateWithOfferRequest>),
    /// The take of the sandbox the offer names.
    Take(Box<wire::TakeWarmRequest>),
}

impl Redeem {
    /// The operation's deadline.
    pub fn not_after(&self) -> UnixMs {
        UnixMs(self.create.not_after_unix_ms)
    }

    /// What redeems `offer` when `left_ms` are left; none for an offer of stock where the
    /// operation takes none.
    pub fn of(&self, offer: &Offer, left_ms: u64) -> Option<Redemption> {
        let Some(sandbox) = offer.warm_sandbox else {
            let mut create = self.create.clone();
            create.offer = Some(offer.wire.clone());
            create.budget_ms = left_ms;
            return Some(Redemption::Create(Box::new(create)));
        };
        let take = self.take.clone()?;
        Some(Redemption::Take(Box::new(wire::TakeWarmRequest {
            version: None,
            operation_id: self.operation.to_string(),
            node_id: offer.node.node_id.to_string(),
            instance_uid: offer.node.incarnation.to_string(),
            take,
            sandbox_id: sandbox.to_string(),
            budget_ms: left_ms,
        })))
    }
}
