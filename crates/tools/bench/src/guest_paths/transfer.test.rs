use clap::Parser;
use tokio::net::TcpStream;

use super::*;

#[derive(Debug, Parser)]
struct Cli {
    #[command(flatten)]
    args: Args,
}

fn args(words: &[&str]) -> Args {
    Cli::parse_from([&["bench"], words].concat()).args
}

#[test]
fn a_run_measures_the_paths_that_it_has_an_end_for() {
    let paths = |args: &Args| Kind::ALL.iter().filter(|kind| kind.runs(args)).count();
    assert_eq!(paths(&args(&[])), 2);
    let with_program = ["--guest-program", "guest"];
    assert_eq!(paths(&args(&with_program)), 4);
    let with_both = [&with_program[..], &["--nic-listen", "127.0.0.1:0"]].concat();
    assert_eq!(paths(&args(&with_both)), 6);
    assert!(args(&["--bytes", "0"]).check().is_err());
    assert!(Cli::try_parse_from(["bench", "--nic-listen", "127.0.0.1:0"]).is_err());
}

#[test]
fn a_program_is_a_node_or_a_vmm_by_its_name() {
    assert_eq!(role("/usr/bin/agentrund"), Some(Role::Node));
    assert_eq!(role("firecracker-v1.18.0"), Some(Role::Vmm));
    assert_eq!(role("/opt/cloud-hypervisor"), Some(Role::Vmm));
    assert_eq!(role("agentrun-bench"), None);
    assert_eq!(role(""), None);
}

#[test]
fn a_report_has_the_rate_and_the_processor_time_of_a_gib() {
    let sample = |elapsed_ms, node| Sample {
        elapsed_ms,
        cpu: Some(Cpu { node, vmm: 2.0 }),
    };
    let report = Report {
        bytes: 512 << 20,
        samples: BTreeMap::from([
            (
                "file/up",
                vec![sample(500.0, 1.0), sample(1000.0, 1.5), sample(2000.0, 9.0)],
            ),
            (
                "port/up",
                vec![Sample {
                    elapsed_ms: 1000.0,
                    cpu: None,
                }],
            ),
        ]),
        refused: Vec::new(),
    };
    let mut metrics = Metrics::default();
    (&report).figures(&mut metrics);
    let value = |name: &str| metrics.get(name).map(|metric| metric.value);
    assert_eq!(value("file/up/rate"), Some(512.0));
    assert_eq!(value("file/up/node_cpu"), Some(3.0));
    assert_eq!(value("file/up/vmm_cpu"), Some(4.0));
    assert_eq!(value("port/up/rate"), Some(512.0));
    assert_eq!(value("port/up/node_cpu"), None);
    assert!(report.text().contains("port/up"));
}

#[tokio::test]
async fn the_side_that_takes_the_bytes_counts_them() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let length = (2 * CHUNK + 17) as u64;
    for way in [Way::Up, Way::Down] {
        let far = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut head = [0; 9];
            stream.read_exact(&mut head).await.unwrap();
            let asked = u64::from_le_bytes(head[1..].try_into().unwrap());
            match head[0] {
                b'u' => take(&mut stream, asked).await.unwrap(),
                _ => give(&mut stream, asked).await.unwrap(),
            }
        };
        let near = async {
            let mut stream = TcpStream::connect(address).await.unwrap();
            ask(&mut stream, way, length).await.unwrap()
        };
        assert_eq!(tokio::join!(far, near), (length, length));
    }
}
