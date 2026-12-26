use std::collections::HashMap;

use agentrun_error::{BoxError, ErrorExt, StatusCode};
use agentrun_node::subsystems::{PublicationReads, RootRead};

use super::*;

const COPY: &str = "0190f000aaaa7bbb8ccc000000000001";

struct Objects(HashMap<String, Vec<u8>>);

impl PublicationReads for Objects {
    fn read_root(&self, _read: RootRead<'_>) -> std::result::Result<Vec<u8>, BoxError> {
        unreachable!("a check reads no root")
    }

    fn fetch_document(&self, key: &str, _deadline: u64) -> std::result::Result<Vec<u8>, BoxError> {
        self.0
            .get(key)
            .cloned()
            .ok_or_else(|| BoxError::new(NodeApiError::invalid(format!("no {key}"))))
    }
}

fn name(bytes: &[u8]) -> String {
    ObjectDigest::of_bytes(bytes).to_string()
}

fn checks(held: &[(&str, &[u8])]) -> ObjectChecks {
    let objects = held
        .iter()
        .map(|(name, bytes)| (format!("objects/{name}.{COPY}"), bytes.to_vec()))
        .collect();
    let reader = PublishedReader::new(Arc::new(Objects(objects)));
    ObjectChecks::new(Arc::new(reader), vec!["o1".to_owned()])
}

fn asked(origin: &str, objects: &[(&str, u64)]) -> internal::NodeObjectVerification {
    internal::NodeObjectVerification {
        origin: origin.to_owned(),
        objects: objects
            .iter()
            .map(|(name, size)| internal::NodeObjectCopy {
                name: (*name).to_owned(),
                copy: COPY.to_owned(),
                size_bytes: *size,
            })
            .collect(),
        deadline_at: i64::MAX,
    }
}

#[tokio::test]
async fn a_check_answers_the_copies_that_hold_their_bytes() {
    let (one, two) = (name(b"one"), name(b"two"));
    let checks = checks(&[(&one, b"one"), (&two, b"owt")]);
    let both = asked("o1", &[(&one, 3), (&two, 3)]);
    assert_eq!(checks.verify(both).await.unwrap(), [name(b"one")]);
    // A copy of another size is not the one its sender states.
    let longer = asked("o1", &[(&one, 4)]);
    assert!(checks.verify(longer).await.unwrap().is_empty());
    // An origin that does not answer, or is not the node's, decides nothing.
    let absent = name(b"absent");
    for request in [asked("o1", &[(&absent, 6)]), asked("o2", &[(&one, 3)])] {
        let error = checks.verify(request).await.unwrap_err();
        let code = StatusCode::Internal(InternalCode::ArtifactUnavailable);
        assert_eq!(error.status_code(), code, "{error}");
    }
}
