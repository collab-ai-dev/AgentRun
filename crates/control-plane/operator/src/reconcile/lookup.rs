//! Which sandboxes a resource has: a whole list, or none.

use std::time::Duration;

use agentrun_api::models::Sandbox;

use crate::api::{ApiError, ApiResult, SandboxApi};

/// Pages a list has at most. A longer one is an error and never a short list.
pub const LIST_PAGES: usize = 1_024;

/// The longest a whole list takes.
pub const LIST_TIME: Duration = Duration::from_secs(30);

fn incomplete<T>(reason: String, retry_after: Option<Duration>) -> ApiResult<T> {
    Err(ApiError::Incomplete {
        reason,
        retry_after,
    })
}

/// Every sandbox of the tenant whose label `key` is `value`, as every node answered it. An error
/// means that nothing is known: not that a sandbox is missing.
pub async fn complete<A: SandboxApi>(api: &A, key: &str, value: &str) -> ApiResult<Vec<Sandbox>> {
    match tokio::time::timeout(LIST_TIME, walk(api, key, value)).await {
        Ok(list) => list,
        Err(_) => incomplete(format!("it took {} s", LIST_TIME.as_secs()), None),
    }
}

async fn walk<A: SandboxApi>(api: &A, key: &str, value: &str) -> ApiResult<Vec<Sandbox>> {
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..LIST_PAGES {
        let page = match api.list(key, value, cursor.as_deref()).await {
            Ok(page) => page,
            // The token is what is wrong, not the list.
            Err(error) if error.unauthorized() => return Err(error),
            Err(error) => return incomplete(error.to_string(), Some(error.requeue())),
        };
        // The list was asked to fail instead. A server that does not know how answers these.
        if page.unreached_nodes > 0 || page.anchors_unread {
            let missing = match page.anchors_unread {
                true => "the archived sandboxes were not read".to_owned(),
                false => format!("{} nodes did not answer", page.unreached_nodes),
            };
            return incomplete(missing, None);
        }
        // Nor is another label's sandbox taken from a server that does not know the filter.
        let ours = |s: &Sandbox| s.labels.get(key).is_some_and(|v| v == value);
        out.extend(page.sandboxes.into_iter().filter(ours));
        match page.next_cursor {
            None => return Ok(out),
            Some(next) if cursor.as_ref() == Some(&next) => {
                return incomplete("a page leads to itself".to_owned(), None);
            }
            next => cursor = next,
        }
    }
    incomplete(format!("it has more than {LIST_PAGES} pages"), None)
}

/// Whether `sandbox` is what a create of `template` with this size makes. Labels are the tenant's
/// to set, so another sandbox may carry a resource's. The size says nothing of a sandbox that may
/// be resized.
pub(super) fn is_made_of(
    sandbox: &Sandbox,
    template: &str,
    vcpus: Option<u32>,
    mem_mib: Option<u64>,
) -> bool {
    let version_of = |name: &str| {
        sandbox
            .template
            .strip_prefix(name)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('@'))
    };
    let may_be_resized = sandbox.vcpus_resize.is_some() || sandbox.mem_resize.is_some();
    version_of(template)
        && (may_be_resized
            || (vcpus.is_none_or(|n| n == sandbox.vcpus)
                && mem_mib.is_none_or(|n| n == sandbox.mem_mib)))
}

/// Takes the one sandbox that stays out of `found`: the one `known`, else the oldest that runs,
/// else the oldest, and of two as old the one with the lower ID.
pub(super) fn keep(found: &mut Vec<Sandbox>, known: Option<&str>) -> Option<Sandbox> {
    let rank = |s: &Sandbox| {
        (
            Some(s.sandbox_id.as_str()) != known,
            s.state != agentrun_api::models::SandboxState::Running,
            s.created_at_ms,
        )
    };
    let at = (0..found.len()).min_by(|&a, &b| {
        let (a, b) = (&found[a], &found[b]);
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.sandbox_id.cmp(&b.sandbox_id))
    })?;
    Some(found.swap_remove(at))
}

#[cfg(test)]
#[path = "lookup.test.rs"]
mod tests;
