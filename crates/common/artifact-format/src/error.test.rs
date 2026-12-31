use agentrun_error::{ErrorExt, InternalCode, OperationKind, StatusCode};

use super::*;

#[test]
fn only_damage_is_worth_another_copy_and_a_version_another_node() {
    let what = "a document";
    let damaged = [
        CrcSnafu { what }.build(),
        LengthSnafu {
            what,
            expected: 8u64,
            actual: 7u64,
        }
        .build(),
        BundleLengthSnafu {
            named: 8u64,
            carried: 7u64,
        }
        .build(),
        BitsPastEndSnafu {
            pages: 8u64,
            bit: 9u64,
        }
        .build(),
    ];
    for error in damaged {
        assert!(error.is_damage(), "{error}");
        assert_eq!(
            error.status_code(),
            StatusCode::Internal(InternalCode::ArtifactUnavailable),
            "{error}"
        );
    }
    let final_ones = [
        invalid::<()>(what, "a rule").unwrap_err(),
        check_limit(what, 9, 8).unwrap_err(),
        JsonSnafu {
            offset: 0usize,
            reason: "no object",
        }
        .build(),
        CopiesSnafu { reason: "unsorted" }.build(),
        ManifestDigestSnafu.build(),
        EncodingSnafu { what }.build(),
        RecordKindSnafu { kind: *b"NONE" }.build(),
    ];
    for error in final_ones {
        assert!(!error.is_damage(), "{error}");
        let status = error.status_code();
        assert_eq!(
            status,
            StatusCode::Internal(InternalCode::Unsupported),
            "{error}"
        );
        let answer = status.public_answer(OperationKind::Create).unwrap();
        assert!(!answer.retryable, "{error}");
    }
    let newer = VersionSnafu {
        what,
        version: 9u64,
    }
    .build();
    assert!(!newer.is_damage());
    let StatusCode::Internal(code) = newer.status_code() else {
        panic!("an internal code");
    };
    assert!(code.create_retried_elsewhere());
}
