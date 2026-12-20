use super::{
    Host, Pressure, StallPpm, cpuinfo_field, cpuinfo_has_flag, major_minor, meminfo_available,
    meminfo_total, other_runs, parse_stall, stall_ppm, stall_ratio,
};

const CPUINFO: &str = "processor\t: 0\nvendor_id\t: GenuineIntel\nmodel name\t: Example CPU @ 2.00GHz\nflags\t\t: fpu vme sse4_2 hypervisor\n";

#[test]
fn cpuinfo_fields_and_flags() {
    assert_eq!(
        cpuinfo_field(CPUINFO, "model name").as_deref(),
        Some("Example CPU @ 2.00GHz")
    );
    assert!(cpuinfo_has_flag(CPUINFO, "hypervisor"));
    assert!(cpuinfo_has_flag(CPUINFO, "sse4_2"));
    assert!(!cpuinfo_has_flag(CPUINFO, "hyper"));
    assert_eq!(cpuinfo_field(CPUINFO, "bogomips"), None);
}

#[test]
fn meminfo_total_in_bytes() {
    let meminfo = "MemTotal:       16314188 kB\nMemFree:         1234 kB\n";
    assert_eq!(meminfo_total(meminfo), Some(16_314_188 * 1024));
    assert_eq!(meminfo_total("MemFree: 1 kB\n"), None);
}

#[test]
fn kernel_major_and_minor() {
    assert_eq!(major_minor("6.8.0-45-generic"), "6.8");
    assert_eq!(major_minor("25.5.0"), "25.5");
    assert_eq!(major_minor("6"), "6");
}

#[test]
fn a_pressure_file_parses() {
    let text = "some avg10=1.50 avg60=0.25 avg300=0.00 total=123456\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=789\n";
    let stall = parse_stall(text).unwrap();
    assert!((stall.some.avg10 - 1.5).abs() < 1e-9);
    assert_eq!(stall.some.total_us, 123_456);
    assert_eq!(stall.full.unwrap().total_us, 789);
    let cpu_only = parse_stall("some avg10=0.00 avg60=0.00 avg300=0.00 total=5\n").unwrap();
    assert!(cpu_only.full.is_none());
    assert!(parse_stall("").is_none());
    assert!(parse_stall("some avg10=x\n").is_none());
}

#[test]
fn the_stall_ratio_is_the_stall_over_the_wall_time() {
    let start = parse_stall("some avg10=0 avg60=0 avg300=0 total=1000\n").unwrap();
    let end = parse_stall("some avg10=0 avg60=0 avg300=0 total=6000\n").unwrap();
    let ratio = stall_ratio(Some(&start), Some(&end), 100_000).unwrap();
    assert!((ratio - 0.05).abs() < 1e-12);
    assert_eq!(stall_ratio(Some(&end), Some(&start), 100_000), None);
    assert_eq!(stall_ratio(None, Some(&end), 100_000), None);
    assert_eq!(stall_ratio(Some(&start), Some(&end), 0), None);
}

#[test]
fn the_host_key_depends_on_the_concurrency() {
    let host = Host::read(false);
    assert!(host.cores >= 1);
    let one = host.key(1);
    assert_eq!(one.len(), 64);
    assert_eq!(one, host.key(1));
    assert_ne!(one, host.key(16));
}

#[test]
fn the_host_tables_are_read_where_the_host_has_them() {
    let pressure = Pressure::read();
    let others = other_runs();
    if cfg!(target_os = "linux") {
        assert!(others.is_some());
        assert!(pressure.is_some());
    } else {
        assert!(others.is_none());
        assert!(pressure.is_none());
    }
}

#[test]
fn meminfo_available_in_bytes() {
    let meminfo = "MemTotal:       16314188 kB\nMemAvailable:    8000000 kB\n";
    assert_eq!(meminfo_available(meminfo), Some(8_000_000 * 1024));
    assert_eq!(meminfo_available("MemTotal: 1 kB\n"), None);
}

#[test]
fn the_stall_is_counted_in_parts_per_million_of_the_wall() {
    let start = parse_stall("some avg10=0 avg60=0 avg300=0 total=1000\n").unwrap();
    let end = parse_stall("some avg10=0 avg60=0 avg300=0 total=1250\n").unwrap();
    assert_eq!(stall_ppm(Some(&start), Some(&end), 1_000_000), Some(250));
    assert_eq!(stall_ppm(Some(&end), Some(&start), 1_000_000), None);
    let at = |cpu: u64, io: u64| Pressure {
        cpu: Some(parse_stall(&format!("some avg10=0 avg60=0 avg300=0 total={cpu}\n")).unwrap()),
        io: Some(parse_stall(&format!("some avg10=0 avg60=0 avg300=0 total={io}\n")).unwrap()),
    };
    assert_eq!(
        StallPpm::between(Some(&at(0, 0)), Some(&at(500, 20)), 1_000_000),
        Some(StallPpm { cpu: 500, io: 20 })
    );
    let no_io = Pressure {
        cpu: at(0, 0).cpu,
        io: None,
    };
    assert_eq!(
        StallPpm::between(Some(&no_io), Some(&at(500, 20)), 1_000_000),
        None,
        "a stall unread at either end is no stall"
    );
    assert_eq!(StallPpm::between(None, Some(&at(1, 1)), 1_000_000), None);
}
