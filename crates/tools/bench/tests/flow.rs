#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::Command;

use serde_json::Value;

// The codec cases' own binary: `agentrun-bench` is the levels bench.
const BIN: &str = env!("CARGO_BIN_EXE_agentrun-bench-crc");

fn run(args: &[&str]) -> (std::process::ExitStatus, String, String) {
    let output = Command::new(BIN).args(args).output().unwrap();
    (
        output.status,
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

fn number(value: &Value) -> f64 {
    value
        .as_f64()
        .unwrap_or_else(|| panic!("{value} is not a number"))
}

#[test]
fn the_codec_flow_check_writes_a_complete_report() {
    let (status, stdout, stderr) = run(&[
        "--case",
        "codecs-crc",
        "--samples",
        "3",
        "--warmup",
        "1",
        "--sizes",
        "4096,65536",
        "--commit",
        "0123456789abcdef",
    ]);
    assert!(status.success(), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();

    // A test build on any host decides nothing.
    assert_eq!(report["report_version"], 1);
    assert_eq!(report["authority"], "not_authoritative");
    let reasons = report["authority_reasons"].as_array().unwrap();
    assert!(reasons.iter().any(|r| r == "a debug build"), "{reasons:?}");
    if cfg!(target_os = "macos") {
        assert!(reasons.iter().any(|r| r == "the host is not Linux"));
    }

    assert_eq!(report["commit"], "0123456789abcdef");
    let build = &report["build"];
    assert_eq!(build["profile"], "debug");
    assert_eq!(build["binary_sha256"].as_str().unwrap().len(), 64);
    assert!(build["allocator"].is_string());
    assert!(build["version"].is_string());

    let host = &report["host"];
    for key in [
        "os",
        "arch",
        "cpu_model",
        "memory_bytes",
        "kernel",
        "nested_guest",
    ] {
        assert!(host.get(key).is_some(), "host lacks {key}");
    }
    assert!(host["cores"].as_u64().unwrap() >= 1);
    assert_eq!(host["shared"], true);
    assert_eq!(host["attested_exclusive"], false);

    for key in [
        "start",
        "end",
        "cpu_some_stall_ratio",
        "io_some_stall_ratio",
    ] {
        assert!(
            report["pressure"].get(key).is_some(),
            "pressure lacks {key}"
        );
    }
    assert!(report["other_runs"]["checked"].is_boolean());
    assert!(report["started_at"].as_str().unwrap().ends_with('Z'));
    assert!(report["ended_at"].as_str().unwrap().ends_with('Z'));
    assert!(number(&report["wall_seconds"]) > 0.0);

    let configuration = &report["configuration"];
    assert_eq!(configuration["population"]["samples"], 3);
    assert_eq!(configuration["population"]["warmup"], 1);
    assert_eq!(configuration["sizes"], serde_json::json!([4096, 65536]));
    assert_eq!(configuration["cases"], serde_json::json!(["codecs-crc"]));
    assert!(!configuration["argv"].as_array().unwrap().is_empty());

    assert_eq!(report["failures"], serde_json::json!([]));
    let results = report["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    let result = &results[0];
    assert_eq!(result["case"], "Codecs, CRC");
    assert_eq!(result["id"], "codecs-crc");
    assert_eq!(result["flow_check"], true);
    assert_eq!(result["concurrency"], 1);
    assert_eq!(result["host_key"].as_str().unwrap().len(), 64);
    assert!(result["facts"]["cpu_crc32c_instructions"].is_string());

    let cells = result["cells"].as_array().unwrap();
    let labels: Vec<&str> = cells.iter().map(|c| c["label"].as_str().unwrap()).collect();
    assert_eq!(
        labels,
        vec![
            "crc32c 4 KiB",
            "crc32c by instruction 4 KiB",
            "lz4 compress 4 KiB",
            "lz4 decompress 4 KiB",
            "crc32c 64 KiB",
            "crc32c by instruction 64 KiB",
            "lz4 compress 64 KiB",
            "lz4 decompress 64 KiB",
        ]
    );
    for cell in cells {
        let nanos = &cell["nanos_per_op"];
        let (min, p50, p90, p99, max) = (
            number(&nanos["min"]),
            number(&nanos["p50"]),
            number(&nanos["p90"]),
            number(&nanos["p99"]),
            number(&nanos["max"]),
        );
        assert!(
            0.0 < min && min <= p50 && p50 <= p90 && p90 <= p99 && p99 <= max,
            "{cell}"
        );
        assert!(number(&nanos["mean"]) > 0.0);
        assert!(number(&cell["mib_per_sec_p50"]) > 0.0);
        assert!(cell["iterations_per_sample"].as_u64().unwrap() >= 1);
        let bytes = cell["bytes"].as_u64().unwrap();
        assert!(bytes == 4096 || bytes == 65536);
        if cell["operation"].as_str().unwrap().starts_with("crc32c") {
            assert!(cell["ratio"].is_null());
        } else {
            let ratio = number(&cell["ratio"]);
            assert!(ratio > 0.0 && ratio < 1.0, "{cell}");
        }
    }
}

#[test]
fn require_authoritative_fails_a_run_that_does_not_count() {
    let (status, stdout, stderr) = run(&[
        "--samples",
        "1",
        "--warmup",
        "0",
        "--sizes",
        "1024",
        "--commit",
        "x",
        "--require-authoritative",
    ]);
    assert!(!status.success());
    assert!(stderr.contains("does not count"), "{stderr}");
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["authority"], "not_authoritative");
}

#[test]
fn the_list_names_every_case_and_an_unknown_case_is_refused() {
    let (status, stdout, _) = run(&["--list"]);
    assert!(status.success());
    assert_eq!(stdout, "codecs-crc\tCodecs, CRC\n");

    let (status, stdout, stderr) = run(&["--case", "nope"]);
    assert!(!status.success());
    assert!(stdout.is_empty());
    assert!(stderr.contains("no case has the ID `nope`"), "{stderr}");
}

#[test]
fn the_report_goes_to_a_file_when_asked() {
    let dir = std::env::temp_dir().join(format!("agentrun-bench-flow-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("report.json");
    let (status, stdout, stderr) = run(&[
        "--samples",
        "1",
        "--warmup",
        "0",
        "--sizes",
        "2048",
        "--commit",
        "x",
        "--output",
        path.to_str().unwrap(),
    ]);
    assert!(status.success(), "{stderr}");
    assert!(stdout.is_empty());
    let report: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    // One size of each operation: the checksum two ways, and LZ4 both ways.
    assert_eq!(report["results"][0]["cells"].as_array().unwrap().len(), 4);
    std::fs::remove_dir_all(&dir).unwrap();
}
