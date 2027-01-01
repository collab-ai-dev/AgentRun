//! `agentrund`'s command forms. One binary runs as three processes, each a systemd unit of its
//! own, and as the confined egress workers; the other forms check, qualify or set the host up and
//! exit.
//!
//! | Form | Process |
//! |---|---|
//! | `--config FILE` | the control process |
//! | `remote --config FILE` | the remote process |
//! | `net --config FILE` | the network process |
//! | `egress --settings FILE --id UUID --socket PATH` | an egress worker |
//! | `remote-ask --socket PATH serving\|close-backings` | ask a remote process and exit: whether it serves; close every backing, then release the stock |
//! | `--dev [DIR] [--listen ADDR]` | the development profile on the simulated backend |
//! | `--check --config FILE` | validate the node file and exit |
//! | `--doctor [--json] [--no-proofs] [--config FILE]` | qualify the host, print the report and exit |
//! | `--setup-host [--dry-run] [--config FILE]` | set the host up, as root, and exit |
//! | `--warm-up-templates [FILE] --warm-up-toolkits [FILE] --config FILE` | hold a cell's pushed set once and exit |
//! | `claims --config FILE [--delete TABLE/KEY]` | print the rows whose claim on a checkpoint does not read, or delete one, and exit |
//! | `toolkit-build --operation UUID --out FILE --work DIR [...]` | a confined toolkit build: the source's tar on standard input |
//! | `layer-encode --plan FILE --out FILE --direct-out FILE [...]` | a confined encode of a sandbox's disk cut as a layer's tar stream |
//!
//! The parser is strict: a flag a form does not take, a repeated flag or a stray word refuses the
//! command line, so a unit that passes one fails its check.

use std::net::SocketAddr;
use std::path::PathBuf;

use agentrun_identity::Uuid;

/// One command form of `agentrund`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Run the control process over a node file.
    Run {
        /// The node file.
        config: PathBuf,
    },
    /// Run the development profile: a standalone node on the simulated backend, every directory
    /// under `root`, listening on `listen`.
    Dev {
        /// The root of every directory.
        root: PathBuf,
        /// The control listener.
        listen: SocketAddr,
    },
    /// Validate a node file, print the result and exit.
    Check {
        /// The node file.
        config: PathBuf,
    },
    /// Probe the host, print the report and exit.
    Doctor {
        /// The node file whose binaries and directories the probes read.
        config: Option<PathBuf>,
        /// Print JSON.
        json: bool,
        /// Run the proofs a start runs; without them what they decide is told as unproven.
        proofs: bool,
    },
    /// Set the host up to fit the node file, never lowering a limit, and exit.
    SetupHost {
        /// The node file; its defaults where absent.
        config: Option<PathBuf>,
        /// Print what it would change, and change nothing.
        dry: bool,
    },
    /// Run the remote process over a node file.
    Remote {
        /// The node file.
        config: PathBuf,
    },
    /// Run the network process over a node file.
    Net {
        /// The node file.
        config: PathBuf,
    },
    /// Hold a cell's pushed set once, before the node joins its cell, and exit: each set read
    /// from its file, or, where none is named, from the cell.
    WarmUp {
        /// The node file.
        config: PathBuf,
        /// Warm up the pushed templates; their file where one is named.
        templates: Option<Option<PathBuf>>,
        /// Warm up the pushed toolkits; their file where one is named.
        toolkits: Option<Option<PathBuf>>,
    },
    /// Build a toolkit image from the source on standard input.
    ToolkitBuild {
        /// The build operation, whose UUID names the image's bytes.
        operation: Uuid,
        /// The image to write; it must not exist.
        out: PathBuf,
        /// A directory for the build's spill files.
        work: PathBuf,
        /// What the source is.
        source: SourceForm,
        /// The owner every entry is written with.
        owner: (u32, u32),
        /// The largest image.
        max_image_bytes: Option<u64>,
        /// How the child confines itself before it reads its input.
        confinement: Confinement,
    },
    /// Encode a sandbox's disk cut as a layer's tar stream and its direct subtrees' stream.
    LayerEncode {
        /// The encode's plan: the disk's chain, the version's images, the direct subtrees.
        plan: PathBuf,
        /// The layer's tar stream.
        out: PathBuf,
        /// The direct subtrees' tar stream.
        direct_out: PathBuf,
        /// How the child confines itself before it reads its input.
        confinement: Confinement,
    },
    /// Run an egress worker of one group.
    Egress {
        /// The version's settings file.
        settings: PathBuf,
        /// The group's ID.
        id: Uuid,
        /// The management socket the worker binds.
        socket: PathBuf,
    },
    /// Run the node's live mount server over its directory.
    MountServer {
        /// The daemon's directory (`<system_dir>/mount-server`).
        dir: PathBuf,
    },
    /// Print the rows of the node's store whose claim on a checkpoint does not read, or delete one
    /// of them, and exit.
    Claims {
        /// The node file.
        config: PathBuf,
        /// The row to delete, as `<table>/<key>`.
        delete: Option<String>,
    },
    /// Ask the remote process on `socket` one thing, print its answer and exit.
    RemoteAsk {
        /// The remote process's socket (`<run>/remote.sock`).
        socket: PathBuf,
        /// What is asked.
        ask: RemoteAsk,
    },
}

/// What `remote-ask` asks a remote process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteAsk {
    /// Whether it serves: the exit is zero only while it does.
    Serving,
    /// Close every backing it lists, each named by its incarnation, then release its stock: a
    /// node stopped for good leaves no device on the host.
    CloseBackings,
}

impl RemoteAsk {
    /// The ask's word on the command line.
    pub const fn word(self) -> &'static str {
        match self {
            RemoteAsk::Serving => "serving",
            RemoteAsk::CloseBackings => "close-backings",
        }
    }
}

impl Command {
    /// The form's name, as a unit's `ExecStart` names it.
    pub const fn form(&self) -> &'static str {
        match self {
            Command::Run { .. } => "control",
            Command::Dev { .. } => "dev",
            Command::Check { .. } => "check",
            Command::Doctor { .. } => "doctor",
            Command::SetupHost { .. } => "setup-host",
            Command::Remote { .. } => "remote",
            Command::Net { .. } => "net",
            Command::Egress { .. } => "egress",
            Command::MountServer { .. } => "mount-server",
            Command::WarmUp { .. } => "warm-up",
            Command::ToolkitBuild { .. } => "toolkit-build",
            Command::LayerEncode { .. } => "layer-encode",
            Command::RemoteAsk { .. } => "remote-ask",
            Command::Claims { .. } => "claims",
        }
    }

    /// The process's name on every log line: the binary's, with the child's form where the
    /// form is one of the node's processes, so one journal tells them apart.
    pub const fn service(&self) -> &'static str {
        match self {
            Command::Remote { .. } => "agentrund-remote",
            Command::Net { .. } => "agentrund-net",
            Command::Egress { .. } => "agentrund-egress",
            Command::MountServer { .. } => "agentrund-mount-server",
            _ => "agentrund",
        }
    }

    /// Where the form logs: the network process and the egress workers, whose guests set how
    /// fast they log, write through the lossy writer, so the thread that serves a guest never
    /// waits on its log; every other form writes its lines itself.
    pub const fn log_writer(&self) -> agentrun_telemetry::LogWriter {
        match self {
            Command::Net { .. } | Command::Egress { .. } => agentrun_telemetry::LogWriter::Lossy,
            _ => agentrun_telemetry::LogWriter::Stderr,
        }
    }
}

/// What a child that reads hostile bytes gives up before it reads the first of them. Its heap
/// and its descriptors are bounded, and new privileges are given up, always.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confinement {
    /// Where the child goes and as whom; none only where its command line says
    /// `--unconfined`, as a node of the simulated backend does.
    pub held: Option<Held>,
    /// The heap bound, in MiB.
    pub heap_mib: u64,
}

/// The namespace and the account a child is held to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    /// The network namespace to enter (a bind mount of one), which reaches nothing.
    pub netns: PathBuf,
    /// The account to run as, user and group, never root.
    pub user: (u32, u32),
}

/// The heap a child keeps where its command line names no bound, in MiB.
pub const DEFAULT_HEAP_MIB: u64 = 1024;

impl Confinement {
    /// The words of a child's command line that say this.
    pub fn words(&self) -> Vec<std::ffi::OsString> {
        let mut words: Vec<std::ffi::OsString> =
            vec!["--heap-mib".into(), self.heap_mib.to_string().into()];
        match &self.held {
            Some(Held { netns, user }) => words.extend([
                "--netns".into(),
                netns.clone().into_os_string(),
                "--user".into(),
                format!("{}:{}", user.0, user.1).into(),
            ]),
            None => words.push("--unconfined".into()),
        }
        words
    }
}

/// What a toolkit's source is, which its build reads on standard input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceForm {
    /// A tar stream.
    Tar,
    /// A gzipped tar stream.
    TarGz,
    /// A zip archive.
    Zip,
    /// One file, kept as it is under this name, whatever it holds.
    File(String),
}

impl SourceForm {
    /// The words of a build's command line that say this.
    pub fn words(&self) -> [&str; 2] {
        match self {
            SourceForm::Tar => ["--unpack", "tar"],
            SourceForm::TarGz => ["--unpack", "tar_gz"],
            SourceForm::Zip => ["--unpack", "zip"],
            SourceForm::File(name) => ["--file", name],
        }
    }
}

/// The usage text.
pub const USAGE: &str = "usage: agentrund --config <file>
       agentrund remote --config <file>
       agentrund net --config <file>
       agentrund egress --settings <file> --id <uuid> --socket <path>
       agentrund mount-server --dir <dir>
       agentrund remote-ask --socket <path> serving|close-backings
       agentrund claims --config <file> [--delete <table>/<key>]
       agentrund --dev [<dir>] [--listen <addr>]
       agentrund --check --config <file>
       agentrund --doctor [--json] [--no-proofs] [--config <file>]
       agentrund --setup-host [--dry-run] [--config <file>]
       agentrund --warm-up-templates [<file>] --warm-up-toolkits [<file>] --config <file>
       agentrund toolkit-build --operation <uuid> --out <file> --work <dir> (--unpack tar|tar_gz|zip | --file <name>) [--owner <uid:gid>] [--max-image-bytes <n>] (--netns <path> --user <uid:gid> | --unconfined) [--heap-mib <n>]
       agentrund layer-encode --plan <file> --out <file> --direct-out <file> (--netns <path> --user <uid:gid> | --unconfined) [--heap-mib <n>]";

/// The development profile's control listener.
pub const DEV_LISTEN: &str = "127.0.0.1:7070";

/// The development profile's root where none is named.
pub const DEV_ROOT: &str = "agentrun-dev";

/// A flag of a form: its name and whether a value follows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flag {
    /// The flag, with its dashes.
    pub name: &'static str,
    /// Whether the next word is its value.
    pub takes_value: bool,
    /// Whether its value may be left out: the next word is its value unless it is a flag.
    pub value_optional: bool,
}

const fn flag(name: &'static str) -> Flag {
    Flag {
        name,
        takes_value: false,
        value_optional: false,
    }
}

const fn valued(name: &'static str) -> Flag {
    Flag {
        name,
        takes_value: true,
        value_optional: false,
    }
}

const fn optional(name: &'static str) -> Flag {
    Flag {
        name,
        takes_value: true,
        value_optional: true,
    }
}

/// The flags of the forms without a subcommand.
pub const CONTROL_FLAGS: &[Flag] = &[
    valued("--config"),
    flag("--check"),
    flag("--doctor"),
    flag("--json"),
    flag("--no-proofs"),
    flag("--setup-host"),
    flag("--dry-run"),
    flag("--dev"),
    valued("--listen"),
    optional("--warm-up-templates"),
    optional("--warm-up-toolkits"),
];

/// Each subcommand and the flags it takes.
pub const SUBCOMMANDS: &[(&str, &[Flag])] = &[
    ("remote", &[valued("--config")]),
    ("net", &[valued("--config")]),
    ("mount-server", &[valued("--dir")]),
    ("remote-ask", &[valued("--socket")]),
    ("claims", &[valued("--config"), valued("--delete")]),
    (
        "egress",
        &[valued("--settings"), valued("--id"), valued("--socket")],
    ),
    (
        "toolkit-build",
        &[
            valued("--operation"),
            valued("--out"),
            valued("--work"),
            valued("--unpack"),
            valued("--file"),
            valued("--owner"),
            valued("--max-image-bytes"),
            valued("--netns"),
            valued("--user"),
            flag("--unconfined"),
            valued("--heap-mib"),
        ],
    ),
    (
        "layer-encode",
        &[
            valued("--plan"),
            valued("--out"),
            valued("--direct-out"),
            valued("--netns"),
            valued("--user"),
            flag("--unconfined"),
            valued("--heap-mib"),
        ],
    ),
];

/// The words of a command line, each flag with its value.
#[derive(Debug, Default)]
struct Words {
    flags: Vec<(&'static str, Option<String>)>,
    /// The one word after `--dev` that is not a flag.
    dev_root: Option<String>,
}

impl Words {
    fn read(args: &[String], flags: &[Flag], dev_root: bool) -> Result<Words, String> {
        let mut words = Words::default();
        let mut at = 0;
        while let Some(arg) = args.get(at) {
            at += 1;
            let Some(known) = flags.iter().find(|f| f.name == arg) else {
                let after_dev = dev_root
                    && words.dev_root.is_none()
                    && !arg.starts_with('-')
                    && args
                        .get(at.wrapping_sub(2))
                        .is_some_and(|prev| prev == "--dev");
                if after_dev {
                    words.dev_root = Some(arg.clone());
                    continue;
                }
                return Err(format!("{arg}: not a flag of this form\n{USAGE}"));
            };
            if words.flags.iter().any(|(name, _)| *name == known.name) {
                return Err(format!("{} is given twice", known.name));
            }
            let value = if known.takes_value {
                match args.get(at).filter(|value| !value.starts_with("--")) {
                    Some(value) => {
                        at += 1;
                        Some(value.clone())
                    }
                    None if known.value_optional => None,
                    None => return Err(format!("{} needs a value", known.name)),
                }
            } else {
                None
            };
            words.flags.push((known.name, value));
        }
        Ok(words)
    }

    fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(flag, _)| *flag == name)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.flags
            .iter()
            .find(|(flag, _)| *flag == name)
            .and_then(|(_, value)| value.as_deref())
    }

    fn path(&self, name: &str) -> Option<PathBuf> {
        self.value(name).map(PathBuf::from)
    }

    fn required(&self, name: &str, form: &str) -> Result<PathBuf, String> {
        self.path(name)
            .ok_or_else(|| format!("{form} needs {name} <value>"))
    }

    /// Refuses every flag but `allowed`.
    fn only(&self, form: &str, allowed: &[&str]) -> Result<(), String> {
        match self.flags.iter().find(|(flag, _)| !allowed.contains(flag)) {
            Some((flag, _)) => Err(format!("{form} does not take {flag}")),
            None => Ok(()),
        }
    }
}

/// `remote-ask`'s words: its flags and the one word that is neither a flag nor a flag's value.
fn remote_ask(args: &[String], flags: &[Flag]) -> Result<Command, String> {
    let mut rest = Vec::with_capacity(args.len());
    let mut asks = Vec::new();
    let mut at = 0;
    while let Some(arg) = args.get(at) {
        at += 1;
        if arg.starts_with('-') {
            rest.push(arg.clone());
            if flags
                .iter()
                .any(|flag| flag.name == arg && flag.takes_value)
                && let Some(value) = args.get(at).filter(|value| !value.starts_with("--"))
            {
                rest.push(value.clone());
                at += 1;
            }
        } else {
            asks.push(arg.as_str());
        }
    }
    let words = Words::read(&rest, flags, false)?;
    let ask = match asks.as_slice() {
        ["serving"] => RemoteAsk::Serving,
        ["close-backings"] => RemoteAsk::CloseBackings,
        [] => {
            return Err(format!(
                "remote-ask needs serving or close-backings\n{USAGE}"
            ));
        }
        [one] => return Err(format!("{one}: not an ask of remote-ask\n{USAGE}")),
        [_, extra, ..] => return Err(format!("{extra}: remote-ask takes one ask\n{USAGE}")),
    };
    Ok(Command::RemoteAsk {
        socket: words.required("--socket", "remote-ask")?,
        ask,
    })
}

/// Parses the command line (without the program name).
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let args: Vec<String> = args.into_iter().collect();
    if let Some(first) = args.first().filter(|first| !first.starts_with('-')) {
        let Some((name, flags)) = SUBCOMMANDS.iter().find(|(name, _)| name == first) else {
            return Err(format!("{first}: not a command of agentrund\n{USAGE}"));
        };
        if *name == "remote-ask" {
            return remote_ask(&args[1..], flags);
        }
        let words = Words::read(&args[1..], flags, false)?;
        return match *name {
            "remote" => Ok(Command::Remote {
                config: words.required("--config", "remote")?,
            }),
            "net" => Ok(Command::Net {
                config: words.required("--config", "net")?,
            }),
            "mount-server" => Ok(Command::MountServer {
                dir: words.required("--dir", "mount-server")?,
            }),
            "claims" => Ok(Command::Claims {
                config: words.required("--config", "claims")?,
                delete: words.value("--delete").map(str::to_owned),
            }),
            "toolkit-build" => Ok(Command::ToolkitBuild {
                operation: words
                    .value("--operation")
                    .ok_or("toolkit-build needs --operation <uuid>")?
                    .parse::<Uuid>()
                    .map_err(|error| format!("--operation: {error}"))?,
                out: words.required("--out", "toolkit-build")?,
                work: words.required("--work", "toolkit-build")?,
                source: source_form(&words)?,
                owner: match words.value("--owner") {
                    Some(text) => account("--owner", text)?,
                    None => (0, 0),
                },
                max_image_bytes: words
                    .value("--max-image-bytes")
                    .map(|text| number("--max-image-bytes", text))
                    .transpose()?,
                confinement: confinement(&words)?,
            }),
            "layer-encode" => Ok(Command::LayerEncode {
                plan: words.required("--plan", "layer-encode")?,
                out: words.required("--out", "layer-encode")?,
                direct_out: words.required("--direct-out", "layer-encode")?,
                confinement: confinement(&words)?,
            }),
            _ => {
                let id = words
                    .value("--id")
                    .ok_or("egress needs --id <uuid>")?
                    .parse::<Uuid>()
                    .map_err(|error| format!("--id: {error}"))?;
                Ok(Command::Egress {
                    settings: words.required("--settings", "egress")?,
                    id,
                    socket: words.required("--socket", "egress")?,
                })
            }
        };
    }
    let words = Words::read(&args, CONTROL_FLAGS, true)?;
    let config = words.path("--config");
    if words.has("--doctor") {
        words.only(
            "--doctor",
            &["--doctor", "--json", "--no-proofs", "--config"],
        )?;
        return Ok(Command::Doctor {
            config,
            json: words.has("--json"),
            proofs: !words.has("--no-proofs"),
        });
    }
    if words.has("--setup-host") {
        words.only("--setup-host", &["--setup-host", "--dry-run", "--config"])?;
        let dry = words.has("--dry-run");
        return Ok(Command::SetupHost { config, dry });
    }
    if words.has("--check") {
        words.only("--check", &["--check", "--config"])?;
        return config
            .map(|config| Command::Check { config })
            .ok_or_else(|| "--check needs --config <file>".to_owned());
    }
    if words.has("--warm-up-templates") || words.has("--warm-up-toolkits") {
        words.only(
            "a warm-up",
            &["--warm-up-templates", "--warm-up-toolkits", "--config"],
        )?;
        let set = |name: &str| words.has(name).then(|| words.path(name));
        return config
            .map(|config| Command::WarmUp {
                config,
                templates: set("--warm-up-templates"),
                toolkits: set("--warm-up-toolkits"),
            })
            .ok_or_else(|| "a warm-up needs --config <file>".to_owned());
    }
    if words.has("--dev") {
        words.only("--dev", &["--dev", "--listen"])?;
        let listen = words
            .value("--listen")
            .unwrap_or(DEV_LISTEN)
            .parse()
            .map_err(|error| format!("--listen: {error}"))?;
        return Ok(Command::Dev {
            root: PathBuf::from(words.dev_root.as_deref().unwrap_or(DEV_ROOT)),
            listen,
        });
    }
    words.only("the control process", &["--config"])?;
    config
        .map(|config| Command::Run { config })
        .ok_or_else(|| USAGE.to_owned())
}

/// A whole number of a flag.
fn number(flag: &str, text: &str) -> Result<u64, String> {
    text.parse::<u64>()
        .map_err(|error| format!("{flag}: {error}"))
}

/// An account of a flag, `uid:gid`.
fn account(flag: &str, text: &str) -> Result<(u32, u32), String> {
    let (uid, gid) = text
        .split_once(':')
        .ok_or_else(|| format!("{flag} is <uid:gid>"))?;
    let id = |text: &str| {
        text.parse::<u32>()
            .map_err(|error| format!("{flag}: {error}"))
    };
    Ok((id(uid)?, id(gid)?))
}

/// The confinement a child's flags name. A child is told where it goes and as whom, or that it
/// goes nowhere: it never runs unconfined because a flag was forgotten.
fn confinement(words: &Words) -> Result<Confinement, String> {
    let held = match (
        words.path("--netns"),
        words.value("--user"),
        words.has("--unconfined"),
    ) {
        (Some(netns), Some(user), false) => {
            let user = account("--user", user)?;
            if user.0 == 0 || user.1 == 0 {
                return Err("--user: a confined child is not root".to_owned());
            }
            Some(Held { netns, user })
        }
        (None, None, true) => None,
        _ => {
            return Err(
                "a child needs --netns <path> and --user <uid:gid>, or --unconfined".to_owned(),
            );
        }
    };
    Ok(Confinement {
        held,
        heap_mib: match words.value("--heap-mib") {
            Some(text) => number("--heap-mib", text)?,
            None => DEFAULT_HEAP_MIB,
        },
    })
}

/// What a build's flags say its source is.
fn source_form(words: &Words) -> Result<SourceForm, String> {
    match (words.value("--unpack"), words.value("--file")) {
        (Some("tar"), None) => Ok(SourceForm::Tar),
        (Some("tar_gz"), None) => Ok(SourceForm::TarGz),
        (Some("zip"), None) => Ok(SourceForm::Zip),
        (None, Some(name)) => Ok(SourceForm::File(name.to_owned())),
        _ => Err("toolkit-build needs --unpack tar|tar_gz|zip or --file <name>".to_owned()),
    }
}

#[cfg(test)]
#[path = "command.test.rs"]
mod tests;
