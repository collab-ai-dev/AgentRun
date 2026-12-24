//! Tenants, their policies and their warm profiles, and the policy snapshot every API server polls.

use std::convert::Infallible;

use agentrun_domain::TemplatePin;
use agentrun_identity::TenantId;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    StoreWarmFailureRecord, StoreWarmProfile, StoreWarmProfileSet, TenantPolicy,
    TenantPolicySnapshot, TenantRecord, TenantRegistration, WarmFailure, WarmSource,
    WarmTemplateKind, WarmTemplateView,
};
use ahash::AHashSet;

use super::{from_json, network, templates, to_json};
use crate::backend::{Cond, Horizon, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse, tell};
use crate::policy::{self, Change};
use crate::schema::Table;

/// Warm profiles one tenant holds at most.
pub const WARM_PROFILES_MAX: i64 = 8;

/// Draws of a tenant ID before a registration fails closed.
const TENANT_ID_DRAWS: usize = 8;

/// A tenant registration's answer: whether the name was new.
#[derive(Clone, Debug, PartialEq)]
pub struct Registered {
    pub record: TenantRecord,
    pub created: bool,
}

fn record_of(row: &Row) -> Result<TenantRecord> {
    Ok(TenantRecord {
        tenant_id: row.text("tenant_id")?.to_owned(),
        name: row.text("name")?.to_owned(),
        created_at: row.int("created_at")?,
    })
}

/// A tenant ID from random bytes: the first 42 bits of a random UUID, which hold neither its
/// version nor its variant.
fn draw_tenant_id() -> Option<TenantId> {
    let word = || {
        let bytes = uuid::Uuid::new_v4().into_bytes();
        let mut word = [0u8; 8];
        word.copy_from_slice(&bytes[..8]);
        Ok::<_, Infallible>(u64::from_be_bytes(word) >> 22)
    };
    TenantId::draw(word).unwrap_or(None)
}

/// Registers a tenant by name, or answers the tenant the name already has.
pub fn register(tx: &mut dyn Tx, request: &TenantRegistration) -> Result<Registered> {
    register_drawn(tx, request, draw_tenant_id)
}

fn register_drawn(
    tx: &mut dyn Tx,
    request: &TenantRegistration,
    mut draw: impl FnMut() -> Option<TenantId>,
) -> Result<Registered> {
    let existing = tx.select(
        &Select::from(Table::Tenants)
            .when(Cond::Eq("name", Value::text(&request.name)))
            .lock(Lock::Share),
    )?;
    if let Some(row) = existing.first() {
        return Ok(Registered {
            record: record_of(row)?,
            created: false,
        });
    }
    let now = tx.now_ms()?;
    for _ in 0..TENANT_ID_DRAWS {
        let Some(id) = draw() else { break };
        let id = id.to_string();
        if tx
            .get(Table::Tenants, &[Value::text(&id)], Lock::Share)?
            .is_some()
        {
            continue;
        }
        let record = TenantRecord {
            tenant_id: id,
            name: request.name.clone(),
            created_at: now,
        };
        tx.insert(&Row::new(
            Table::Tenants,
            vec![
                Value::text(&record.tenant_id),
                Value::text(&record.name),
                Value::Int(now),
                Value::Int(0),
            ],
        )?)?;
        return Ok(Registered {
            record,
            created: true,
        });
    }
    refuse(
        Refusal::LifecycleConflict,
        "no free tenant ID was drawn; the registration fails closed",
    )
}

fn lock_tenant(tx: &mut dyn Tx, tenant_id: &str) -> Result<Row> {
    match tx.get(Table::Tenants, &[Value::text(tenant_id)], Lock::Update)? {
        Some(row) => Ok(row),
        None => refuse(Refusal::NotFound, format!("no tenant {tenant_id}")),
    }
}

fn move_policy_stamp(tx: &mut dyn Tx, mut tenant: Row) -> Result<()> {
    let stamp = tx.stamp()?;
    tenant.set("policy_stamp", stamp)?;
    tx.update(&tenant)?;
    Ok(())
}

/// Refuses a network ceiling that names no active policy version: every create of the tenant
/// would be refused for it. The version's row is locked shared, so it is not revoked meanwhile.
fn check_ceiling(tx: &mut dyn Tx, policy: &TenantPolicy) -> Result<()> {
    let Some(ceiling) = &policy.network_ceiling else {
        return Ok(());
    };
    if network::is_active(tx, &policy.tenant_id, ceiling)? {
        return Ok(());
    }
    refuse(
        Refusal::InvalidRequest,
        format!(
            "network_ceiling names {}@{}, which is not an active policy version of the tenant",
            ceiling.policy_id, ceiling.version
        ),
    )
}

/// Sets a tenant's authoritative policy and moves the tenant's policy revision. A policy equal to
/// the stored one writes nothing, and one that would take a later epoch's decision back is
/// refused: every API server pushes what its own file names, and one of them may be behind.
pub fn put_policy(tx: &mut dyn Tx, new: &TenantPolicy) -> Result<TenantPolicy> {
    let tenant = lock_tenant(tx, &new.tenant_id)?;
    let held: Option<TenantPolicy> = tx
        .get(
            Table::TenantPolicies,
            &[Value::text(&new.tenant_id)],
            Lock::Update,
        )?
        .map(|row| row.text("body").and_then(|b| from_json("tenant policy", b)))
        .transpose()?;
    if let Some(held) = &held
        && policy::may_replace(held, new)? == Change::Nothing
    {
        return Ok(held.clone());
    }
    policy::check(new)?;
    // A ceiling the stored policy names already is not judged again: its version may have been
    // retired since, and that must not hold a revocation back.
    if held.as_ref().and_then(|held| held.network_ceiling.as_ref()) != new.network_ceiling.as_ref()
    {
        check_ceiling(tx, new)?;
    }
    let mut stored = new.clone();
    stored.updated_at = tx.now_ms()?;
    let row = Row::new(
        Table::TenantPolicies,
        vec![
            Value::text(&stored.tenant_id),
            Value::text(to_json("tenant policy", &stored)?),
        ],
    )?;
    if held.is_some() {
        tx.update(&row)?;
    } else {
        tx.insert(&row)?;
    }
    move_policy_stamp(tx, tenant)?;
    Ok(stored)
}

fn source_text(source: &WarmSource) -> Result<String> {
    to_json("warm source", source)
}

fn profile_of(row: &Row) -> Result<StoreWarmProfile> {
    let mut profile: StoreWarmProfile = from_json("warm profile", row.text("body")?)?;
    profile.last_failure = row
        .opt_text("last_failure")?
        .map(|t| from_json("warm failure", t))
        .transpose()?;
    profile.created_at = row.int("created_at")?;
    profile.updated_at = row.int("updated_at")?;
    Ok(profile)
}

fn profile_row(profile: &StoreWarmProfile) -> Result<Row> {
    let mut body = profile.clone();
    body.last_failure = None;
    Row::new(
        Table::WarmProfiles,
        vec![
            Value::text(&profile.tenant_id),
            Value::text(&profile.id),
            Value::text(source_text(&profile.source)?),
            Value::text(to_json("warm profile", &body)?),
            Value::opt_text(
                profile
                    .last_failure
                    .as_ref()
                    .map(|f| to_json("warm failure", f))
                    .transpose()?,
            ),
            Value::Int(profile.created_at),
            Value::Int(profile.updated_at),
        ],
    )
}

/// Sets one of a tenant's warm profiles. The budget of all the tenant's profiles is checked here,
/// in the writing transaction.
pub fn put_profile(
    tx: &mut dyn Tx,
    tenant_id: &str,
    profile_id: &str,
    set: &StoreWarmProfileSet,
) -> Result<StoreWarmProfile> {
    let tenant = lock_tenant(tx, tenant_id)?;
    let frozen = set.frozen_count.unwrap_or(0);
    if frozen > set.count {
        return refuse(
            Refusal::InvalidRequest,
            format!("frozen_count {frozen} exceeds count {}", set.count),
        );
    }
    let template = match &set.source {
        WarmSource::BootStart(start) => &start.template,
        WarmSource::WarmRestoreStart(start) => &start.template,
    };
    if TemplatePin::parse(template)
        .and_then(TemplatePin::registered)
        .is_err()
    {
        return tell(
            Refusal::InvalidRequest,
            "a warm profile's template is a registered one, named with its owner",
        );
    }
    let profiles = tx.select(
        &Select::from(Table::WarmProfiles)
            .when(Cond::Eq("tenant_id", Value::text(tenant_id)))
            .lock(Lock::Update),
    )?;
    let source = source_text(&set.source)?;
    let mut previous: Option<StoreWarmProfile> = None;
    let mut others: i64 = 0;
    for row in &profiles {
        let id = row.text("profile_id")?;
        if id == profile_id {
            previous = Some(profile_of(row)?);
            continue;
        }
        if row.text("source_text")? == source {
            return tell(
                Refusal::LifecycleConflict,
                format!("profile {id} already names this source"),
            );
        }
        others += i64::from(profile_of(row)?.count);
    }
    if previous.is_none() && profiles.len() as i64 >= WARM_PROFILES_MAX {
        return refuse(
            Refusal::QuotaExceeded,
            format!("a tenant holds at most {WARM_PROFILES_MAX} warm profiles"),
        );
    }
    let budget = i64::try_from(set.budget).unwrap_or(i64::MAX);
    let total = others + i64::from(set.count);
    let lowering = previous.as_ref().is_some_and(|p| set.count <= p.count);
    if total > budget && !lowering {
        return tell(
            Refusal::QuotaExceeded,
            format!("the profiles' counts ({total}) exceed the budget {budget}"),
        );
    }
    // A deployment tool sends what is there: that moves no reader, and what failed still fails.
    if let Some(held) = previous.as_ref().filter(|held| {
        held.source == set.source
            && held.count == set.count
            && held.frozen_count.unwrap_or(0) == frozen
            && held.network == set.network
    }) {
        return Ok(held.clone());
    }
    let now = tx.now_ms()?;
    let profile = StoreWarmProfile {
        tenant_id: tenant_id.to_owned(),
        id: profile_id.to_owned(),
        source: set.source.clone(),
        count: set.count,
        frozen_count: set.frozen_count,
        network: set.network.clone(),
        // What failed was another profile.
        last_failure: None,
        created_at: previous.as_ref().map_or(now, |p| p.created_at),
        updated_at: now,
    };
    super::conforms("warm profile", &profile)?;
    let row = profile_row(&profile)?;
    if previous.is_some() {
        tx.update(&row)?;
    } else {
        tx.insert(&row)?;
    }
    move_policy_stamp(tx, tenant)?;
    Ok(profile)
}

/// Removes one of a tenant's warm profiles; answers the profile removed.
pub fn delete_profile(
    tx: &mut dyn Tx,
    tenant_id: &str,
    profile_id: &str,
) -> Result<StoreWarmProfile> {
    let tenant = lock_tenant(tx, tenant_id)?;
    let key = [Value::text(tenant_id), Value::text(profile_id)];
    let Some(row) = tx.get(Table::WarmProfiles, &key, Lock::Update)? else {
        return refuse(Refusal::NotFound, format!("no warm profile {profile_id}"));
    };
    let profile = profile_of(&row)?;
    tx.delete(Table::WarmProfiles, &key)?;
    move_policy_stamp(tx, tenant)?;
    Ok(profile)
}

/// Records why the controller could not add to a profile's stock, or clears it. The same failure
/// again is no news and changes nothing, its time included: every reader of the policies reads the
/// cell's again at each change.
pub fn put_failure(
    tx: &mut dyn Tx,
    tenant_id: &str,
    profile_id: &str,
    record: &StoreWarmFailureRecord,
) -> Result<StoreWarmProfile> {
    let tenant = lock_tenant(tx, tenant_id)?;
    let key = [Value::text(tenant_id), Value::text(profile_id)];
    let Some(row) = tx.get(Table::WarmProfiles, &key, Lock::Update)? else {
        return refuse(Refusal::NotFound, format!("no warm profile {profile_id}"));
    };
    let mut profile = profile_of(&row)?;
    let mut failure = record.failure.clone();
    if let Some(f) = failure.as_mut()
        && f.message.len() > 512
    {
        let mut cut = 512;
        while !f.message.is_char_boundary(cut) {
            cut -= 1;
        }
        f.message.truncate(cut);
    }
    let told = |f: &Option<WarmFailure>| f.as_ref().map(|f| (f.reason, f.message.clone()));
    if told(&profile.last_failure) == told(&failure) {
        return Ok(profile);
    }
    profile.last_failure = failure;
    profile.updated_at = tx.now_ms()?;
    tx.update(&profile_row(&profile)?)?;
    move_policy_stamp(tx, tenant)?;
    Ok(profile)
}

/// The template a profile's source names, and which of its reads a take resolves.
fn profile_template(source: &WarmSource) -> (&str, WarmTemplateKind) {
    match source {
        WarmSource::BootStart(b) => (&b.template, WarmTemplateKind::Latest),
        WarmSource::WarmRestoreStart(r) => (&r.template, WarmTemplateKind::ReadySnapshot),
    }
}

/// The templates that warm profiles name, as owner and name.
pub type NamedTemplates = AHashSet<(String, String)>;

/// The highest policy stamp at or below `horizon`.
pub fn policy_stamp(tx: &mut dyn Tx, horizon: i64) -> Result<i64> {
    let ended = Cond::Le("policy_stamp", Value::Int(horizon));
    let highest = tx.max(Table::Tenants, "policy_stamp", &[ended])?;
    Ok(highest.unwrap_or(0))
}

/// The registered templates that the warm profiles name.
pub fn named_templates(tx: &mut dyn Tx) -> Result<NamedTemplates> {
    let mut named = NamedTemplates::default();
    for row in tx.select(&Select::from(Table::WarmProfiles))? {
        let profile = profile_of(&row)?;
        let (template, _) = profile_template(&profile.source);
        if let Some((owner, name)) = templates::name_of(template) {
            named.insert((owner.to_owned(), name.to_owned()));
        }
    }
    Ok(named)
}

/// The highest catalog mark after `after` and at or below `horizon` of one of `named`. Reads the
/// names written since `after`, however many names there are.
pub fn highest_mark(
    tx: &mut dyn Tx,
    named: &NamedTemplates,
    after: i64,
    horizon: i64,
) -> Result<Option<i64>> {
    if named.is_empty() {
        return Ok(None);
    }
    let written = Select::from(Table::TemplateNames)
        .when(Cond::Gt("stamp", Value::Int(after)))
        .when(Cond::Le("stamp", Value::Int(horizon)));
    let mut highest = None;
    for row in tx.select(&written)? {
        let name = (row.text("owner")?.to_owned(), row.text("name")?.to_owned());
        if named.contains(&name) {
            highest = highest.max(Some(row.int("stamp")?));
        }
    }
    Ok(highest)
}

/// The place of the policy feed and the template generation. The revision is the highest
/// policy stamp at or below the horizon, or the highest catalog mark of a template a profile
/// names, whichever is higher.
pub fn revision(tx: &mut dyn Tx) -> Result<(FeedMark, i64)> {
    let Horizon {
        epoch,
        stamp: horizon,
    } = tx.horizon()?;
    let policies = policy_stamp(tx, horizon)?;
    let generation = templates::generation(tx, horizon)?;
    let named = named_templates(tx)?;
    let mark = highest_mark(tx, &named, policies, horizon)?;
    let revision = u64::try_from(mark.unwrap_or(policies)).unwrap_or(0);
    Ok((FeedMark { epoch, revision }, generation))
}

/// Every tenant policy, warm profile and warm view under one revision, and the template
/// generation.
pub fn snapshot(tx: &mut dyn Tx) -> Result<TenantPolicySnapshot> {
    let (at, generation) = revision(tx)?;
    snapshot_at(tx, at, generation)
}

/// The snapshot, for a caller that read its place and the template generation in this
/// transaction.
pub fn snapshot_at(tx: &mut dyn Tx, at: FeedMark, generation: i64) -> Result<TenantPolicySnapshot> {
    let policies = tx
        .select(&Select::from(Table::TenantPolicies).asc("tenant_id"))?
        .iter()
        .map(|row| row.text("body").and_then(|b| from_json("tenant policy", b)))
        .collect::<Result<Vec<TenantPolicy>>>()?;
    let profiles = tx
        .select(
            &Select::from(Table::WarmProfiles)
                .asc("tenant_id")
                .asc("profile_id"),
        )?
        .iter()
        .map(profile_of)
        .collect::<Result<Vec<_>>>()?;
    let mut views: Vec<WarmTemplateView> = Vec::new();
    let mut seen = AHashSet::new();
    for profile in &profiles {
        let (template, kind) = profile_template(&profile.source);
        let latest = matches!(kind, WarmTemplateKind::Latest);
        if !seen.insert((profile.tenant_id.as_str(), template, latest)) {
            continue;
        }
        let record = templates::warm_read(tx, &profile.tenant_id, template, kind)?;
        views.push(WarmTemplateView {
            tenant_id: profile.tenant_id.clone(),
            template: template.to_owned(),
            kind,
            record,
        });
    }
    Ok(TenantPolicySnapshot {
        epoch: at.epoch,
        revision: at.revision,
        template_generation: u64::try_from(generation).unwrap_or(0),
        policies,
        warm_profiles: profiles,
        warm_templates: views,
    })
}

#[cfg(test)]
#[path = "tenants.test.rs"]
mod tests;
