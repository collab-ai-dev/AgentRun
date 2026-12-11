//! further.12-oci-images: public OCI images, and application images built on them, become
//! node-file templates the way an operator makes one, and boot with their own entrypoint,
//! environment, working directory and user.

use std::time::Duration;

use agentrun_sdk::{Client, SandboxId};
use serde_json::{Value, json};

use crate::ensure;
use crate::further::{pause_resume, sh};
use crate::images::{Layer, Layout, encode, produce};
use crate::node::{Node, NodeSetup};
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model};

/// The entrypoint of the shell applications: it records how it was started and idles.
fn entrypoint(shell: &str) -> String {
    format!(
        "#!{shell}\nmkdir -p /tmp/app\n{{ echo \"argv=$0 $*\"; echo \"pid=$$\"; echo \"uid=$(id -u)\"; echo \"cwd=$(pwd)\"; echo \"greeting=$APP_GREETING\"; echo \"bash=${{BASH_VERSION:-}}\"; }} > /tmp/app/started.tmp\nmv /tmp/app/started.tmp /tmp/app/started\nexec sleep 2147483647\n"
    )
}

/// The Python application: an HTTP server of JSON facts about itself.
const SERVE_PY: &str = r#"import http.server, json, os, sys
os.makedirs("/tmp/app", exist_ok=True)
facts = {"argv": sys.argv, "pid": os.getpid(), "uid": os.getuid(), "cwd": os.getcwd(),
         "greeting": os.environ.get("APP_GREETING"), "python": "python " + sys.version.split()[0]}
with open("/tmp/app/started.tmp", "w") as out:
    out.write("argv=%s\npid=%d\nuid=%d\ncwd=%s\ngreeting=%s\nbash=\n" % (" ".join(sys.argv), facts["pid"], facts["uid"], facts["cwd"], facts["greeting"]))
os.rename("/tmp/app/started.tmp", "/tmp/app/started")
class Facts(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = json.dumps(facts).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(body)
http.server.HTTPServer(("0.0.0.0", int(sys.argv[sys.argv.index("--port") + 1])), Facts).serve_forever()
"#;

struct App {
    name: &'static str,
    base: &'static str,
    entrypoint: Vec<&'static str>,
    cmd: Vec<&'static str>,
    user: Option<&'static str>,
    uid: u32,
    /// The command that prints the image's release, and the release's prefix.
    release: (&'static str, &'static str),
    bash: bool,
}

fn apps() -> Vec<App> {
    vec![
        App {
            name: "alpine",
            base: "alpine:3.20",
            entrypoint: vec!["/app/entrypoint"],
            cmd: vec!["serve", "alpine"],
            user: None,
            uid: 0,
            release: ("cat /etc/alpine-release", "3.20."),
            bash: false,
        },
        App {
            name: "python",
            base: "python:3.12-alpine",
            entrypoint: vec!["python3", "/app/serve.py"],
            cmd: vec!["--port", "8080"],
            user: None,
            uid: 0,
            release: ("python3 --version 2>&1", "Python 3.12."),
            bash: false,
        },
        App {
            name: "debian",
            base: "debian:bookworm-slim",
            entrypoint: vec!["/app/entrypoint"],
            cmd: vec!["serve", "debian"],
            user: Some("nobody"),
            uid: 65534,
            release: ("cat /etc/debian_version", "12."),
            bash: true,
        },
    ]
}

impl App {
    fn greeting(&self) -> String {
        format!("hello from {}", self.name)
    }

    fn argv(&self) -> Vec<String> {
        self.entrypoint
            .iter()
            .chain(&self.cmd)
            .map(|s| (*s).to_owned())
            .collect()
    }

    fn layer(&self) -> Layer {
        if self.name == "python" {
            Layer::default().file("app/serve.py", SERVE_PY, 0o644)
        } else {
            let shell = if self.bash { "/bin/bash" } else { "/bin/sh" };
            Layer::default().file("app/entrypoint", &entrypoint(shell), 0o755)
        }
    }
}

/// The report's suggested start matches the image's configuration.
fn check_suggestion(app: &App, start: &Value) -> Outcome {
    let argv: Vec<String> = start["argv"]
        .as_array()
        .map(|argv| {
            argv.iter()
                .filter_map(|a| a.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    ensure!(
        argv == app.argv(),
        "{}: the suggestion's argv is {argv:?}",
        app.name
    );
    ensure!(
        start["cwd"] == json!("/app"),
        "{}: the suggestion's cwd is {}",
        app.name,
        start["cwd"]
    );
    ensure!(
        start["user"] == app.user.map_or(Value::Null, |user| json!(user)),
        "{}: the suggestion's user is {}",
        app.name,
        start["user"]
    );
    ensure!(
        start["env"]["APP_GREETING"] == json!(app.greeting()),
        "{}: the suggestion's greeting is {}",
        app.name,
        start["env"]["APP_GREETING"]
    );
    ensure!(
        start["env"]["PATH"].is_string(),
        "{}: the suggestion has no PATH",
        app.name
    );
    Ok(())
}

/// A TOML value of `value`, its nulls left out.
fn toml_of(value: &Value) -> Option<toml::Value> {
    match value {
        Value::Null => None,
        Value::Bool(b) => Some(toml::Value::Boolean(*b)),
        Value::Number(n) => n
            .as_i64()
            .map(toml::Value::Integer)
            .or_else(|| n.as_f64().map(toml::Value::Float)),
        Value::String(s) => Some(toml::Value::String(s.clone())),
        Value::Array(items) => Some(toml::Value::Array(
            items.iter().filter_map(toml_of).collect(),
        )),
        Value::Object(map) => Some(toml::Value::Table(
            map.iter()
                .filter_map(|(k, v)| Some((k.clone(), toml_of(v)?)))
                .collect(),
        )),
    }
}

/// The node-file lines of an application template.
fn template_lines(app: &App, manifest: &std::path::Path, start: &Value) -> Result<String, String> {
    let mut start = start.clone();
    start["readiness"] = if app.name == "python" {
        json!({"probe": {"kind": "http", "port": 8080, "path": "/"}, "period_ms": 200, "timeout_secs": 120})
    } else {
        json!({"probe": {"kind": "exec", "argv": ["test", "-s", "/tmp/app/started"]}, "period_ms": 200, "timeout_secs": 120})
    };
    let artifact = json!({
        "backend": crate::real::backend().node_file_name(),
        "remote_rootfs": {"manifest_path": manifest.display().to_string()},
        "start": start
    });
    let mut artifacts = toml::Table::new();
    artifacts.insert(
        app.name.to_owned(),
        toml_of(&artifact).ok_or("an empty template")?,
    );
    let mut template = toml::Table::new();
    template.insert("artifacts".to_owned(), toml::Value::Table(artifacts));
    let mut file = toml::Table::new();
    file.insert("template".to_owned(), toml::Value::Table(template));
    toml::to_string(&file).map_err(|e| format!("the template's lines: {e}"))
}

fn field(started: &str, key: &str) -> String {
    started
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{key}=")))
        .unwrap_or_default()
        .to_owned()
}

/// The application runs as its image says.
async fn check_entrypoint(client: &Client, id: &SandboxId, app: &App) -> Result<String, String> {
    let (_, started) = sh(client, id, "cat /tmp/app/started").await?;
    let argv = field(&started, "argv");
    let wanted = if app.name == "python" {
        app.argv()[1..].join(" ")
    } else {
        app.argv().join(" ")
    };
    ensure!(
        argv == wanted,
        "{}: started as `{argv}`, not `{wanted}`",
        app.name
    );
    ensure!(
        field(&started, "greeting") == app.greeting(),
        "{}: greeted `{}`",
        app.name,
        field(&started, "greeting")
    );
    ensure!(
        field(&started, "cwd") == "/app",
        "{}: ran in `{}`",
        app.name,
        field(&started, "cwd")
    );
    ensure!(
        field(&started, "uid") == app.uid.to_string(),
        "{}: ran as uid {}",
        app.name,
        field(&started, "uid")
    );
    ensure!(
        field(&started, "bash").is_empty() != app.bash,
        "{}: bash `{}`",
        app.name,
        field(&started, "bash")
    );
    let pid = field(&started, "pid");
    let (_, cmdline) = sh(client, id, &format!("tr '\\0' ' ' < /proc/{pid}/cmdline")).await?;
    let runs = if app.name == "python" {
        app.argv().join(" ")
    } else {
        "sleep 2147483647".to_owned()
    };
    ensure!(
        cmdline.trim() == runs,
        "{}: process {pid} runs `{}`",
        app.name,
        cmdline.trim()
    );
    let (_, release) = sh(client, id, app.release.0).await?;
    ensure!(
        release.trim().starts_with(app.release.1),
        "{}: the release is `{}`",
        app.name,
        release.trim()
    );
    if app.name == "python" {
        let (_, facts) = sh(client, id, "wget -qO- http://127.0.0.1:8080/").await?;
        ensure!(
            facts.contains("python 3.12."),
            "the Python application answers {facts:?}"
        );
    }
    let (_, root) = sh(
        client,
        id,
        "grep ' / ' /proc/mounts | cut -d' ' -f3 | tail -1",
    )
    .await?;
    ensure!(
        root.trim() == "overlay",
        "{}: the root is `{}`",
        app.name,
        root.trim()
    );
    let (_, hosts) = sh(client, id, "cat /etc/hosts").await?;
    ensure!(
        hosts.contains("localhost"),
        "{}: /etc/hosts names no localhost",
        app.name
    );
    Ok(pid)
}

pub fn oci_images() -> Outcome {
    crate::real::needs_real("an image's root boots in a real guest")?;
    let tenant = crate::node::TENANT;
    let dir = crate::node::short_dir("oci")?;
    let mut lines = String::new();
    for app in apps() {
        let layout = Layout::save(app.base, &dir.path().join(format!("layout-{}", app.name)))?;
        let greeting = app.greeting();
        layout.derive(None, app.name, &app.layer(), |config| {
            let mut env: Vec<Value> = config["Env"].as_array().cloned().unwrap_or_default();
            env.push(json!(format!("APP_GREETING={greeting}")));
            config["Env"] = json!(env);
            config["WorkingDir"] = json!("/app");
            config["Entrypoint"] = json!(app.entrypoint);
            config["Cmd"] = json!(app.cmd);
            if let Some(user) = app.user {
                config["User"] = json!(user);
            }
        })?;
        let produced = produce(
            &layout,
            app.name,
            None,
            "1G",
            None,
            &dir.path().join(format!("root-{}", app.name)),
        )?;
        produced.check_padding()?;
        check_suggestion(&app, &produced.report["start"])?;
        let encoded = encode(
            &produced,
            None,
            &dir.path().join(format!("origin-{}", app.name)),
            tenant,
        )?;
        lines.push('\n');
        lines.push_str(&template_lines(
            &app,
            &encoded.manifest(),
            &produced.report["start"],
        )?);
    }
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra = lines;
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    let mut faults = Vec::new();
    for app in apps() {
        let checked = node.block_on(async {
            let created = client
                .create_sandbox(&model(
                    json!({"source": {"kind": "boot", "template": app.name}}),
                )?)
                .await
                .ctx("a boot of the application")?;
            let id = id_of(&created)?;
            let pid = check_entrypoint(&client, &id, &app).await?;
            let deadline = std::time::Instant::now() + Duration::from_secs(30);
            loop {
                let status = client.get_application(&id).await.ctx("the application")?;
                let status = serde_json::to_value(&status).ctx("status")?;
                if status["phase"] == json!("ready") {
                    break;
                }
                ensure!(
                    std::time::Instant::now() < deadline,
                    "{}: the application's phase is {} (issue 0182)",
                    app.name,
                    status["phase"]
                );
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            pause_resume(&client, &id, json!({})).await?;
            let (_, started) = sh(&client, &id, "cat /tmp/app/started").await?;
            ensure!(
                field(&started, "pid") == pid,
                "{}: the application is process {} after the resume, not {pid}",
                app.name,
                field(&started, "pid")
            );
            let (code, _) = sh(&client, &id, &format!("test -d /proc/{pid}")).await?;
            ensure!(
                code == 0,
                "{}: process {pid} is gone after the resume",
                app.name
            );
            let _ = client.delete_sandbox(&id).await;
            Ok::<_, String>(())
        });
        if let Err(fault) = checked {
            faults.push(fault);
        }
    }
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
