//! Each command, run over the SDK.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use agentrun_network_policy::PolicyDocument;
use agentrun_sdk::data_plane::{
    DownloadOptions, ExecEvent, OutputStream, SessionEvent, SessionRequest, TransferCommit,
    UploadOptions,
};
use agentrun_sdk::models::{
    AmendDiskVersionRequest, CreateSandboxRequest, DiskVersion, DiskVersionList, DiskVersionPage,
    NetworkPolicyDocument, Operation, RollbackRequest, TakeDiskVersionRequest,
    TemplateRegistration, Toolkit, ToolkitDistributionRequest, ToolkitRequest,
};
use agentrun_sdk::{
    Client, ClientBuilder, DiskVersionQuery, PageQuery, PauseOutcome, RetryPolicy, SnapshotOutcome,
    Uuid,
};
use serde::de::DeserializeOwned;
use snafu::ResultExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::cli::{
    Cli, Command, DiskVersionCommand, DiskVersionStateArg, FilesCommand, Global, MetricsArgs,
    OperationCommand, PolicyCommand, SandboxCommand, SnapshotCommand, TemplateCommand,
    ToolkitCommand, WorkspaceCommand, resume_request,
};
use crate::error::{
    CliError, PolicySnafu, ReadFileSnafu, TerminalSnafu, UsageSnafu, WriteFileSnafu,
};
use crate::output::Output;
use crate::terminal;

/// How often a wait reads an operation.
const POLL: Duration = Duration::from_secs(1);

/// What a command leaves for the process to do.
#[derive(Debug)]
pub enum Outcome {
    /// Print this result.
    Print(Box<Output>),
    /// The command printed what it had; exit with this status.
    Exit(u8),
}

/// The outcome that prints `output`.
pub fn print(output: Output) -> Result<Outcome, CliError> {
    Ok(Outcome::Print(Box::new(output)))
}

/// The client the global options name.
pub fn client(global: &Global) -> Result<Client, CliError> {
    let client = builder(global)?.build()?;
    Ok(match &global.idempotency_key {
        Some(key) => client.with_idempotency_key(key.clone()),
        None => client,
    })
}

/// The bytes of a local file.
fn read_file(path: &Path) -> Result<Vec<u8>, CliError> {
    std::fs::read(path).context(ReadFileSnafu {
        path: path.display().to_string(),
    })
}

/// A builder of the client the global options name.
fn builder(global: &Global) -> Result<ClientBuilder, CliError> {
    let Some(endpoint) = global.endpoint.clone() else {
        return UsageSnafu {
            message: "no endpoint: give --endpoint or set AGENTRUN_ENDPOINT",
        }
        .fail();
    };
    let token = match (&global.token_file, &global.token) {
        (Some(path), _) => Some(
            std::fs::read_to_string(path)
                .context(ReadFileSnafu {
                    path: path.display().to_string(),
                })?
                .trim()
                .to_string(),
        ),
        (None, Some(token)) => Some(token.clone()),
        (None, None) => None,
    };
    let mut builder = Client::builder(endpoint)
        .retry_policy(RetryPolicy {
            max_attempts: global.attempts,
            ..RetryPolicy::default()
        })
        .request_timeout(Duration::from_secs(global.request_timeout_secs))
        .user_agent(concat!("agentrun-cli/", env!("CARGO_PKG_VERSION")));
    if let Some(token) = token {
        builder = builder.token(token);
    }
    if let Some(path) = &global.ca_file {
        builder = builder.root_certificates_pem(&read_file(path)?)?;
    }
    Ok(builder)
}

/// Reads a JSON file as `T`.
pub fn read_json<T: DeserializeOwned>(path: &Path, what: &'static str) -> Result<T, CliError> {
    let bytes = std::fs::read(path).context(ReadFileSnafu {
        path: path.display().to_string(),
    })?;
    serde_json::from_slice(&bytes).context(crate::error::ParseFileSnafu {
        path: path.display().to_string(),
        what,
    })
}

/// Compiles a policy document offline: validated, normalized, its digest.
pub fn compile(bytes: &[u8]) -> Result<Output, CliError> {
    let document = PolicyDocument::from_json(bytes).context(PolicySnafu)?;
    Ok(Output::Compiled {
        digest: document.digest().to_string(),
        canonical_bytes: document.canonical_bytes().len(),
        document: serde_json::to_value(&document).unwrap_or(serde_json::Value::Null),
    })
}

/// The exit status of a guest process's exit code.
pub fn exit_status(code: i64) -> u8 {
    u8::try_from(code).unwrap_or(255)
}

/// Runs the command.
pub async fn run(cli: &Cli) -> Result<Outcome, CliError> {
    let global = &cli.global;
    match &cli.command {
        Command::Policy(PolicyCommand::Compile { file }) => {
            let bytes = std::fs::read(file).context(ReadFileSnafu {
                path: file.display().to_string(),
            })?;
            print(compile(&bytes)?)
        }
        Command::Template(command) => template(&client(global)?, command).await,
        Command::Sandbox(command) => sandbox(&client(global)?, global, command).await,
        Command::Files(command) => files(&client(global)?, command).await,
        Command::Workspace(command) => workspace(&client(global)?, command).await,
        Command::Policy(command) => policy(&client(global)?, command).await,
        Command::Desktop(command) => crate::desktop::run(&client(global)?, command).await,
        Command::Snapshot(command) => snapshot(&client(global)?, command).await,
        Command::Toolkit(command) => toolkit(&client(global)?, command).await,
        Command::DiskVersion(command) => disk_version(&client(global)?, command).await,
        Command::Operation(command) => operation(&client(global)?, command).await,
        Command::Metrics(args) => metrics(global, args).await,
    }
}

/// Reads a process's metrics, to standard output or to a file of their own.
async fn metrics(global: &Global, args: &MetricsArgs) -> Result<Outcome, CliError> {
    let mut builder = builder(global)?;
    if let (Some(cert), Some(key)) = (&args.cert_file, &args.key_file) {
        builder = builder.client_certificate_pem(&read_file(cert)?, &read_file(key)?)?;
    }
    let exposition = builder.build()?.metrics(&args.path).await?;
    let Some(file) = &args.file else {
        return print(Output::Metrics(
            String::from_utf8_lossy(&exposition).into_owned(),
        ));
    };
    let path = file.display().to_string();
    crate::desktop::write_private(file, &exposition)
        .context(WriteFileSnafu { path: path.clone() })?;
    print(Output::File {
        file: path,
        bytes: exposition.len(),
    })
}

async fn wait(client: &Client, operation: &Operation, secs: u64) -> Result<Operation, CliError> {
    Ok(client
        .wait_operation(&operation.operation_id, POLL, Duration::from_secs(secs))
        .await?)
}

async fn template(client: &Client, command: &TemplateCommand) -> Result<Outcome, CliError> {
    match command {
        TemplateCommand::Build(args) => {
            let registration: TemplateRegistration =
                read_json(&args.registration, "template registration")?;
            let registered = client.register_template(&args.name, &registration).await?;
            let startup = if args.startup {
                let request = args.shape.request(Some(registered.version.version));
                let mut operation = client
                    .prepare_template_startup(&args.name, &request)
                    .await?;
                if args.shape.wait {
                    operation = wait(client, &operation, args.shape.wait_secs).await?;
                }
                Some(Box::new(operation))
            } else {
                None
            };
            print(Output::Build {
                version: Box::new(registered.version),
                created: registered.created,
                startup,
            })
        }
        TemplateCommand::List(list) => {
            if list.all {
                let templates = client.iter_templates(list.page()).collect().await?;
                print(Output::Templates {
                    templates,
                    next_cursor: None,
                })
            } else {
                let page = client.list_templates(&list.page()).await?;
                print(Output::Templates {
                    templates: page.templates,
                    next_cursor: page.next_cursor,
                })
            }
        }
        TemplateCommand::Get { name, version } => {
            let version = client.get_template(name, *version).await?;
            print(Output::TemplateVersion {
                version: Box::new(version),
                created: None,
            })
        }
        TemplateCommand::Versions { name, list } => {
            if list.all {
                let versions = client
                    .iter_template_versions(name.clone(), list.page())
                    .collect()
                    .await?;
                print(Output::TemplateVersions {
                    versions,
                    next_cursor: None,
                })
            } else {
                let page = client.list_template_versions(name, &list.page()).await?;
                print(Output::TemplateVersions {
                    versions: page.versions,
                    next_cursor: page.next_cursor,
                })
            }
        }
        TemplateCommand::Startup(args) => {
            let request = args.shape.request(args.version);
            let mut operation = client
                .prepare_template_startup(&args.name, &request)
                .await?;
            if args.shape.wait {
                operation = wait(client, &operation, args.shape.wait_secs).await?;
            }
            print(Output::Operation(Box::new(operation)))
        }
        TemplateCommand::Delete { name, version } => {
            let version = client.delete_template_version(name, *version).await?;
            print(Output::TemplateVersion {
                version: Box::new(version),
                created: None,
            })
        }
    }
}

async fn sandbox(
    client: &Client,
    global: &Global,
    command: &SandboxCommand,
) -> Result<Outcome, CliError> {
    match command {
        SandboxCommand::Create(args) => {
            let request = match args.request() {
                Ok(Some(request)) => request,
                Ok(None) => match &args.request {
                    Some(path) => read_json::<CreateSandboxRequest>(path, "create request")?,
                    None => {
                        return UsageSnafu {
                            message: "give --template or --request",
                        }
                        .fail();
                    }
                },
                Err(message) => return UsageSnafu { message }.fail(),
            };
            let created = client.create_sandbox(&request).await?;
            print(Output::Sandbox(Box::new(created)))
        }
        SandboxCommand::Get { id } => {
            print(Output::Sandbox(Box::new(client.get_sandbox(id).await?)))
        }
        SandboxCommand::List(args) => {
            let query = args.query();
            if args.list.all {
                let mut pager = client.iter_sandboxes(query);
                let mut sandboxes = Vec::new();
                while let Some(sandbox) = pager.next().await {
                    sandboxes.push(sandbox?);
                }
                print(Output::Sandboxes {
                    sandboxes,
                    next_cursor: None,
                    unreached_nodes: pager.unreached_nodes(),
                    anchors_unread: pager.anchors_unread(),
                })
            } else {
                let page = client.list_sandboxes(&query).await?;
                print(Output::Sandboxes {
                    sandboxes: page.sandboxes,
                    next_cursor: page.next_cursor,
                    unreached_nodes: page.unreached_nodes,
                    anchors_unread: page.anchors_unread,
                })
            }
        }
        SandboxCommand::Exec(args) => exec(client, global, args).await,
        SandboxCommand::Pty(args) => pty(client, args).await,
        SandboxCommand::Pause(args) => match client.pause_sandbox(&args.id, &args.request()).await?
        {
            PauseOutcome::Paused(sandbox) => print(Output::Sandbox(sandbox)),
            PauseOutcome::Archiving(operation) => {
                let operation = if args.wait {
                    Box::new(wait(client, &operation, 3600).await?)
                } else {
                    operation
                };
                print(Output::Operation(operation))
            }
        },
        SandboxCommand::Resume { id, vcpus, mem_mib } => {
            let resumed = client
                .resume_sandbox(id, &resume_request(*vcpus, *mem_mib))
                .await?;
            print(Output::Sandbox(Box::new(resumed)))
        }
        SandboxCommand::Snapshot(args) => {
            match client.snapshot_sandbox(&args.id, &args.request()).await? {
                SnapshotOutcome::Sealed(snapshot) => print(Output::Snapshot(snapshot)),
                SnapshotOutcome::Accepted(operation) => {
                    let operation = if args.wait {
                        Box::new(wait(client, &operation, 3600).await?)
                    } else {
                        operation
                    };
                    print(Output::Operation(operation))
                }
            }
        }
        SandboxCommand::Rollback { id, snapshot } => {
            let request = RollbackRequest::new(snapshot.clone());
            print(Output::Sandbox(Box::new(
                client.rollback_sandbox(id, &request).await?,
            )))
        }
        SandboxCommand::Delete { id } => {
            print(Output::Sandbox(Box::new(client.delete_sandbox(id).await?)))
        }
        SandboxCommand::Connect { id } => {
            print(Output::Ticket(client.issue_connect_ticket(id).await?))
        }
        SandboxCommand::NetworkPolicy { id } => print(Output::Binding(Box::new(
            client.get_network_binding(id).await?,
        ))),
        SandboxCommand::SetNetworkPolicy(args) => print(Output::Binding(Box::new(
            client
                .update_network_binding(&args.id, &args.request())
                .await?,
        ))),
    }
}

async fn exec(
    client: &Client,
    global: &Global,
    args: &crate::cli::ExecArgs,
) -> Result<Outcome, CliError> {
    let agent = client.agent(&args.id).await?;
    let execution = agent.exec(&args.request()).await?;
    let (mut input, mut events) = execution.into_parts();
    let feeder = if args.interactive {
        Some(tokio::spawn(async move {
            let mut stdin = tokio::io::stdin();
            let mut buffer = vec![0u8; 64 << 10];
            loop {
                match stdin.read(&mut buffer).await {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        if input.write(&buffer[..read]).await.is_err() {
                            return;
                        }
                    }
                }
            }
            let _ = input.close().await;
        }))
    } else {
        input.close().await?;
        None
    };
    let json = global.output == crate::output::Format::Json;
    let mut stdout_bytes = Vec::new();
    let mut stderr_bytes = Vec::new();
    let mut stdout = tokio::io::stdout();
    let mut stderr = tokio::io::stderr();
    let result = loop {
        match events.next().await? {
            Some(ExecEvent::Output { stream, data, .. }) => {
                let (sink, kept): (&mut (dyn tokio::io::AsyncWrite + Unpin + Send), _) =
                    match stream {
                        OutputStream::Stderr => (&mut stderr, &mut stderr_bytes),
                        _ => (&mut stdout, &mut stdout_bytes),
                    };
                if json {
                    kept.extend_from_slice(&data);
                } else {
                    sink.write_all(&data).await.context(WriteFileSnafu {
                        path: "standard output",
                    })?;
                    sink.flush().await.context(WriteFileSnafu {
                        path: "standard output",
                    })?;
                }
            }
            Some(ExecEvent::Lost { from, to, .. }) => {
                eprintln!("agentrun: {} bytes of its output are gone", to - from);
            }
            Some(ExecEvent::InputRefused { reason }) => {
                eprintln!("agentrun: the process did not get its input: {reason}");
            }
            Some(ExecEvent::Exit(result)) => break result,
            None => {
                return UsageSnafu {
                    message: "the process's events ended without its exit",
                }
                .fail();
            }
        }
    };
    if let Some(feeder) = feeder {
        feeder.abort();
    }
    if let Some(setup) = &result.setup_error {
        eprintln!("agentrun: the command did not run: {setup}");
    }
    if json {
        let status = exit_status(result.exit_code);
        let output = Output::Exec(agentrun_sdk::data_plane::ExecOutput {
            execution_id: result.execution_id,
            exit_code: result.exit_code,
            setup_error: result.setup_error,
            oom_killed: result.oom_killed.unwrap_or(false),
            cpu_time: result.cpu_time_us.map(std::time::Duration::from_micros),
            stdout: stdout_bytes,
            stderr: stderr_bytes,
            ..agentrun_sdk::data_plane::ExecOutput::default()
        });
        let mut out = std::io::stdout();
        let _ = std::io::Write::write_all(&mut out, output.render(global.output).as_bytes());
        return Ok(Outcome::Exit(status));
    }
    Ok(Outcome::Exit(exit_status(result.exit_code)))
}

async fn pty(client: &Client, args: &crate::cli::PtyArgs) -> Result<Outcome, CliError> {
    let (rows, cols) = terminal::initial_size(args.rows, args.cols, terminal::size());
    let mut request = SessionRequest::pty(args.program(), rows, cols);
    request.run_as = args
        .user
        .clone()
        .map(|name| agentrun_sdk::data_plane::RunAs::User { name });
    request.confinement = args.confine.confinement();
    let agent = client.agent(&args.id).await?;
    let session = agent.open_session(&request).await?;
    let (mut input, mut events) = session.into_parts();
    let raw = terminal::RawMode::enable().context(TerminalSnafu)?;
    let follow_size = raw.is_some() && args.rows.is_none() && args.cols.is_none();
    let feeder = tokio::spawn(async move {
        let mut stdin = tokio::io::stdin();
        let mut resized =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::window_change()).ok();
        let mut buffer = vec![0u8; 16 << 10];
        loop {
            tokio::select! {
                read = stdin.read(&mut buffer) => match read {
                    Ok(0) | Err(_) => {
                        let _ = input.close_input().await;
                        return;
                    }
                    Ok(read) => {
                        if input.write(&buffer[..read]).await.is_err() {
                            return;
                        }
                    }
                },
                Some(()) = async {
                    match resized.as_mut() {
                        Some(signal) => signal.recv().await,
                        None => std::future::pending().await,
                    }
                } => {
                    if follow_size && let Some((rows, cols)) = terminal::size() {
                        let _ = input.resize(rows, cols).await;
                    }
                }
            }
        }
    });
    let mut stdout = tokio::io::stdout();
    let code = loop {
        match events.next().await {
            Ok(Some(SessionEvent::Output { data, .. })) => {
                stdout.write_all(&data).await.context(WriteFileSnafu {
                    path: "standard output",
                })?;
                stdout.flush().await.context(WriteFileSnafu {
                    path: "standard output",
                })?;
            }
            Ok(Some(SessionEvent::Lost { .. })) => {}
            Ok(Some(SessionEvent::InputRefused { reason })) => {
                drop(raw);
                feeder.abort();
                return Err(agentrun_sdk::Error::InputRefused {
                    reason,
                    location: snafu::location!(),
                }
                .into());
            }
            Ok(Some(SessionEvent::Exit(exit))) => break exit.exit_code,
            Ok(None) => break 0,
            Err(error) => {
                drop(raw);
                feeder.abort();
                return Err(error.into());
            }
        }
    };
    feeder.abort();
    drop(raw);
    Ok(Outcome::Exit(exit_status(code)))
}

async fn files(client: &Client, command: &FilesCommand) -> Result<Outcome, CliError> {
    match command {
        FilesCommand::Upload {
            id,
            local,
            remote,
            mode,
            in_place,
            sha256,
        } => {
            let options = UploadOptions {
                commit: if *in_place {
                    TransferCommit::InPlace
                } else {
                    TransferCommit::Atomic
                },
                mode: *mode,
                sha256: *sha256,
                ..UploadOptions::default()
            };
            let agent = client.agent(id).await?;
            let result = if local.as_os_str() == "-" {
                agent.upload(remote, tokio::io::stdin(), &options).await?
            } else {
                let file = tokio::fs::File::open(local).await.context(ReadFileSnafu {
                    path: local.display().to_string(),
                })?;
                agent.upload(remote, file, &options).await?
            };
            print(Output::Transfer {
                path: remote.clone(),
                result,
            })
        }
        FilesCommand::Download {
            id,
            remote,
            local,
            sha256,
        } => {
            let options = DownloadOptions {
                sha256: *sha256,
                ..DownloadOptions::default()
            };
            let agent = client.agent(id).await?;
            if local.as_os_str() == "-" {
                agent
                    .download(remote, tokio::io::stdout(), &options)
                    .await?;
                return Ok(Outcome::Exit(0));
            }
            let file = tokio::fs::File::create(local)
                .await
                .context(WriteFileSnafu {
                    path: local.display().to_string(),
                })?;
            let result = agent.download(remote, file, &options).await?;
            print(Output::Transfer {
                path: local.display().to_string(),
                result,
            })
        }
        FilesCommand::Stat {
            id,
            path,
            no_follow,
        } => {
            let agent = client.agent(id).await?;
            print(Output::Stat(agent.stat(path, !no_follow).await?))
        }
    }
}

async fn workspace(client: &Client, command: &WorkspaceCommand) -> Result<Outcome, CliError> {
    match command {
        WorkspaceCommand::Create { id, base, name } => {
            let agent = client.agent(id).await?;
            let made = agent.create_workspace(base, name.as_deref()).await?;
            print(Output::Workspace(made))
        }
        WorkspaceCommand::Diff {
            id,
            workspace,
            local,
        } => {
            let layer = client.agent(id).await?.diff_workspace(workspace).await?;
            if local.as_os_str() == "-" {
                let mut out = tokio::io::stdout();
                let written = async {
                    out.write_all(&layer).await?;
                    out.flush().await
                };
                written.await.context(WriteFileSnafu {
                    path: "standard output",
                })?;
                return Ok(Outcome::Exit(0));
            }
            let file = local.display().to_string();
            tokio::fs::write(local, &layer)
                .await
                .context(WriteFileSnafu { path: file.clone() })?;
            print(Output::File {
                file,
                bytes: layer.len(),
            })
        }
        WorkspaceCommand::Commit { id, workspace } => {
            let agent = client.agent(id).await?;
            let done = agent.commit_workspace(workspace).await?;
            print(Output::WorkspaceCommit(done))
        }
        WorkspaceCommand::Delete { id, workspace } => {
            let deleted = client.agent(id).await?.delete_workspace(workspace).await?;
            print(Output::WorkspaceDeleted {
                workspace: workspace.clone(),
                deleted,
            })
        }
    }
}

async fn policy(client: &Client, command: &PolicyCommand) -> Result<Outcome, CliError> {
    match command {
        PolicyCommand::Compile { file } => {
            let bytes = std::fs::read(file).context(ReadFileSnafu {
                path: file.display().to_string(),
            })?;
            print(compile(&bytes)?)
        }
        PolicyCommand::Publish {
            policy_id,
            version,
            file,
        } => {
            let bytes = std::fs::read(file).context(ReadFileSnafu {
                path: file.display().to_string(),
            })?;
            // Refused offline first: the server would refuse it the same way.
            PolicyDocument::from_json(&bytes).context(PolicySnafu)?;
            let document: NetworkPolicyDocument =
                serde_json::from_slice(&bytes).context(crate::error::ParseFileSnafu {
                    path: file.display().to_string(),
                    what: "network policy document",
                })?;
            let published = client
                .publish_network_policy_version(policy_id, version, &document)
                .await?;
            print(Output::PolicyVersion {
                version: Box::new(published.version),
                created: Some(published.created),
            })
        }
        PolicyCommand::Get { policy_id, version } => print(Output::PolicyVersion {
            version: Box::new(
                client
                    .get_network_policy_version(policy_id, version)
                    .await?,
            ),
            created: None,
        }),
        PolicyCommand::List { policy_id, list } => {
            let query = agentrun_sdk::PolicyQuery {
                page: list.page(),
                policy_id: policy_id.clone(),
            };
            if list.all {
                let versions = client.iter_network_policy_versions(query).collect().await?;
                print(Output::PolicyVersions {
                    versions,
                    next_cursor: None,
                })
            } else {
                let page = client.list_network_policy_versions(&query).await?;
                print(Output::PolicyVersions {
                    versions: page.versions,
                    next_cursor: page.next_cursor,
                })
            }
        }
        PolicyCommand::Retire { policy_id, version } => print(Output::PolicyVersion {
            version: Box::new(
                client
                    .retire_network_policy_version(policy_id, version)
                    .await?,
            ),
            created: None,
        }),
        PolicyCommand::Revoke { policy_id, version } => print(Output::PolicyVersion {
            version: Box::new(
                client
                    .revoke_network_policy_version(policy_id, version)
                    .await?,
            ),
            created: None,
        }),
    }
}

async fn snapshot(client: &Client, command: &SnapshotCommand) -> Result<Outcome, CliError> {
    match command {
        SnapshotCommand::List(list) => {
            if list.all {
                let snapshots = client.iter_snapshots(list.page()).collect().await?;
                print(Output::Snapshots {
                    snapshots,
                    next_cursor: None,
                })
            } else {
                let page = client.list_snapshots(&list.page()).await?;
                print(Output::Snapshots {
                    snapshots: page.snapshots,
                    next_cursor: page.next_cursor,
                })
            }
        }
        SnapshotCommand::Get { artifact_id } => print(Output::Snapshot(Box::new(
            client.get_snapshot(artifact_id).await?,
        ))),
        SnapshotCommand::Delete { artifact_id } => print(Output::Snapshot(Box::new(
            client.delete_snapshot(artifact_id).await?,
        ))),
    }
}

async fn disk_version(client: &Client, command: &DiskVersionCommand) -> Result<Outcome, CliError> {
    let labels = |labels: &[(String, String)]| {
        (!labels.is_empty()).then(|| labels.iter().cloned().collect::<HashMap<_, _>>())
    };
    let one = |version: DiskVersion| print(Output::DiskVersion(Box::new(version)));
    let page = |page: DiskVersionPage| {
        print(Output::DiskVersions {
            next_cursor: page.next_cursor.clone(),
            page: Box::new(page),
        })
    };
    match command {
        DiskVersionCommand::Take {
            id,
            key,
            labels: named,
            keep,
            durable,
            expires_after_secs,
            root,
        } => {
            let request = TakeDiskVersionRequest {
                labels: labels(named),
                keep: keep.then_some(true),
                durable: durable.then_some(true),
                expires_after_secs: *expires_after_secs,
                root: root.then_some(true),
            };
            one(client.take_disk_version(id, key.clone(), &request).await?)
        }
        DiskVersionCommand::List { id, list } if list.all => {
            let first = client.list_disk_versions(id, &list.page()).await?;
            let versions = client.iter_disk_versions(id, list.page()).collect().await?;
            page(DiskVersionPage {
                versions,
                next_cursor: None,
                ..first
            })
        }
        DiskVersionCommand::List { id, list } => {
            page(client.list_disk_versions(id, &list.page()).await?)
        }
        DiskVersionCommand::Rules { id, rules } => {
            let rules = rules.rules().unwrap_or_default();
            page(client.set_disk_version_rules(id, &rules).await?)
        }
        DiskVersionCommand::Amend {
            id,
            version_id,
            labels: named,
            keep,
            durable,
            expires_after_secs,
        } => {
            let request = AmendDiskVersionRequest {
                labels: labels(named),
                keep: *keep,
                durable: durable.then_some(true),
                expires_after_secs: *expires_after_secs,
            };
            one(client.amend_disk_version(id, version_id, &request).await?)
        }
        DiskVersionCommand::Delete { id, version_id } => {
            one(client.delete_disk_version(id, version_id).await?)
        }
        DiskVersionCommand::Search {
            sandbox,
            labels,
            state,
            taken_from_ms,
            taken_before_ms,
            list,
        } => {
            let query = DiskVersionQuery {
                page: list.page(),
                sandbox_id: *sandbox,
                labels: labels.clone(),
                state: state.map(DiskVersionStateArg::model),
                taken_from_ms: *taken_from_ms,
                taken_before_ms: *taken_before_ms,
            };
            print(Output::TenantDiskVersions(if list.all {
                DiskVersionList {
                    versions: client.iter_tenant_disk_versions(query).collect().await?,
                    next_cursor: None,
                }
            } else {
                client.list_tenant_disk_versions(&query).await?
            }))
        }
        DiskVersionCommand::Get { version_id } => print(Output::TenantDiskVersion(Box::new(
            client.get_disk_version(version_id).await?,
        ))),
        DiskVersionCommand::Usage(list) => {
            let mut usage = client.disk_version_usage(&list.page()).await?;
            if let (true, Some(cursor)) = (list.all, usage.next_cursor.take()) {
                let rest = PageQuery {
                    cursor: Some(cursor),
                    limit: list.limit,
                };
                let rest = client.iter_disk_version_usage(rest).collect().await?;
                usage.disks.extend(rest);
            }
            print(Output::DiskVersionUsage(usage))
        }
    }
}

async fn toolkit(client: &Client, command: &ToolkitCommand) -> Result<Outcome, CliError> {
    let one = |toolkit: Toolkit, operation: Option<Operation>| {
        print(Output::Toolkit {
            toolkit: Box::new(toolkit),
            operation: operation.map(Box::new),
        })
    };
    let pushed = |pushed| ToolkitDistributionRequest::new(pushed);
    match command {
        ToolkitCommand::Create {
            file,
            wait: until_built,
            wait_secs,
        } => {
            let request: ToolkitRequest = read_json(file, "toolkit request")?;
            let made = client.create_toolkit(&request).await?;
            let (mut toolkit, mut operation) = (made.toolkit, made.operation);
            if *until_built {
                operation = wait(client, &operation, *wait_secs).await?;
                toolkit = client.get_toolkit(&toolkit.toolkit_id).await?;
            }
            one(toolkit, Some(operation))
        }
        ToolkitCommand::List(list) if list.all => print(Output::Toolkits {
            toolkits: client.iter_toolkits(list.page()).collect().await?,
            next_cursor: None,
        }),
        ToolkitCommand::List(list) => {
            let page = client.list_toolkits(&list.page()).await?;
            print(Output::Toolkits {
                toolkits: page.toolkits,
                next_cursor: page.next_cursor,
            })
        }
        ToolkitCommand::Get { toolkit_id } => one(client.get_toolkit(toolkit_id).await?, None),
        ToolkitCommand::Push { toolkit_id } => one(
            client
                .set_toolkit_distribution(toolkit_id, &pushed(true))
                .await?,
            None,
        ),
        ToolkitCommand::Unpush { toolkit_id } => one(
            client
                .set_toolkit_distribution(toolkit_id, &pushed(false))
                .await?,
            None,
        ),
        ToolkitCommand::Delete { toolkit_id } => {
            one(client.delete_toolkit(toolkit_id).await?, None)
        }
    }
}

async fn operation(client: &Client, command: &OperationCommand) -> Result<Outcome, CliError> {
    let (id, wait_secs): (&Uuid, Option<u64>) = match command {
        OperationCommand::Get { id } => (id, None),
        OperationCommand::Wait { id, wait_secs } => (id, Some(*wait_secs)),
    };
    let id = id.to_string();
    let operation = match wait_secs {
        Some(secs) => {
            client
                .wait_operation(&id, POLL, Duration::from_secs(secs))
                .await?
        }
        None => client.get_operation(&id).await?,
    };
    print(Output::Operation(Box::new(operation)))
}

#[cfg(test)]
#[path = "commands.test.rs"]
mod tests;
