//! The command line: global flags before the command, then the command's own flags and operands,
//! by runc's word rules.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::error::{Error, usage};

/// The default state directory.
pub const DEFAULT_ROOT: &str = "/run/agentrun-sentry-oci";
/// The runtime specification version the runtime implements.
pub const SPEC_VERSION: &str = "1.2.0";
/// The program's name in its error lines and its help.
pub const PROGRAM: &str = "agentrun-sentry-oci";

/// The commands the runtime takes, as a usage error names them.
const COMMANDS: &str = "create, start, state, kill, delete, exec, ps, pause, resume, update, list, metrics, debug, version, help";

/// The form of a `--log` line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogFormat {
    #[default]
    Text,
    Json,
}

/// The global flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Global {
    pub root: PathBuf,
    pub log: Option<PathBuf>,
    pub log_format: LogFormat,
    pub systemd_cgroup: bool,
}

impl Default for Global {
    fn default() -> Global {
        Global {
            root: PathBuf::from(DEFAULT_ROOT),
            log: None,
            log_format: LogFormat::Text,
            systemd_cgroup: false,
        }
    }
}

/// `create`'s flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateArgs {
    pub id: String,
    pub bundle: PathBuf,
    pub pid_file: Option<PathBuf>,
    pub console_socket: Option<PathBuf>,
    pub preserve_fds: u32,
}

/// `exec`'s flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecArgs {
    pub id: String,
    pub process: PathBuf,
    pub detach: bool,
    pub pid_file: Option<PathBuf>,
    pub console_socket: Option<PathBuf>,
}

/// The internal `__exec-proxy`'s flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyArgs {
    pub id: String,
    pub process: PathBuf,
    pub console_socket: Option<PathBuf>,
    pub ready_fd: Option<i32>,
}

/// The form of `ps` and `list`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Table,
    Json,
}

/// The one mode of `debug`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugMode {
    Threads,
    Health,
    Stacks {
        symbols: Option<PathBuf>,
    },
    Log {
        lines: usize,
    },
    /// The `MetricsSet` switches: bit 0 the call metrics, bit 1 the dispatch latency.
    CallMetrics {
        switches: u8,
    },
}

/// A command and its operands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Create(CreateArgs),
    Start {
        id: String,
    },
    State {
        id: String,
    },
    Pause {
        id: String,
    },
    Resume {
        id: String,
    },
    Kill {
        id: String,
        signal: Option<String>,
        all: bool,
    },
    Delete {
        id: String,
        force: bool,
    },
    Exec(ExecArgs),
    Ps {
        id: String,
        format: Format,
    },
    Update {
        id: String,
        resources: String,
    },
    List {
        format: Format,
    },
    Metrics {
        id: String,
    },
    Debug {
        id: String,
        mode: DebugMode,
    },
    ExecProxy(ProxyArgs),
    Keeper {
        ready_fd: Option<i32>,
    },
}

/// What a command line asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Invocation {
    /// Print this text to standard output and end with status 0 (help and version).
    Print(String),
    /// Run a command.
    Run(Global, Command),
}

/// The version text.
pub fn version_text() -> String {
    format!(
        "{PROGRAM} {}\nspec: {SPEC_VERSION}\n",
        env!("CARGO_PKG_VERSION")
    )
}

/// Parses a command line, the program's name excluded.
pub fn parse(args: &[OsString]) -> Result<Invocation, Error> {
    let mut words = Vec::with_capacity(args.len());
    for arg in args {
        words.push(
            arg.to_str()
                .ok_or_else(|| usage(format!("an argument is not UTF-8: {arg:?}")))?
                .to_owned(),
        );
    }
    let mut global = Global::default();
    let mut at = 0;
    while at < words.len() {
        let word = &words[at];
        if !word.starts_with('-') || word == "-" {
            break;
        }
        at += 1;
        if word == "--" {
            break;
        }
        let (name, inline) = split_flag(word);
        match name {
            "root" => global.root = PathBuf::from(value(name, inline, &words, &mut at)?),
            "log" => global.log = Some(PathBuf::from(value(name, inline, &words, &mut at)?)),
            "log-format" => {
                global.log_format = match value(name, inline, &words, &mut at)?.as_str() {
                    "text" => LogFormat::Text,
                    "json" => LogFormat::Json,
                    other => {
                        return Err(usage(format!(
                            "invalid value \"{other}\" for --log-format: text or json"
                        )));
                    }
                }
            }
            "systemd-cgroup" => global.systemd_cgroup = switch(name, inline)?,
            "debug" => {
                switch(name, inline)?;
            }
            "version" | "v" => {
                if switch(name, inline)? {
                    return Ok(Invocation::Print(version_text()));
                }
            }
            "help" | "h" => {
                if switch(name, inline)? {
                    return Ok(Invocation::Print(general_help()));
                }
            }
            _ => return Err(unknown_flag(name)),
        }
    }
    let Some(command) = words.get(at) else {
        return Err(usage(format!("no command: the runtime takes {COMMANDS}")));
    };
    let rest = &words[at + 1..];
    let spec = CommandSpec::named(command).ok_or_else(|| {
        usage(format!(
            "unknown command \"{command}\": the runtime takes {COMMANDS}"
        ))
    })?;
    let Some(words) = spec.parse(rest)? else {
        return Ok(Invocation::Print(spec.help()));
    };
    Ok(match spec.build(words)? {
        Built::Command(command) => Invocation::Run(global, command),
        Built::Print(text) => Invocation::Print(text),
    })
}

/// Splits `--name=value` (any number of leading dashes) into the name and the inline value.
fn split_flag(word: &str) -> (&str, Option<&str>) {
    let trimmed = word.trim_start_matches('-');
    match trimmed.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (trimmed, None),
    }
}

fn value(
    name: &str,
    inline: Option<&str>,
    words: &[String],
    at: &mut usize,
) -> Result<String, Error> {
    if let Some(v) = inline {
        return Ok(v.to_owned());
    }
    let v = words
        .get(*at)
        .ok_or_else(|| usage(format!("flag needs an argument: --{name}")))?;
    *at += 1;
    Ok(v.clone())
}

fn switch(name: &str, inline: Option<&str>) -> Result<bool, Error> {
    match inline {
        None | Some("true") => Ok(true),
        Some("false") => Ok(false),
        Some(other) => Err(usage(format!(
            "invalid boolean value \"{other}\" for --{name}: true or false"
        ))),
    }
}

fn unknown_flag(name: &str) -> Error {
    usage(format!("flag provided but not defined: --{name}"))
}

/// Whether a flag takes a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Switch,
    Value,
}

/// One flag of a command: its names (the first is the canonical one) and its kind.
struct Flag {
    names: &'static [&'static str],
    kind: Kind,
    help: &'static str,
}

const fn flag(names: &'static [&'static str], kind: Kind, help: &'static str) -> Flag {
    Flag { names, kind, help }
}

/// A command's word rules and help.
struct CommandSpec {
    name: &'static str,
    operands: &'static str,
    summary: &'static str,
    flags: &'static [Flag],
}

/// The words of a command after its flags were read.
struct Words {
    name: &'static str,
    flags: Vec<(&'static str, String)>,
    operands: Vec<String>,
}

impl Words {
    fn get(&self, name: &str) -> Option<&str> {
        self.flags
            .iter()
            .rev()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_str())
    }

    fn on(&self, name: &str) -> bool {
        self.get(name) == Some("true")
    }

    fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(n, _)| *n == name)
    }

    /// The one operand of a command that takes the container ID alone.
    fn one_id(&self) -> Result<String, Error> {
        match self.operands.as_slice() {
            [id] => Ok(id.clone()),
            _ => Err(usage(format!("{} takes one container id", self.name))),
        }
    }
}

enum Built {
    Command(Command),
    Print(String),
}

const NO_FLAGS: &[Flag] = &[];

const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "create",
        operands: "<container-id>",
        summary: "create a container from a bundle",
        flags: &[
            flag(
                &["bundle", "b"],
                Kind::Value,
                "the bundle's directory (default .)",
            ),
            flag(
                &["pid-file"],
                Kind::Value,
                "write the container's PID to this file",
            ),
            flag(
                &["console-socket"],
                Kind::Value,
                "send the console's master to this socket",
            ),
            flag(
                &["preserve-fds"],
                Kind::Value,
                "descriptors to pass beside 0 to 2 (only 0)",
            ),
            flag(&["no-pivot"], Kind::Switch, "no effect"),
            flag(&["no-new-keyring"], Kind::Switch, "no effect"),
            flag(&["detach"], Kind::Switch, "no effect"),
        ],
    },
    CommandSpec {
        name: "start",
        operands: "<container-id>",
        summary: "start the container's first process",
        flags: NO_FLAGS,
    },
    CommandSpec {
        name: "state",
        operands: "<container-id>",
        summary: "print the container's OCI state",
        flags: NO_FLAGS,
    },
    CommandSpec {
        name: "kill",
        operands: "<container-id> [signal]",
        summary: "send a signal (default SIGTERM) to the container",
        flags: &[flag(
            &["all", "a"],
            Kind::Switch,
            "send it to every process of the container",
        )],
    },
    CommandSpec {
        name: "delete",
        operands: "<container-id>",
        summary: "delete the container and what it holds",
        flags: &[flag(
            &["force", "f"],
            Kind::Switch,
            "kill a container that runs first",
        )],
    },
    CommandSpec {
        name: "exec",
        operands: "<container-id>",
        summary: "run a process in the container",
        flags: &[
            flag(
                &["process", "p"],
                Kind::Value,
                "the process.json of the process (required)",
            ),
            flag(
                &["detach", "d"],
                Kind::Switch,
                "leave a proxy of the process and end",
            ),
            flag(
                &["pid-file"],
                Kind::Value,
                "write the proxy's PID to this file",
            ),
            flag(
                &["console-socket"],
                Kind::Value,
                "send the console's master to this socket",
            ),
        ],
    },
    CommandSpec {
        name: "ps",
        operands: "<container-id>",
        summary: "list the guest PIDs of the container's cgroup",
        flags: &[flag(&["format", "f"], Kind::Value, "table or json")],
    },
    CommandSpec {
        name: "pause",
        operands: "<container-id>",
        summary: "freeze the container",
        flags: NO_FLAGS,
    },
    CommandSpec {
        name: "resume",
        operands: "<container-id>",
        summary: "thaw the container",
        flags: NO_FLAGS,
    },
    CommandSpec {
        name: "update",
        operands: "<container-id>",
        summary: "change the container's resources",
        flags: &[flag(
            &["resources", "r"],
            Kind::Value,
            "the resources' JSON file, or - (required)",
        )],
    },
    CommandSpec {
        name: "list",
        operands: "",
        summary: "list the containers",
        flags: &[
            flag(
                &["format", "f"],
                Kind::Value,
                "json, or the table for any other value",
            ),
            flag(&["quiet", "q"], Kind::Switch, "no effect"),
        ],
    },
    CommandSpec {
        name: "metrics",
        operands: "<container-id>",
        summary: "print the sentry's metrics as Prometheus text",
        flags: NO_FLAGS,
    },
    CommandSpec {
        name: "debug",
        operands: "<container-id>",
        summary: "read the container's sentry",
        flags: &[
            flag(&["threads"], Kind::Switch, "the tenant threads"),
            flag(
                &["health"],
                Kind::Switch,
                "the watchdog's check; status 1 on a finding",
            ),
            flag(&["stacks"], Kind::Switch, "the sentry's stacks"),
            flag(&["symbols"], Kind::Value, "the symbols of --stacks"),
            flag(&["log"], Kind::Switch, "the end of the sentry's log"),
            flag(&["lines"], Kind::Value, "the lines of --log (default 200)"),
            flag(
                &["call-metrics"],
                Kind::Value,
                "calls, latency, both or off",
            ),
        ],
    },
    CommandSpec {
        name: "version",
        operands: "",
        summary: "print the version",
        flags: NO_FLAGS,
    },
    CommandSpec {
        name: "help",
        operands: "[command]",
        summary: "print the help",
        flags: NO_FLAGS,
    },
    CommandSpec {
        name: "__exec-proxy",
        operands: "<container-id>",
        summary: "",
        flags: &[
            flag(&["process"], Kind::Value, ""),
            flag(&["console-socket"], Kind::Value, ""),
            flag(&["ready-fd"], Kind::Value, ""),
        ],
    },
    CommandSpec {
        name: "__keeper",
        operands: "",
        summary: "",
        flags: &[flag(&["ready-fd"], Kind::Value, "")],
    },
];

impl CommandSpec {
    fn named(name: &str) -> Option<&'static CommandSpec> {
        SPECS.iter().find(|s| s.name == name)
    }

    fn internal(&self) -> bool {
        self.name.starts_with("__")
    }

    fn flag(&self, name: &str) -> Option<&Flag> {
        self.flags.iter().find(|f| f.names.contains(&name))
    }

    /// Reads the command's words; `None` when `--help` asks for the command's help.
    fn parse(&'static self, rest: &[String]) -> Result<Option<Words>, Error> {
        let mut out = Words {
            name: self.name,
            flags: Vec::new(),
            operands: Vec::new(),
        };
        let mut at = 0;
        while at < rest.len() {
            let word = &rest[at];
            at += 1;
            if word == "--" {
                out.operands.extend(rest[at..].iter().cloned());
                break;
            }
            if !word.starts_with('-') || word == "-" {
                out.operands.push(word.clone());
                continue;
            }
            let (name, inline) = split_flag(word);
            if (name == "help" || name == "h") && self.flag(name).is_none() {
                if switch(name, inline)? {
                    return Ok(None);
                }
                continue;
            }
            let flag = self.flag(name).ok_or_else(|| unknown_flag(name))?;
            let canonical = flag.names[0];
            let v = match flag.kind {
                Kind::Switch => switch(name, inline)?.to_string(),
                Kind::Value => value(name, inline, rest, &mut at)?,
            };
            out.flags.push((canonical, v));
        }
        Ok(Some(out))
    }

    fn help(&self) -> String {
        let mut text = format!("usage: {PROGRAM} [global flags] {}", self.name);
        if !self.flags.is_empty() {
            text.push_str(" [flags]");
        }
        if !self.operands.is_empty() {
            text.push(' ');
            text.push_str(self.operands);
        }
        text.push_str("\n\n");
        text.push_str(self.summary);
        text.push('\n');
        if !self.flags.is_empty() {
            text.push_str("\nflags:\n");
            for f in self.flags {
                let names: Vec<String> = f
                    .names
                    .iter()
                    .map(|n| {
                        if n.len() == 1 {
                            format!("-{n}")
                        } else {
                            format!("--{n}")
                        }
                    })
                    .collect();
                let mut left = names.join(", ");
                if f.kind == Kind::Value {
                    left.push_str(" VALUE");
                }
                text.push_str(&format!("  {left:<28} {}\n", f.help));
            }
        }
        text
    }

    fn build(&self, w: Words) -> Result<Built, Error> {
        Ok(Built::Command(match self.name {
            "create" => {
                let preserve_fds = match w.get("preserve-fds") {
                    None => 0,
                    Some(v) => v
                        .parse()
                        .map_err(|_| usage(format!("invalid value \"{v}\" for --preserve-fds")))?,
                };
                Command::Create(CreateArgs {
                    id: w.one_id()?,
                    bundle: PathBuf::from(w.get("bundle").unwrap_or(".")),
                    pid_file: w.get("pid-file").map(PathBuf::from),
                    console_socket: w.get("console-socket").map(PathBuf::from),
                    preserve_fds,
                })
            }
            "start" => Command::Start { id: w.one_id()? },
            "state" => Command::State { id: w.one_id()? },
            "pause" => Command::Pause { id: w.one_id()? },
            "resume" => Command::Resume { id: w.one_id()? },
            "kill" => match w.operands.as_slice() {
                [id] => Command::Kill {
                    id: id.clone(),
                    signal: None,
                    all: w.on("all"),
                },
                [id, signal] => Command::Kill {
                    id: id.clone(),
                    signal: Some(signal.clone()),
                    all: w.on("all"),
                },
                _ => return Err(usage("kill takes the container id and an optional signal")),
            },
            "delete" => Command::Delete {
                id: w.one_id()?,
                force: w.on("force"),
            },
            "exec" => {
                let process = w.get("process");
                let (Some(process), [id]) = (process, w.operands.as_slice()) else {
                    return Err(usage(
                        "exec takes the container id and --process: the runtime takes no command as operands",
                    ));
                };
                Command::Exec(ExecArgs {
                    id: id.clone(),
                    process: PathBuf::from(process),
                    detach: w.on("detach"),
                    pid_file: w.get("pid-file").map(PathBuf::from),
                    console_socket: w.get("console-socket").map(PathBuf::from),
                })
            }
            "ps" => Command::Ps {
                id: w.one_id()?,
                format: match w.get("format").unwrap_or("table") {
                    "table" => Format::Table,
                    "json" => Format::Json,
                    other => {
                        return Err(usage(format!(
                            "invalid value \"{other}\" for --format: table or json"
                        )));
                    }
                },
            },
            "update" => {
                let resources = w
                    .get("resources")
                    .ok_or_else(|| usage("update needs --resources: a file or -"))?;
                Command::Update {
                    id: w.one_id()?,
                    resources: resources.to_owned(),
                }
            }
            "list" => {
                if !w.operands.is_empty() {
                    return Err(usage("list takes no operand"));
                }
                Command::List {
                    format: if w.get("format") == Some("json") {
                        Format::Json
                    } else {
                        Format::Table
                    },
                }
            }
            "metrics" => Command::Metrics { id: w.one_id()? },
            "debug" => {
                let mode = debug_mode(&w)?;
                Command::Debug {
                    id: w.one_id()?,
                    mode,
                }
            }
            "version" => {
                if !w.operands.is_empty() {
                    return Err(usage("version takes no operand"));
                }
                return Ok(Built::Print(version_text()));
            }
            "help" => {
                return Ok(Built::Print(match w.operands.as_slice() {
                    [] => general_help(),
                    [name] => match CommandSpec::named(name).filter(|s| !s.internal()) {
                        Some(spec) => spec.help(),
                        None => {
                            return Err(usage(format!(
                                "unknown command \"{name}\": the runtime takes {COMMANDS}"
                            )));
                        }
                    },
                    _ => return Err(usage("help takes at most one command")),
                }));
            }
            "__exec-proxy" => {
                let process = w
                    .get("process")
                    .ok_or_else(|| usage("__exec-proxy needs --process"))?;
                Command::ExecProxy(ProxyArgs {
                    id: w.one_id()?,
                    process: PathBuf::from(process),
                    console_socket: w.get("console-socket").map(PathBuf::from),
                    ready_fd: ready_fd(&w)?,
                })
            }
            "__keeper" => {
                if !w.operands.is_empty() {
                    return Err(usage("__keeper takes no operand"));
                }
                Command::Keeper {
                    ready_fd: ready_fd(&w)?,
                }
            }
            other => return Err(usage(format!("unknown command \"{other}\""))),
        }))
    }
}

fn ready_fd(w: &Words) -> Result<Option<i32>, Error> {
    w.get("ready-fd")
        .map(|v| {
            v.parse::<i32>()
                .ok()
                .filter(|fd| *fd >= 0)
                .ok_or_else(|| usage(format!("invalid value \"{v}\" for --ready-fd")))
        })
        .transpose()
}

fn debug_mode(w: &Words) -> Result<DebugMode, Error> {
    let modes = ["threads", "health", "stacks", "log", "call-metrics"];
    let chosen: Vec<&str> = modes.iter().copied().filter(|m| w.has(m)).collect();
    let [mode] = chosen.as_slice() else {
        return Err(usage(
            "debug takes exactly one of --threads, --health, --stacks, --log, --call-metrics",
        ));
    };
    if w.has("symbols") && *mode != "stacks" {
        return Err(usage("--symbols goes with --stacks"));
    }
    if w.has("lines") && *mode != "log" {
        return Err(usage("--lines goes with --log"));
    }
    let off = |m: &str| w.get(m) == Some("false");
    Ok(match *mode {
        "threads" if !off("threads") => DebugMode::Threads,
        "health" if !off("health") => DebugMode::Health,
        "stacks" if !off("stacks") => DebugMode::Stacks {
            symbols: w.get("symbols").map(PathBuf::from),
        },
        "log" if !off("log") => DebugMode::Log {
            lines: match w.get("lines") {
                None => 200,
                Some(v) => v
                    .parse()
                    .map_err(|_| usage(format!("invalid value \"{v}\" for --lines")))?,
            },
        },
        "call-metrics" => DebugMode::CallMetrics {
            switches: call_metrics(w.get("call-metrics").unwrap_or_default())?,
        },
        _ => {
            return Err(usage(
                "debug takes exactly one of --threads, --health, --stacks, --log, --call-metrics",
            ));
        }
    })
}

/// The switches of `--call-metrics`: `calls`, `latency`, both (`both` or `calls,latency`), or
/// `off`.
fn call_metrics(value: &str) -> Result<u8, Error> {
    if value == "off" {
        return Ok(0);
    }
    if value == "both" {
        return Ok(3);
    }
    let mut switches = 0;
    for part in value.split(',') {
        switches |= match part {
            "calls" => 1,
            "latency" => 2,
            _ => {
                return Err(usage(format!(
                    "invalid value \"{value}\" for --call-metrics: calls, latency, both or off"
                )));
            }
        };
    }
    Ok(switches)
}

/// The general help.
pub fn general_help() -> String {
    let mut text = format!(
        "usage: {PROGRAM} [global flags] <command> [flags] [operands]\n\n\
         An OCI runtime that runs each container in a sentry of its own.\n\n\
         global flags:\n\
         \x20 --root DIR                   the state directory (default {DEFAULT_ROOT})\n\
         \x20 --log FILE                   a failed command appends its error line here\n\
         \x20 --log-format text|json       the form of that line\n\
         \x20 --systemd-cgroup             refused by create: the guest runs no systemd\n\
         \x20 --debug                      no effect\n\
         \x20 --version, -v                print the version\n\
         \x20 --help, -h                   print this help\n\n\
         commands:\n"
    );
    for spec in SPECS.iter().filter(|s| !s.internal()) {
        text.push_str(&format!("  {:<10} {}\n", spec.name, spec.summary));
    }
    text
}

#[cfg(test)]
#[path = "cli.test.rs"]
mod tests;
