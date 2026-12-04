//! A document frozen by validation and encoding: the only holder of its digest.

use std::fmt;
use std::ops::Deref;

use sha2::{Digest, Sha256};

/// A validated document with its encoding and the SHA-256 of that encoding.
///
/// No other path yields a document's digest: a document is frozen by its encoder (after
/// validating it) or by its decoder (after validating the bytes it read, which it keeps).
#[derive(Clone, PartialEq, Eq)]
pub struct Frozen<T> {
    document: T,
    bytes: Box<[u8]>,
    sha256: [u8; 32],
}

impl<T> Frozen<T> {
    pub(crate) fn new(document: T, bytes: Vec<u8>) -> Self {
        let sha256 = Sha256::digest(&bytes).into();
        Frozen {
            document,
            bytes: bytes.into_boxed_slice(),
            sha256,
        }
    }

    /// The document.
    pub fn document(&self) -> &T {
        &self.document
    }

    /// The encoding the digest is over.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The SHA-256 of [`Frozen::bytes`].
    pub(crate) fn sha256(&self) -> [u8; 32] {
        self.sha256
    }

    /// The document and its encoding.
    pub fn into_parts(self) -> (T, Box<[u8]>) {
        (self.document, self.bytes)
    }
}

impl<T> Deref for Frozen<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.document
    }
}

impl<T: fmt::Debug> fmt::Debug for Frozen<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frozen")
            .field("document", &self.document)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}
