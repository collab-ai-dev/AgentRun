//! The command line: every command and option, and the requests the options make.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;

use agentrun_sdk::models::{
    self, BootSource, CreateSandboxRequest, CreateSource, Delivery, LifecycleRequest,
    NetworkPolicyReference, NetworkPolicySelection, PauseRequest, RestoreFrom, RestoreSource,
    ResumeRequest, SnapshotRequest, SnapshotRestore, StartupRestore, TemplateStartupRequest,
    UpdateNetworkPolicyRequest,
};
use agentrun_sdk::{BrowserOrigin, IdempotencyKey, SandboxId, TemplateName};
use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::output::Format;

/// The tenant's and the operator's command line over the public API.
#[derive(Debug, Parser)]
#[command(name = "agentrun", version, about)]
pub struct Cli {
    #[command(flatten)]
    pub global: Global,
    #[command(subcommand)]
    pub command: Command,
}

/// Options every command takes.
#[derive(Debug, Args)]
pub struct Global {
    /// The public API's base URL: a cell's API servers or a standalone node.
    #[arg(long, env = "AGENTRUN_ENDPOINT", global = true)]
    pub endpoint: Option<String>,
    /// A file holding the tenant's bearer token.
    #[arg(long, env = "AGENTRUN_TOKEN_FILE", global = true)]
    pub token_file: Option<PathBuf>,
    /// The tenant's bearer token; a token file keeps it out of the process list.
    #[arg(long, env = "AGENTRUN_TOKEN", global = true, hide_env_values = true)]
    pub token: Option<String>,
    /// A PEM bundle of the certificate authorities to trust in place of the host's.
    #[arg(long, global = true)]
    pub ca_file: Option<PathBuf>,
    /// How results are printed.
    #[arg(long, short, value_enum, default_value_t = Format::Text, global = true)]
    pub output: Format,
    /// The bound of one request, in seconds.
    #[arg(long, default_value_t = 90, global = true, value_parser = clap::value_parser!(u64).range(1..=3600))]
    pub request_timeout_secs: u64,
    /// Attempts of each call, the first included; retries follow the server's advice.
    #[arg(long, default_value_t = 4, global = true, value_parser = clap::value_parser!(u32).range(1..=20))]
    pub attempts: u32,
    /// The idempotency key of this invocation's mutation, so that running it again replays the
    /// first answer; a fresh key otherwise.
    #[arg(long, global = true, value_parser = parse_key)]
    pub idempotency_key: Option<IdempotencyKey>,
    /// Logs the client's retries and connections to standard error.
    #[arg(long, short, global = true)]
    pub verbose: bool,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Templates: register a built image, prepare its startup, list and read versions.
    #[command(subcommand)]
    Template(TemplateCommand),
    /// Sandboxes: create, read, list, exec, PTY, pause, resume, snapshot, rollback, delete.
    #[command(subcommand)]
    Sandbox(SandboxCommand),
    /// Files of a running sandbox: upload, download, stat.
    #[command(subcommand)]
    Files(FilesCommand),
    /// Workspaces of a running sandbox, which confined commands write into in place of a directory:
    /// create, diff, commit, delete.
    #[command(subcommand)]
    Workspace(WorkspaceCommand),
    /// Network policy versions, and offline compilation of a policy document.
    #[command(subcommand)]
    Policy(PolicyCommand),
    /// The desktop of a Windows sandbox: open, read, close, and connect an RDP client to it.
    #[command(subcommand)]
    Desktop(DesktopCommand),
    /// Snapshots the tenant may read.
    #[command(subcommand)]
    Snapshot(SnapshotCommand),
    /// Toolkits: build an image of tools from a directory, a file or an archive, read, list,
    /// push to the nodes ahead of starts, delete.
    #[command(subcommand)]
    Toolkit(ToolkitCommand),
    /// Disk versions: take, list, set the rules, amend, delete; search those of all sandboxes,
    /// wait for one, and see what they take.
    #[command(subcommand, name = "disk-version")]
    DiskVersion(DiskVersionCommand),
    /// Operations: read one, or wait for its end.
    #[command(subcommand)]
    Operation(OperationCommand),
    /// The metrics of the process at the endpoint, as it serves them: an operator's command.
    Metrics(MetricsArgs),
}

/// The options of `metrics`.
#[derive(Debug, Args)]
pub struct MetricsArgs {
    /// Where the process serves them: an API server and the store at this default, every other
    /// process at `/metrics` of its metrics listener.
    #[arg(long, default_value = "/internal/v1/metrics")]
    pub path: String,
    /// Writes them to this new file, which only its owner can read, not to standard output.
    #[arg(long)]
    pub file: Option<PathBuf>,
    /// A PEM file of the certificate to show, with its chain: a cell's listeners ask for one
    /// over TLS.
    #[arg(long, requires = "key_file")]
    pub cert_file: Option<PathBuf>,
    /// The PEM file of that certificate's private key.
    #[arg(long, requires = "cert_file")]
    pub key_file: Option<PathBuf>,
}

#[derive(Debug, Subcommand)]
pub enum TemplateCommand {
    /// Registers a built template image (the body `agentrun-remote-image publish` prints),
    /// then optionally prepares its startup checkpoint.
    #[command(alias = "register")]
    Build(BuildArgs),
    /// Lists the caller's templates, each at its latest version.
    List(ListArgs),
    /// Reads one version of a template, else its latest.
    Get {
        #[arg(value_parser = parse_template)]
        name: TemplateName,
        #[arg(long)]
        version: Option<u64>,
    },
    /// Lists the versions of a template, oldest first.
    Versions {
        #[arg(value_parser = parse_template)]
        name: TemplateName,
        #[command(flatten)]
        list: ListArgs,
    },
    /// Prepares a startup checkpoint of a template version.
    Startup(StartupArgs),
    /// Deletes one version of a template.
    Delete {
        #[arg(value_parser = parse_template)]
        name: TemplateName,
        #[arg(long)]
        version: u64,
    },
}

/// The options of `template build`.
#[derive(Debug, Args)]
pub struct BuildArgs {
    /// The template's name: `owner/name`.
    #[arg(value_parser = parse_template)]
    pub name: TemplateName,
    /// The registration body: a JSON file.
    #[arg(long)]
    pub registration: PathBuf,
    /// Prepares the new version's startup checkpoint.
    #[arg(long)]
    pub startup: bool,
    #[command(flatten)]
    pub shape: StartupShape,
}

/// The options of `template startup`.
#[derive(Debug, Args)]
pub struct StartupArgs {
    #[arg(value_parser = parse_template)]
    pub name: TemplateName,
    /// The version; the latest by default.
    #[arg(long)]
    pub version: Option<u64>,
    #[command(flatten)]
    pub shape: StartupShape,
}

/// The shape of a startup checkpoint, and whether to wait for it.
#[derive(Debug, Args)]
pub struct StartupShape {
    #[arg(long)]
    pub vcpus: Option<u32>,
    #[arg(long)]
    pub mem_mib: Option<u64>,
    /// Builds without filling the build node's hydration store.
    #[arg(long)]
    pub no_hydrate: bool,
    /// Waits for the startup's operation to end.
    #[arg(long)]
    pub wait: bool,
    /// The longest wait, in seconds.
    #[arg(long, default_value_t = 1800)]
    pub wait_secs: u64,
}

impl StartupShape {
    /// The startup request of `version`.
    pub fn request(&self, version: Option<u64>) -> TemplateStartupRequest {
        TemplateStartupRequest {
            version,
            vcpus: self.vcpus,
            mem_mib: self.mem_mib,
            hydrate: self.no_hydrate.then_some(false),
            ..TemplateStartupRequest::default()
        }
    }
}

/// The page options of a list.
#[derive(Debug, Args)]
pub struct ListArgs {
    /// At most this many items in one page (1 to 1,000).
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=1000))]
    pub limit: Option<u32>,
    /// The page after this cursor.
    #[arg(long, conflicts_with = "all")]
    pub cursor: Option<String>,
    /// Follows every page to the end.
    #[arg(long)]
    pub all: bool,
}

impl ListArgs {
    pub fn page(&self) -> agentrun_sdk::PageQuery {
        agentrun_sdk::PageQuery {
            cursor: self.cursor.clone(),
            limit: self.limit,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum SandboxCommand {
    /// Creates a sandbox and waits for its guest to be ready.
    Create(Box<CreateArgs>),
    /// Reads a sandbox's record.
    Get {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
    },
    /// Lists sandboxes by state and label.
    List(SandboxListArgs),
    /// Runs a command in the guest and streams its output; exits with its exit code.
    Exec(ExecArgs),
    /// Opens a pseudo-terminal in the guest on this terminal.
    Pty(PtyArgs),
    /// Pauses a sandbox.
    Pause(PauseArgs),
    /// Resumes a paused sandbox.
    Resume {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        /// The size of a sandbox paused to its disk alone.
        #[arg(long)]
        vcpus: Option<u32>,
        #[arg(long)]
        mem_mib: Option<u64>,
    },
    /// Takes a snapshot of a sandbox.
    Snapshot(SnapshotArgs),
    /// Replaces a sandbox's VM by a restore of one of its own snapshots.
    Rollback {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        /// The snapshot's artifact ID.
        #[arg(long)]
        snapshot: String,
    },
    /// Deletes a sandbox: kills a running one, deletes a paused one's checkpoint.
    Delete {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
    },
    /// Issues a renewed connect ticket.
    Connect {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
    },
    /// Reads the sandbox's network policy binding.
    NetworkPolicy {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
    },
    /// Changes the sandbox's network policy selection live.
    SetNetworkPolicy(SetPolicyArgs),
}

/// How a sandbox starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Warm {
    Prefer,
    Never,
}

/// What a sandbox does at its expiry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum OnExpiry {
    Kill,
    Pause,
}

/// A sandbox class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Class {
    LatencySensitive,
    BestEffort,
}

/// The options of `sandbox create`.
#[derive(Debug, Args)]
pub struct CreateArgs {
    /// The template: `owner/name` (the latest version) or `owner/name@N`.
    #[arg(long, required_unless_present = "request")]
    pub template: Option<String>,
    /// Restores from this snapshot instead of booting.
    #[arg(long, conflicts_with = "startup")]
    pub snapshot: Option<String>,
    /// Restores from the template's startup checkpoint instead of booting.
    #[arg(long)]
    pub startup: bool,
    /// The vCPUs of a boot.
    #[arg(long)]
    pub vcpus: Option<u32>,
    /// The memory of a boot, in MiB.
    #[arg(long)]
    pub mem_mib: Option<u64>,
    /// Whether warm stock may serve the create.
    #[arg(long, value_enum)]
    pub warm: Option<Warm>,
    /// A label `key=value`; repeated.
    #[arg(long = "label", value_parser = parse_key_value)]
    pub labels: Vec<(String, String)>,
    /// An environment variable `NAME=value`; repeated.
    #[arg(long = "env", value_parser = parse_key_value)]
    pub env: Vec<(String, String)>,
    /// The running time to live, in seconds.
    #[arg(long)]
    pub ttl_secs: Option<u64>,
    #[arg(long, value_enum)]
    pub on_expiry: Option<OnExpiry>,
    #[arg(long, value_enum)]
    pub class: Option<Class>,
    /// How long the server waits for the guest to be ready, in seconds.
    #[arg(long)]
    pub ready_timeout_secs: Option<u64>,
    /// A data disk at this guest path, which keeps disk versions. Only a boot takes one.
    #[arg(long, requires = "data_disk_gib", conflicts_with_all = ["snapshot", "startup"])]
    pub data_disk: Option<String>,
    /// The size of the data disk, in GiB (1 to 256); with `--from-version`, that version's.
    #[arg(long, requires = "data_disk", value_parser = clap::value_parser!(u32).range(1..=256))]
    pub data_disk_gib: Option<u32>,
    /// The data disk begins as this disk version of the tenant.
    #[arg(long, requires = "data_disk")]
    pub from_version: Option<String>,
    /// The sandbox keeps disk versions of its root disk too. Only a boot takes it.
    #[arg(long, default_value_t = false)]
    pub root_versions: bool,
    /// The root begins as the root of this disk version of the tenant.
    #[arg(long, value_name = "ID")]
    pub root_from_version: Option<String>,
    #[command(flatten)]
    pub rules: RulesArgs,
    /// The guest gives back what its kernel caches once its workload rested for this many
    /// seconds; 0 never.
    #[arg(long, value_parser = clap::value_parser!(u32).range(0..=86_400))]
    pub idle_reclaim_after_secs: Option<u32>,
    /// What the caches must have grown by first, in MiB.
    #[arg(long, requires = "idle_reclaim_after_secs",
        value_parser = clap::value_parser!(u32).range(1..=1_048_576))]
    pub idle_reclaim_min_growth_mib: Option<u32>,
    /// The CPU, in thousandths of one, that a resting workload uses at most.
    #[arg(long, requires = "idle_reclaim_after_secs",
        value_parser = clap::value_parser!(u32).range(1..=1_000_000))]
    pub idle_reclaim_max_cpu_millicores: Option<u32>,
    /// The whole create request as a JSON file, in place of every other option.
    #[arg(long, conflicts_with_all = ["template", "snapshot", "startup", "vcpus", "mem_mib",
        "warm", "labels", "env", "ttl_secs", "on_expiry", "class", "ready_timeout_secs",
        "data_disk", "data_disk_gib", "from_version", "root_versions", "root_from_version",
        "keep_last_count", "keep_last_secs", "versions_max_bytes", "idle_reclaim_after_secs",
        "idle_reclaim_min_growth_mib", "idle_reclaim_max_cpu_millicores"])]
    pub request: Option<PathBuf>,
}

/// The rules of a sandbox's disk versions.
#[derive(Clone, Debug, Default, Args)]
pub struct RulesArgs {
    /// The newest this many disk versions stay.
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..=4_294_967_295))]
    pub keep_last_count: Option<u64>,
    /// Disk versions younger than this many seconds stay.
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    pub keep_last_secs: Option<u64>,
    /// The space of the disk versions, in bytes; the size of the disk where it is left out.
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    pub versions_max_bytes: Option<u64>,
}

impl RulesArgs {
    /// The rules the options name; `None` where they name none.
    pub fn rules(&self) -> Option<models::DiskVersionRules> {
        let rules = models::DiskVersionRules {
            keep_last_count: self.keep_last_count,
            keep_last_secs: self.keep_last_secs,
            max_bytes: self.versions_max_bytes,
        };
        (rules != models::DiskVersionRules::default()).then_some(rules)
    }
}

impl CreateArgs {
    /// The create request the options name; `None` where it comes from `--request`.
    pub fn request(&self) -> Result<Option<CreateSandboxRequest>, String> {
        if self.request.is_some() {
            return Ok(None);
        }
        let Some(template) = self.template.clone() else {
            return Err("give --template or --request".to_string());
        };
        let restore = self.snapshot.is_some() || self.startup;
        if restore && (self.vcpus.is_some() || self.mem_mib.is_some()) {
            return Err(
                "--vcpus and --mem-mib size a boot; a restore takes its checkpoint's".to_string(),
            );
        }
        let source = match (&self.snapshot, self.startup) {
            (Some(snapshot), _) => CreateSource::RestoreSource(RestoreSource::new(
                models::restore_source::Kind::Restore,
                RestoreFrom::SnapshotRestore(SnapshotRestore::new(
                    models::snapshot_restore::Kind::Snapshot,
                    snapshot.clone(),
                )),
                template,
            )),
            (None, true) => CreateSource::RestoreSource(RestoreSource::new(
                models::restore_source::Kind::Restore,
                RestoreFrom::StartupRestore(StartupRestore::new(
                    models::startup_restore::Kind::Startup,
                )),
                template,
            )),
            (None, false) => CreateSource::BootSource(BootSource {
                vcpus: self.vcpus,
                mem_mib: self.mem_mib,
                ..BootSource::new(models::boot_source::Kind::Boot, template)
            }),
        };
        let mut request = CreateSandboxRequest::new(source);
        request.delivery = self.warm.map(|warm| Delivery {
            warm: Some(match warm {
                Warm::Prefer => models::delivery::Warm::Prefer,
                Warm::Never => models::delivery::Warm::Never,
            }),
        });
        if !self.labels.is_empty() {
            request.labels = Some(self.labels.iter().cloned().collect::<HashMap<_, _>>());
        }
        if !self.env.is_empty() {
            agentrun_domain::check_env(self.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                .map_err(|error| error.to_string())?;
            request.env = Some(self.env.iter().cloned().collect::<HashMap<_, _>>());
        }
        if self.ttl_secs.is_some() || self.on_expiry.is_some() {
            request.lifecycle = Some(LifecycleRequest {
                ttl_secs: self.ttl_secs,
                on_expiry: self.on_expiry.map(|action| match action {
                    OnExpiry::Kill => models::ExpiryAction::Kill,
                    OnExpiry::Pause => models::ExpiryAction::Pause,
                }),
                ..LifecycleRequest::default()
            });
        }
        request.class = self.class.map(|class| match class {
            Class::LatencySensitive => models::SandboxClass::LatencySensitive,
            Class::BestEffort => models::SandboxClass::BestEffort,
        });
        request.timeout_secs = self.ready_timeout_secs;
        request.idle_reclaim =
            (self.idle_reclaim_after_secs).map(|after_secs| models::SandboxIdleReclaimRequest {
                after_secs,
                min_growth_mib: self.idle_reclaim_min_growth_mib,
                max_cpu_millicores: self.idle_reclaim_max_cpu_millicores,
            });
        let roots = self.root_versions || self.root_from_version.is_some();
        match (&self.data_disk, self.data_disk_gib) {
            (Some(path), Some(size_gib)) => {
                request.data_disk = Some(models::DataDisk {
                    from_version: self.from_version.clone(),
                    ..models::DataDisk::new(path.clone(), size_gib)
                });
            }
            _ if self.rules.rules().is_some() && !roots => {
                return Err(
                    "the rules of disk versions are of a data disk or of the root: give \
                     --data-disk or --root-versions"
                        .to_string(),
                );
            }
            _ if self.from_version.is_some() => {
                return Err("--from-version is of a data disk: give --data-disk".to_string());
            }
            _ => {}
        }
        if request.data_disk.is_some() || roots {
            request.disk_versions = Some(models::DiskVersionsRequest {
                root: self.root_versions.then_some(true),
                root_from_version: self.root_from_version.clone(),
                rules: self.rules.rules(),
            });
        }
        Ok(Some(request))
    }
}

/// A sandbox state, as a list filters by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum State {
    Creating,
    Restoring,
    Running,
    Snapshotting,
    Forking,
    Pausing,
    Paused,
    Archiving,
    Resuming,
    RollingBack,
    Killing,
    Quarantined,
}

impl State {
    pub fn model(self) -> models::SandboxState {
        use models::SandboxState as S;
        match self {
            State::Creating => S::Creating,
            State::Restoring => S::Restoring,
            State::Running => S::Running,
            State::Snapshotting => S::Snapshotting,
            State::Forking => S::Forking,
            State::Pausing => S::Pausing,
            State::Paused => S::Paused,
            State::Archiving => S::Archiving,
            State::Resuming => S::Resuming,
            State::RollingBack => S::RollingBack,
            State::Killing => S::Killing,
            State::Quarantined => S::Quarantined,
        }
    }
}

/// The options of `sandbox list`.
#[derive(Debug, Args)]
pub struct SandboxListArgs {
    /// Only sandboxes in this state; repeated.
    #[arg(long = "state", value_enum)]
    pub states: Vec<State>,
    /// Only sandboxes with this label `key=value`; repeated, at most 16.
    #[arg(long = "label", value_parser = parse_key_value)]
    pub labels: Vec<(String, String)>,
    /// Fails instead of answering a partial page.
    #[arg(long)]
    pub consistent: bool,
    #[command(flatten)]
    pub list: ListArgs,
}

impl SandboxListArgs {
    pub fn query(&self) -> agentrun_sdk::SandboxQuery {
        agentrun_sdk::SandboxQuery {
            page: self.list.page(),
            states: self.states.iter().map(|state| state.model()).collect(),
            labels: self.labels.clone(),
            consistent: self.consistent,
        }
    }
}

/// The options of `sandbox exec`.
#[derive(Debug, Args)]
pub struct ExecArgs {
    #[arg(value_parser = parse_sandbox)]
    pub id: SandboxId,
    /// The working directory.
    #[arg(long)]
    pub cwd: Option<String>,
    /// An environment variable `NAME=value`; repeated.
    #[arg(long = "env", value_parser = parse_key_value)]
    pub env: Vec<(String, String)>,
    /// The user to run as: a name or a uid the guest lists.
    #[arg(long)]
    pub user: Option<String>,
    /// Runs the command in the Android of an Android sandbox, not beside it: with the environment
    /// that Android gives its services.
    #[arg(long, conflicts_with_all = ["cwd", "env", "user", "name", "hardened", "sandbox"])]
    pub android: bool,
    #[command(flatten)]
    pub confine: ConfineArgs,
    /// Makes the command the sandbox's one running command of this name: while it runs, another
    /// exec of the name starts nothing and joins it.
    #[arg(long)]
    pub name: Option<String>,
    /// When the guest starts the command again after it ended: this exec answers its first end.
    #[arg(long, value_enum, requires = "name")]
    pub restart: Option<Restart>,
    /// What the guest asks the command to see whether it is well, `tcp:PORT` or `http:PORT/PATH` of
    /// its loopback address; a command that fails it is ended.
    #[arg(long, value_parser = parse_liveness, requires = "name")]
    pub liveness: Option<agentrun_sdk::data_plane::LivenessProbe>,
    /// The time between two liveness checks.
    #[arg(long, value_name = "MS", default_value_t = 10_000, value_parser = clap::value_parser!(u32).range(100..), requires = "liveness")]
    pub liveness_period_ms: u32,
    /// The time that one liveness check has.
    #[arg(long, value_name = "MS", default_value_t = 1_000, value_parser = clap::value_parser!(u32).range(10..), requires = "liveness")]
    pub liveness_timeout_ms: u32,
    /// The liveness checks that fail one after the other before the command is ended.
    #[arg(long, value_name = "COUNT", default_value_t = 3, value_parser = clap::value_parser!(u32).range(1..), requires = "liveness")]
    pub liveness_failures: u32,
    /// Holds the command together with everything it starts: a kill ends all of it, also a
    /// program that began a session of its own, and the JSON output states the CPU time it used.
    #[arg(long, conflicts_with = "android")]
    pub whole_tree: bool,
    /// Sends this process's standard input to the command.
    #[arg(long, short)]
    pub interactive: bool,
    /// The command and its arguments.
    #[arg(last = true, required = true, num_args = 1..)]
    pub argv: Vec<String>,
}

impl ExecArgs {
    pub fn request(&self) -> agentrun_sdk::data_plane::ExecRequest {
        if self.android {
            return agentrun_sdk::data_plane::ExecRequest::in_android(&self.argv);
        }
        agentrun_sdk::data_plane::ExecRequest {
            argv: self.argv.clone(),
            cwd: self.cwd.clone(),
            env: self.env.iter().cloned().collect(),
            run_as: self
                .user
                .clone()
                .map(|name| agentrun_sdk::data_plane::RunAs::User { name }),
            confinement: self.confine.confinement(),
            name: self.name.clone(),
            supervision: self.supervision(),
            whole_tree: self.whole_tree,
            ..agentrun_sdk::data_plane::ExecRequest::default()
        }
    }

    /// How the guest is to look after the command; none where the caller asked for nothing of it.
    fn supervision(&self) -> Option<agentrun_sdk::data_plane::Supervision> {
        if self.restart.is_none() && self.liveness.is_none() {
            return None;
        }
        let liveness = self
            .liveness
            .clone()
            .map(|probe| agentrun_sdk::data_plane::Liveness {
                probe,
                period_ms: self.liveness_period_ms,
                timeout_ms: self.liveness_timeout_ms,
                failure_threshold: self.liveness_failures,
                initial_delay_ms: None,
            });
        Some(agentrun_sdk::data_plane::Supervision {
            liveness,
            restart: self.restart.map(Restart::policy),
        })
    }
}

/// How a command of `sandbox exec` or `sandbox pty` is confined inside the guest.
#[derive(Debug, Default, Args)]
pub struct ConfineArgs {
    /// Runs it without a capability and behind a filter that refuses it sockets to the host, mounts
    /// and what else no workload needs of the guest's kernel.
    #[arg(long, conflicts_with = "sandbox")]
    pub hardened: bool,
    /// Runs it in a sandbox of its own inside the guest: it sees no other process, reads the
    /// guest's files and writes none but its own `/tmp` and its workspace.
    #[arg(long, requires = "user")]
    pub sandbox: bool,
    /// Leaves the sandbox the guest's network; it has one of its own, with nobody in it, by default.
    #[arg(long, requires = "sandbox")]
    pub share_network: bool,
    /// How long the sandbox may run; it is killed then and exits with 137.
    #[arg(long, value_name = "MS", default_value_t = 60_000, value_parser = clap::value_parser!(u32).range(1..=3_600_000), requires = "sandbox")]
    pub timeout_ms: u32,
    /// The workspace that the sandbox finds at `/workspace`, as `workspace create` names it.
    #[arg(long, value_name = "ID", requires = "sandbox")]
    pub workspace: Option<String>,
}

impl ConfineArgs {
    /// The confinement asked for; none is the guest's default.
    pub fn confinement(&self) -> Option<agentrun_sdk::data_plane::Confinement> {
        use agentrun_sdk::data_plane::{Confinement, SandboxNetwork, SandboxOptions};
        if self.hardened {
            return Some(Confinement::Hardened);
        }
        self.sandbox.then(|| {
            Confinement::Sandbox(SandboxOptions {
                network: match self.share_network {
                    true => SandboxNetwork::Shared,
                    false => SandboxNetwork::Private,
                },
                timeout: std::time::Duration::from_millis(self.timeout_ms.into()),
                workspace: self.workspace.clone(),
            })
        })
    }
}

/// When a guest starts a command again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Restart {
    Never,
    /// After an end by a signal, a failed liveness check or an exit code other than 0.
    OnFailure,
    Always,
}

impl Restart {
    fn policy(self) -> agentrun_sdk::data_plane::RestartPolicy {
        use agentrun_sdk::data_plane::RestartPolicy;
        match self {
            Restart::Never => RestartPolicy::Never,
            Restart::OnFailure => RestartPolicy::OnFailure,
            Restart::Always => RestartPolicy::Always,
        }
    }
}

/// The options of `sandbox pty`.
#[derive(Debug, Args)]
pub struct PtyArgs {
    #[arg(value_parser = parse_sandbox)]
    pub id: SandboxId,
    /// The terminal's rows; this terminal's by default.
    #[arg(long)]
    pub rows: Option<u32>,
    /// The terminal's columns; this terminal's by default.
    #[arg(long)]
    pub cols: Option<u32>,
    /// The user to run as.
    #[arg(long)]
    pub user: Option<String>,
    /// Runs the program in the Android of an Android sandbox, not beside it.
    #[arg(long, conflicts_with_all = ["user", "hardened", "sandbox"])]
    pub android: bool,
    #[command(flatten)]
    pub confine: ConfineArgs,
    /// The program; a shell by default.
    #[arg(last = true)]
    pub argv: Vec<String>,
}

impl PtyArgs {
    /// The program that the terminal runs.
    pub fn program(&self) -> Vec<String> {
        let shell = if self.android {
            "/system/bin/sh"
        } else {
            "/bin/sh"
        };
        let argv = match self.argv.is_empty() {
            true => vec![shell.to_owned()],
            false => self.argv.clone(),
        };
        match self.android {
            true => agentrun_sdk::data_plane::ExecRequest::in_android(argv).argv,
            false => argv,
        }
    }
}

/// How a sandbox pauses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum PauseKind {
    Memory,
    FilesystemOnly,
}

/// Where a pause keeps its checkpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Retention {
    NodeLocal,
    Archived,
}

/// The options of `sandbox pause`.
#[derive(Debug, Args)]
pub struct PauseArgs {
    #[arg(value_parser = parse_sandbox)]
    pub id: SandboxId,
    #[arg(long, value_enum)]
    pub kind: Option<PauseKind>,
    #[arg(long, value_enum)]
    pub retention: Option<Retention>,
    /// Waits for an archived pause's operation to end.
    #[arg(long)]
    pub wait: bool,
}

impl PauseArgs {
    pub fn request(&self) -> PauseRequest {
        PauseRequest {
            kind: self.kind.map(|kind| match kind {
                PauseKind::Memory => models::PauseKind::Memory,
                PauseKind::FilesystemOnly => models::PauseKind::FilesystemOnly,
            }),
            retention: self.retention.map(|retention| match retention {
                Retention::NodeLocal => models::PauseRetention::NodeLocal,
                Retention::Archived => models::PauseRetention::Archived,
            }),
            ..PauseRequest::default()
        }
    }
}

/// The resume request of `sandbox resume`.
pub fn resume_request(vcpus: Option<u32>, mem_mib: Option<u64>) -> ResumeRequest {
    ResumeRequest {
        vcpus,
        mem_mib,
        ..ResumeRequest::default()
    }
}

/// The options of `sandbox snapshot`.
#[derive(Debug, Args)]
pub struct SnapshotArgs {
    #[arg(value_parser = parse_sandbox)]
    pub id: SandboxId,
    /// Stores the checkpoint durably (a cell's default; a standalone node refuses it).
    #[arg(long, conflicts_with = "no_publish")]
    pub publish: bool,
    /// Keeps the checkpoint on its node (a standalone node's only form).
    #[arg(long)]
    pub no_publish: bool,
    /// Waits for a cell's snapshot operation to end.
    #[arg(long)]
    pub wait: bool,
}

impl SnapshotArgs {
    pub fn request(&self) -> SnapshotRequest {
        SnapshotRequest {
            publish: if self.publish {
                Some(true)
            } else if self.no_publish {
                Some(false)
            } else {
                None
            },
            ..SnapshotRequest::default()
        }
    }
}

/// The options of `sandbox set-network-policy`.
#[derive(Debug, Args)]
pub struct SetPolicyArgs {
    #[arg(value_parser = parse_sandbox)]
    pub id: SandboxId,
    /// The binding's revision this change replaces.
    #[arg(long)]
    pub expected_revision: u64,
    /// A restriction `policy_id@version`; repeated, intersecting.
    #[arg(long = "restriction", value_parser = parse_policy_ref)]
    pub restrictions: Vec<NetworkPolicyReference>,
    /// A grant `policy_id@version`; repeated, one union.
    #[arg(long = "grant", value_parser = parse_policy_ref)]
    pub grants: Vec<NetworkPolicyReference>,
    /// An explicitly empty grant list, which allows nothing.
    #[arg(long, conflicts_with = "grants")]
    pub no_grants: bool,
}

impl SetPolicyArgs {
    pub fn request(&self) -> UpdateNetworkPolicyRequest {
        let grants = if self.no_grants {
            Some(Vec::new())
        } else if self.grants.is_empty() {
            None
        } else {
            Some(self.grants.clone())
        };
        UpdateNetworkPolicyRequest::new(
            self.expected_revision,
            NetworkPolicySelection {
                restrictions: self.restrictions.clone(),
                grants,
                inline: None,
            },
        )
    }
}

#[derive(Debug, Subcommand)]
pub enum FilesCommand {
    /// Writes a local file (or `-` for standard input) into the guest.
    Upload {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        local: PathBuf,
        remote: String,
        /// The permission bits of a created file, in octal.
        #[arg(long, value_parser = parse_mode)]
        mode: Option<u32>,
        /// Writes into the file as bytes arrive, instead of replacing it at the end.
        #[arg(long)]
        in_place: bool,
        /// Asks the agent for the bytes' SHA-256.
        #[arg(long)]
        sha256: bool,
    },
    /// Reads a guest file into a local file (or `-` for standard output).
    Download {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        remote: String,
        local: PathBuf,
        /// Asks the agent for the bytes' SHA-256.
        #[arg(long)]
        sha256: bool,
    },
    /// Reads a guest file's metadata.
    Stat {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        path: String,
        /// Reads a symbolic link itself rather than its target.
        #[arg(long)]
        no_follow: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum WorkspaceCommand {
    /// Makes a workspace over a guest directory: `sandbox exec --sandbox --workspace` writes into
    /// it, and the directory stays as it is until the workspace is committed.
    Create {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        /// The guest's directory; no link may lead to it.
        base: String,
        /// The workspace's ID; a fresh one by default.
        #[arg(long, value_name = "ID")]
        name: Option<String>,
    },
    /// Writes what a workspace changed into a local file (or `-` for standard output): an
    /// uncompressed image layer, of 16 MiB at most.
    Diff {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        workspace: String,
        local: PathBuf,
    },
    /// Writes what a workspace changed into its directory, and ends the workspace.
    Commit {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        workspace: String,
    },
    /// Drops a workspace and what it changed.
    Delete {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        workspace: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum PolicyCommand {
    /// Validates and normalizes a policy document offline, and prints its content digest.
    Compile { file: PathBuf },
    /// Publishes a document as a policy version (content-idempotent).
    Publish {
        policy_id: String,
        version: String,
        file: PathBuf,
    },
    /// Reads a policy version.
    Get { policy_id: String, version: String },
    /// Lists the tenant's policy versions.
    List {
        #[arg(long)]
        policy_id: Option<String>,
        #[command(flatten)]
        list: ListArgs,
    },
    /// Retires a version: no new selection may reference it.
    Retire { policy_id: String, version: String },
    /// Revokes a version, irreversibly: every running binding that pins it is closed or replaced.
    Revoke { policy_id: String, version: String },
}

#[derive(Debug, Subcommand)]
pub enum SnapshotCommand {
    /// Lists the ready snapshots the tenant may read.
    List(ListArgs),
    /// Reads a snapshot.
    Get { artifact_id: String },
    /// Deletes a snapshot.
    Delete { artifact_id: String },
}

#[derive(Debug, Subcommand)]
pub enum ToolkitCommand {
    /// Starts a toolkit's build and prints the toolkit and the build's operation.
    Create {
        /// The request, a JSON file: the source with its key where it needs one, the format and
        /// the options. A key has no option of its own, so that no process list shows it.
        file: PathBuf,
        /// Waits for the build's end.
        #[arg(long)]
        wait: bool,
        /// The longest wait, in seconds.
        #[arg(long, default_value_t = 900)]
        wait_secs: u64,
    },
    /// Lists the tenant's toolkits.
    List(ListArgs),
    /// Reads a toolkit.
    Get { toolkit_id: String },
    /// Has the nodes hold the toolkit's image ahead of starts.
    Push { toolkit_id: String },
    /// Lets the nodes fetch it at the first start that mounts it.
    Unpush { toolkit_id: String },
    /// Deletes a toolkit: no new sandbox may mount it.
    Delete { toolkit_id: String },
}

#[derive(Debug, Subcommand)]
pub enum DiskVersionCommand {
    /// Takes a disk version of a running sandbox's data disk.
    Take {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        /// The idempotency key of this take. The same key answers the same disk version; a new
        /// key cuts another one, so send a take that failed again with its key.
        #[arg(long, value_parser = parse_key)]
        key: IdempotencyKey,
        /// A label `name=value`; repeated.
        #[arg(long = "label", value_parser = parse_key_value)]
        labels: Vec<(String, String)>,
        /// No rule drops the disk version.
        #[arg(long)]
        keep: bool,
        /// Asks for a copy that outlives the node.
        #[arg(long)]
        durable: bool,
        /// The disk version ends this many seconds after it was taken.
        #[arg(long)]
        expires_after_secs: Option<u64>,
        /// The disk version holds the root disk too, of a sandbox that was created for it. Such
        /// a version is never durable.
        #[arg(long, conflicts_with = "durable")]
        root: bool,
    },
    /// Lists a sandbox's disk versions, oldest first, with the rules in force.
    List {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        #[command(flatten)]
        list: ListArgs,
    },
    /// Replaces the whole set of rules: a rule that is not given is gone.
    Rules {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        #[command(flatten)]
        rules: RulesArgs,
    },
    /// Adds labels to a disk version, sets or clears its mark and its end time.
    Amend {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        version_id: String,
        /// A label `name=value`, added to those it has; repeated.
        #[arg(long = "label", value_parser = parse_key_value)]
        labels: Vec<(String, String)>,
        /// Whether a rule may drop it: `true` marks it, `false` takes the mark away.
        #[arg(long)]
        keep: Option<bool>,
        /// Asks for a copy that outlives the node.
        #[arg(long)]
        durable: bool,
        /// It ends this many seconds from now; 0 takes its end time away.
        #[arg(long)]
        expires_after_secs: Option<u64>,
    },
    /// Drops a disk version, whatever holds it.
    Delete {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        version_id: String,
    },
    /// Searches the disk versions of all sandboxes, newest first. A page may be short or empty
    /// and have a next one.
    Search {
        /// Of this sandbox alone.
        #[arg(long, value_parser = parse_sandbox)]
        sandbox: Option<SandboxId>,
        /// A label `name=value` that they have; repeated.
        #[arg(long = "label", value_parser = parse_key_value)]
        labels: Vec<(String, String)>,
        /// In this state alone.
        #[arg(long)]
        state: Option<DiskVersionStateArg>,
        /// Taken at this time or later, in milliseconds since 1970.
        #[arg(long)]
        taken_from_ms: Option<u64>,
        /// Taken before this time.
        #[arg(long)]
        taken_before_ms: Option<u64>,
        #[command(flatten)]
        list: ListArgs,
    },
    /// Reads a disk version by its ID alone. One that was taken a moment ago may not be there
    /// yet.
    Get { version_id: String },
    /// What the disk versions of each sandbox and the durable ones together take: an estimate.
    Usage(ListArgs),
}

/// A state of a disk version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum DiskVersionStateArg {
    Local,
    Uploading,
    Durable,
    Ended,
    Lost,
}

impl DiskVersionStateArg {
    pub fn model(self) -> models::DiskVersionState {
        use models::DiskVersionState as S;
        match self {
            DiskVersionStateArg::Local => S::Local,
            DiskVersionStateArg::Uploading => S::Uploading,
            DiskVersionStateArg::Durable => S::Durable,
            DiskVersionStateArg::Ended => S::Ended,
            DiskVersionStateArg::Lost => S::Lost,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum DesktopCommand {
    /// Opens the desktop, or finds it open, and prints its user and its certificate's digest.
    Open {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        /// The file of the desktop's login, which this makes where there is none. Keep it: only
        /// it reaches the desktop again.
        #[arg(long)]
        grant: PathBuf,
    },
    /// Reads the desktop of a grant without changing it.
    Inspect {
        /// The file `open` wrote.
        #[arg(long)]
        grant: PathBuf,
    },
    /// Signs the user off and closes the desktop; its grant opens nothing again.
    Close {
        /// The file `open` wrote.
        #[arg(long)]
        grant: PathBuf,
    },
    /// Opens the desktop and writes a link that shows it in a browser to a new file. Whoever has the
    /// link has the desktop, so it is not printed.
    Browser {
        /// The file `open` wrote.
        #[arg(long)]
        grant: PathBuf,
        /// The origin of the desktop gateway, such as `https://desktop.example.com`.
        #[arg(long, value_parser = parse_origin)]
        gateway: BrowserOrigin,
        /// The file to write the link to; there is none yet.
        #[arg(long)]
        link: PathBuf,
        /// How long the page may connect, 60 to 86,400 seconds.
        #[arg(long, default_value_t = 28_800, value_parser = clap::value_parser!(u32).range(60..=86_400))]
        ttl_secs: u32,
    },
    /// Writes a PNG of the screen to a new file. It needs no service in the guest, and wakes no
    /// paused sandbox.
    Screen {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        /// The file to write; there is none yet.
        #[arg(long)]
        output: PathBuf,
    },
    /// Moves, taps, drags and turns the wheel at pixels of the screen, in order.
    Pointer {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        /// A JSON file such as `{"actions":[{"kind":"tap","at":{"x":10,"y":10}}]}`; the kinds are
        /// `move`, `tap`, `drag` and `wheel`, 1 to 32 of them.
        #[arg(long)]
        actions: PathBuf,
    },
    /// Asks a macOS desktop one thing of its accessibility tree and prints the answer. It wakes a
    /// paused sandbox.
    Accessibility {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        /// A JSON file such as `{"operation":"tree","application":null,"depth":8,"elements":500}`;
        /// the operations are `tree`, `element_at`, `press`, `set_value`, `focus`, `keys` and
        /// `scroll`.
        #[arg(long)]
        request: PathBuf,
    },
    /// Collects a Windows guest's services, sessions, network, devices and last events into a new
    /// file. It holds the tenant's data, so only its owner can read the file.
    Diagnose {
        #[arg(value_parser = parse_sandbox)]
        id: SandboxId,
        /// The file to write; there is none yet.
        #[arg(long)]
        output: PathBuf,
    },
    /// Serves the desktop on a loopback port for a native RDP client, until interrupted.
    Connect {
        /// The file `open` wrote.
        #[arg(long)]
        grant: PathBuf,
        /// The loopback address to listen on; port 0 takes a free one.
        #[arg(long, default_value = "127.0.0.1:0")]
        listen: SocketAddr,
        /// The RDP file to write for the client; it holds no password.
        #[arg(long)]
        rdp_file: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub enum OperationCommand {
    /// Reads an operation.
    Get { id: agentrun_sdk::Uuid },
    /// Waits for an operation to end.
    Wait {
        id: agentrun_sdk::Uuid,
        /// The longest wait, in seconds.
        #[arg(long, default_value_t = 1800)]
        wait_secs: u64,
    },
}

/// Parses a sandbox ID.
pub fn parse_sandbox(text: &str) -> Result<SandboxId, String> {
    SandboxId::parse(text).map_err(|error| error.to_string())
}

/// Parses the origin of a desktop gateway.
pub fn parse_origin(text: &str) -> Result<BrowserOrigin, String> {
    BrowserOrigin::parse(text).map_err(|error| error.to_string())
}

/// Parses a template name `owner/name`.
pub fn parse_template(text: &str) -> Result<TemplateName, String> {
    TemplateName::parse(text).map_err(|error| error.to_string())
}

/// Parses an idempotency key.
pub fn parse_key(text: &str) -> Result<IdempotencyKey, String> {
    IdempotencyKey::parse(text).map_err(|error| error.to_string())
}

/// Parses a liveness check: `tcp:PORT`, or `http:PORT/PATH` with its path from the slash on.
pub fn parse_liveness(text: &str) -> Result<agentrun_sdk::data_plane::LivenessProbe, String> {
    use agentrun_sdk::data_plane::{HttpLivenessProbe, LivenessProbe, TcpLivenessProbe};
    let port_of = |port: &str| {
        let port = port.parse::<u16>().ok().filter(|port| *port > 0);
        port.map(u32::from)
            .ok_or_else(|| format!("{text:?} names no port of 1 to 65535"))
    };
    match text.split_once(':') {
        Some(("tcp", port)) => Ok(LivenessProbe::Tcp(TcpLivenessProbe {
            port: port_of(port)?,
        })),
        Some(("http", rest)) => {
            let slash = rest.find('/').unwrap_or(rest.len());
            let (port, path) = rest.split_at(slash);
            Ok(LivenessProbe::Http(HttpLivenessProbe {
                port: port_of(port)?,
                path: if path.is_empty() { "/" } else { path }.to_owned(),
            }))
        }
        _ => Err(format!("{text:?} is neither tcp:PORT nor http:PORT/PATH")),
    }
}

/// Parses `key=value`: a nonempty key without `=`, then any value.
pub fn parse_key_value(text: &str) -> Result<(String, String), String> {
    match text.split_once('=') {
        Some((key, value)) if !key.is_empty() => Ok((key.to_string(), value.to_string())),
        _ => Err(format!("{text:?} is not key=value")),
    }
}

/// Parses a policy reference `policy_id@version`.
pub fn parse_policy_ref(text: &str) -> Result<NetworkPolicyReference, String> {
    match text.split_once('@') {
        Some((id, version)) if !id.is_empty() && !version.is_empty() => Ok(
            NetworkPolicyReference::new(id.to_string(), version.to_string()),
        ),
        _ => Err(format!("{text:?} is not policy_id@version")),
    }
}

/// Parses permission bits in octal: `644`, `0644` or `0o644`.
pub fn parse_mode(text: &str) -> Result<u32, String> {
    let digits = text.strip_prefix("0o").unwrap_or(text);
    match u32::from_str_radix(digits, 8) {
        Ok(mode) if mode <= 0o7777 => Ok(mode),
        _ => Err(format!("{text:?} is not octal permission bits")),
    }
}

#[cfg(test)]
#[path = "cli.test.rs"]
mod tests;
