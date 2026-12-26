//! One pass over a `Sandbox`.

use agentrun_api::models::{Sandbox, SandboxState};

use super::lookup::{complete, is_made_of, keep};
use super::pass::{Pass, Reason, Truth, Writer};
use super::{CHANGING, Operator, Outcome, SOON, create_request, reserved, rests};
use crate::api::SandboxApi;
use crate::crd::{
    AppliedSpec, OPERATOR_KEY_LABEL, Sandbox as SandboxResource, SandboxSpec, change_key, kill_key,
    sandbox_key,
};
use crate::error::Result;
use crate::metrics::METRICS;

type SandboxPass<'a, A, W> = Pass<'a, SandboxResource, A, W>;

/// What a pass learned of the resource's sandbox.
enum Known {
    /// This is it.
    Is(Box<Sandbox>),
    /// It is the one on record.
    Recorded,
    /// The pass ends here.
    Over(Outcome),
}

fn is_made(sandbox: &Sandbox, applied: &AppliedSpec) -> bool {
    is_made_of(sandbox, &applied.template, applied.vcpus, applied.mem_mib)
}

/// What names the state that a pause or a resume leaves: its run, and when it was entered.
fn state_of(sandbox: &Sandbox) -> String {
    let run = sandbox.execution_id.as_deref().unwrap_or("none");
    format!("{run}:{}", sandbox.updated_at_ms)
}

impl<A: SandboxApi, W: Writer> Operator<A, W> {
    /// Reconciles one `Sandbox`.
    pub async fn sandbox(&self, obj: &SandboxResource) -> Result<Outcome> {
        let mut pass = Pass::of(self, obj)?;
        if obj.metadata.deletion_timestamp.is_some() {
            return self.delete_sandbox(pass, &obj.spec).await;
        }
        pass.hold().await?;
        // Both are set where the surplus of a create that was sent twice is not ended yet.
        if pass.status.sandbox_id.is_none() || pass.status.create_started_at.is_some() {
            match self.identify(&mut pass, &obj.spec).await? {
                Known::Is(sandbox) => {
                    pass.status.sandbox_id = Some(sandbox.sandbox_id.clone());
                    pass.status.create_started_at = None;
                    let message = format!("the sandbox is {}", sandbox.state);
                    pass.say(Truth::False, Reason::SandboxProgressing, &message);
                    // On record before anything else is asked: what follows may fail.
                    pass.write().await?;
                    return self.steer(pass, &obj.spec, *sandbox).await;
                }
                Known::Recorded => pass.status.create_started_at = None,
                Known::Over(outcome) => return pass.end(outcome).await,
            }
        }
        let id = pass.status.sandbox_id.clone().unwrap_or_default();
        match self.api.get(&id).await {
            Ok(sandbox) => self.steer(pass, &obj.spec, sandbox).await,
            Err(error) if error.absent() => {
                pass.status.phase = "gone".to_owned();
                pass.status.endpoint = None;
                pass.say(Truth::False, Reason::SandboxGone, "the sandbox has ended");
                pass.end(Outcome::Ended).await
            }
            Err(error) => pass.refused(&error).await,
        }
    }

    /// Finds the sandbox of a create whose answer was lost, or makes one.
    async fn identify(
        &self,
        pass: &mut SandboxPass<'_, A, W>,
        spec: &SandboxSpec,
    ) -> Result<Known> {
        let key = sandbox_key(&pass.place.uid);
        let sent = pass.status.create_started_at.clone();
        if sent.is_some() {
            let applied = pass
                .status
                .applied_spec
                .clone()
                .unwrap_or_else(|| AppliedSpec::of(spec));
            let found = match complete(&self.api, OPERATOR_KEY_LABEL, &key).await {
                Ok(found) => found,
                Err(error) => return Ok(Known::Over(pass.judged(&error))),
            };
            let (mut ours, others): (Vec<_>, Vec<_>) =
                found.into_iter().partition(|s| is_made(s, &applied));
            let known = pass.status.sandbox_id.clone();
            if let Some(kept) = keep(&mut ours, known.as_deref()) {
                if ours.is_empty() {
                    return Ok(Known::Is(Box::new(kept)));
                }
                return self.end_surplus(pass, kept, ours).await.map(Known::Over);
            }
            if known.is_some() {
                return Ok(Known::Recorded);
            }
            if let Some(other) = others.first() {
                let message = format!(
                    "the sandbox {} carries this resource's label and is not what it asks for",
                    other.sandbox_id
                );
                pass.say(Truth::False, Reason::ForeignSandbox, &message);
                return Ok(Known::Over(Outcome::Settled));
            }
            if let Some(left) = self.unsettled_for(sent.as_deref()) {
                pass.say(
                    Truth::Unknown,
                    Reason::CreateUnsettled,
                    "the answer of a create was lost, and its sandbox may still come",
                );
                return Ok(Known::Over(Outcome::Unknown(left.min(2 * CHANGING))));
            }
        }
        self.create(pass, spec, &key).await
    }

    async fn create(
        &self,
        pass: &mut SandboxPass<'_, A, W>,
        spec: &SandboxSpec,
        key: &str,
    ) -> Result<Known> {
        if let Some(label) = reserved(&spec.labels) {
            pass.status.create_started_at = None;
            pass.status.applied_spec = None;
            let message = format!("the label {label} is the operator's to set");
            pass.say(Truth::False, Reason::ReservedLabel, &message);
            return Ok(Known::Over(Outcome::Settled));
        }
        // Not waited for here: a pass that waits keeps a place among the passes.
        let Ok(_permit) = self.creates.try_acquire() else {
            let message = "the create waits for those before it";
            pass.say(Truth::False, Reason::SandboxProgressing, message);
            return Ok(Known::Over(Outcome::Changing(SOON)));
        };
        pass.status.create_started_at = Some(self.now().to_string());
        pass.status.applied_spec = Some(AppliedSpec::of(spec));
        pass.say(
            Truth::False,
            Reason::SandboxProgressing,
            "the sandbox is being made",
        );
        pass.write_first().await?;
        let request = create_request(
            &spec.template,
            spec.from_snapshot.as_deref(),
            spec.vcpus,
            spec.mem_mib,
            &spec.labels,
            key,
            None,
        );
        match self.api.create(&request).await {
            Ok(sandbox) => Ok(Known::Is(Box::new(sandbox))),
            Err(error) => {
                if error.settles_a_create() {
                    pass.status.create_started_at = None;
                    pass.status.applied_spec = None;
                }
                Ok(Known::Over(pass.judged(&error)))
            }
        }
    }

    /// Ends all of `surplus`, and leaves the resource with `kept`.
    async fn end_surplus(
        &self,
        pass: &mut SandboxPass<'_, A, W>,
        kept: Sandbox,
        surplus: Vec<Sandbox>,
    ) -> Result<Outcome> {
        // On record first: which one stays is decided once.
        pass.status.sandbox_id = Some(kept.sandbox_id.clone());
        let ids: Vec<&str> = surplus.iter().map(|s| s.sandbox_id.as_str()).collect();
        let note = format!("kept {}, ended {}", kept.sandbox_id, ids.join(", "));
        pass.say(Truth::False, Reason::DuplicateRemoved, &note);
        pass.write().await?;
        let doomed = surplus
            .iter()
            .map(|s| {
                let key = kill_key(&pass.place.uid, &s.sandbox_id);
                (s.sandbox_id.clone(), key)
            })
            .collect();
        if let Err(error) = self.end_all(doomed).await {
            // The create stays unsettled, so the next pass finds them again.
            return Ok(pass.judged(&error));
        }
        METRICS
            .duplicates_removed_total
            .add(u64::try_from(surplus.len()).unwrap_or(u64::MAX));
        pass.tell(Reason::DuplicateRemoved, note).await;
        pass.status.create_started_at = None;
        Ok(Outcome::Changing(SOON))
    }

    /// Brings a sandbox to where the resource asks it to be, and says how it stands.
    async fn steer(
        &self,
        mut pass: SandboxPass<'_, A, W>,
        spec: &SandboxSpec,
        mut sandbox: Sandbox,
    ) -> Result<Outcome> {
        let show = |pass: &mut SandboxPass<'_, A, W>, sandbox: &Sandbox| {
            pass.status.phase = sandbox.state.to_string();
            pass.status.endpoint = sandbox.data_plane.as_ref().map(|d| d.endpoint.clone());
        };
        show(&mut pass, &sandbox);
        let asked = AppliedSpec::of(spec);
        if *pass
            .status
            .applied_spec
            .get_or_insert_with(|| asked.clone())
            != asked
        {
            pass.say(
                Truth::False,
                Reason::ImmutableField,
                "only pause may change after the sandbox was created",
            );
            return pass.end(Outcome::Settled).await;
        }
        let verb = match (spec.pause, sandbox.state) {
            (Some(true), SandboxState::Running) => Some("pause"),
            (Some(false), SandboxState::Paused) => Some("resume"),
            _ => None,
        };
        if let Some(verb) = verb {
            let id = sandbox.sandbox_id.clone();
            let key = change_key(&pass.place.uid, pass.generation, verb, &state_of(&sandbox));
            pass.status.operation_id = Some(key.clone());
            let sent = match verb {
                "pause" => self.api.pause(&id, &key).await,
                _ => self.api.resume(&id, &key).await,
            };
            // A repeated call is answered as the first was, so only a read says what is so now.
            let read = match sent {
                Ok(()) => self.api.get(&id).await,
                Err(error) => Err(error),
            };
            match read {
                Ok(now) => sandbox = now,
                Err(error) => return pass.refused(&error).await,
            }
            show(&mut pass, &sandbox);
        }
        pass.status.applied_pause = spec.pause;
        let is_as_asked = match spec.pause {
            Some(true) => sandbox.state == SandboxState::Paused,
            Some(false) => sandbox.state == SandboxState::Running,
            None => matches!(sandbox.state, SandboxState::Running | SandboxState::Paused),
        };
        if is_as_asked {
            pass.say(Truth::True, Reason::SandboxReady, "the sandbox is as asked");
            return pass.end(Outcome::Settled).await;
        }
        let message = format!("the sandbox is {}", sandbox.state);
        pass.say(Truth::False, Reason::SandboxProgressing, &message);
        pass.end(match rests(sandbox.state) {
            true => Outcome::Settled,
            false => Outcome::Changing(CHANGING),
        })
        .await
    }

    /// Ends every sandbox of a resource that is being deleted, then lets the resource go.
    async fn delete_sandbox(
        &self,
        mut pass: SandboxPass<'_, A, W>,
        spec: &SandboxSpec,
    ) -> Result<Outcome> {
        if !pass.is_held() {
            return Ok(Outcome::Released);
        }
        let known = pass.status.sandbox_id.clone();
        let applied = pass
            .status
            .applied_spec
            .clone()
            .unwrap_or_else(|| AppliedSpec::of(spec));
        let key = sandbox_key(&pass.place.uid);
        let found = complete(&self.api, OPERATOR_KEY_LABEL, &key).await;
        let listed: Vec<String> = found
            .iter()
            .flatten()
            .filter(|s| known.as_ref() == Some(&s.sandbox_id) || is_made(s, &applied))
            .map(|s| s.sandbox_id.clone())
            .collect();
        // The one on record is ended whatever the list says, or does not: its label may be gone,
        // and a node that does not answer holds up no other.
        let mut doomed = listed.clone();
        doomed.extend(known.clone().filter(|id| !listed.contains(id)));
        let count = doomed.len();
        let keyed = doomed
            .into_iter()
            .map(|id| {
                let key = kill_key(&pass.place.uid, &id);
                (id, key)
            })
            .collect();
        if let Err(error) = found.and(self.end_all(keyed).await) {
            return pass.refused(&error).await;
        }
        if !listed.is_empty() {
            let message = format!("{count} sandboxes are being ended");
            pass.say(Truth::False, Reason::Deleting, &message);
            return pass.end(Outcome::Changing(SOON)).await;
        }
        if known.is_none()
            && let Some(left) = self.unsettled_for(pass.status.create_started_at.as_deref())
        {
            pass.say(
                Truth::Unknown,
                Reason::CreateUnsettled,
                "the answer of a create was lost, and its sandbox may still come",
            );
            return pass.end(Outcome::Unknown(left.min(2 * CHANGING))).await;
        }
        pass.release().await
    }
}

#[cfg(test)]
#[path = "sandbox.test.rs"]
mod tests;
