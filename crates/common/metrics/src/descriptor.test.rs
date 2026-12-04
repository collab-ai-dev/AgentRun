use std::time::Duration;

use super::{Descriptor, NANOS_PER_SECOND, ends_with, str_eq};

const READS: Descriptor = Descriptor::new("agentrun_demo_reads_total", "Reads.");
const WAIT: Descriptor = Descriptor::new("agentrun_demo_wait_seconds", "Waits.");
const BUSY: Descriptor = Descriptor::new("agentrun_demo_busy_seconds_total", "Busy time.");
const MICROS: Descriptor =
    Descriptor::new("agentrun_demo_wait_seconds", "Waits.").with_scale(1_000_000);

#[test]
fn a_seconds_family_counts_nanoseconds() {
    assert_eq!(READS.scale(), 1);
    assert_eq!(WAIT.scale(), NANOS_PER_SECOND);
    assert_eq!(BUSY.scale(), NANOS_PER_SECOND);
    assert_eq!(MICROS.scale(), 1_000_000);
    assert_eq!(READS.name(), "agentrun_demo_reads_total");
    assert_eq!(READS.help(), "Reads.");
}

#[test]
fn a_duration_becomes_raw_units_of_the_scale() {
    let d = Duration::new(2, 345_678_901);
    assert_eq!(WAIT.raw_from_duration(d), 2_345_678_901);
    assert_eq!(MICROS.raw_from_duration(d), 2_345_678);
    assert_eq!(READS.raw_from_duration(d), 2);
    assert_eq!(WAIT.raw_from_duration(Duration::MAX), u64::MAX);
    assert_eq!(MICROS.raw_from_duration(Duration::MAX), u64::MAX);
}

#[test]
fn constant_string_helpers() {
    assert!(ends_with("agentrun_x_seconds", "_seconds"));
    assert!(!ends_with("s", "_seconds"));
    assert!(str_eq("le", "le"));
    assert!(!str_eq("le", "lf"));
    assert!(!str_eq("le", "les"));
}

#[test]
#[should_panic(expected = "a family name starts with agentrun_")]
fn a_name_outside_the_prefix_is_refused() {
    let name = std::hint::black_box("other_reads_total");
    let _ = Descriptor::new(name, "Reads.");
}

#[test]
#[should_panic(expected = "a family name holds only a-z, 0-9 and _")]
fn a_name_with_capitals_is_refused() {
    let name = std::hint::black_box("agentrun_Reads");
    let _ = Descriptor::new(name, "Reads.");
}

#[test]
#[should_panic(expected = "a family has help text")]
fn empty_help_is_refused() {
    let _ = Descriptor::new("agentrun_demo_reads_total", std::hint::black_box(""));
}
