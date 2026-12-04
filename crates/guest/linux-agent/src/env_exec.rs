//! `agentrun-agent --env-exec [--set NAME=VALUE]... -- COMMAND [ARG...]`: an external launcher's
//! way into the sandbox's default environment. It validates the environment file, clears what it
//! inherited, supplies `PATH` and the user's `HOME`, `USER` and `LOGNAME`, applies the file's
//! defaults and then the overrides, and executes the command directly (no shell).

use std::collections::BTreeMap;

use crate::env_file::{EnvFile, valid_name};

/// The `PATH` every launch starts from.
pub const DEFAULT_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// The exit status of a refusal before the command runs.
pub const REFUSED: u8 = 125;
/// The exit status of a command that cannot be executed.
pub const NOT_EXECUTABLE: u8 = 126;
/// The exit status of a command that is not found.
pub const NOT_FOUND: u8 = 127;

/// A parsed `--env-exec` command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvExec {
    /// The overrides, in order; a later one of a name wins.
    pub overrides: Vec<(String, String)>,
    /// The command and its arguments.
    pub command: Vec<String>,
}

/// Parses the arguments after `--env-exec`.
pub fn parse_args(args: &[String]) -> Result<EnvExec, String> {
    let mut overrides = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--" => {
                let command = args[index + 1..].to_vec();
                if command.is_empty() {
                    return Err("no command after `--`".to_string());
                }
                return Ok(EnvExec { overrides, command });
            }
            "--set" => {
                let pair = args.get(index + 1).ok_or("`--set` takes NAME=VALUE")?;
                let (name, value) = pair
                    .split_once('=')
                    .ok_or_else(|| format!("`--set {pair}` is not NAME=VALUE"))?;
                if !valid_name(name) {
                    return Err(format!("`{name}` is not a name a launch may set"));
                }
                if value.contains('\0') {
                    return Err(format!("the value of `{name}` holds a NUL"));
                }
                overrides.push((name.to_string(), value.to_string()));
                index += 2;
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    Err("no `--` before the command".to_string())
}

/// The user a launch runs as: its name and home, from the image's `passwd` by uid; a uid the
/// image does not list is named by its number, with `/` as its home.
pub fn user_of(passwd: &str, uid: u32) -> (String, String) {
    for line in passwd.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split(':').collect();
        if fields.len() >= 7 && fields[2].parse::<u32>().ok() == Some(uid) {
            return (fields[0].to_string(), fields[5].to_string());
        }
    }
    (uid.to_string(), "/".to_string())
}

/// The launch's environment: `PATH` and the user's names, then the file's defaults, then the
/// overrides.
pub fn environment(
    file: &EnvFile,
    user: &str,
    home: &str,
    overrides: &[(String, String)],
) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    env.insert("PATH".to_string(), DEFAULT_PATH.to_string());
    env.insert("HOME".to_string(), home.to_string());
    env.insert("USER".to_string(), user.to_string());
    env.insert("LOGNAME".to_string(), user.to_string());
    for (name, value) in &file.entries {
        env.insert(name.clone(), value.clone());
    }
    for (name, value) in overrides {
        env.insert(name.clone(), value.clone());
    }
    env
}

/// Runs `--env-exec`: answers only when the command could not be executed, with the status to
/// exit with.
#[cfg(unix)]
pub fn run(args: &[String]) -> u8 {
    use std::os::unix::process::CommandExt as _;

    let refuse = |why: &str| {
        crate::log::line(&format!("--env-exec: {why}"));
        REFUSED
    };
    let exec = match parse_args(args) {
        Ok(exec) => exec,
        Err(why) => return refuse(&why),
    };
    let text = match read_bounded(std::path::Path::new(crate::env_file::ENVIRONMENT_FILE)) {
        Ok(text) => text,
        Err(why) => return refuse(&why),
    };
    let file = match EnvFile::parse(&text) {
        Ok(file) => file,
        Err(why) => return refuse(&format!("the environment file is refused: {why}")),
    };
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    let (user, home) = user_of(&passwd, rustix::process::getuid().as_raw());
    let env = environment(&file, &user, &home, &exec.overrides);
    let error = std::process::Command::new(&exec.command[0])
        .args(&exec.command[1..])
        .env_clear()
        .envs(env)
        .exec();
    crate::log::line(&format!(
        "--env-exec: cannot execute `{}`: {error}",
        exec.command[0]
    ));
    if error.kind() == std::io::ErrorKind::NotFound {
        NOT_FOUND
    } else {
        NOT_EXECUTABLE
    }
}

/// Reads the file, refusing one above the bound before reading it whole.
#[cfg(unix)]
fn read_bounded(path: &std::path::Path) -> Result<String, String> {
    let size = std::fs::metadata(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?
        .len();
    if size > crate::env_file::MAX_FILE_BYTES as u64 {
        return Err(format!("{} is above the bound", path.display()));
    }
    std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}

#[cfg(test)]
#[path = "env_exec.test.rs"]
mod tests;
