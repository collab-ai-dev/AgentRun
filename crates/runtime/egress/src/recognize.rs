//! Bounded content recognition of a TCP flow, independent of its port.
//!
//! The recognizer reads at most 64 bytes of the client's prefix: a first byte 22 with version
//! major 3 and minor at most 4 is TLS; a prefix starting `SSH-` is opaque; HTTP is a token of
//! method characters, a space, and then `/`, `*`, `http://` or `https://`, or the method
//! `CONNECT`; anything else is opaque.

/// The most bytes of a prefix the recognizer reads.
pub const RECOGNITION_BOUND: usize = 64;

/// What a flow's prefix is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Recognition {
    /// A TLS record: the ClientHello follows.
    Tls,
    /// An HTTP/1 request line.
    Http,
    /// Anything else, SSH included.
    Opaque,
    /// The prefix could still become TLS or HTTP: read more.
    NeedMore,
}

fn is_method_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

/// Whether `prefix` is a prefix of `whole`, or `whole` a prefix of `prefix`.
fn agrees(prefix: &[u8], whole: &[u8]) -> bool {
    let shared = prefix.len().min(whole.len());
    prefix[..shared] == whole[..shared]
}

/// Recognizes `prefix`. With `complete` (end of stream, the bound or the deadline) a prefix
/// that could still become something is opaque.
pub fn recognize(prefix: &[u8], complete: bool) -> Recognition {
    let prefix = &prefix[..prefix.len().min(RECOGNITION_BOUND)];
    let complete = complete || prefix.len() == RECOGNITION_BOUND;
    let undecided = if complete {
        Recognition::Opaque
    } else {
        Recognition::NeedMore
    };
    let Some(&first) = prefix.first() else {
        return undecided;
    };
    if first == 22 {
        return match (prefix.get(1), prefix.get(2)) {
            (Some(3), Some(minor)) if *minor <= 4 => Recognition::Tls,
            (Some(3), None) | (None, _) => undecided,
            _ => Recognition::Opaque,
        };
    }
    if agrees(prefix, b"SSH-") {
        return if prefix.len() >= 4 {
            Recognition::Opaque
        } else {
            undecided
        };
    }
    // A shorter `CONNEC` may still be another method followed by a target.
    if agrees(prefix, b"CONNECT ") && prefix.len() >= 8 {
        return Recognition::Http;
    }
    let method_len = prefix
        .iter()
        .take_while(|byte| is_method_char(**byte))
        .count();
    if method_len == 0 {
        return Recognition::Opaque;
    }
    let Some(&after) = prefix.get(method_len) else {
        return undecided;
    };
    if after != b' ' {
        return Recognition::Opaque;
    }
    let target = &prefix[method_len + 1..];
    match target.first() {
        None => undecided,
        Some(b'/' | b'*') => Recognition::Http,
        Some(_) => {
            for scheme in [&b"http://"[..], b"https://"] {
                if agrees(target, scheme) {
                    if target.len() >= scheme.len() {
                        return Recognition::Http;
                    }
                    return undecided;
                }
            }
            Recognition::Opaque
        }
    }
}

#[cfg(test)]
#[path = "recognize.test.rs"]
mod tests;
