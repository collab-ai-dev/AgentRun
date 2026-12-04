//! The fact plane's generated messages against the `fact-plane/` vectors.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_fact_wire::node::v1::{FactAck, FactRequest, NodeFact};
use serde_json::Value;

fn valid(pool: &prost_reflect::DescriptorPool, item: &Value) {
    match support::parts(item).1 {
        "agentrun.node.v1.FactRequest" => support::decode_valid::<FactRequest>(pool, item),
        "agentrun.node.v1.NodeFact" => support::decode_valid::<NodeFact>(pool, item),
        "agentrun.node.v1.FactAck" => support::decode_valid::<FactAck>(pool, item),
        other => panic!("no generated type is checked for {other}"),
    }
}

fn invalid(item: &Value) {
    match support::parts(item).1 {
        "agentrun.node.v1.FactRequest" => support::refuse::<FactRequest>(item),
        "agentrun.node.v1.NodeFact" => support::refuse::<NodeFact>(item),
        "agentrun.node.v1.FactAck" => support::refuse::<FactAck>(item),
        other => panic!("no generated type is checked for {other}"),
    }
}

#[test]
fn every_valid_vector_decodes_to_its_value_and_encodes_to_its_bytes() {
    let pool = support::pool();
    for item in support::read("fact-plane/messages.valid.json") {
        valid(&pool, &item);
    }
}

#[test]
fn every_invalid_vector_is_refused() {
    for item in support::read("fact-plane/messages.invalid.json") {
        invalid(&item);
    }
}
