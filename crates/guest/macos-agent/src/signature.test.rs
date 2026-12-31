#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

const HASH: [u8; 20] = [0xab; 20];

fn words(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_be_bytes()).collect()
}

/// A blob of `magic` around `body`.
fn of(magic: u32, body: &[u8]) -> Vec<u8> {
    let len = u32::try_from(8 + body.len()).unwrap();
    [&words(&[magic, len])[..], body].concat()
}

/// A table of blobs that holds `blob` under `kind`, after one of another kind.
fn table(magic: u32, kind: u32, blob: &[u8]) -> Vec<u8> {
    let other = of(0xfade_0c02, &[0; 4]);
    let first = 8 + 4 + 2 * 8;
    let second = first + u32::try_from(other.len()).unwrap();
    let index = words(&[2, 0, first, kind, second]);
    of(magic, &[&index[..], &other, blob].concat())
}

/// Bytes with their length before them, filled up to whole words.
fn counted(bytes: &[u8]) -> Vec<u8> {
    let mut out = words(&[u32::try_from(bytes.len()).unwrap()]);
    out.extend(bytes);
    out.resize(out.len().next_multiple_of(4), 0);
    out
}

fn expression(identifier: &str, slot: u32, hash: &[u8]) -> Vec<u8> {
    [
        words(&[EXPRESSION, AND, IS_IDENTIFIER]),
        counted(identifier.as_bytes()),
        words(&[IS_CERTIFICATE, slot]),
        counted(hash),
    ]
    .concat()
}

/// A program whose load commands are one of another kind and, where there is a signature, its own.
fn program(signature: Option<&[u8]>) -> Vec<u8> {
    let le = |words: &[u32]| -> Vec<u8> { words.iter().flat_map(|w| w.to_le_bytes()).collect() };
    let commands = 1 + u32::from(signature.is_some());
    let mut file = MACH_O_64.to_vec();
    file.extend(le(&[0x0100_0007, 3, 2, commands, 40, 0, 0]));
    // LC_UUID.
    file.extend(le(&[0x1b, 24, 1, 2, 3, 4]));
    if let Some(signature) = signature {
        let at = u32::try_from(file.len() + 16).unwrap();
        file.extend(le(&[
            CODE_SIGNATURE,
            16,
            at,
            u32::try_from(signature.len()).unwrap(),
        ]));
        file.extend(signature);
    }
    file
}

fn signed_with(expression: &[u8]) -> Vec<u8> {
    let requirement = of(REQUIREMENT, expression);
    let requirements = table(REQUIREMENTS, DESIGNATED, &requirement);
    program(Some(&table(SIGNATURE, REQUIREMENTS_SLOT, &requirements)))
}

/// An agent as the certificate of hash `sha1` signs it.
pub(crate) fn signed_agent(sha1: [u8; 20]) -> Vec<u8> {
    signed_with(&expression(IDENTIFIER, ROOT, &sha1))
}

#[test]
fn an_agent_that_a_certificate_signed_is_known_by_its_identifier_and_the_certificate() {
    let requirement = requirement(&signed_agent(HASH)).unwrap();
    assert_eq!(requirement.sha1, HASH);
    assert_eq!(
        requirement.to_string(),
        format!(
            "identifier \"run.agent.agentrun-agent-macos\" and certificate root = H\"{}\"",
            "ab".repeat(20)
        )
    );
    let leaf = signed_with(&expression(IDENTIFIER, LEAF, &HASH));
    assert!(
        super::requirement(&leaf)
            .unwrap()
            .to_string()
            .contains("certificate leaf = H")
    );
}

#[test]
fn an_agent_whose_grants_would_end_with_the_next_build_is_refused() {
    let no_requirement = table(
        SIGNATURE,
        REQUIREMENTS_SLOT,
        &of(REQUIREMENTS, &words(&[0])),
    );
    // The hash of the program's own code (operator 8), which the next build has not.
    let by_code = [words(&[EXPRESSION, 8]), counted(&HASH)].concat();
    let and_more = [expression(IDENTIFIER, ROOT, &HASH), words(&[1])].concat();
    for (file, why) in [
        (b"agent".to_vec(), "no thin 64-bit Mach-O"),
        (program(None), "is not signed"),
        (program(Some(&no_requirement)), "signed ad hoc"),
        (signed_with(&by_code), "is not its identifier and one"),
        (signed_with(&and_more), "is not its identifier and one"),
        (
            signed_with(&expression(IDENTIFIER, 7, &HASH)),
            "is not its identifier and one",
        ),
        (
            signed_with(&expression(IDENTIFIER, ROOT, &HASH[..19])),
            "is not its identifier and one",
        ),
        (
            signed_with(&expression("com.example.other", ROOT, &HASH)),
            "is signed as `com.example.other`",
        ),
    ] {
        let refusal = requirement(&file).unwrap_err();
        assert!(refusal.contains(why), "{refusal}");
    }
}

#[test]
fn a_program_cut_anywhere_is_refused_and_not_read_past_its_end() {
    let file = signed_agent(HASH);
    for len in 0..file.len() {
        assert!(requirement(&file[..len]).is_err(), "{len} bytes");
    }
    // A table that counts more entries than it holds.
    let mut table = table(SIGNATURE, 77, &of(REQUIREMENTS, &words(&[0])));
    table[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(requirement(&program(Some(&table))).is_err());
}
