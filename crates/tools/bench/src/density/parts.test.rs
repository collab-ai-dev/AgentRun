use serde_json::json;

use super::*;

fn report(arm: &str, worked: f64, kinds: Value) -> Value {
    json!({
        "bench": "density",
        "settings": {"arm": arm, "start": "restore", "templates": 1},
        "burst": {"backend": "firecracker", "usable": 10},
        "windows": [
            {"kind": "idle", "cost": {"leaf_mib": 34.0}},
            {"kind": "work", "cost": {"leaf_mib": 900.0}, "tally": {"kinds": {}}},
            {"kind": "work", "cost": {"leaf_mib": worked}, "tally": {"kinds": kinds}},
            {"kind": "quiet", "cost": {"leaf_mib": 165.0}},
        ],
        "faults": [],
    })
}

#[test]
fn each_run_is_a_line_with_its_last_window_of_each_sort() {
    let whole = report("all", 381.0, json!({"look": {"guest_us": {"p50": 11_300}}}));
    let mut without = report(
        "none",
        529.0,
        json!({
            "look": {"guest_us": {"p50": 11_600}}, "walk": {"guest_us": null}
        }),
    );
    without["faults"] = json!(["one"]);
    assert_eq!(
        table(&[whole, without]),
        "arm\tbackend\tstart\tsandboxes\ttemplates\tidle_mib\tworked_mib\trested_mib\tfaults\t\
         look_p50_ms\twalk_p50_ms\n\
         all\tfirecracker\trestore\t10\t1\t34.0\t381.0\t165.0\t0\t11.3\t-\n\
         none\tfirecracker\trestore\t10\t1\t34.0\t529.0\t165.0\t1\t11.6\t-\n"
    );
}

#[test]
fn another_bench_s_report_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("levels.json");
    std::fs::write(&path, json!({"bench": "levels"}).to_string()).unwrap();
    let reports = vec![path];
    assert!(parts(&PartsArgs { reports }).is_err());
}
