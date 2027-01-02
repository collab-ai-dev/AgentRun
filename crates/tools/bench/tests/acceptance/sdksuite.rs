//! The conformance suites of the two SDKs, the Python and the JavaScript one, on a cell: every case
//! that the facade's crate keeps, through the pinned SDK, with guests behind it. The SDK reaches a guest as `<port>-<sandbox>.<domain>` on
//! port 443, so the cell gets a public ingress and, before it, the suite's TLS front. Every name
//! below `localhost` is this host, and the guests' egress cases dial the isolation witness.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use crate::cell::{Cell, CellSetup, E2B_KEY};
use crate::ensure;
use crate::node::until;
use crate::public::Ingress;
use crate::runner::{Outcome, Scenario};
use crate::steps::Ctx;

/// The domain of the sandboxes' hosts.
const DOMAIN: &str = "sdk.localhost";
/// The port the SDK dials every sandbox's host on.
const FRONT_PORT: u16 = 443;
/// The one release of the daemon a node runs that takes no metadata of a file.
const NO_FILE_METADATA: &str = "0.5.28";
/// Every case, on a host of few processors.
const BOUND: Duration = Duration::from_secs(1_500);

/// The suites: each runner, what it reads beside it, and the TLS front.
const SUITE: [(&str, &str); 11] = [
    ("requirements.txt", crate::r2::E2B_SDK_PINS),
    (
        "js/package.json",
        include_str!("../../../../control-plane/e2b/conformance/js/package.json"),
    ),
    (
        "js/suite.mjs",
        include_str!("../../../../control-plane/e2b/conformance/js/suite.mjs"),
    ),
    (
        "run.py",
        include_str!("../../../../control-plane/e2b/conformance/run.py"),
    ),
    (
        "target.py",
        include_str!("../../../../control-plane/e2b/conformance/target.py"),
    ),
    (
        "tls_front.py",
        include_str!("../../../../control-plane/e2b/conformance/tls_front.py"),
    ),
    (
        "test_control_plane.py",
        include_str!("../../../../control-plane/e2b/conformance/test_control_plane.py"),
    ),
    (
        "test_data_plane.py",
        include_str!("../../../../control-plane/e2b/conformance/test_data_plane.py"),
    ),
    (
        "test_daemon.py",
        include_str!("../../../../control-plane/e2b/conformance/test_daemon.py"),
    ),
    (
        "test_translation.py",
        include_str!("../../../../control-plane/e2b/conformance/test_translation.py"),
    ),
    (
        "test_volumes.py",
        include_str!("../../../../control-plane/e2b/conformance/test_volumes.py"),
    ),
];

pub fn catalog() -> Vec<Scenario> {
    // Each takes the one port that the SDK dials, so neither runs beside the other.
    vec![
        Scenario::run(
            "r2.e2b.conformance",
            "R2",
            "The SDK's conformance suite passes against a cell: commands, files, ports and egress of real guests",
            python,
        )
        .within(BOUND + Duration::from_secs(300))
        .apart(),
        Scenario::run(
            "r2.e2b.conformance-js",
            "R2",
            "The JavaScript SDK does what the Python one does against a cell: commands, their streams and files of real guests",
            javascript,
        )
        .within(BOUND + Duration::from_secs(300))
        .apart(),
        Scenario::run(
            "r2.e2b.cost",
            "R2",
            "What the SDK's daemon adds to a start, a resume and a call of a real guest is told, beside the same template without it",
            cost,
        )
        .within(BOUND + Duration::from_secs(300))
        .apart(),
    ]
}

/// The measurement: `SDK_COST_ROUNDS` and `SDK_COST_CALLS` say how much of it.
const COST: &str = include_str!("sdkcost.py");

/// A process that ends with its value.
struct Stopped(Child);

impl Drop for Stopped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The suite's TLS front of every sandbox's host, before the ingress.
fn front(cell: &Cell, suite: &Path, ingress: &Ingress) -> Result<Stopped, String> {
    let files = cell.identity_for("front", &[&format!("*.{DOMAIN}")])?;
    let log = suite.join("front.log");
    let mut front = Command::new("python3")
        .arg("-I")
        .arg(suite.join("tls_front.py"))
        .args(["--upstream", &ingress.address.port().to_string()])
        .args(["--port", &FRONT_PORT.to_string()])
        .arg("--cert")
        .arg(&files.certificate)
        .arg("--key")
        .arg(&files.key)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&log).ctx("the front's log")?)
        .spawn()
        .map(Stopped)
        .ctx("start the TLS front")?;
    until("the TLS front listens", Duration::from_secs(20), || {
        std::fs::read_to_string(&log).is_ok_and(|text| text.contains("listening on"))
            || matches!(front.0.try_wait(), Ok(Some(_)))
    })?;
    ensure!(
        matches!(front.0.try_wait(), Ok(None)),
        "the TLS front ended: {}",
        std::fs::read_to_string(&log).unwrap_or_default().trim()
    );
    Ok(front)
}

fn python() -> Outcome {
    crate::real::needs_real("the suite's cases run in guests")?;
    let python = crate::r2::e2b_sdk_python().ok_or(crate::r2::NO_E2B_SDK)?;
    conformance(|suite| {
        let mut command = Command::new(&python);
        command.arg("-I").arg(suite.join("run.py")).arg("-v");
        command
    })
}

fn javascript() -> Outcome {
    crate::real::needs_real("the suite's cases run in guests")?;
    let sdk = crate::r2::e2b_sdk_javascript().ok_or(crate::r2::NO_E2B_JAVASCRIPT_SDK)?;
    conformance(|suite| {
        let mut command = Command::new("node");
        command
            .arg(suite.join("js/suite.mjs"))
            .env("AGENTRUN_E2B_SDK_JS", &sdk);
        command
    })
}

/// A cell with the suite's templates and its public door, and `runner` against it.
fn conformance(runner: impl Fn(&Path) -> Command) -> Outcome {
    crate::isolation::witness()?;
    let cell = Cell::new(&CellSetup {
        e2b: format!("sdk_domain = \"{DOMAIN}\"\n"),
        ..CellSetup::default()
    })?;
    let sdk_root = &crate::real::kit()?.sdk_root_manifest;
    cell.register_root_template("base", sdk_root, None)?;
    cell.register_root_template("snap", sdk_root, None)?;
    crate::r2::prepare_registered(&cell, "snap")?;
    let plain = crate::cell::plain_start();
    cell.register_root_template("plain", &crate::real::kit()?.root_manifest, Some(plain))?;

    let suite = cell.root.join("suite");
    std::fs::create_dir_all(suite.join("js")).ctx("the suite's directory")?;
    for (name, text) in SUITE {
        std::fs::write(suite.join(name), text).ctx("write the suite")?;
    }
    let ingress = Ingress::start(&cell, DOMAIN)?;
    let _front = front(&cell, &suite, &ingress)?;
    run(&cell, runner(&suite), &suite)
}

/// Two templates that differ in the daemon alone, and what each start of them takes.
fn cost() -> Outcome {
    crate::real::needs_real("it measures guests")?;
    let cell = Cell::new(&CellSetup {
        e2b: format!("sdk_domain = \"{DOMAIN}\"\n"),
        ..CellSetup::default()
    })?;
    let sdk_root = &crate::real::kit()?.sdk_root_manifest;
    for (name, envd) in [("with", true), ("without", false)] {
        let start = serde_json::json!({
            "argv": ["/bin/sleep", "86400"],
            "env": {},
            "readiness": {"probe": {"kind": "exec", "argv": ["/bin/true"]}, "period_ms": 100, "timeout_secs": 60},
            "envd": envd,
        });
        cell.register_root_template(name, sdk_root, Some(start))?;
        crate::r2::prepare_registered(&cell, name)?;
    }
    let suite = cell.root.join("suite");
    std::fs::create_dir_all(&suite).ctx("the measurement's directory")?;
    for (name, text) in SUITE
        .into_iter()
        .filter(|(name, _)| *name == "tls_front.py")
    {
        std::fs::write(suite.join(name), text).ctx("write the TLS front")?;
    }
    std::fs::write(suite.join("cost.py"), COST).ctx("write the measurement")?;
    let ingress = Ingress::start(&cell, DOMAIN)?;
    let _front = front(&cell, &suite, &ingress)?;
    let tenant = cell.tenant.ok_or("the cell names no tenant `acme`")?;
    let mut runner = Command::new("python3");
    runner
        .arg("-I")
        .arg(suite.join("cost.py"))
        .env("SDK_COST_TENANT", tenant.as_str());
    run(&cell, runner, &suite)?;
    // Where a start's time went, the daemon's own parts among them, summed over the run.
    let scraped = cell.nodes[0].metrics()?;
    let parts = [
        "envd_phase_seconds",
        "envd_init_tries",
        "start_phase_seconds",
    ];
    let mut told = false;
    for line in scraped.0.lines().filter(|line| {
        parts.iter().any(|part| line.contains(part))
            && !line.starts_with('#')
            && !line.contains("_bucket")
    }) {
        told |= line.contains("envd_phase_seconds_count");
        eprintln!("{line}");
    }
    ensure!(
        told,
        "the node's metrics tell no part of the daemon's starts"
    );
    Ok(())
}

/// The release of the SDK daemon that the kit's tools drive holds.
fn daemon_release() -> Result<String, String> {
    let attestation = format!("{}.manifest", crate::real::kit()?.tools.display());
    std::fs::read_to_string(&attestation)
        .ctx("the tools attestation")?
        .lines()
        .find_map(|line| line.strip_prefix("envd_version="))
        .map(str::to_owned)
        .ok_or_else(|| format!("{attestation} names no SDK daemon"))
}

/// Runs the suite and prints its lines; every case that ran has to pass.
fn run(cell: &Cell, mut runner: Command, suite: &Path) -> Outcome {
    // Its guests have no IPv6, and it serves no provider volume.
    let mut capabilities = "guest,snapshot,ipv4,native-api,archive".to_owned();
    if daemon_release()? != NO_FILE_METADATA {
        capabilities.push_str(",file-metadata");
    }
    let api = format!("http://{}", cell.replicas[0].address);
    let out: PathBuf = suite.join("out.txt");
    let output = std::fs::File::create(&out).ctx("the suite's output")?;
    let authority = cell.root.join("pki/ca.crt");
    let mut child = runner
        .env_remove("E2B_SANDBOX_URL")
        .env("E2B_API_URL", format!("{api}/e2b"))
        .env("E2B_API_KEY", E2B_KEY)
        .env("E2B_DOMAIN", DOMAIN)
        .env("SSL_CERT_FILE", &authority)
        .env("NODE_EXTRA_CA_CERTS", &authority)
        .env("E2B_COMPAT_CAPABILITIES", capabilities)
        .env("E2B_COMPAT_TEMPLATE", "base")
        .env("E2B_COMPAT_PLAIN_TEMPLATE", "plain")
        .env("E2B_COMPAT_SNAPSHOT_TEMPLATE", "snap")
        .env("E2B_COMPAT_RUN", "acceptance")
        .env(
            "E2B_COMPAT_REACH_V4",
            format!(
                "{}:{}",
                crate::isolation::WITNESS,
                crate::isolation::HTTP_PORT
            ),
        )
        .env("AGENTRUN_API_URL", &api)
        .env(
            "AGENTRUN_TENANT_TOKEN_FILE",
            cell.root.join("s").join("acme"),
        )
        .stdin(Stdio::null())
        .stdout(output.try_clone().ctx("the suite's output")?)
        .stderr(output)
        .spawn()
        .map(Stopped)
        .ctx("run the suite")?;
    let ended = until("the suite ends", BOUND, || {
        matches!(child.0.try_wait(), Ok(Some(_)))
    });
    let text = std::fs::read_to_string(&out).ctx("read the suite's output")?;
    eprintln!("{text}");
    ended?;
    let status = child.0.wait().ctx("the suite's end")?;
    let failed: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("FAIL"))
        .collect();
    ensure!(
        !text.lines().any(|line| line == "partial run"),
        "a partial run of the suite qualifies nothing"
    );
    ensure!(
        status.success() && failed.is_empty(),
        "the suite ended with {status}: {}",
        if failed.is_empty() {
            text.lines().last().unwrap_or_default().to_owned()
        } else {
            failed.join(" | ")
        }
    );
    Ok(())
}
