//! The template targets a cell pushes to a node (`PUT /internal/v1/template-targets`): the
//! complete set of registered templates, toolkits and tools images the node should hold.
//!
//! A push is invalid with a fence or revision of 0 or more than 1,024 templates. It is accepted
//! when its fence is above the accepted one, or equal with a higher revision. The accepted push
//! itself, sent again because its answer was lost, is answered as it was the first time; any
//! other is a conflict and nothing changes. Each template may be refused on its own, checked in order:
//! `duplicate`, `backend_not_linked`, `kernel_not_pinned` (its version pins kernels, and none for
//! this kind of node), `origin_not_read`; a refused entry never blocks the others.
//! A template leaving the set is not evicted for it, and a node that hears nothing keeps its last
//! set. A start of a template the set names pulls it as any registered start does: no wait is
//! owed to the set. The startup checkpoints of the set's `full` templates are what the node's
//! build of flat memory images wants first ([`flat_memory_chains`]).

use agentrun_error::InternalCode;
use agentrun_internal_api::models as internal;
use agentrun_node::boots_kernel_of;
use sha2::{Digest, Sha256};

use crate::error::{NodeApiError, Result};

/// The most templates one push names.
pub const MAX_TEMPLATES: usize = 1_024;

/// The set the node accepted last, and where it stands.
#[derive(Debug, Default)]
pub struct Targets {
    fence: u64,
    revision: u64,
    accepted: Vec<internal::RegisteredTemplateRef>,
    /// The digest of the accepted push, and what was refused of it.
    digest: [u8; 32],
    refused: Vec<internal::TemplateTargetRefusal>,
}

/// What tells two pushes of one fence and revision apart.
fn digest(push: &internal::TemplateTargetPush) -> Result<[u8; 32]> {
    let bytes = serde_json::to_vec(push).map_err(|e| NodeApiError::invalid(e.to_string()))?;
    Ok(Sha256::digest(bytes).into())
}

impl Targets {
    /// Takes `push` where it advances the set; answers the fence and revision now accepted and
    /// the entries refused.
    pub fn accept(
        &mut self,
        push: internal::TemplateTargetPush,
        backend: internal::NodeBackend,
        virt: Option<internal::Virt>,
        origins: &[String],
    ) -> Result<internal::TemplateTargetAck> {
        if push.fence == 0 || push.revision == 0 {
            return Err(NodeApiError::invalid(
                "a push's fence and revision are above 0",
            ));
        }
        if push.templates.len() > MAX_TEMPLATES {
            return Err(NodeApiError::invalid(format!(
                "a push names at most {MAX_TEMPLATES} templates"
            )));
        }
        let digest = digest(&push)?;
        let is_same = push.fence == self.fence && push.revision == self.revision;
        if is_same && digest == self.digest {
            return Ok(self.acknowledged());
        }
        let advances =
            push.fence > self.fence || (push.fence == self.fence && push.revision > self.revision);
        if !advances {
            return Err(NodeApiError::refused(
                InternalCode::Conflict,
                format!(
                    "the push at fence {} revision {} does not advance the accepted fence {} revision {}",
                    push.fence, push.revision, self.fence, self.revision
                ),
            ));
        }
        let mut refused = Vec::new();
        let mut accepted: Vec<internal::RegisteredTemplateRef> = Vec::new();
        for template in push.templates {
            let reason = if accepted
                .iter()
                .any(|held| held.artifact_id == template.artifact_id)
            {
                Some(internal::template_target_refusal::Reason::Duplicate)
            } else if template.backend != backend {
                Some(internal::template_target_refusal::Reason::BackendNotLinked)
            } else if (template.kernels.as_deref())
                .is_some_and(|pinned| !pinned.iter().any(|k| boots_kernel_of(virt, k.virt)))
            {
                Some(internal::template_target_refusal::Reason::KernelNotPinned)
            } else if !origins.contains(&template.origin) {
                Some(internal::template_target_refusal::Reason::OriginNotRead)
            } else {
                None
            };
            match reason {
                Some(reason) => refused.push(internal::TemplateTargetRefusal {
                    artifact_id: template.artifact_id.clone(),
                    reason,
                }),
                None => accepted.push(template),
            }
        }
        self.fence = push.fence;
        self.revision = push.revision;
        self.accepted = accepted;
        (self.digest, self.refused) = (digest, refused);
        Ok(self.acknowledged())
    }

    fn acknowledged(&self) -> internal::TemplateTargetAck {
        internal::TemplateTargetAck {
            accepted_fence: self.fence,
            accepted_revision: self.revision,
            refused: self.refused.clone(),
        }
    }

    /// The templates the accepted set names.
    pub fn templates(&self) -> &[internal::RegisteredTemplateRef] {
        &self.accepted
    }
}

/// The memory chains of the startup checkpoints `templates` name at the `full` distribution
/// level, each with whether its template asks a flat memory image: what the node's build of flat
/// memory images wants. A chain that does not parse is left out.
pub fn flat_memory_chains(
    templates: &[internal::RegisteredTemplateRef],
) -> Vec<(agentrun_identity::ChainIdentity, bool)> {
    let mut chains: Vec<(agentrun_identity::ChainIdentity, bool)> = Vec::new();
    for template in templates {
        if template.level != internal::DistributionLevel::Full {
            continue;
        }
        for startup in &template.startups {
            let Some(chain) = startup.memory_chain.as_ref().and_then(|chain| {
                agentrun_identity::ChainIdentity::parse(&chain.document_digest).ok()
            }) else {
                continue;
            };
            match chains.iter_mut().find(|(known, _)| *known == chain) {
                Some((_, asked)) => *asked |= template.flat_memory,
                None => chains.push((chain, template.flat_memory)),
            }
        }
    }
    chains
}

#[cfg(test)]
#[path = "targets.test.rs"]
mod tests;
