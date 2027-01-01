use std::path::Path;

use super::*;

const CPU: &str = "usage_usec 84213377\nuser_usec 61002114\nsystem_usec 23211263\n\
    nice_usec 0\nnr_periods 0\nnr_throttled 0\nthrottled_usec 0\n";

fn leaf(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in files {
        std::fs::write(dir.path().join(name), text).unwrap();
    }
    dir
}

#[test]
fn a_leaf_s_files_are_read_for_what_its_vm_uses() {
    let io = "259:0 rbytes=4096 wbytes=8192 rios=1 wios=2 dbytes=0 dios=0\n\
        252:16 rbytes=1048576 wbytes=0 rios=8 wios=0 dbytes=512 dios=1\n7:0\n";
    let whole = leaf(&[
        ("cpu.stat", CPU),
        ("memory.current", "536870912\n"),
        ("memory.peak", "805306368\n"),
        ("io.stat", io),
    ]);
    let usage = read_usage(whole.path()).unwrap();
    assert_eq!(
        usage,
        VmUsage {
            cpu_usec: 84_213_377,
            memory_bytes: 512 << 20,
            memory_peak_bytes: Some(768 << 20),
            io: Some(VmIo {
                read_bytes: 1_052_672,
                write_bytes: 8_192,
            }),
            shadow_pages: None,
        }
    );
}

#[test]
fn a_guest_s_shadow_pages_are_read_with_the_limit_they_count_against() {
    let stat = "anon 4096\npagetables 8192\nsec_pagetables 21311488\nkernel 50331648\n";
    let of = |limit| leaf(&[("memory.stat", stat), ("memory.max", limit)]);
    let read = |limit| read_shadow_pages(of(limit).path()).unwrap();
    assert_eq!(
        read("1318060032\n"),
        ShadowPages {
            bytes: 20_812 << 10,
            limit_bytes: Some(1_318_060_032),
        }
    );
    assert_eq!(read("max\n").limit_bytes, None);
    let old = leaf(&[("memory.stat", "anon 4096\n"), ("memory.max", "max\n")]);
    assert!(read_shadow_pages(old.path()).is_err());
}

#[test]
fn what_the_host_does_not_count_is_left_out_and_is_not_zero() {
    let old = leaf(&[("cpu.stat", CPU), ("memory.current", "4096\n")]);
    let usage = read_usage(old.path()).unwrap();
    assert_eq!((usage.memory_peak_bytes, usage.io), (None, None));
    // The controller is there and the VM read and wrote nothing.
    let idle = leaf(&[
        ("cpu.stat", CPU),
        ("memory.current", "4096\n"),
        ("io.stat", ""),
    ]);
    let usage = read_usage(idle.path()).unwrap();
    assert_eq!(usage.io, Some(VmIo::default()));
}

#[test]
fn a_leaf_that_is_gone_or_does_not_read_has_no_usage() {
    let gone = read_usage(Path::new("/nonexistent/leaf")).unwrap_err();
    assert_eq!(gone.kind(), io::ErrorKind::NotFound);
    for (cpu, memory, io_stat) in [
        ("user_usec 1\n", "4096\n", ""),
        (CPU, "max\n", ""),
        (CPU, "4096\n", "259:0 rbytes=many\n"),
    ] {
        let broken = leaf(&[
            ("cpu.stat", cpu),
            ("memory.current", memory),
            ("io.stat", io_stat),
        ]);
        let error = read_usage(broken.path()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{cpu}{memory}");
    }
}

#[test]
fn a_field_is_read_by_its_whole_name() {
    assert_eq!(stat_value(CPU, "usage_usec"), Some(84_213_377));
    assert_eq!(stat_value(CPU, "usage"), None);
    let events = "low 0\nhigh 0\nmax 3\noom 1\noom_kill 2\n";
    assert_eq!(stat_value(events, "oom"), Some(1));
    assert_eq!(stat_value(events, "oom_kill"), Some(2));
    assert_eq!(stat_value("oom_kill many\n", "oom_kill"), None);
}
