//! The policies a worker holds: each for as long as an admission runs under it.
//!
//! A connection brings the documents of a policy, then the binding that composes them, then the
//! message that names the binding. So the last few of each are held, and beyond those a policy
//! goes with its last user. Two policies that share a document share its memory.
//!
//! A document has up to 1 MiB, several times that in memory, and an update may bring another each
//! time. The documents of all the policies a worker holds stay within [`MAX_POLICY_BYTES`]: past it
//! another binding is refused, so one sandbox's updates do not take the memory of the others.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Weak};

use agentrun_network_policy::CanonicalPolicy;
use agentrun_node_channel::net::v1 as wire;

use crate::judge::{Policy, content_of};

/// The documents held for a binding still to come: also the most that a connection sends between
/// two `ForgetPolicyContent`.
pub const DOCUMENTS_IN_WAIT: usize = 32;

/// The bindings held for an admission or an update still to come.
pub const BINDINGS_IN_WAIT: usize = 32;

/// The most memory the documents take that a worker's policies are made of: a part of what the
/// worker's memory limit counts beside its flows.
pub const MAX_POLICY_BYTES: usize = 64 << 20;

/// The policies of a worker.
#[derive(Debug)]
pub struct Policies {
    /// The most memory of the documents.
    most_bytes: usize,
    /// The last documents that came, oldest first.
    documents_in_wait: VecDeque<(String, Arc<CanonicalPolicy>)>,
    /// Every document that something holds, by digest, with the memory it takes.
    documents: HashMap<String, (Weak<CanonicalPolicy>, usize)>,
    /// The last bindings that came, oldest first.
    bindings_in_wait: VecDeque<Arc<Policy>>,
    /// Every binding that something holds, by digest.
    bindings: HashMap<String, Weak<Policy>>,
    /// The last binding that was refused, and why.
    refused: Option<(String, String)>,
}

impl Default for Policies {
    fn default() -> Self {
        Policies::within(MAX_POLICY_BYTES)
    }
}

impl Policies {
    /// Policies whose documents take at most `most_bytes`.
    fn within(most_bytes: usize) -> Self {
        Policies {
            most_bytes,
            documents_in_wait: VecDeque::new(),
            documents: HashMap::new(),
            bindings_in_wait: VecDeque::new(),
            bindings: HashMap::new(),
            refused: None,
        }
    }

    /// Takes a document.
    pub fn document(&mut self, content: wire::PolicyContent) -> Result<(), String> {
        let document = match self.document_of(&content.digest) {
            Some(held) => held,
            None => {
                let document = Arc::new(content_of(&content)?);
                let bytes = document.document().footprint();
                let held = (Arc::downgrade(&document), bytes);
                self.documents.insert(content.digest.clone(), held);
                document
            }
        };
        self.documents_in_wait
            .retain(|(digest, _)| *digest != content.digest);
        if self.documents_in_wait.len() == DOCUMENTS_IN_WAIT {
            self.documents_in_wait.pop_front();
        }
        self.documents_in_wait.push_back((content.digest, document));
        Ok(())
    }

    /// Forgets the documents in wait.
    pub fn forget_documents(&mut self) {
        self.documents_in_wait.clear();
        self.prune();
    }

    /// Takes a binding, composed of documents that came before it.
    pub fn binding(&mut self, binding: &wire::PolicyBinding) -> Result<(), String> {
        let digest = &binding.digest;
        self.bindings_in_wait.retain(|held| held.digest != *digest);
        let composed = match self.bindings.get(digest).and_then(Weak::upgrade) {
            Some(held) => Ok(held),
            None => Policy::from_binding(binding, |digest| self.document_of(digest)).map(Arc::new),
        };
        let outcome = composed.and_then(|policy| {
            self.make_room()?;
            self.bindings
                .insert(digest.clone(), Arc::downgrade(&policy));
            if self.bindings_in_wait.len() == BINDINGS_IN_WAIT {
                self.bindings_in_wait.pop_front();
            }
            self.bindings_in_wait.push_back(policy);
            Ok(())
        });
        self.refused = outcome
            .as_ref()
            .err()
            .map(|reason| (digest.clone(), reason.clone()));
        self.prune();
        outcome
    }

    /// The policy of the binding `digest`; the unnamed one allows what the node does not deny.
    pub fn of(&self, digest: &str) -> Result<Arc<Policy>, String> {
        if digest.is_empty() {
            return Ok(Arc::new(Policy::allow_all()));
        }
        if let Some(policy) = self.bindings.get(digest).and_then(Weak::upgrade) {
            return Ok(policy);
        }
        match &self.refused {
            Some((refused, reason)) if refused == digest => Err(reason.clone()),
            _ => Err(format!("no prepared policy {digest}")),
        }
    }

    fn document_of(&self, digest: &str) -> Option<Arc<CanonicalPolicy>> {
        self.documents.get(digest)?.0.upgrade()
    }

    /// Lets go of what only waits, the oldest first, until the documents are within their bound.
    fn make_room(&mut self) -> Result<(), String> {
        while self.bytes() > self.most_bytes {
            if self.bindings_in_wait.pop_front().is_none()
                && self.documents_in_wait.pop_front().is_none()
            {
                return Err(format!(
                    "the documents of the policies that the worker's sandboxes run under would \
                     take more than {} KiB",
                    self.most_bytes >> 10
                ));
            }
        }
        Ok(())
    }

    /// The memory of the documents that something holds.
    pub fn bytes(&self) -> usize {
        let held = self.documents.values();
        held.filter(|(document, _)| document.strong_count() > 0)
            .map(|(_, bytes)| bytes)
            .sum()
    }

    fn prune(&mut self) {
        self.documents
            .retain(|_, (held, _)| held.strong_count() > 0);
        self.bindings.retain(|_, held| held.strong_count() > 0);
    }
}

#[cfg(test)]
#[path = "policies.test.rs"]
mod tests;
