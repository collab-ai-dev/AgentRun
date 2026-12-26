//! Judges settings that a page states with their defaults. Standard input has one a line,
//! `<program> TAB <key> = <value>`, and each is answered with a line: `default` where the
//! program's file with that setting reads as it does without it, `other` where it does not,
//! `unknown` where the program takes no such setting, and `refused` with the reason.

use std::io::BufRead;

use agentrun_cp_admin::config::Flags;
use clap::Parser as _;
use serde::de::DeserializeOwned;
use toml::{Table, Value};

/// A node's file may be empty; its settings of an S3 origin are read beside one alone.
const NODE: &str = r#"
[artifact_storage.origin]
kind = "s3"
id = "o1"
endpoint = "https://s3.example.test"
region = "r1"
bucket = "b1"
credentials = { kind = "environment" }
"#;

/// What an API server's file must state, and the derived state's server.
const API_SERVER: &str = r#"
tenants = []
nodes = []
api = { listen = "127.0.0.1:8443", transport = "loopback-cleartext" }
store = { url = "http://127.0.0.1:2671", token_file = "/secrets/store" }
ticket = { signing_key_id = "k1", signing_seed_file = "/secrets/seed" }
placement = { domain = "cell-a" }
redis = { url = "redis://127.0.0.1:2673", key_prefix = "cell-a" }

[api_server]
replica_id = "api-0"
public_endpoint = "https://api.example.test"
ingress_endpoint = "https://ingress.example.test"
boot_snapshot_file = "/tmp/boot.json"
"#;

/// What a collector's file must state.
const COLLECTOR: &str = r#"
store_token_file = "/etc/agentrun-collector/store.token"
node_control_token_file = "/etc/agentrun-collector/nodes.tokens"
origin = { kind = "filesystem", id = "o1", root = "/var/lib/agentrun/origin" }
"#;

fn main() -> std::io::Result<()> {
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let (program, setting) = line.split_once('\t').unwrap_or(("", &line));
        let answer = match program {
            "node" => judge::<agentrun_node_config::NodeConfiguration>(NODE, setting),
            "api-server" => judge::<agentrun_cp_api::config::ServerConfig>(API_SERVER, setting),
            "collector" => judge::<agentrun_cp_collector::CollectorConfig>(COLLECTOR, setting),
            "admin-worker" => judge_flag(setting),
            _ => Err(format!("refused no program {program}")),
        };
        println!("{}", answer.unwrap_or_else(|why| why).replace('\n', " "));
    }
    Ok(())
}

fn judge<C: DeserializeOwned + PartialEq>(required: &str, setting: &str) -> Result<String, String> {
    let refused = |error: toml::de::Error| match error.message() {
        message if message.starts_with("unknown field") => "unknown".to_owned(),
        message => format!("refused {message}"),
    };
    let required: Table = required.parse().map_err(refused)?;
    let setting: Table = setting.parse().map_err(refused)?;
    let read = |more: Table| {
        let mut file = required.clone();
        merge(&mut file, more);
        file.try_into::<C>()
    };
    let with = read(setting.clone()).map_err(refused)?;
    // A section that the file may leave out is another thing than one that is there and empty.
    let without = read(sections(setting))
        .or_else(|_| read(Table::new()))
        .map_err(refused)?;
    Ok(if with == without { "default" } else { "other" }.to_owned())
}

/// The admin worker has flags and no file: a setting of the section `admin` is a flag of it.
fn judge_flag(setting: &str) -> Result<String, String> {
    let setting: Table = setting
        .parse()
        .map_err(|error| format!("refused {error}"))?;
    let Some(Value::Table(flags)) = setting.get("admin") else {
        return Ok("unknown".to_owned());
    };
    let words = flags.iter().flat_map(|(name, value)| {
        let value = value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned);
        [format!("--{}", name.replace('_', "-")), value]
    });
    let program = || std::iter::once("agentrun-admin".to_owned());
    let refused = |error: clap::Error| match error.kind() {
        clap::error::ErrorKind::UnknownArgument => "unknown".to_owned(),
        kind => format!("refused {kind}"),
    };
    let with = Flags::try_parse_from(program().chain(words)).map_err(refused)?;
    let without = Flags::try_parse_from(program()).map_err(refused)?;
    let same = format!("{with:?}") == format!("{without:?}");
    Ok(if same { "default" } else { "other" }.to_owned())
}

fn merge(into: &mut Table, more: Table) {
    for (key, value) in more {
        match (into.get_mut(&key), value) {
            (Some(Value::Table(there)), Value::Table(more)) => merge(there, more),
            (_, value) => {
                into.insert(key, value);
            }
        }
    }
}

/// The sections a setting lies in, without the setting.
fn sections(setting: Table) -> Table {
    setting
        .into_iter()
        .filter_map(|(key, value)| match value {
            Value::Table(inner) if !inner.is_empty() => Some((key, Value::Table(sections(inner)))),
            _ => None,
        })
        .collect()
}
