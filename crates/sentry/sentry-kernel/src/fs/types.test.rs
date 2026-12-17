use super::*;

#[test]
fn a_device_number_gives_back_its_major_and_minor() {
    for (major, minor) in [
        (0, 0),
        (0, 0xFF),
        (0, 0x100),
        (0, 0xF_FF10),
        (0, 0xF_FFFF),
        (1, 3),
        (5, 2),
        (136, 0),
        (0xFFF, 0xF_FFFF),
        (0x1000, 1),
        (0xF_FFFF, 0xF_FFFF),
    ] {
        let dev = make_dev(major, minor);
        assert_eq!((major_of(dev), minor_of(dev)), (major, minor), "{dev:#x}");
    }
}
