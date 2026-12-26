//! The placement protocol's generated messages against the `placement/` vectors.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_placement_wire::PLACEMENT;
use agentrun_placement_wire::placement::v1::{
    CancelCreateReply, CancelCreateRequest, CreateReply, CreateWithOfferRequest, NodeFrame,
    QueryOperationReply, QueryOperationRequest, SchedulerFrame, TakeWarmRequest, TryCreateRequest,
};
use serde_json::Value;

fn valid(pool: &prost_reflect::DescriptorPool, item: &Value) {
    match support::parts(item).1 {
        "agentrun.placement.v1.SchedulerFrame" => {
            support::decode_valid::<SchedulerFrame>(pool, item);
        }
        "agentrun.placement.v1.CreateReply" => support::decode_valid::<CreateReply>(pool, item),
        "agentrun.placement.v1.NodeFrame" => support::decode_valid::<NodeFrame>(pool, item),
        "agentrun.placement.v1.TryCreateRequest" => {
            support::decode_valid::<TryCreateRequest>(pool, item)
        }
        "agentrun.placement.v1.CreateWithOfferRequest" => {
            support::decode_valid::<CreateWithOfferRequest>(pool, item)
        }
        "agentrun.placement.v1.TakeWarmRequest" => {
            support::decode_valid::<TakeWarmRequest>(pool, item)
        }
        "agentrun.placement.v1.QueryOperationRequest" => {
            support::decode_valid::<QueryOperationRequest>(pool, item)
        }
        "agentrun.placement.v1.QueryOperationReply" => {
            support::decode_valid::<QueryOperationReply>(pool, item)
        }
        "agentrun.placement.v1.CancelCreateRequest" => {
            support::decode_valid::<CancelCreateRequest>(pool, item)
        }
        "agentrun.placement.v1.CancelCreateReply" => {
            support::decode_valid::<CancelCreateReply>(pool, item)
        }
        other => panic!("no generated type is checked for {other}"),
    }
}

fn invalid(item: &Value) {
    match support::parts(item).1 {
        "agentrun.placement.v1.SchedulerFrame" => support::refuse::<SchedulerFrame>(item),
        "agentrun.placement.v1.CreateReply" => support::refuse::<CreateReply>(item),
        other => panic!("no generated type is checked for {other}"),
    }
}

#[test]
fn every_valid_vector_decodes_to_its_value_and_encodes_to_its_bytes() {
    let pool = support::pool();
    for item in support::read("placement/messages.valid.json") {
        valid(&pool, &item);
    }
}

#[test]
fn every_invalid_vector_is_refused() {
    for item in support::read("placement/messages.invalid.json") {
        invalid(&item);
    }
}

#[test]
fn the_hello_carries_a_version_this_end_admits() {
    use agentrun_placement_wire::placement::v1::scheduler_frame::Payload;
    use prost::Message;

    let item = &support::read("placement/messages.valid.json")[0];
    let frame = SchedulerFrame::decode(support::parts(item).2.as_slice()).unwrap();
    let Some(Payload::Hello(hello)) = frame.payload else {
        panic!("the first placement vector is a hello");
    };
    assert_eq!(PLACEMENT.admit(hello.version.as_ref()).unwrap().major, 1);
}
