//! How much one node may state of itself. A cell's readers keep every list of every node, and
//! creates look things up in them, so a message past a limit is refused whole when it is decoded:
//! one broken node slows no create of the others. A node keeps within the same limits before it
//! publishes.

use crate::error::{Result, malformed};

/// The bytes of a name a node states: a template, an origin, a capability, a mount provider.
pub const NAME_BYTES: usize = 240;
/// The resources of a catalog.
pub const RESOURCES: usize = 64;
/// The capabilities of a node.
pub const CAPABILITIES: usize = 64;
/// The CPU templates a node qualifies, the current one beside them.
pub const CPU_TEMPLATES: usize = 32;
/// The snapshot formats a node restores.
pub const RESTORE_FORMATS: usize = 32;
/// The guest agent wires a node speaks.
pub const AGENT_WIRES: usize = 8;
/// The live mount providers of a node.
pub const MOUNT_PROVIDERS: usize = 32;
/// The origins a node reads.
pub const ORIGINS: usize = 8;
/// The templates a node states that it holds. One with more states so: a template it does not
/// name is then not known to be missing.
pub const TEMPLATES: usize = 4_096;
/// The checkpoints whose memory a node holds decoded.
pub const IMAGES: usize = 4_096;
/// The manifests, the roots, the documents and the bindings a node says it serves, of each.
pub const PROVIDER_DIGESTS: usize = 1_024;
/// The addresses of a node's peer endpoint.
pub const PROVIDER_ADDRESSES: usize = 32;
/// The longest a statement of what a node serves holds.
pub const PROVIDER_VALID_SECS: u32 = 120;

/// Refuses a list of `count` items past `limit`.
pub(crate) fn within(what: &'static str, count: usize, limit: usize) -> Result<()> {
    if count > limit {
        return malformed(what, "more than a node may state");
    }
    Ok(())
}

/// Refuses a list past `limit`, and one with a name that is empty or longer than
/// [`NAME_BYTES`].
pub(crate) fn names<'a>(
    what: &'static str,
    names: impl ExactSizeIterator<Item = &'a str>,
    limit: usize,
) -> Result<()> {
    within(what, names.len(), limit)?;
    for name in names {
        if name.is_empty() || name.len() > NAME_BYTES {
            return malformed(what, "a name that is empty or longer than 240 bytes");
        }
    }
    Ok(())
}
