use agentrun_error::{ErrorExt, InternalCode, StackError, StatusCode};

use super::*;

fn checksum(format: Format) -> FormatError {
    ChecksumSnafu {
        format,
        field: "header_crc",
        stored: 1u32,
        computed: 2u32,
    }
    .build()
}

#[test]
fn a_refusal_names_its_field_or_rule() {
    assert_eq!(checksum(Format::DeltaHeader).refused(), "header_crc");
    let overlap = OverlapSnafu {
        format: Format::RunTable,
        index: 1u64,
        first: 0u64,
        end: 8192u64,
    }
    .build();
    assert_eq!(overlap.refused(), "overlap");
    assert_eq!(overlap.format(), Format::RunTable);
    let magic = MagicSnafu {
        format: Format::DirtySet,
        found: *b"NOTDIRTY",
        expected: *b"ARDIRTY1",
    }
    .build();
    assert_eq!(magic.refused(), "magic");
    assert_eq!(
        magic.to_string(),
        "dirty set: the magic is \"NOTDIRTY\", not \"ARDIRTY1\""
    );
}

#[test]
fn a_local_file_refusal_is_not_restorable_and_a_dirty_set_is_the_vmm() {
    assert_eq!(
        checksum(Format::Delta).status_code(),
        StatusCode::Internal(InternalCode::NotRestorable)
    );
    assert_eq!(
        checksum(Format::DirtySet).status_code(),
        StatusCode::Internal(InternalCode::VmmFailed)
    );
}

#[test]
fn debug_prints_one_layer_with_its_place() {
    let error = checksum(Format::ChainIndex);
    let lines = error.stack_lines();
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0].starts_with("0: chain index: the CRC32C of `header_crc` is 0x00000002"),
        "{lines:?}"
    );
    assert!(lines[0].contains("error.test.rs"), "{lines:?}");
    assert!(error.as_any().downcast_ref::<FormatError>().is_some());
}
