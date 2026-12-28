//! Which versions stay: a pure function of the versions and the rules of their sources.

/// Who asked for a version. The rules are given for each source, so a schedule on the node would
/// bring a second set beside the tenant's calls.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum VersionSource {
    /// A call of the tenant.
    Call,
    /// A schedule of the node.
    Schedule,
}

/// The rules of one source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SourceRules {
    /// How many of the newest versions of this source stay.
    pub last: Option<u32>,
    /// How long before the newest version of all a version of this source stays.
    pub within_ms: Option<u64>,
}

/// What a version of a store is, for the rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionFacts {
    /// Its place in the list.
    pub sequence: u64,
    /// Who asked for it.
    pub source: VersionSource,
    /// Whether the tenant marked it to keep.
    pub keep: bool,
    /// Whether it is on its way to the origin.
    pub uploading: bool,
    /// Whether it has the root disk.
    pub has_root: bool,
    /// Whether it has the data disk.
    pub has_data: bool,
    /// When it was taken.
    pub taken_at_ms: u64,
}

/// Why a version stays, or that it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stay {
    /// It is the newest of all, or the newest that has one of the disks.
    Newest,
    /// The tenant marked it to keep.
    Keep,
    /// It is on its way to the origin.
    Uploading,
    /// It is among the newest that the count of its source holds.
    Count,
    /// It was taken inside the time of its source.
    Time,
    /// Its source has neither rule: nothing but the space drops it.
    NoRule,
    /// Nothing holds it: it goes at the next compaction.
    Goes,
}

impl Stay {
    /// Whether the version stays.
    pub fn stays(self) -> bool {
        !matches!(self, Stay::Goes)
    }
}

/// Why each version of `versions` (newest first) stays, with `rules` for each source. The newest
/// version of each disk stays under every rule: else many versions of the data disk would push
/// the only version of the root out.
pub fn which_stay(
    versions: &[VersionFacts],
    rules: impl Fn(VersionSource) -> SourceRules,
) -> Vec<Stay> {
    let newest_root = versions.iter().position(|version| version.has_root);
    let newest_data = versions.iter().position(|version| version.has_data);
    let newest_at_ms = versions.first().map_or(0, |version| version.taken_at_ms);
    let mut counted: std::collections::BTreeMap<VersionSource, u32> =
        std::collections::BTreeMap::new();
    let mut stays = Vec::with_capacity(versions.len());
    for (place, version) in versions.iter().enumerate() {
        let rules = rules(version.source);
        let newest = place == 0 || Some(place) == newest_root || Some(place) == newest_data;
        let stay = if newest {
            // It takes a place in the count, unless the tenant marked it to keep.
            if !version.keep {
                *counted.entry(version.source).or_default() += 1;
            }
            Stay::Newest
        } else if version.keep {
            Stay::Keep
        } else if version.uploading {
            Stay::Uploading
        } else {
            let count = counted.entry(version.source).or_default();
            if rules.last.is_some_and(|last| *count < last) {
                *count += 1;
                Stay::Count
            } else if rules
                .within_ms
                .is_some_and(|within| newest_at_ms.saturating_sub(version.taken_at_ms) <= within)
            {
                Stay::Time
            } else if rules.last.is_none() && rules.within_ms.is_none() {
                Stay::NoRule
            } else {
                Stay::Goes
            }
        };
        stays.push(stay);
    }
    stays
}

#[cfg(test)]
#[path = "rules.test.rs"]
mod tests;
