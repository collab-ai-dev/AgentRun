//! Tenant network policy catalogs: immutable normalized content (one row per tenant and digest),
//! tenant-owned named versions with a publication or retirement revision, an append-only change
//! log, and a per-tenant epoch and revision; and the sync a node or an API server reads them by.

use agentrun_internal_api::models::{
    NetworkPolicyCursor, NetworkPolicyDocument, NetworkPolicyMetadata, NetworkPolicyRecord,
    NetworkPolicyReference, NetworkPolicySyncMode, NetworkPolicySyncRequest,
    NetworkPolicySyncResponse, NetworkPolicyVersionState,
};
use agentrun_network_policy::CanonicalPolicy;

use super::{from_json, to_json};
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse, tell};
use crate::schema::Table;

/// Versions one tenant holds at most.
pub const VERSIONS_MAX: i64 = 10_000;
/// Contents one tenant holds at most.
pub const CONTENTS_MAX: i64 = 10_000;
/// Changes one tenant's log keeps at most.
pub const CHANGES_MAX: i64 = 100_000;

/// The content digest of a document: the digest of its canonical bytes.
pub fn digest_of(document: &NetworkPolicyDocument) -> Result<String> {
    let json = to_json("network policy", document)?;
    match CanonicalPolicy::from_json(json.as_bytes()) {
        Ok(policy) => Ok(policy.digest().to_string()),
        Err(e) => tell(
            Refusal::InvalidRequest,
            format!("the network policy is invalid: {e}"),
        ),
    }
}

/// Keeps a document's content for a tenant; answers its digest.
pub fn retain_content(
    tx: &mut dyn Tx,
    tenant_id: &str,
    document: &NetworkPolicyDocument,
) -> Result<String> {
    let digest = digest_of(document)?;
    let key = [Value::text(tenant_id), Value::text(&digest)];
    if tx
        .get(Table::NetworkPolicyContents, &key, Lock::Share)?
        .is_none()
    {
        let held = tx.count(
            Table::NetworkPolicyContents,
            &[Cond::Eq("tenant_id", Value::text(tenant_id))],
        )?;
        if held >= CONTENTS_MAX {
            return refuse(
                Refusal::QuotaExceeded,
                format!("a tenant holds at most {CONTENTS_MAX} policy contents"),
            );
        }
        tx.insert(&Row::new(
            Table::NetworkPolicyContents,
            vec![
                key[0].clone(),
                key[1].clone(),
                Value::text(to_json("network policy", document)?),
            ],
        )?)?;
    }
    Ok(digest)
}

struct Catalog {
    epoch: agentrun_identity::Uuid,
    revision: i64,
    floor: i64,
}

fn catalog(tx: &mut dyn Tx, tenant_id: &str, lock: Lock) -> Result<Option<(Catalog, Row)>> {
    let Some(row) = tx.get(
        Table::TenantNetworkCatalogs,
        &[Value::text(tenant_id)],
        lock,
    )?
    else {
        return Ok(None);
    };
    let epoch = super::uuid_text("catalog epoch", row.text("epoch")?)?;
    Ok(Some((
        Catalog {
            epoch,
            revision: row.int("revision")?,
            floor: row.int("floor")?,
        },
        row,
    )))
}

/// The tenant's catalog row, locked; created on the tenant's first publication.
fn catalog_for_write(tx: &mut dyn Tx, tenant_id: &str) -> Result<(Catalog, Row)> {
    if tx
        .get(Table::Tenants, &[Value::text(tenant_id)], Lock::Share)?
        .is_none()
    {
        return refuse(Refusal::NotFound, format!("no tenant {tenant_id}"));
    }
    if let Some(found) = catalog(tx, tenant_id, Lock::Update)? {
        return Ok(found);
    }
    let epoch = agentrun_identity::Uuid::from_bytes(uuid::Uuid::new_v4().into_bytes());
    let row = Row::new(
        Table::TenantNetworkCatalogs,
        vec![
            Value::text(tenant_id),
            Value::text(epoch.to_string()),
            Value::Int(0),
            Value::Int(0),
        ],
    )?;
    tx.insert(&row)?;
    Ok((
        Catalog {
            epoch,
            revision: 0,
            floor: 0,
        },
        row,
    ))
}

fn state_text(state: NetworkPolicyVersionState) -> &'static str {
    match state {
        NetworkPolicyVersionState::Active => "active",
        NetworkPolicyVersionState::Retired => "retired",
        NetworkPolicyVersionState::Revoked => "revoked",
    }
}

fn state_of(text: &str) -> Result<NetworkPolicyVersionState> {
    Ok(match text {
        "active" => NetworkPolicyVersionState::Active,
        "retired" => NetworkPolicyVersionState::Retired,
        "revoked" => NetworkPolicyVersionState::Revoked,
        other => {
            return crate::error::invariant("network policy version", format!("state {other}"));
        }
    })
}

fn metadata_of(row: &Row, epoch: agentrun_identity::Uuid) -> Result<NetworkPolicyMetadata> {
    Ok(NetworkPolicyMetadata {
        tenant_id: row.text("tenant_id")?.to_owned(),
        reference: NetworkPolicyReference {
            policy_id: row.text("policy_id")?.to_owned(),
            version: row.text("version")?.to_owned(),
        },
        content_digest: row.text("digest")?.to_owned(),
        state: state_of(row.text("state")?)?,
        revision: u64::try_from(row.int("revision")?).unwrap_or(0),
        catalog_epoch: epoch,
    })
}

fn record_of(
    tx: &mut dyn Tx,
    row: &Row,
    epoch: agentrun_identity::Uuid,
) -> Result<NetworkPolicyRecord> {
    let metadata = metadata_of(row, epoch)?;
    let key = [
        Value::text(&metadata.tenant_id),
        Value::text(&metadata.content_digest),
    ];
    let Some(content) = tx.get(Table::NetworkPolicyContents, &key, Lock::None)? else {
        return crate::error::invariant("network policy version", "its content is missing");
    };
    Ok(NetworkPolicyRecord {
        metadata,
        document: from_json("network policy", content.text("body")?)?,
    })
}

fn version_key(tenant_id: &str, policy_id: &str, version: &str) -> [Value; 3] {
    [
        Value::text(tenant_id),
        Value::text(policy_id),
        Value::text(version),
    ]
}

/// Whether `reference` names an active version of the tenant, its row locked shared.
pub fn is_active(
    tx: &mut dyn Tx,
    tenant_id: &str,
    reference: &NetworkPolicyReference,
) -> Result<bool> {
    let key = version_key(tenant_id, &reference.policy_id, &reference.version);
    match tx.get(Table::NetworkPolicyVersions, &key, Lock::Share)? {
        Some(row) => Ok(state_of(row.text("state")?)? == NetworkPolicyVersionState::Active),
        None => Ok(false),
    }
}

/// Moves the catalog's revision and logs the change of one version.
fn log_change(
    tx: &mut dyn Tx,
    tenant_id: &str,
    catalog: &mut Catalog,
    mut catalog_row: Row,
    policy_id: &str,
    version: &str,
) -> Result<i64> {
    catalog.revision += 1;
    tx.insert(&Row::new(
        Table::NetworkPolicyChanges,
        vec![
            Value::text(tenant_id),
            Value::Int(catalog.revision),
            Value::text(policy_id),
            Value::text(version),
        ],
    )?)?;
    let floor = catalog.revision - CHANGES_MAX;
    if floor > catalog.floor {
        tx.delete_where(
            Table::NetworkPolicyChanges,
            &[
                Cond::Eq("tenant_id", Value::text(tenant_id)),
                Cond::Le("revision", Value::Int(floor)),
            ],
        )?;
        catalog.floor = floor;
    }
    catalog_row.set("revision", catalog.revision)?;
    catalog_row.set("floor", catalog.floor)?;
    tx.update(&catalog_row)?;
    Ok(catalog.revision)
}

/// Publishes an immutable version. The same content again answers the version; other content
/// under a published name is a conflict.
pub fn publish(
    tx: &mut dyn Tx,
    tenant_id: &str,
    policy_id: &str,
    version: &str,
    document: &NetworkPolicyDocument,
) -> Result<NetworkPolicyRecord> {
    let (mut catalog, catalog_row) = catalog_for_write(tx, tenant_id)?;
    let digest = digest_of(document)?;
    let key = version_key(tenant_id, policy_id, version);
    if let Some(row) = tx.get(Table::NetworkPolicyVersions, &key, Lock::Update)? {
        if row.text("digest")? == digest {
            return record_of(tx, &row, catalog.epoch);
        }
        return refuse(
            Refusal::LifecycleConflict,
            format!("{policy_id}@{version} is published with other content"),
        );
    }
    let held = tx.count(
        Table::NetworkPolicyVersions,
        &[Cond::Eq("tenant_id", Value::text(tenant_id))],
    )?;
    if held >= VERSIONS_MAX {
        return refuse(
            Refusal::QuotaExceeded,
            format!("a tenant holds at most {VERSIONS_MAX} policy versions"),
        );
    }
    retain_content(tx, tenant_id, document)?;
    let revision = log_change(tx, tenant_id, &mut catalog, catalog_row, policy_id, version)?;
    let row = Row::new(
        Table::NetworkPolicyVersions,
        vec![
            key[0].clone(),
            key[1].clone(),
            key[2].clone(),
            Value::text(&digest),
            Value::text(state_text(NetworkPolicyVersionState::Active)),
            Value::Int(revision),
        ],
    )?;
    tx.insert(&row)?;
    record_of(tx, &row, catalog.epoch)
}

/// Reads an exact version.
pub fn read(
    tx: &mut dyn Tx,
    tenant_id: &str,
    policy_id: &str,
    version: &str,
) -> Result<NetworkPolicyRecord> {
    let Some((catalog, _)) = catalog(tx, tenant_id, Lock::None)? else {
        return refuse(
            Refusal::NotFound,
            format!("no policy {policy_id}@{version}"),
        );
    };
    match tx.get(
        Table::NetworkPolicyVersions,
        &version_key(tenant_id, policy_id, version),
        Lock::None,
    )? {
        Some(row) => record_of(tx, &row, catalog.epoch),
        None => refuse(
            Refusal::NotFound,
            format!("no policy {policy_id}@{version}"),
        ),
    }
}

fn change_state(
    tx: &mut dyn Tx,
    tenant_id: &str,
    policy_id: &str,
    version: &str,
    to: NetworkPolicyVersionState,
) -> Result<NetworkPolicyRecord> {
    let (mut catalog, catalog_row) = catalog_for_write(tx, tenant_id)?;
    let key = version_key(tenant_id, policy_id, version);
    let Some(mut row) = tx.get(Table::NetworkPolicyVersions, &key, Lock::Update)? else {
        return refuse(
            Refusal::NotFound,
            format!("no policy {policy_id}@{version}"),
        );
    };
    let from = state_of(row.text("state")?)?;
    let moves = matches!(
        (from, to),
        (NetworkPolicyVersionState::Active, _)
            | (
                NetworkPolicyVersionState::Retired,
                NetworkPolicyVersionState::Revoked
            )
    );
    if moves {
        let revision = log_change(tx, tenant_id, &mut catalog, catalog_row, policy_id, version)?;
        row.set("state", state_text(to))?;
        row.set("revision", revision)?;
        tx.update(&row)?;
    }
    record_of(tx, &row, catalog.epoch)
}

/// Retires a version without changing existing bindings.
pub fn retire(
    tx: &mut dyn Tx,
    tenant_id: &str,
    policy_id: &str,
    version: &str,
) -> Result<NetworkPolicyRecord> {
    change_state(
        tx,
        tenant_id,
        policy_id,
        version,
        NetworkPolicyVersionState::Retired,
    )
}

/// Revokes a version; the API server closes or replaces every affected binding.
pub fn revoke(
    tx: &mut dyn Tx,
    tenant_id: &str,
    policy_id: &str,
    version: &str,
) -> Result<NetworkPolicyRecord> {
    change_state(
        tx,
        tenant_id,
        policy_id,
        version,
        NetworkPolicyVersionState::Revoked,
    )
}

/// Reads immutable content a tenant retains.
pub fn object(tx: &mut dyn Tx, tenant_id: &str, digest: &str) -> Result<NetworkPolicyDocument> {
    match tx.get(
        Table::NetworkPolicyContents,
        &[Value::text(tenant_id), Value::text(digest)],
        Lock::None,
    )? {
        Some(row) => from_json("network policy", row.text("body")?),
        None => refuse(Refusal::NotFound, format!("no policy content {digest}")),
    }
}

/// Synchronizes one tenant scope: a bounded baseline from a fixed watermark, then the changes
/// after it; and every required version.
pub fn sync(
    tx: &mut dyn Tx,
    request: &NetworkPolicySyncRequest,
) -> Result<NetworkPolicySyncResponse> {
    let limit = i64::try_from(request.limit).unwrap_or(128).clamp(1, 128);
    let catalog = catalog(tx, &request.tenant_id, Lock::None)?
        .map(|(c, _)| c)
        .unwrap_or(Catalog {
            epoch: agentrun_identity::Uuid::default(),
            revision: 0,
            floor: 0,
        });
    let current = request.cursor.as_ref().filter(|c| {
        c.tenant_id == request.tenant_id
            && c.epoch == catalog.epoch
            && (c.mode == NetworkPolicySyncMode::Baseline
                || i64::try_from(c.after).unwrap_or(i64::MAX) >= catalog.floor)
            && i64::try_from(c.after).unwrap_or(i64::MAX) <= catalog.revision
    });
    let reset = current.is_none();
    let mut cursor = current.cloned().unwrap_or(NetworkPolicyCursor {
        tenant_id: request.tenant_id.clone(),
        epoch: catalog.epoch,
        mode: NetworkPolicySyncMode::Baseline,
        after: 0,
        watermark: u64::try_from(catalog.revision).unwrap_or(0),
    });
    let mut changes = Vec::new();
    let has_more;
    match cursor.mode {
        NetworkPolicySyncMode::Baseline => {
            let after = i64::try_from(cursor.after).unwrap_or(0);
            let watermark = i64::try_from(cursor.watermark).unwrap_or(0);
            let rows = tx.select(
                &Select::from(Table::NetworkPolicyVersions)
                    .when(Cond::Eq("tenant_id", Value::text(&request.tenant_id)))
                    .when(Cond::Gt("revision", Value::Int(after)))
                    .when(Cond::Le("revision", Value::Int(watermark)))
                    .asc("revision")
                    .limit(limit + 1),
            )?;
            has_more = rows.len() as i64 > limit;
            for row in rows.iter().take(usize::try_from(limit).unwrap_or(128)) {
                changes.push(metadata_of(row, catalog.epoch)?);
            }
            if let Some(last) = changes.last() {
                cursor.after = last.revision;
            }
            if !has_more {
                cursor.mode = NetworkPolicySyncMode::Changes;
                cursor.after = cursor.watermark;
            }
        }
        NetworkPolicySyncMode::Changes => {
            let after = i64::try_from(cursor.after).unwrap_or(0);
            cursor.watermark = u64::try_from(catalog.revision).unwrap_or(0);
            let rows = tx.select(
                &Select::from(Table::NetworkPolicyChanges)
                    .when(Cond::Eq("tenant_id", Value::text(&request.tenant_id)))
                    .when(Cond::Gt("revision", Value::Int(after)))
                    .asc("revision")
                    .limit(limit + 1),
            )?;
            has_more = rows.len() as i64 > limit;
            for row in rows.iter().take(usize::try_from(limit).unwrap_or(128)) {
                let key = version_key(
                    &request.tenant_id,
                    row.text("policy_id")?,
                    row.text("version")?,
                );
                cursor.after = u64::try_from(row.int("revision")?).unwrap_or(cursor.after);
                if let Some(version) = tx.get(Table::NetworkPolicyVersions, &key, Lock::None)? {
                    let metadata = metadata_of(&version, catalog.epoch)?;
                    changes.retain(|m: &NetworkPolicyMetadata| m.reference != metadata.reference);
                    changes.push(metadata);
                }
            }
        }
    }
    let mut required = Vec::new();
    for reference in &request.required {
        let key = version_key(&request.tenant_id, &reference.policy_id, &reference.version);
        if let Some(row) = tx.get(Table::NetworkPolicyVersions, &key, Lock::None)?
            && row.text("state")? != state_text(NetworkPolicyVersionState::Revoked)
        {
            required.push(record_of(tx, &row, catalog.epoch)?);
        }
    }
    Ok(NetworkPolicySyncResponse {
        cursor,
        has_more,
        reset,
        changes,
        required,
    })
}

#[cfg(test)]
#[path = "network.test.rs"]
mod tests;
