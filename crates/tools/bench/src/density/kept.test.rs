use super::*;

#[test]
fn a_guest_s_answer_is_read_by_its_names() {
    let answer = parse("free_lists 2048\nnames 20480\nfiles 7\nkernel_objects 9000\n");
    assert_eq!(answer.free_lists, Some(2_048));
    assert_eq!(answer.names, Some(20_480));
    assert_eq!(
        (answer.files, answer.kernel_objects),
        (Some(7), Some(9_000))
    );
    // A guest whose kernel does not tell one of them still tells the others.
    let some = parse("names \nfiles 12\n");
    assert_eq!((some.names, some.files), (None, Some(12)));
}
