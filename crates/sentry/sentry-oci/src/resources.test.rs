use super::*;

fn res(json: &str) -> Resources {
    serde_json::from_str(json).unwrap()
}

fn writes(json: &str) -> Vec<(String, String)> {
    plan(&res(json))
        .unwrap()
        .into_iter()
        .map(|w| (w.file, w.value))
        .collect()
}

fn w(file: &str, value: &str) -> (String, String) {
    (file.to_owned(), value.to_owned())
}

#[test]
fn kubernetes_conversions() {
    let got = writes(
        r#"{"memory":{"limit":536870912},"cpu":{"shares":512,"quota":50000,"period":100000},
            "blockIO":{"weight":500},"pids":{"limit":100}}"#,
    );
    assert_eq!(
        got,
        vec![
            w("memory.max", "536870912"),
            w("memory.high", "503316480"),
            w("cpu.weight", "20"),
            w("cpu.max", "50000 100000"),
            w("pids.max", "100"),
            w("io.weight", "default 4950"),
        ]
    );
}

#[test]
fn minus_one_and_zero_become_max() {
    let got = writes(
        r#"{"memory":{"limit":-1,"reservation":-1,"swap":0},"cpu":{"quota":0,"period":50000},"pids":{"limit":0}}"#,
    );
    assert_eq!(
        got,
        vec![
            w("memory.low", "max"),
            w("memory.max", "max"),
            w("memory.high", "max"),
            w("memory.swap.max", "max"),
            w("cpu.max", "max 50000"),
            w("pids.max", "max"),
        ]
    );
    assert_eq!(
        writes(r#"{"pids":{"limit":-1}}"#),
        vec![w("pids.max", "max")]
    );
    assert_eq!(
        writes(r#"{"cpu":{"quota":-1}}"#),
        vec![w("cpu.max", "max 100000")]
    );
    assert_eq!(writes(r#"{"cpu":{"quota":0,"period":0}}"#), vec![]);
    assert_eq!(writes(r#"{"memory":{"limit":0}}"#), vec![]);
}

#[test]
fn a_specs_own_memory_high_leaves_the_rules_write_out() {
    let got = writes(
        r#"{"memory":{"limit":1048576},"unified":{"memory.high":"900000","io.max":"8:0 rbps=1"}}"#,
    );
    assert_eq!(
        got,
        vec![
            w("memory.max", "1048576"),
            w("io.max", "8:0 rbps=1"),
            w("memory.high", "900000"),
        ]
    );
}

#[test]
fn swap_counts_memory_plus_swap() {
    assert_eq!(
        writes(r#"{"memory":{"limit":100,"swap":300}}"#),
        vec![
            w("memory.max", "100"),
            w("memory.high", "94"),
            w("memory.swap.max", "200")
        ]
    );
    assert_eq!(
        writes(r#"{"memory":{"limit":100,"swap":-1}}"#),
        vec![
            w("memory.max", "100"),
            w("memory.high", "94"),
            w("memory.swap.max", "max")
        ]
    );
    let zero = plan(&res(r#"{"memory":{"limit":100,"swap":100}}"#)).unwrap();
    assert!(zero.last().unwrap().skips_when_missing());
    assert!(plan(&res(r#"{"memory":{"limit":200,"swap":100}}"#)).is_err());
    assert!(plan(&res(r#"{"memory":{"swap":100}}"#)).is_err());
    assert!(plan(&res(r#"{"memory":{"limit":-1,"swap":100}}"#)).is_err());
}

#[test]
fn cpu_weights_clamp() {
    assert_eq!(
        writes(r#"{"cpu":{"shares":2}}"#),
        vec![w("cpu.weight", "1")]
    );
    assert_eq!(
        writes(r#"{"cpu":{"shares":1}}"#),
        vec![w("cpu.weight", "1")]
    );
    assert_eq!(
        writes(r#"{"cpu":{"shares":262144}}"#),
        vec![w("cpu.weight", "10000")]
    );
    assert_eq!(
        writes(r#"{"cpu":{"shares":1024}}"#),
        vec![w("cpu.weight", "39")]
    );
    assert_eq!(
        writes(r#"{"blockIO":{"weight":10}}"#),
        vec![w("io.weight", "default 1")]
    );
    assert_eq!(
        writes(r#"{"blockIO":{"weight":1000}}"#),
        vec![w("io.weight", "default 10000")]
    );
    assert_eq!(
        writes(r#"{"cpu":{"cpus":"0-1","mems":"0","burst":5,"idle":1}}"#),
        vec![
            w("cpu.max.burst", "5"),
            w("cpu.idle", "1"),
            w("cpuset.cpus", "0-1"),
            w("cpuset.mems", "0"),
        ]
    );
}

#[test]
fn the_refusals_name_their_property() {
    let cases = [
        (
            r#"{"hugepageLimits":[{"pageSize":"2MB","limit":1}]}"#,
            "hugepageLimits",
        ),
        (r#"{"rdma":{"mlx":{"hcaHandles":1}}}"#, "rdma"),
        (r#"{"network":{"classID":1}}"#, "network"),
        (
            r#"{"memory":{"disableOOMKiller":true}}"#,
            "disableOOMKiller",
        ),
        (r#"{"memory":{"swappiness":60}}"#, "swappiness"),
        (r#"{"cpu":{"realtimeRuntime":5}}"#, "realtimeRuntime"),
        (r#"{"cpu":{"realtimePeriod":5}}"#, "realtimePeriod"),
        (
            r#"{"blockIO":{"weightDevice":[{"major":8,"minor":0,"weight":10}]}}"#,
            "weightDevice",
        ),
        (
            r#"{"blockIO":{"throttleReadBpsDevice":[{"major":8,"minor":0,"rate":10}]}}"#,
            "throttleReadBpsDevice",
        ),
        (r#"{"unified":{"a/b.c":"1"}}"#, "a/b.c"),
        (r#"{"unified":{".x":"1"}}"#, ".x"),
        (r#"{"unified":{"nodot":"1"}}"#, "nodot"),
    ];
    for (json, name) in cases {
        let err = plan(&res(json)).unwrap_err();
        assert!(err.to_string().contains(name), "{err}");
    }
}

#[test]
fn accepted_properties_that_are_not_applied() {
    let got = writes(
        r#"{"devices":[{"allow":false,"access":"rwm"}],"memory":{"kernel":1,"kernelTCP":1,"useHierarchy":true,
            "checkBeforeUpdate":true,"swappiness":0,"disableOOMKiller":false},"blockIO":{"leafWeight":10,"weightDevice":[]},
            "hugepageLimits":[{"pageSize":"2MB","limit":0}],"rdma":{}}"#,
    );
    assert_eq!(got, vec![]);
}
