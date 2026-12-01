use super::*;
use crate::test_support::{is_invalid, is_unsupported};

fn size(vcpus: u32, mem_mib: u64) -> Size {
    Size::new(vcpus, mem_mib).unwrap()
}

#[test]
fn a_size_has_at_least_one_vcpu_and_one_mib() {
    assert_eq!(size(1, 1).to_string(), "1x1");
    assert!(is_invalid(Size::new(0, 512)));
    assert!(is_invalid(Size::new(2, 0)));
    assert_eq!(size(u32::MAX, u64::MAX).vcpus(), u32::MAX);
}

#[test]
fn a_resizable_maximum_is_one_to_32() {
    assert!(VcpusResize::new(1).is_ok());
    assert!(VcpusResize::new(32).is_ok());
    assert!(is_invalid(VcpusResize::new(0)));
    assert!(is_invalid(VcpusResize::new(33)));
    assert!(MemResize::new(MemResizeMode::Grow, 1).is_ok());
    assert!(is_invalid(MemResize::new(MemResizeMode::Grow, 0)));
}

#[test]
fn a_fixed_boot_runs_exactly_its_size() {
    let shape = BootShape::at_create(size(2, 2048), None, None).unwrap();
    assert_eq!(shape.vcpus_max(), 2);
    assert_eq!(shape.boot_mem_mib(), 2048);
    assert!(!shape.resizable());
    assert_eq!(shape.mem_max_mib(), None);
    assert!(!shape.mem_movable());
    assert!(shape.vcpus_resize().is_none());
    assert!(shape.mem_resize().is_none());
    assert_eq!(shape.memory_region_mib(), 0);
    assert!(shape.fits(size(2, 2048)));
    assert!(is_unsupported(shape.check(size(1, 2048))));
    assert!(is_unsupported(shape.check(size(3, 2048))));
    assert!(is_unsupported(shape.check(size(2, 2048 + 128))));
}

#[test]
fn the_vcpu_maximum_is_at_least_the_vcpus_it_starts_with() {
    let four = VcpusResize::new(4).unwrap();
    assert!(BootShape::at_create(size(4, 512), Some(four), None).is_ok());
    assert!(BootShape::at_create(size(3, 512), Some(four), None).is_ok());
    assert!(is_invalid(BootShape::at_create(
        size(5, 512),
        Some(four),
        None
    )));
}

#[test]
fn a_resizable_boot_runs_one_to_its_maximum() {
    let shape =
        BootShape::at_create(size(2, 1024), Some(VcpusResize::new(4).unwrap()), None).unwrap();
    assert!(shape.resizable());
    assert_eq!(shape.vcpus_resize().unwrap().max_vcpus(), 4);
    assert!(shape.fits(size(1, 1024)));
    assert!(shape.fits(size(4, 1024)));
    assert!(is_invalid(shape.check(size(5, 1024))));
    assert!(is_unsupported(shape.check(size(2, 1152))));
}

#[test]
fn a_resizable_boot_has_at_most_32_vcpus() {
    assert!(BootShape::new(32, 512, true, None, false).is_ok());
    assert!(is_invalid(BootShape::new(33, 512, true, None, false)));
    assert!(BootShape::new(33, 512, false, None, false).is_ok());
    assert!(is_invalid(BootShape::new(0, 512, false, None, false)));
    assert!(is_invalid(BootShape::new(1, 0, false, None, false)));
}

#[test]
fn memory_grows_in_whole_steps_to_its_maximum() {
    let grow = MemResize::new(MemResizeMode::Grow, 1024 + 4 * 128).unwrap();
    let shape = BootShape::at_create(size(2, 1024), None, Some(grow)).unwrap();
    assert_eq!(shape.mem_max_mib(), Some(1536));
    assert!(!shape.mem_movable());
    assert_eq!(shape.mem_resize().unwrap().mode(), MemResizeMode::Grow);
    assert_eq!(shape.memory_region_mib(), 512);
    assert!(shape.fits(size(2, 1024)));
    assert!(shape.fits(size(2, 1152)));
    assert!(shape.fits(size(2, 1536)));
    assert!(is_invalid(shape.check(size(2, 1153))));
    assert!(is_invalid(shape.check(size(2, 1664))));
    assert!(is_invalid(shape.check(size(2, 896))));
    assert!(is_unsupported(shape.check(size(3, 1024))));
}

#[test]
fn grow_and_shrink_makes_memory_movable() {
    let mode = MemResize::new(MemResizeMode::GrowAndShrink, 2048).unwrap();
    let shape = BootShape::at_create(size(1, 1024), None, Some(mode)).unwrap();
    assert!(shape.mem_movable());
    assert_eq!(shape.mem_resize().unwrap(), mode);
}

#[test]
fn the_memory_maximum_is_the_boot_memory_plus_whole_steps() {
    let at = |max| {
        BootShape::at_create(
            size(1, 1000),
            None,
            Some(MemResize::new(MemResizeMode::Grow, max).unwrap()),
        )
    };
    assert!(at(1000).is_ok());
    assert!(at(1128).is_ok());
    assert!(is_invalid(at(1127)));
    assert!(is_invalid(at(1129)));
    assert!(is_invalid(at(999)));
    assert!(is_invalid(at(872)));
}

#[test]
fn movable_memory_needs_a_maximum() {
    assert!(is_unsupported(BootShape::new(1, 512, false, None, true)));
    assert!(BootShape::new(1, 512, false, Some(640), true).is_ok());
}

#[test]
fn a_cold_boot_keeps_the_maxima_and_boots_at_the_size() {
    let shape = BootShape::new(4, 1024, true, Some(2048), false).unwrap();
    let smaller = shape.cold_boot(size(1, 512)).unwrap();
    assert_eq!(smaller.boot_mem_mib(), 512);
    assert_eq!(smaller.mem_max_mib(), Some(2048));
    assert_eq!(smaller.vcpus_max(), 4);
    let top = shape.cold_boot(size(4, 2048)).unwrap();
    assert_eq!(top.memory_region_mib(), 0);
    assert!(is_invalid(shape.cold_boot(size(1, 513))));
    assert!(is_invalid(shape.cold_boot(size(1, 2176))));
    assert!(is_invalid(shape.cold_boot(size(5, 1024))));

    let fixed = BootShape::new(2, 1024, false, None, false).unwrap();
    assert!(fixed.cold_boot(size(2, 1024)).is_ok());
    assert!(is_unsupported(fixed.cold_boot(size(1, 1024))));
    assert!(is_unsupported(fixed.cold_boot(size(2, 896))));
}

#[test]
fn serde_goes_through_the_checks() {
    let shape = BootShape::new(4, 1024, true, Some(1536), true).unwrap();
    let text = serde_json::to_string(&shape).unwrap();
    assert_eq!(
        text,
        r#"{"vcpus_max":4,"boot_mem_mib":1024,"resizable":true,"mem_max_mib":1536,"mem_movable":true}"#
    );
    assert_eq!(serde_json::from_str::<BootShape>(&text).unwrap(), shape);
    assert!(
        serde_json::from_str::<BootShape>(
            r#"{"vcpus_max":4,"boot_mem_mib":1024,"resizable":true,"mem_max_mib":1500,"mem_movable":false}"#
        )
        .is_err()
    );
    assert!(serde_json::from_str::<Size>(r#"{"vcpus":0,"mem_mib":1}"#).is_err());
    assert!(serde_json::from_str::<Size>(r#"{"vcpus":1,"mem_mib":1,"x":1}"#).is_err());
    let resize: MemResize =
        serde_json::from_str(r#"{"mode":"grow_and_shrink","max_mib":4096}"#).unwrap();
    assert_eq!(resize.mode(), MemResizeMode::GrowAndShrink);
    assert!(serde_json::from_str::<VcpusResize>(r#"{"max_vcpus":33}"#).is_err());
}
