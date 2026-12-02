//! The template targets a cell pushes to a node (`PUT /internal/v1/template-targets`): the
//! complete set of registered templates, toolkits and tools images the node should hold.
//!
//! A push is invalid with a fence or revision of 0 or more than 1,024 templates. It is accepted
//! when its fence is above the accepted one, or equal with a higher revision; otherwise it is a
//! conflict and nothing changes. Each template may be refused on its own, checked in order:
//! `duplicate`, `backend_not_linked`, `origin_not_read`; a refused entry never blocks the others.
//! A template leaving the set is not evicted for it, and a node that hears nothing keeps its last
//! set. A start of a template the set names pulls it as any registered start does: no wait is
//! owed to the set.

use agentrun_error::InternalCode;
use agentrun_internal_api::models as internal;

use crate::error::{NodeApiError, Result};

/// The most templates one push names.
pub const MAX_TEMPLATES: usize = 1_024;

/// The set the node accepted last, and where it stands.
#[derive(Debug, Default)]
pub struct Targets {
    fence: u64,
    revision: u64,
    accepted: Vec<internal::RegisteredTemplateRef>,
}

impl Targets {
    /// Takes `push` where it advances the set; answers the fence and revision now accepted and
    /// the entries refused.
    pub fn accept(
        &mut self,
        push: internal::TemplateTargetPush,
        backend: internal::NodeBackend,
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
        Ok(internal::TemplateTargetAck {
            accepted_fence: self.fence,
            accepted_revision: self.revision,
            refused,
        })
    }

    /// The templates the accepted set names.
    pub fn templates(&self) -> &[internal::RegisteredTemplateRef] {
        &self.accepted
    }
}

#[cfg(test)]
#[path = "targets.test.rs"]
mod tests;
