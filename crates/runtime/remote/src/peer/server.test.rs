use http::StatusCode;

use super::check_range;
use crate::peer::wire::{RangePriority, RangeRead, version};

fn read() -> RangeRead {
    RangeRead {
        version: version(),
        request_id: vec![1; 16],
        artifact_id: String::new(),
        manifest_digest: vec![2; 32],
        blob: "memory".into(),
        object: format!("sha256:{}", "03".repeat(32)),
        object_size: 1 << 20,
        first_chunk: 0,
        chunk_count: 4,
        offset: 0,
        length: 65_536,
        tenant_id: "t0a1b2c3".into(),
        ends: None,
        max_returned_bytes: 65_536,
        deadline_ms: 2_000,
        priority: RangePriority::Foreground as i32,
    }
}

#[test]
fn a_well_formed_range_read_passes_with_either_kind_of_name() {
    let mut read = read();
    let named = |read: &RangeRead| check_range(read, 4 << 20).map(|name| name.to_string());
    assert_eq!(named(&read), Ok(read.object.clone()));
    read.object = "uuid7:t0a1b2c3-0192f1c0a0b07000800000000000000a".into();
    assert_eq!(named(&read), Ok(read.object.clone()));
}

#[test]
fn the_semantic_refusals_are_bad_requests() {
    type Case = Box<dyn Fn(&mut RangeRead)>;
    let cases: Vec<Case> = vec![
        Box::new(|r| r.request_id.truncate(15)),
        Box::new(|r| r.object.truncate(70)),
        Box::new(|r| r.object.clear()),
        Box::new(|r| r.object = "../sha256".into()),
        Box::new(|r| r.object = "uuid7:t0a1b2c3-0192f1c0".into()),
        Box::new(|r| r.manifest_digest.truncate(31)),
        Box::new(|r| r.offset = (1 << 20) - 100),
        Box::new(|r| r.priority = 7),
        Box::new(|r| r.priority = RangePriority::Unspecified as i32),
        Box::new(|r| r.length = 0),
        Box::new(|r| r.max_returned_bytes = 100),
        Box::new(|r| r.version = None),
        Box::new(|r| r.artifact_id = "not an artifact".into()),
        Box::new(|r| {
            r.length = (4 << 20) + 1;
            r.max_returned_bytes = r.length;
            r.object_size = 64 << 20;
        }),
    ];
    for (n, case) in cases.iter().enumerate() {
        let mut request = read();
        case(&mut request);
        assert_eq!(
            check_range(&request, 4 << 20),
            Err(StatusCode::BAD_REQUEST),
            "case {n}"
        );
    }
}
