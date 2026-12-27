//! Builders the unit tests share.

use std::sync::Arc;

use agentrun_network_policy::{CanonicalPolicy, Composition, DenySet};

use crate::judge::{Judge, Policy};

/// The policy of one document's JSON, inspecting.
pub(crate) fn policy(json: &str) -> Policy {
    let document = CanonicalPolicy::from_json(json.as_bytes()).unwrap();
    Policy {
        digest: document.digest().to_string(),
        composition: Composition::new(vec![Arc::new(document)], None, None, None).unwrap(),
        inspection: true,
        dns_servers: Arc::default(),
    }
}

/// A judge of `policy` with `denials` (CIDRs, one a line).
pub(crate) fn judge(policy: Policy, denials: &str) -> Judge {
    Judge {
        denials: Arc::new(DenySet::of_lists("", denials, &[]).unwrap()),
        policy: Arc::new(policy),
    }
}

/// What gives no socket a mark: a test's sockets have none.
pub(crate) fn no_marks() -> Arc<crate::live::SocketTagger> {
    Arc::new(|_, _| Ok(()))
}

/// The registry of an admission of `mark`, judged by `judge`.
pub(crate) fn live_sockets(
    mark: u32,
    judge: Judge,
    tagger: Arc<crate::live::SocketTagger>,
) -> Arc<crate::live::LiveSockets> {
    crate::live::LiveSockets::new(binding(mark, judge), tagger)
}

/// The admission of `mark`, whose number is its mark.
pub(crate) fn binding(mark: u32, judge: Judge) -> crate::admission::Binding {
    let mut identity = crate::admission::tests::admit(mark).identity.unwrap();
    identity.admission = u64::from(mark);
    crate::admission::Binding::new(identity, judge)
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

/// One entry of a toolkit source: a path, its kind, its mode and its data (a link's target).
pub(crate) type SourceEntry<'a> = (&'a str, tar::EntryType, u32, &'a [u8]);

/// A toolkit image built as a node builds one, from a tar source of `entries`, owned by
/// 1000:1000: its bytes.
pub(crate) fn toolkit_image(entries: &[SourceEntry<'_>]) -> Vec<u8> {
    use agentrun_image_builder::{ToolkitBounds, ToolkitImage, ToolkitOwner};

    let mut builder = tar::Builder::new(Vec::new());
    for (path, kind, mode, data) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(*kind);
        header.set_mode(*mode);
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(1_700_000_000);
        if matches!(kind, tar::EntryType::Symlink | tar::EntryType::Link) {
            header.set_size(0);
            builder
                .append_link(&mut header, path, std::str::from_utf8(data).unwrap())
                .unwrap();
        } else {
            header.set_size(data.len() as u64);
            builder.append_data(&mut header, path, *data).unwrap();
        }
    }
    let source = builder.into_inner().unwrap();
    let work = tempfile::tempdir().unwrap();
    let out = work.path().join("image.erofs");
    let build = ToolkitImage {
        operation: [7; 16],
        owner: ToolkitOwner {
            uid: 1000,
            gid: 1000,
        },
        bounds: ToolkitBounds::default(),
    };
    build.build(&mut &source[..], work.path(), &out).unwrap();
    std::fs::read(&out).unwrap()
}

/// The source of the toolkit the export tests serve: a tree with a directory of many files, a
/// file larger than a block, a link and a private file.
pub(crate) fn sample_toolkit() -> Vec<u8> {
    use tar::EntryType::{Directory, Regular, Symlink};
    let big: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
    let names: Vec<String> = (0..400).map(|i| format!("many/file-{i:04}")).collect();
    let mut entries: Vec<SourceEntry<'_>> = vec![
        ("bin", Directory, 0o755, b""),
        ("bin/tool", Regular, 0o755, b"#!/bin/sh\necho tool\n"),
        ("data/big.bin", Regular, 0o644, &big),
        ("data/private", Regular, 0o600, b"secret"),
        ("lib/tool", Symlink, 0o777, b"../bin/tool"),
    ];
    for name in &names {
        entries.push((name, Regular, 0o644, b"x"));
    }
    toolkit_image(&entries)
}
