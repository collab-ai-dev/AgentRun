//! What a macOS image's privacy grants know the agent by: the designated requirement of its
//! signature, read out of the program's own bytes.
//!
//! The grants hold for each program that meets the requirement. One that names the agent's identifier
//! and the certificate that signed it is met by every later agent that the certificate signs. An
//! unsigned program has none, and one signed without a certificate is known by the hash of its code:
//! the grants would end with the next build of the agent, so no disk is written of either.
//!
//! A thin 64-bit little-endian Mach-O names its signature in a load command. The signature is a table
//! of blobs in big-endian numbers, one of them the table of requirements, and in it the designated
//! one: an expression of operators in prefix order.

use std::fmt;

/// The identifier every agent is signed under.
pub const IDENTIFIER: &str = "run.agent.agentrun-agent-macos";

const MACH_O_64: [u8; 4] = [0xcf, 0xfa, 0xed, 0xfe];
const MACH_HEADER: usize = 32;
/// The load command that names the signature (`LC_CODE_SIGNATURE`).
const CODE_SIGNATURE: u32 = 0x1d;
/// The signature's blobs (`CSMAGIC_EMBEDDED_SIGNATURE`).
const SIGNATURE: u32 = 0xfade_0cc0;
/// The table of requirements (`CSMAGIC_REQUIREMENTS`) and its place in the signature.
const REQUIREMENTS: u32 = 0xfade_0c01;
const REQUIREMENTS_SLOT: u32 = 2;
/// One requirement (`CSMAGIC_REQUIREMENT`), and the designated one's type.
const REQUIREMENT: u32 = 0xfade_0c00;
const DESIGNATED: u32 = 3;
/// A requirement that is an expression.
const EXPRESSION: u32 = 1;
/// The operators: the identifier, a certificate by its hash, and both of two.
const IS_IDENTIFIER: u32 = 2;
const IS_CERTIFICATE: u32 = 4;
const AND: u32 = 6;
/// The certificate of an [`IS_CERTIFICATE`]: the chain's root, or the signer's own.
const ROOT: u32 = u32::MAX;
const LEAF: u32 = 0;

/// The designated requirement of a signed agent: its identifier and a certificate of its signer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Requirement {
    certificate: Certificate,
    /// The certificate's SHA-1.
    pub sha1: [u8; 20],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Certificate {
    Root,
    Leaf,
}

impl fmt::Display for Requirement {
    /// The requirement as macOS writes it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let certificate = match self.certificate {
            Certificate::Root => "root",
            Certificate::Leaf => "leaf",
        };
        write!(
            f,
            "identifier \"{IDENTIFIER}\" and certificate {certificate} = H\""
        )?;
        self.sha1.iter().try_for_each(|b| write!(f, "{b:02x}"))?;
        write!(f, "\"")
    }
}

/// The big-endian number at `at`.
fn be(bytes: &[u8], at: usize) -> Option<u32> {
    let word = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(word.try_into().ok()?))
}

/// The little-endian number at `at`.
fn le(bytes: &[u8], at: usize) -> Option<u32> {
    let word = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(word.try_into().ok()?))
}

/// The blob of `magic` at `at`, as long as it says it is.
fn blob(bytes: &[u8], at: usize, magic: u32) -> Option<&[u8]> {
    if be(bytes, at)? != magic {
        return None;
    }
    let len = usize::try_from(be(bytes, at + 4)?).ok()?;
    bytes.get(at..at.checked_add(len)?)
}

/// The blob of `magic` under `kind` in the table of blobs `table`: a count, then a type and an
/// offset each.
fn entry(table: &[u8], kind: u32, magic: u32) -> Option<&[u8]> {
    let count = usize::try_from(be(table, 8)?).ok()?;
    let at = (0..count)
        .map(|index| 12 + 8 * index)
        .take_while(|at| at + 8 <= table.len())
        .find(|at| be(table, *at) == Some(kind))?;
    blob(table, usize::try_from(be(table, at + 4)?).ok()?, magic)
}

/// The signature of the program `file`.
fn signature(file: &[u8]) -> Option<&[u8]> {
    let commands = le(file, 16)?;
    let mut at = MACH_HEADER;
    for _ in 0..commands {
        let len = usize::try_from(le(file, at + 4)?).ok()?;
        if le(file, at)? == CODE_SIGNATURE {
            return blob(file, usize::try_from(le(file, at + 8)?).ok()?, SIGNATURE);
        }
        // A command holds at least its kind and its length.
        at = at.checked_add(len.max(8))?;
    }
    None
}

/// Bytes with their length before them, and where what follows them starts.
fn data(expression: &[u8], at: usize) -> Option<(&[u8], usize)> {
    let len = usize::try_from(be(expression, at)?).ok()?;
    let start = at + 4;
    let end = start.checked_add(len)?;
    Some((expression.get(start..end)?, end.next_multiple_of(4)))
}

/// The requirement of `expression`, where it names an identifier and a certificate; and that
/// identifier.
fn parse(expression: &[u8]) -> Option<(&[u8], Requirement)> {
    if be(expression, 8)? != EXPRESSION
        || be(expression, 12)? != AND
        || be(expression, 16)? != IS_IDENTIFIER
    {
        return None;
    }
    let (identifier, at) = data(expression, 20)?;
    if be(expression, at)? != IS_CERTIFICATE {
        return None;
    }
    let certificate = match be(expression, at + 4)? {
        ROOT => Certificate::Root,
        LEAF => Certificate::Leaf,
        _ => return None,
    };
    let (hash, end) = data(expression, at + 8)?;
    // Nothing more is asked of the program.
    let sha1 = hash.try_into().ok()?;
    (end == expression.len()).then_some((identifier, Requirement { certificate, sha1 }))
}

/// The designated requirement of the agent `file`; else why an image's grants would not hold for
/// the agents after it.
pub fn requirement(file: &[u8]) -> Result<Requirement, String> {
    if !file.starts_with(&MACH_O_64) {
        return Err("the agent is no thin 64-bit Mach-O program".to_owned());
    }
    let signature = signature(file).ok_or("the agent is not signed")?;
    let designated = entry(signature, REQUIREMENTS_SLOT, REQUIREMENTS)
        .and_then(|table| entry(table, DESIGNATED, REQUIREMENT))
        .ok_or("the agent's signature names no certificate: it is signed ad hoc")?;
    let (identifier, requirement) = parse(designated)
        .ok_or("the agent's designated requirement is not its identifier and one certificate")?;
    if identifier != IDENTIFIER.as_bytes() {
        return Err(format!(
            "the agent is signed as `{}`, not as `{IDENTIFIER}`",
            String::from_utf8_lossy(identifier).escape_debug()
        ));
    }
    Ok(requirement)
}

#[cfg(test)]
#[path = "signature.test.rs"]
pub(crate) mod tests;
