#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn an_operation_names_its_create_and_is_read_back_from_its_text() {
    for index in [0, 1, 9_999_999] {
        let id = operation(42, index);
        assert_eq!(OperationId::parse(&id.to_string()).unwrap(), id);
        assert_eq!(index_of(&id), Some(index as usize));
    }
    assert_ne!(operation(42, 1), operation(43, 1));
}
