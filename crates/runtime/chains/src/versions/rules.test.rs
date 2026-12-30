use super::*;

fn version(sequence: u64, source: VersionSource) -> VersionFacts {
    VersionFacts {
        sequence,
        source,
        keep: false,
        uploading: false,
        has_root: false,
        has_data: true,
        taken_at_ms: sequence * 1_000,
    }
}

/// Calls of the tenant with the numbers `from` down to 1, newest first.
fn calls(from: u64) -> Vec<VersionFacts> {
    (1..=from)
        .rev()
        .map(|sequence| version(sequence, VersionSource::Call))
        .collect()
}

fn last(last: u32) -> impl Fn(VersionSource) -> SourceRules {
    move |_| SourceRules {
        last: Some(last),
        within_ms: None,
    }
}

#[test]
fn the_count_of_a_source_holds_its_newest() {
    let stays = which_stay(&calls(4), last(2));
    assert_eq!(stays, [Stay::Newest, Stay::Count, Stay::Goes, Stay::Goes]);
    assert_eq!(which_stay(&calls(1), last(0)), [Stay::Newest]);
    assert!(which_stay(&[], last(1)).is_empty());
    assert!(Stay::Count.stays() && !Stay::Goes.stays());
}

#[test]
fn a_kept_version_and_one_on_its_way_stay_and_take_no_place() {
    let mut versions = calls(5);
    versions[1].keep = true;
    versions[2].uploading = true;
    let stays = which_stay(&versions, last(2));
    assert_eq!(
        stays,
        [
            Stay::Newest,
            Stay::Keep,
            Stay::Uploading,
            Stay::Count,
            Stay::Goes
        ]
    );
    // A kept newest leaves both places of the count to the versions below it.
    let mut versions = calls(4);
    versions[0].keep = true;
    assert_eq!(
        which_stay(&versions, last(2)),
        [Stay::Newest, Stay::Count, Stay::Count, Stay::Goes]
    );
}

#[test]
fn the_time_of_a_source_is_counted_back_from_the_newest_version() {
    let rules = |_| SourceRules {
        last: Some(1),
        within_ms: Some(2_000),
    };
    assert_eq!(
        which_stay(&calls(5), rules),
        [Stay::Newest, Stay::Time, Stay::Time, Stay::Goes, Stay::Goes]
    );
}

#[test]
fn a_source_with_no_rule_loses_nothing_to_the_rules() {
    let stays = which_stay(&calls(3), |_| SourceRules::default());
    assert_eq!(stays, [Stay::Newest, Stay::NoRule, Stay::NoRule]);
}

#[test]
fn the_only_version_of_a_disk_stays_under_every_rule() {
    let mut versions = calls(4);
    versions[3].has_root = true;
    versions[3].has_data = false;
    assert_eq!(
        which_stay(&versions, last(1)),
        [Stay::Newest, Stay::Goes, Stay::Goes, Stay::Newest]
    );
}

#[test]
fn each_source_has_rules_of_its_own() {
    let mut versions = calls(6);
    for place in [1, 3, 5] {
        versions[place].source = VersionSource::Schedule;
    }
    let rules = |source| match source {
        VersionSource::Call => SourceRules {
            last: Some(3),
            within_ms: None,
        },
        VersionSource::Schedule => SourceRules {
            last: Some(1),
            within_ms: None,
        },
    };
    assert_eq!(
        which_stay(&versions, rules),
        [
            Stay::Newest,
            Stay::Count,
            Stay::Count,
            Stay::Goes,
            Stay::Count,
            Stay::Goes
        ]
    );
}
