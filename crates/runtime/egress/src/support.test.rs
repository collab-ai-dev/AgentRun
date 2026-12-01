//! Builders the unit tests share.

use std::sync::Arc;

use agentrun_network_policy::{CanonicalPolicy, Composition};

use crate::judge::{Denials, Judge, Policy};

/// The policy of one document's JSON, inspecting.
pub(crate) fn policy(json: &str) -> Policy {
    let document = CanonicalPolicy::from_json(json.as_bytes()).unwrap();
    Policy {
        digest: document.digest().to_string(),
        composition: Composition::new(vec![Arc::new(document)], None, None, None).unwrap(),
        inspection: true,
        dns_servers: Vec::new(),
    }
}

/// A judge of `policy` with `denials` (CIDRs, one a line).
pub(crate) fn judge(policy: Policy, denials: &str) -> Judge {
    Judge {
        denials: Arc::new(Denials::of_lists("", denials).unwrap()),
        policy: Arc::new(policy),
    }
}

/// A name in DNS wire form.
pub(crate) fn wire_name(name: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for label in name.split('.').filter(|label| !label.is_empty()) {
        bytes.push(label.len() as u8);
        bytes.extend_from_slice(label.as_bytes());
    }
    bytes.push(0);
    bytes
}

/// One answer record: owner, type, TTL, data.
pub(crate) type Answer<'a> = (&'a str, u16, u32, Vec<u8>);

/// The response to `query` with `rcode` and `answers`; an owner equal to the question's name
/// is written as a pointer to it.
pub(crate) fn response(query: &[u8], rcode: u8, answers: &[Answer<'_>]) -> Vec<u8> {
    let parsed = crate::dns::parse_query(query).unwrap();
    let question_end = 12 + wire_name(&parsed.question.name).len() + 4;
    let mut message = query[..question_end].to_vec();
    message[2] = 0x81;
    message[3] = 0x80 | rcode;
    message[6..8].copy_from_slice(&(answers.len() as u16).to_be_bytes());
    message[8..12].fill(0);
    for (owner, rtype, ttl, data) in answers {
        if *owner == parsed.question.name {
            message.extend_from_slice(&[0xc0, 12]);
        } else {
            message.extend_from_slice(&wire_name(owner));
        }
        message.extend_from_slice(&rtype.to_be_bytes());
        message.extend_from_slice(&1u16.to_be_bytes());
        message.extend_from_slice(&ttl.to_be_bytes());
        message.extend_from_slice(&(data.len() as u16).to_be_bytes());
        message.extend_from_slice(data);
    }
    message
}

/// An HTTPS record's data with an `ech` parameter.
pub(crate) fn https_with_ech() -> Vec<u8> {
    let mut data = vec![0, 1, 0];
    // alpn (1) then ech (5).
    data.extend_from_slice(&[0, 1, 0, 3, 2, b'h', b'2']);
    data.extend_from_slice(&[0, 5, 0, 2, 0xaa, 0xbb]);
    data
}
