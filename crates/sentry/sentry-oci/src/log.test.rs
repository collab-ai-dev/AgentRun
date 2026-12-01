use super::*;

#[test]
fn both_forms_of_the_line() {
    let t = "2026-12-01T10:00:00.123456789Z";
    assert_eq!(
        line(LogFormat::Json, t, "container c1 does not exist"),
        "{\"level\":\"error\",\"msg\":\"container c1 does not exist\",\"time\":\"2026-12-01T10:00:00.123456789Z\"}\n"
    );
    assert_eq!(
        line(LogFormat::Text, t, "a \"b\"\nc"),
        "2026-12-01T10:00:00.123456789Z level=error msg=\"a \\\"b\\\"\\nc\"\n"
    );
}

#[test]
fn lines_are_appended() {
    let dir = tempfile::Builder::new().prefix("l").tempdir().unwrap();
    let path = dir.path().join("log.json");
    append(&path, LogFormat::Json, "one");
    append(&path, LogFormat::Json, "two");
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1]["msg"], "two");
    let time = lines[0]["time"].as_str().unwrap();
    assert_eq!(time.len(), "2026-12-01T10:00:00.123456789Z".len());
    assert!(time.ends_with('Z'));
}
