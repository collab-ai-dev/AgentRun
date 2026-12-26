use super::*;

const NONE: ArchiveTarget = ArchiveTarget::None;
const STORAGE: ArchiveTarget = ArchiveTarget::ObjectStorage;
const NODE_LOCAL: Option<PauseRetention> = Some(PauseRetention::NodeLocal);
const ARCHIVED: Option<PauseRetention> = Some(PauseRetention::Archived);

/// The values that a cell of the plan's table stands for.
fn values(cell: &str, any: &[Option<u64>]) -> Vec<Option<u64>> {
    match cell {
        "absent" => vec![None],
        "0" => vec![Some(0)],
        "N" => vec![Some(0), Some(5)],
        "N > 0" => vec![Some(600)],
        "any" => any.to_vec(),
        other => panic!("no value for {other:?}"),
    }
}

fn plan_of(ask: PauseAsk, policy: ArchivePolicy) -> Result<PausePlan, PublicCode> {
    pause_plan(ask, policy).map_err(|refused| refused.code())
}

/// The documented table and the function say the same, and each request has one row.
#[test]
fn every_row_of_the_plan() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/vectors/lifecycle/pause-plan.valid.json"
    );
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let mut seen = Vec::new();
    for row in &rows {
        let cell = |name: &str| row[name].as_str().unwrap();
        let retention = match cell("retention") {
            "absent" => None,
            "archived" => ARCHIVED,
            "node_local" => NODE_LOCAL,
            other => panic!("no retention {other:?}"),
        };
        let targets = match cell("target") {
            "any" => vec![NONE, STORAGE],
            "none" => vec![NONE],
            "object_storage" => vec![STORAGE],
            other => panic!("no target {other:?}"),
        };
        for target in targets {
            for asked in values(cell("archive_after_secs"), &[]) {
                for delay in values(cell("tenant_delay"), &[Some(0), Some(600)]) {
                    let after_secs = delay.unwrap();
                    let want = match cell("plan") {
                        "local" => Ok(PausePlan::Local),
                        "archived" => Ok(PausePlan::Archived),
                        "local_then_archive" => Ok(PausePlan::LocalThenArchive {
                            after_secs: asked.unwrap_or(after_secs),
                        }),
                        code => Err(code.parse().unwrap()),
                    };
                    let ask = PauseAsk {
                        retention,
                        archive_after_secs: asked,
                    };
                    let policy = ArchivePolicy { target, after_secs };
                    assert_eq!(plan_of(ask, policy), want, "{ask:?} under {policy:?}");
                    assert!(!seen.contains(&(ask, policy)), "two rows for {ask:?}");
                    seen.push((ask, policy));
                }
            }
        }
    }
    // Three retentions, no delay asked for or one of two, two targets, two delays of a tenant.
    assert_eq!(seen.len(), 3 * 3 * 2 * 2);
}

#[test]
fn a_node_is_never_asked_for_an_archive_with_a_delay() {
    for (plan, want) in [
        (PausePlan::Local, (PauseRetention::NodeLocal, None)),
        (PausePlan::Archived, (PauseRetention::Archived, None)),
        (
            PausePlan::LocalThenArchive { after_secs: 0 },
            (PauseRetention::NodeLocal, Some(0)),
        ),
    ] {
        assert_eq!(plan.of_node(), want);
    }
}

#[test]
fn a_run_carries_a_delay_of_nought() {
    let delay = |target, after_secs| ArchivePolicy { target, after_secs }.delay();
    assert_eq!(delay(STORAGE, 0), Some(0));
    assert_eq!(delay(STORAGE, 600), Some(600));
    assert_eq!(delay(NONE, 600), None);
}
