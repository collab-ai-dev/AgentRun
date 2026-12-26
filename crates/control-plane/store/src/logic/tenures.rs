//! Tenures: the cell's reap tenure and each origin's collector tenure, and the fence checks every
//! write a tenure makes carries.
//!
//! A claim locks the row: the incumbent with an unexpired lease renews, and only `lease_until`
//! moves; another holder's unexpired lease gives no lease; a vacant or expired lease starts a new
//! tenure with `fence + 1` (1 when the row is first inserted) and `observer_resumed_at = now`. A
//! holder that stops gives its tenure back: the lease ends at once, so nobody waits for it.

use agentrun_internal_api::models::{ReapLease, ReapLeaseClaim};

use crate::backend::{Lock, Row, Tx, Value};
use crate::error::{Refusal, Result, refuse};
use crate::schema::Table;

/// The prefix of a collector's tenure name.
pub const COLLECTOR_PREFIX: &str = "collector:";

/// One tenure as the store holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tenure {
    pub name: String,
    pub holder: String,
    pub fence: i64,
    pub lease_until: i64,
    pub observer_resumed_at: i64,
}

impl Tenure {
    fn from_row(row: &Row) -> Result<Self> {
        Ok(Tenure {
            name: row.text("name")?.to_owned(),
            holder: row.text("holder")?.to_owned(),
            fence: row.int("fence")?,
            lease_until: row.int("lease_until")?,
            observer_resumed_at: row.int("observer_resumed_at")?,
        })
    }

    fn row(&self) -> Result<Row> {
        Row::new(
            Table::Tenures,
            vec![
                Value::text(&self.name),
                Value::text(&self.holder),
                Value::Int(self.fence),
                Value::Int(self.lease_until),
                Value::Int(self.observer_resumed_at),
            ],
        )
    }

    /// The tenure as the answer of a claim that was given it, or was not.
    pub fn lease(&self, granted: bool) -> ReapLease {
        ReapLease {
            cell_id: self.name.clone(),
            granted,
            holder: self.holder.clone(),
            fence: u64::try_from(self.fence).unwrap_or(0),
            lease_until: self.lease_until,
            observer_resumed_at: self.observer_resumed_at,
        }
    }
}

/// Claims or renews a tenure, or gives it back.
pub fn claim(tx: &mut dyn Tx, name: &str, claim: &ReapLeaseClaim) -> Result<ReapLease> {
    if claim.holder.is_empty() {
        return refuse(Refusal::InvalidRequest, "a tenure's holder is empty");
    }
    let row = tx.get(Table::Tenures, &[Value::text(name)], Lock::Update)?;
    let now = tx.now_ms()?;
    let ttl_ms = i64::try_from(claim.lease_ttl_secs)
        .unwrap_or(i64::MAX)
        .saturating_mul(1000);
    let until = now.saturating_add(ttl_ms);
    let current = row.as_ref().map(Tenure::from_row).transpose()?;
    if claim.release == Some(true) {
        let Some(mut held) = current else {
            return refuse(
                Refusal::LifecycleConflict,
                format!("no tenure {name} is held"),
            );
        };
        if held.holder == claim.holder && held.lease_until > now {
            held.lease_until = now;
            tx.update(&held.row()?)?;
        }
        return Ok(held.lease(false));
    }
    let next = match current {
        Some(t) if t.lease_until > now && t.holder == claim.holder => Tenure {
            lease_until: until.max(t.lease_until),
            ..t
        },
        Some(t) if t.lease_until > now => return Ok(t.lease(false)),
        Some(t) => Tenure {
            name: name.to_owned(),
            holder: claim.holder.clone(),
            fence: t.fence.saturating_add(1),
            lease_until: until,
            observer_resumed_at: now,
        },
        None => Tenure {
            name: name.to_owned(),
            holder: claim.holder.clone(),
            fence: 1,
            lease_until: until,
            observer_resumed_at: now,
        },
    };
    if row.is_some() {
        tx.update(&next.row()?)?;
    } else {
        tx.insert(&next.row()?)?;
    }
    Ok(next.lease(true))
}

/// Checks a fence a write carries against the current tenure, locked shared: the fence must be
/// the tenure's and its lease unexpired at the transaction's time. `holder`, when the write names
/// one, must be the tenure's holder.
pub fn check_fence(
    tx: &mut dyn Tx,
    name: &str,
    fence: u64,
    holder: Option<&str>,
) -> Result<Tenure> {
    let fence = i64::try_from(fence).unwrap_or(-1);
    let row = tx.get(Table::Tenures, &[Value::text(name)], Lock::Share)?;
    let Some(row) = row else {
        return refuse(
            Refusal::LifecycleConflict,
            format!("no tenure {name} is held"),
        );
    };
    let tenure = Tenure::from_row(&row)?;
    let now = tx.now_ms()?;
    if tenure.fence != fence {
        return refuse(
            Refusal::LifecycleConflict,
            format!(
                "fence {fence} is not tenure {name}'s current fence {}",
                tenure.fence
            ),
        );
    }
    if tenure.lease_until <= now {
        return refuse(
            Refusal::LifecycleConflict,
            format!("tenure {name}'s lease has passed"),
        );
    }
    if let Some(holder) = holder
        && holder != tenure.holder
    {
        return refuse(
            Refusal::LifecycleConflict,
            format!("{holder} does not hold tenure {name}"),
        );
    }
    Ok(tenure)
}

#[cfg(test)]
#[path = "tenures.test.rs"]
mod tests;
