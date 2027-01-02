//! The `mounts`, `artifact_storage`, `template`, `migration` and `replica` sections.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use agentrun_domain::ProviderName;
use serde::Deserialize;

use crate::values::Check;

/// The live mount providers a node may state to the cell.
const PROVIDERS_MAX: usize = 32;

/// One MiB.
const MIB: u64 = 1_024 * 1_024;

/// The longest hold of a workload before a pause that any sandbox may ask, in milliseconds.
const WORKLOAD_HOLD_MAX_MS: u32 = 600_000;

/// The `[mounts]` section.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MountsSettings {
    /// One subdirectory per tenant; absent, a mount naming a secret is refused.
    pub credentials_dir: Option<PathBuf>,
    /// The host's directories and sockets that a sandbox of a standalone node may mount, each
    /// named exactly; empty, none. A managed node lists none.
    pub host_paths: Vec<PathBuf>,
    /// How long a pause may take to stop the workload and write back what it stored in the live
    /// mounts its checkpoint keeps, where the sandbox names no budget.
    pub workload_hold_budget_ms: u32,
    /// The most a sandbox may name for it: a drain of the node waits for each such pause.
    pub workload_hold_budget_max_ms: u32,
    /// Has a managed node take a provider of kind `s3`, whose one process on the node holds the
    /// credentials of every tenant that mounts through it.
    pub allow_shared_mount_server: bool,
    /// The most memory the mount server takes, the page cache of its files with it. A node with
    /// a provider sells that much less.
    pub server_memory_mib: u64,
    /// Live mount providers, by name.
    pub providers: BTreeMap<String, MountProvider>,
}

impl Default for MountsSettings {
    fn default() -> Self {
        MountsSettings {
            credentials_dir: None,
            host_paths: Vec::new(),
            workload_hold_budget_ms: 10_000,
            workload_hold_budget_max_ms: 60_000,
            allow_shared_mount_server: false,
            server_memory_mib: 1_024,
            providers: BTreeMap::new(),
        }
    }
}

/// The kind of a live mount provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    /// An S3 API store.
    S3,
}

/// `[mounts.providers.<name>]`: one live mount provider.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountProvider {
    /// The provider's kind.
    pub kind: ProviderKind,
    /// Live mounts the provider serves at once.
    pub max_mounts: u32,
    /// The server binary.
    pub server: PathBuf,
    /// The store's endpoint.
    pub endpoint: String,
    /// The store's region.
    pub region: Option<String>,
    /// The store's product.
    pub product: Option<String>,
    /// The bound on the cache of one mount's server, in bytes; 10 GiB where unset. Files that
    /// the store lacks count too: past the bound, writes wait for the store.
    pub cache_max_bytes: Option<u64>,
    /// The mode of a file whose object in the store says none: `0o666` where unset. `0o777` has a
    /// volume of programs run them.
    pub file_mode: Option<u32>,
    /// Whether an object's metadata keep the mode, the owner and the times of its file, and say
    /// which file is a link: they do where unset. It takes a request of its own at the first use
    /// of each file that is not small.
    pub keep_attributes: Option<bool>,
}

impl MountsSettings {
    /// The memory the node keeps for its mount server, in MiB: none without a provider.
    pub fn held_memory_mib(&self) -> u64 {
        if self.providers.is_empty() {
            0
        } else {
            self.server_memory_mib
        }
    }

    pub(crate) fn check(&self, check: &mut Check) {
        check.range(
            "mounts.server_memory_mib",
            self.server_memory_mib,
            256,
            65_536,
        );
        if let Some(dir) = &self.credentials_dir {
            check.absolute("mounts.credentials_dir", dir);
        }
        for path in &self.host_paths {
            check.absolute("mounts.host_paths", path);
            // A guest that writes the outer one could put a link where the inner one is.
            let nested = |other: &PathBuf| other != path && path.starts_with(other);
            if self.host_paths.iter().any(nested) {
                check.fail(
                    "mounts.host_paths",
                    format!("{} is below another entry", path.display()),
                );
            }
        }
        let (budget, most) = (
            self.workload_hold_budget_ms,
            self.workload_hold_budget_max_ms,
        );
        if !(1..=WORKLOAD_HOLD_MAX_MS).contains(&most) {
            check.fail(
                "mounts.workload_hold_budget_max_ms",
                "is 1 to 600000 milliseconds",
            );
        }
        if budget == 0 || budget > most {
            check.fail(
                "mounts.workload_hold_budget_ms",
                format!("is 1 to {most} milliseconds, the node's maximum"),
            );
        }
        if self.providers.len() > PROVIDERS_MAX {
            check.fail("mounts.providers", "a node has at most 32 providers");
        }
        for (name, provider) in &self.providers {
            let key = format!("mounts.providers.{name}");
            if ProviderName::parse(name).is_err() {
                check.fail(
                    &key,
                    "a provider name is 1 to 64 of [a-z0-9.-], the first a letter or digit",
                );
            }
            check.at_least(&format!("{key}.max_mounts"), provider.max_mounts, 1);
            check.absolute(&format!("{key}.server"), &provider.server);
            check.not_empty(&format!("{key}.endpoint"), &provider.endpoint);
            if provider
                .file_mode
                .is_some_and(|mode| mode & !0o777 != 0 || mode & 0o400 == 0)
            {
                check.fail(
                    format!("{key}.file_mode"),
                    "is permission bits (0o400 to 0o777) that let the owner read",
                );
            }
        }
    }
}

/// The `[artifact_storage]` section.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ArtifactStorageSettings {
    /// The artifact root; `<first data directory>/artifacts` where unset.
    pub root: Option<PathBuf>,
    /// The node's durable origin.
    pub origin: Option<Origin>,
}

/// The node's durable origin: an S3 API store, or one host's directory for tests and drills.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Origin {
    /// Any store that speaks the S3 API.
    S3(S3Origin),
    /// One host's directory: never a cell's durability.
    Filesystem {
        /// The origin's ID.
        id: String,
        /// The directory.
        root: PathBuf,
    },
}

/// How an S3 store is addressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Addressing {
    /// The bucket in the path.
    #[default]
    Path,
    /// The bucket in the host.
    VirtualHost,
}

/// An S3 origin.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct S3Origin {
    /// The origin's ID.
    pub id: String,
    /// Scheme, host and optional base path.
    pub endpoint: String,
    /// The region.
    pub region: String,
    /// The bucket.
    pub bucket: String,
    /// Empty, or ending in `/`.
    #[serde(default)]
    pub prefix: String,
    /// Path or virtual-host addressing.
    #[serde(default)]
    pub addressing: Addressing,
    /// Where the credentials come from.
    pub credentials: Credentials,
    /// The header the store honors to refuse an overwrite.
    pub conditional_create: Option<ConditionalCreate>,
    /// The multipart part size, in bytes; 0 is 16 MiB.
    #[serde(default)]
    pub part_bytes: u64,
    /// Parts in flight per object; 0 is 4.
    #[serde(default)]
    pub max_concurrent_parts: u32,
    /// One request's bound, in seconds; 0 is 60.
    #[serde(default)]
    pub request_timeout_secs: u64,
}

impl S3Origin {
    /// The part size the uploads use.
    pub const fn part_bytes(&self) -> u64 {
        if self.part_bytes == 0 {
            16 * MIB
        } else {
            self.part_bytes
        }
    }

    /// The parts in flight per object.
    pub const fn max_concurrent_parts(&self) -> u32 {
        if self.max_concurrent_parts == 0 {
            4
        } else {
            self.max_concurrent_parts
        }
    }

    /// One request's bound, in seconds.
    pub const fn request_timeout_secs(&self) -> u64 {
        if self.request_timeout_secs == 0 {
            60
        } else {
            self.request_timeout_secs
        }
    }
}

/// Where an S3 origin's credentials come from.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Credentials {
    /// An access key and secret in the configuration (tests).
    Static {
        /// The access key ID.
        access_key_id: String,
        /// The secret.
        secret_access_key: String,
    },
    /// The standard environment variables, read once.
    Environment {},
    /// A file in the `credential_process` JSON form.
    File {
        /// The file.
        path: PathBuf,
    },
    /// A command whose output is the `credential_process` JSON form.
    Process {
        /// The command and its arguments.
        command: Vec<String>,
    },
}

/// A conditional create: the header that refuses an overwrite.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConditionalCreate {
    /// The header.
    pub header: String,
    /// Its value.
    pub value: String,
    /// Whether the store honors it on a multipart completion.
    pub on_multipart: bool,
}

/// The smallest S3 part.
pub const S3_PART_MIN_BYTES: u64 = 5 * MIB;

/// The headers by which the known stores refuse to overwrite an object.
const CONDITIONAL_HEADERS: [&str; 3] = [
    "if-none-match",
    "x-oss-forbid-overwrite",
    "x-tos-forbid-overwrite",
];

impl ArtifactStorageSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        if let Some(root) = &self.root {
            check.absolute("artifact_storage.root", root);
        }
        match &self.origin {
            None => {}
            Some(Origin::Filesystem { id, root }) => {
                check.not_empty("artifact_storage.origin.id", id);
                check.absolute("artifact_storage.origin.root", root);
            }
            Some(Origin::S3(s3)) => {
                check.not_empty("artifact_storage.origin.id", &s3.id);
                check.not_empty("artifact_storage.origin.region", &s3.region);
                check.not_empty("artifact_storage.origin.bucket", &s3.bucket);
                if !(s3.endpoint.starts_with("https://") || s3.endpoint.starts_with("http://")) {
                    check.fail(
                        "artifact_storage.origin.endpoint",
                        "a scheme, a host and an optional base path",
                    );
                }
                if !(s3.prefix.is_empty() || s3.prefix.ends_with('/')) {
                    check.fail("artifact_storage.origin.prefix", "empty, or ending in /");
                }
                if s3.part_bytes != 0 {
                    check.at_least(
                        "artifact_storage.origin.part_bytes",
                        s3.part_bytes,
                        S3_PART_MIN_BYTES,
                    );
                }
                match &s3.credentials {
                    Credentials::File { path } => {
                        check.absolute("artifact_storage.origin.credentials.path", path);
                    }
                    Credentials::Process { command } => {
                        if command.first().is_none_or(|program| program.is_empty()) {
                            check.fail(
                                "artifact_storage.origin.credentials.command",
                                "names no program",
                            );
                        }
                    }
                    Credentials::Static { .. } | Credentials::Environment {} => {}
                }
                if let Some(conditional) = &s3.conditional_create {
                    // A misspelled header would switch the refusal off without a sign.
                    let known = CONDITIONAL_HEADERS
                        .iter()
                        .any(|name| conditional.header.eq_ignore_ascii_case(name));
                    if !known {
                        check.fail(
                            "artifact_storage.origin.conditional_create.header",
                            format!("is none of {}", CONDITIONAL_HEADERS.join(", ")),
                        );
                    }
                }
            }
        }
    }
}

/// The `[template]` section: node-configured templates and the startup build's bounds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TemplateSettings {
    /// Node-configured templates, by name.
    pub artifacts: BTreeMap<String, ConfiguredTemplate>,
    /// The startup build's settle.
    pub startup_settle: StartupSettle,
    /// The startup build's reclaim.
    pub startup_reclaim: StartupReclaim,
    /// How long a startup build's fill may stall, in seconds.
    pub build_fill_stall_secs: u64,
    /// The access-time mode of writable disks.
    pub disk_atime: Option<String>,
}

impl TemplateSettings {
    /// The directories that hold the objects of the node-configured templates, each once: a
    /// manifest's objects lie beside it.
    pub fn object_dirs(&self) -> Vec<PathBuf> {
        let dirs = (self.artifacts.values())
            .filter_map(|template| template.remote_rootfs.as_ref()?.manifest_path.parent())
            .map(Path::to_path_buf);
        dirs.collect::<BTreeSet<_>>().into_iter().collect()
    }
}

impl Default for TemplateSettings {
    fn default() -> Self {
        TemplateSettings {
            artifacts: BTreeMap::new(),
            startup_settle: StartupSettle::default(),
            startup_reclaim: StartupReclaim::default(),
            build_fill_stall_secs: 600,
            disk_atime: None,
        }
    }
}

/// `[template.artifacts.<name>]`: one node-configured template.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfiguredTemplate {
    /// The concrete backend the template runs on.
    pub backend: crate::vmm::Backend,
    /// The remote root's manifest.
    pub remote_rootfs: Option<RemoteRootfs>,
    /// The template's mount slots, as the public start declares them; checked by the
    /// template's consumer.
    #[serde(default)]
    pub mounts: Vec<toml::Table>,
    /// The scratch disks its sandboxes are expected to mount, each `{size_bytes, fs}`: the node
    /// builds their bases at its start; checked by the template's consumer.
    #[serde(default)]
    pub scratch_disks: Vec<toml::Table>,
    /// The start, in the public start's shape; checked by the template's consumer.
    pub start: Option<toml::Table>,
}

/// A configured template's remote root.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteRootfs {
    /// The manifest, read once at registration.
    pub manifest_path: PathBuf,
}

/// `[template.startup_settle]`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StartupSettle {
    /// The commands the settle runs.
    pub commands: Vec<Vec<String>>,
    /// Each command's bound, in milliseconds.
    pub command_budget_ms: u64,
    /// The wait after them, in milliseconds.
    pub wait_ms: u64,
}

impl Default for StartupSettle {
    fn default() -> Self {
        StartupSettle {
            commands: vec![vec!["ls".into(), "-al".into(), "/".into()]],
            command_budget_ms: 5_000,
            wait_ms: 3_000,
        }
    }
}

/// `[template.startup_reclaim]`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StartupReclaim {
    /// The steps a startup build sheds with, before `stop_reclaim`.
    pub steps: Vec<String>,
    /// Each step's bound, which also bounds `stop_reclaim`, in milliseconds.
    pub step_budget_ms: u64,
    /// The bound of a free page hinting run, in milliseconds.
    pub hinting_bound_ms: u64,
}

impl Default for StartupReclaim {
    fn default() -> Self {
        StartupReclaim {
            steps: Vec::new(),
            step_budget_ms: 5_000,
            hinting_bound_ms: 10_000,
        }
    }
}

impl TemplateSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        for (name, template) in &self.artifacts {
            let key = format!("template.artifacts.{name}");
            let valid_name = !name.is_empty()
                && name.len() <= 128
                && name
                    .bytes()
                    .next()
                    .is_some_and(|b| b.is_ascii_alphanumeric())
                && name.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
                });
            if !valid_name {
                check.fail(
                    &key,
                    "a template name is 1 to 128 of [a-z0-9._-], first alphanumeric",
                );
            }
            if matches!(template.backend, crate::vmm::Backend::Auto) {
                check.fail(format!("{key}.backend"), "a concrete backend, not auto");
            }
            if let Some(remote) = &template.remote_rootfs {
                check.absolute(
                    &format!("{key}.remote_rootfs.manifest_path"),
                    &remote.manifest_path,
                );
            }
        }
        for command in &self.startup_settle.commands {
            if command.first().is_none_or(|program| program.is_empty()) {
                check.fail(
                    "template.startup_settle.commands",
                    "a command names no program",
                );
            }
        }
        check.at_least(
            "template.startup_settle.command_budget_ms",
            self.startup_settle.command_budget_ms,
            1,
        );
        for step in &self.startup_reclaim.steps {
            if step == "fstrim" {
                check.fail("template.startup_reclaim.steps", "names fstrim");
            }
            check.not_empty("template.startup_reclaim.steps", step);
        }
        check.at_least(
            "template.startup_reclaim.step_budget_ms",
            self.startup_reclaim.step_budget_ms,
            1,
        );
        check.at_least(
            "template.startup_reclaim.hinting_bound_ms",
            self.startup_reclaim.hinting_bound_ms,
            1,
        );
        check.at_least(
            "template.build_fill_stall_secs",
            self.build_fill_stall_secs,
            1,
        );
    }
}

/// The `[migration]` section. Migration settings have no code defaults: a node that enables
/// moves names each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MigrationSettings {
    /// How long a migration is observed before the admin worker looks at it, in seconds.
    pub deadline_secs: Option<u64>,
    /// The source's stop, in seconds.
    pub stop_timeout_secs: Option<u64>,
    /// The target's restore lease, in seconds.
    pub restore_lease_secs: Option<u64>,
    /// Attempts in all, the source's own included.
    pub retry_attempts: Option<u32>,
    /// How long after the commit a recovery may give attempts, in seconds.
    pub retry_window_secs: Option<u64>,
    /// The most memory rounds before the stop, 0 to 32.
    pub rounds: Option<u32>,
    /// A round of at most this many MiB...
    pub round_residual_mib: Option<u64>,
    /// ...that took at most this long, in milliseconds, is the last.
    pub round_residual_ms: Option<u64>,
    /// How long the rounds may run in all, in seconds.
    pub rounds_secs: Option<u64>,
    /// How much longer than the deadline the target's hold of room lives, in seconds.
    pub hold_margin_secs: Option<u64>,
}

/// Migration settings a node that enables moves names, every one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Migration {
    /// See [`MigrationSettings::deadline_secs`].
    pub deadline_secs: u64,
    /// See [`MigrationSettings::stop_timeout_secs`].
    pub stop_timeout_secs: u64,
    /// See [`MigrationSettings::restore_lease_secs`].
    pub restore_lease_secs: u64,
    /// See [`MigrationSettings::retry_attempts`].
    pub retry_attempts: u32,
    /// See [`MigrationSettings::retry_window_secs`].
    pub retry_window_secs: u64,
    /// See [`MigrationSettings::rounds`].
    pub rounds: u32,
    /// See [`MigrationSettings::round_residual_mib`].
    pub round_residual_mib: u64,
    /// See [`MigrationSettings::round_residual_ms`].
    pub round_residual_ms: u64,
    /// See [`MigrationSettings::rounds_secs`].
    pub rounds_secs: u64,
    /// See [`MigrationSettings::hold_margin_secs`].
    pub hold_margin_secs: u64,
}

impl MigrationSettings {
    /// The settings, where the node enables moves: every one named.
    pub fn enabled(&self) -> Option<Migration> {
        Some(Migration {
            deadline_secs: self.deadline_secs?,
            stop_timeout_secs: self.stop_timeout_secs?,
            restore_lease_secs: self.restore_lease_secs?,
            retry_attempts: self.retry_attempts?,
            retry_window_secs: self.retry_window_secs?,
            rounds: self.rounds?,
            round_residual_mib: self.round_residual_mib?,
            round_residual_ms: self.round_residual_ms?,
            rounds_secs: self.rounds_secs?,
            hold_margin_secs: self.hold_margin_secs?,
        })
    }

    fn named(&self) -> usize {
        [
            self.deadline_secs.is_some(),
            self.stop_timeout_secs.is_some(),
            self.restore_lease_secs.is_some(),
            self.retry_attempts.is_some(),
            self.retry_window_secs.is_some(),
            self.rounds.is_some(),
            self.round_residual_mib.is_some(),
            self.round_residual_ms.is_some(),
            self.rounds_secs.is_some(),
            self.hold_margin_secs.is_some(),
        ]
        .into_iter()
        .filter(|named| *named)
        .count()
    }

    pub(crate) fn check(&self, check: &mut Check) {
        let named = self.named();
        if named == 0 {
            return;
        }
        let Some(m) = self.enabled() else {
            check.fail(
                "migration",
                "a node that enables moves names every migration setting",
            );
            return;
        };
        check.at_most("migration.rounds", m.rounds, 32);
        check.at_least("migration.retry_attempts", m.retry_attempts, 1);
        for (key, value) in [
            ("migration.deadline_secs", m.deadline_secs),
            ("migration.stop_timeout_secs", m.stop_timeout_secs),
            ("migration.restore_lease_secs", m.restore_lease_secs),
        ] {
            check.at_least(key, value, 1);
        }
        check.rule(
            m.rounds_secs.saturating_add(m.stop_timeout_secs) < m.deadline_secs,
            "migration",
            "rounds_secs + stop_timeout_secs < deadline_secs",
        );
        check.rule(
            m.hold_margin_secs >= m.restore_lease_secs,
            "migration.hold_margin_secs",
            "at least restore_lease_secs",
        );
    }
}

/// The `[replica]` section: protection rounds. A node names all three or none; with none the
/// engine's design values stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReplicaSettings {
    /// Rounds at once; each holds its place until what it captured is encoded.
    pub rounds_at_once: Option<u32>,
    /// The guest's CPU use over one period, in thousandths of one CPU, below which it takes no
    /// round.
    pub busy_cpu_permille: Option<u32>,
    /// How long after it was due a round waits at most while starts run, in seconds.
    pub start_deferral_secs: Option<u64>,
}

impl ReplicaSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        let named = usize::from(self.rounds_at_once.is_some())
            + usize::from(self.busy_cpu_permille.is_some())
            + usize::from(self.start_deferral_secs.is_some());
        if named != 0 && named != 3 {
            check.fail(
                "replica",
                "a node that enables protection rounds names every replica setting",
            );
        }
        if let Some(rounds) = self.rounds_at_once {
            check.at_least("replica.rounds_at_once", rounds, 1);
        }
        if let Some(permille) = self.busy_cpu_permille {
            check.at_most("replica.busy_cpu_permille", permille, 1_000);
        }
    }
}

#[cfg(test)]
#[path = "storage.test.rs"]
mod tests;
