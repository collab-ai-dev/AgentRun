#![allow(clippy::unwrap_used, clippy::expect_used)]

use prost_reflect::{DescriptorPool, Kind};

use crate::net::v1::{Route, SdkRoute};

/// The messages whose secret fields print as hidden, each held to it below.
const HIDDEN: [&str; 1] = ["agentrun.net.v1.SdkRoute"];

#[test]
fn a_route_prints_no_credential() {
    let route = Route {
        sdk: Some(SdkRoute {
            port: 49_983,
            credential: Some("a-known-credential".to_owned()),
            epoch: 3,
        }),
        ..Route::default()
    };
    let text = format!("{route:?} {route:#?}");
    assert!(!text.contains("a-known-credential"), "{text}");
    assert!(text.contains("[hidden]"), "{text}");
    assert!(format!("{:?}", SdkRoute::default()).contains("credential: None"));
}

#[test]
fn every_message_with_a_secret_field_writes_its_own_debug() {
    let pool =
        DescriptorPool::decode(include_bytes!("../generated/file_descriptor_set.bin").as_slice())
            .unwrap();
    let mut found: Vec<String> = pool
        .all_messages()
        .filter(|message| {
            message.fields().any(|field| {
                matches!(field.kind(), Kind::String | Kind::Bytes)
                    && ["credential", "token", "secret", "password"]
                        .iter()
                        .any(|word| field.name().contains(word))
            })
        })
        .map(|message| message.full_name().to_owned())
        .collect();
    found.sort();
    assert_eq!(found, HIDDEN);
}
