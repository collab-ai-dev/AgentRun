//! A create as the engine and every dispatch of it read it: the request with its constraints in
//! order, and what is worked out from it once, on the caller's own task.

use std::ops::Deref;

use agentrun_scheduling::{
    CreateDemand, DomainId, MEMORY, PlacementConstraints, RefusalQuery, ShapeDigest, StockKey,
    Subject, UnixMs, VCPU, WorkloadDigest, shape_digest, workload_digest,
};

use crate::engine::{CreateKind, PlaceRequest, Reason};

/// A create that passed the checks no lock is needed for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Create {
    request: PlaceRequest,
    shape: ShapeDigest,
    workload: WorkloadDigest,
    subjects: Vec<Subject>,
    /// The subjects that keep a fault score.
    carried: Vec<Subject>,
    template_key: Option<String>,
    /// The stock a build adds to.
    stock_key: Option<StockKey>,
}

impl Deref for Create {
    type Target = PlaceRequest;

    fn deref(&self) -> &PlaceRequest {
        &self.request
    }
}

impl Create {
    /// Checks and digests `request` at `now`.
    pub fn new(mut request: PlaceRequest, now: UnixMs) -> Result<Self, Reason> {
        if request.request.is_zero() {
            return Err(Reason::rejected("the create asks for no resource"));
        }
        if now > request.not_after {
            return Err(Reason::rejected(
                "the create's deadline passed before it was queued",
            ));
        }
        request.constraints = std::mem::take(&mut request.constraints)
            .normalize()
            .map_err(|error| Reason::rejected(format!("the placement constraints: {error}")))?;
        let constraints = &request.constraints;
        let mut subjects = subjects_of(constraints);
        subjects.push(Subject::NetworkPolicy(request.tenant.to_string()));
        Ok(Create {
            shape: shape_digest(&request.request, &request.meanings, constraints),
            workload: workload_digest(&request.workload),
            carried: subjects
                .iter()
                .filter(|subject| subject.keeps_fault_score())
                .cloned()
                .collect(),
            subjects,
            template_key: template_key_of(constraints),
            stock_key: request.build_key().map(|key| (request.tenant, key.clone())),
            request,
        })
    }

    /// Lets go of what only a create still to be sent needs: its start, the take of stock and
    /// what it asks of its node. What says which create it was stays.
    pub fn end(&mut self) {
        self.request.workload = Vec::new();
        self.request.meanings = Vec::new();
        self.request.constraints = PlacementConstraints::default();
        if let CreateKind::Create { stock } = &mut self.request.kind {
            *stock = None;
        }
    }

    /// The create as [`Self::end`] leaves it, beside this one.
    pub fn ended(&self) -> Self {
        Create {
            request: PlaceRequest {
                operation: self.request.operation,
                tenant: self.request.tenant,
                arrival: self.request.arrival,
                not_after: self.request.not_after,
                queue_until: self.request.queue_until,
                request: self.request.request.clone(),
                meanings: Vec::new(),
                constraints: PlacementConstraints::default(),
                workload: Vec::new(),
                kind: match &self.request.kind {
                    CreateKind::Create { .. } => CreateKind::Create { stock: None },
                    build @ CreateKind::Build { .. } => build.clone(),
                },
            },
            shape: self.shape,
            workload: self.workload,
            subjects: self.subjects.clone(),
            carried: self.carried.clone(),
            template_key: self.template_key.clone(),
            stock_key: self.stock_key.clone(),
        }
    }

    /// The digest of what it asks of a node.
    pub fn shape(&self) -> ShapeDigest {
        self.shape
    }

    /// The digest of its workload.
    pub fn workload(&self) -> WorkloadDigest {
        self.workload
    }

    /// What it carries that a node may refuse by name.
    pub fn subjects(&self) -> &[Subject] {
        &self.subjects
    }

    /// Those of its subjects that keep a fault score.
    pub fn carried(&self) -> &[Subject] {
        &self.carried
    }

    /// The stock it adds to, for a build.
    pub fn stock_key(&self) -> Option<&StockKey> {
        self.stock_key.as_ref()
    }

    /// The whole vCPUs it asks for.
    pub fn vcpus(&self) -> u32 {
        u32::try_from(self.request.request.get(VCPU) / 1_000).unwrap_or(u32::MAX)
    }

    /// The memory it asks for, in MiB.
    pub fn memory_mib(&self) -> u64 {
        self.request.request.get(MEMORY) >> 20
    }

    /// What it asks of the nodes of `domain`.
    pub fn demand<'a>(&'a self, domain: &'a DomainId) -> CreateDemand<'a> {
        CreateDemand {
            operation: self.request.operation,
            domain,
            request: &self.request.request,
            meanings: &self.request.meanings,
            constraints: &self.request.constraints,
            template_key: self.template_key.as_deref(),
            refusal: self.refusal_query(),
            stock_key: self.stock_key.as_ref(),
        }
    }

    /// What of it a node's refusal may be about.
    pub(crate) fn refusal_query(&self) -> RefusalQuery<'_> {
        RefusalQuery {
            shape: self.shape,
            workload: self.workload,
            subjects: &self.subjects,
            holds_image: false,
        }
    }
}

/// What a node that holds the template `constraints` name states it under.
pub(crate) fn template_key_of(constraints: &PlacementConstraints) -> Option<String> {
    let template = constraints.template.as_ref().map(ToString::to_string);
    template.or_else(|| {
        constraints
            .registered_template
            .as_ref()
            .map(ToString::to_string)
    })
}

/// The subjects a create carries, for refusal memory and fault scores.
pub(crate) fn subjects_of(constraints: &PlacementConstraints) -> Vec<Subject> {
    let mut subjects = Vec::new();
    if let Some(template) = &constraints.template {
        subjects.push(Subject::Template(template.to_string()));
    }
    if let Some(template) = &constraints.registered_template {
        subjects.push(Subject::Artifact(template.to_string()));
    }
    if let Some(image) = &constraints.memory_image {
        subjects.push(Subject::Artifact(image.to_string()));
    }
    if let Some(origin) = &constraints.origin {
        subjects.push(Subject::Origin(origin.clone()));
    }
    if let Some(cpu) = &constraints.cpu_template {
        subjects.push(Subject::CpuTemplate(cpu.clone()));
    }
    if let Some(format) = &constraints.restore_format {
        subjects.push(Subject::RestoreFormat(format.family.clone()));
    }
    subjects.extend(
        constraints
            .memory_backends
            .iter()
            .cloned()
            .map(Subject::MemoryBackend),
    );
    subjects.extend(
        constraints
            .root_realizations
            .iter()
            .cloned()
            .map(Subject::RootRealization),
    );
    subjects.extend(
        constraints
            .mounts
            .iter()
            .map(|mount| Subject::MountProvider(mount.provider.clone())),
    );
    subjects.extend(
        constraints
            .required_capabilities
            .iter()
            .cloned()
            .map(Subject::Constraint),
    );
    subjects
}

#[cfg(test)]
#[path = "create.test.rs"]
mod tests;
