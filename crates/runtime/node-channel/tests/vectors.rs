//! The node channels' generated messages against the `node-channels/` vectors.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_node_channel::ContractVersion;
use agentrun_node_channel::net::v1::{FromNet, ToNet};
use agentrun_node_channel::remote::v1::{Answer, Request, Version};
use prost::Message;
use serde_json::Value;

fn valid(pool: &prost_reflect::DescriptorPool, item: &Value) {
    match support::parts(item).1 {
        "agentrun.remote.v1.Request" => support::decode_valid::<Request>(pool, item),
        "agentrun.remote.v1.Answer" => support::decode_valid::<Answer>(pool, item),
        "agentrun.remote.v1.Version" => support::decode_valid::<Version>(pool, item),
        "agentrun.net.v1.ToNet" => support::decode_valid::<ToNet>(pool, item),
        "agentrun.net.v1.FromNet" => support::decode_valid::<FromNet>(pool, item),
        other => panic!("no generated type is checked for {other}"),
    }
}

fn invalid(item: &Value) {
    match support::parts(item).1 {
        "agentrun.remote.v1.Request" => support::refuse::<Request>(item),
        "agentrun.remote.v1.Answer" => support::refuse::<Answer>(item),
        "agentrun.remote.v1.Version" => support::refuse::<Version>(item),
        "agentrun.net.v1.ToNet" => support::refuse::<ToNet>(item),
        "agentrun.net.v1.FromNet" => support::refuse::<FromNet>(item),
        other => panic!("no generated type is checked for {other}"),
    }
}

#[test]
fn every_valid_vector_decodes_to_its_value_and_encodes_to_its_bytes() {
    let pool = support::pool();
    for item in support::read("node-channels/messages.valid.json") {
        valid(&pool, &item);
    }
}

#[test]
fn every_invalid_vector_is_refused() {
    for item in support::read("node-channels/messages.invalid.json") {
        invalid(&item);
    }
}

#[test]
fn each_valid_message_carries_a_version_this_end_admits() {
    for item in support::read("node-channels/messages.valid.json") {
        let (name, message, bytes) = support::parts(&item);
        let version = match message {
            "agentrun.remote.v1.Request" => Request::decode(bytes.as_slice())
                .unwrap()
                .version
                .map(ContractVersion::from)
                .map(|v| (ContractVersion::REMOTE, v)),
            "agentrun.net.v1.ToNet" => ToNet::decode(bytes.as_slice())
                .unwrap()
                .version
                .map(ContractVersion::from)
                .map(|v| (ContractVersion::NET, v)),
            other => panic!("{name}: no version check for {other}"),
        };
        let (ours, theirs) = version.unwrap();
        assert_eq!(ours.admit(Some(theirs)).unwrap(), theirs, "{name}");
    }
}
