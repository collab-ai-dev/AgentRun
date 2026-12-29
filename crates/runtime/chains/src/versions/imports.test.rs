use super::*;
use crate::testing::node;

#[test]
fn what_an_earlier_process_left_moves_aside_and_goes_and_a_new_one_stays() {
    let node = node(4);
    assert_eq!(leave_imports(&node.root).unwrap(), 0);
    assert_eq!(remove_left_imports(&node.root).unwrap(), 0);
    let old = begin_import(&node.root, "ab-1").unwrap();
    fs::write(old.join("file"), b"x").unwrap();
    // A name is given once.
    assert!(begin_import(&node.root, "ab-1").is_err());
    assert!(begin_import(&node.root, "../x").is_err());

    assert_eq!(leave_imports(&node.root).unwrap(), 1);
    assert!(!old.exists());
    // A removal that was stopped is taken up by the next start, which moves nothing twice.
    assert_eq!(leave_imports(&node.root).unwrap(), 0);
    let new = begin_import(&node.root, "ab-1").unwrap();
    assert_eq!(remove_left_imports(&node.root).unwrap(), 1);
    assert!(new.exists());
    assert_eq!(
        names(&node.root.path().join(IMPORTS_DIR)).unwrap(),
        ["ab-1"]
    );
}
