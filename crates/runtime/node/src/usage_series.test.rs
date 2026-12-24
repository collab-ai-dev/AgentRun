use agentrun_metrics::{Registry, TextEncoder};
use agentrun_vmm_driver::VmIo;

use super::*;

static CPU: UsageSeries<true> = UsageSeries::new(
    Descriptor::new("agentrun_test_cpu_seconds_total", "The CPU time.").with_scale(1_000_000),
);
static READ: UsageSeries<true> = UsageSeries::new(Descriptor::new(
    "agentrun_test_read_bytes_total",
    "The bytes read.",
));
static MEMORY: UsageSeries<false> =
    UsageSeries::new(Descriptor::new("agentrun_test_memory_bytes", "The memory."));

fn reading(sandbox: &str, cpu_usec: u64, io: Option<VmIo>) -> SandboxUsage {
    SandboxUsage {
        sandbox: sandbox.into(),
        tenant: "ten_a".into(),
        usage: VmUsage {
            cpu_usec,
            memory_bytes: 4_096,
            memory_peak_bytes: None,
            io,
        },
    }
}

#[test]
fn a_sandbox_has_the_series_its_reading_has_and_goes_with_it() {
    static REGISTRY: Registry = Registry::new();
    for family in [&CPU as &dyn MetricFamily, &READ, &MEMORY] {
        assert!(REGISTRY.register(family));
    }
    let scrape = |readings: &[SandboxUsage]| {
        CPU.replace(readings, |usage| Some(usage.cpu_usec));
        READ.replace(readings, |usage| Some(usage.io?.read_bytes));
        MEMORY.replace(readings, |usage| Some(usage.memory_bytes));
        let text = TextEncoder::encode_to_string(&REGISTRY);
        let is_series = |line: &&str| line.starts_with("agentrun_test_");
        text.lines()
            .filter(is_series)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let io = VmIo {
        read_bytes: 7,
        write_bytes: 9,
    };
    let both = [reading("s1", 1_500_000, Some(io)), reading("s2", 0, None)];
    assert_eq!(
        scrape(&both),
        [
            r#"agentrun_test_cpu_seconds_total{sandbox_id="s1",tenant_id="ten_a"} 1.5"#,
            r#"agentrun_test_cpu_seconds_total{sandbox_id="s2",tenant_id="ten_a"} 0"#,
            r#"agentrun_test_memory_bytes{sandbox_id="s1",tenant_id="ten_a"} 4096"#,
            r#"agentrun_test_memory_bytes{sandbox_id="s2",tenant_id="ten_a"} 4096"#,
            r#"agentrun_test_read_bytes_total{sandbox_id="s1",tenant_id="ten_a"} 7"#,
        ]
    );
    assert_eq!(scrape(&both[1..]).len(), 2);
    assert!(scrape(&[]).is_empty());
}
