#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_fact_wire::node::v1 as facts;
use agentrun_identity::{OfferId, OperationId, Uuid};
use agentrun_launch::RefusalCode;
use agentrun_placement_wire::placement::v1 as wire;

use super::{claim_of, class_of};

fn vector(memory: u64) -> facts::ResourceVector {
    facts::ResourceVector {
        entries: vec![
            facts::ResourceEntry {
                name: "memory".to_owned(),
                quantity: memory,
            },
            facts::ResourceEntry {
                name: "sandbox".to_owned(),
                quantity: 1,
            },
        ],
    }
}

#[test]
fn a_class_is_the_digest_of_the_resource_request() {
    assert_eq!(
        class_of(Some(&vector(1 << 30))),
        class_of(Some(&vector(1 << 30)))
    );
    assert_ne!(
        class_of(Some(&vector(1 << 30))),
        class_of(Some(&vector(2 << 30)))
    );
}

#[test]
fn a_claim_names_the_live_offer_and_its_digest() {
    let offer = wire::ReadyOffer {
        offer_id: OfferId::new_v7().to_string(),
        offer_fence: 7,
        operation_id: OperationId::from_uuid(Uuid::now_v7()).to_string(),
        resource_digest: class_of(Some(&vector(1 << 30))).to_vec(),
        generation: 3,
        ..wire::ReadyOffer::default()
    };
    let claim = claim_of(Some(&offer), Some(&vector(1 << 30))).unwrap();
    assert_eq!(claim.fence, 7);
    assert_eq!(claim.generation, 3);
    assert_eq!(
        claim_of(Some(&offer), Some(&vector(2 << 30)))
            .unwrap_err()
            .code(),
        RefusalCode::InvalidRequest
    );
    assert_eq!(
        claim_of(None, None).unwrap_err().code(),
        RefusalCode::OfferInvalidOrExpired
    );
}
