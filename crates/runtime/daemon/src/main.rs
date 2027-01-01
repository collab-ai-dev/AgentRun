//! `agentrund`: the node's one binary. `--config` runs the control process, `remote` and `net`
//! the remote and network processes, `egress` an egress worker, `mount-server` the live mount
//! server; `--dev` runs the development profile; `--check`, `--doctor` and `--setup-host` check,
//! qualify or set the host up and exit.

#![forbid(unsafe_code)]

use std::process::ExitCode;
use std::sync::Arc;

use agentrun_allocator as _;
use agentrun_capability::{HostProber, Prober};
use agentrun_daemon::backend::{self, BackendKind};
use agentrun_daemon::command::{self, Command};
use agentrun_daemon::control;
use agentrun_daemon::start::RunMode;
use agentrun_daemon::systemd::Manager;
use agentrun_daemon::{DaemonError, children, claims, doctor, egress, net, remote, setup, warmup};
use agentrun_node_config::{DevProfile, NodeConfiguration};
use agentrun_vmm_cloud_hypervisor::CloudHypervisorDriver;
use agentrun_vmm_firecracker::FirecrackerDriver;
use agentrun_vmm_simulated::SimBackend;
use tokio_util::sync::CancellationToken;

fn main() -> ExitCode {
    let command = match command::parse(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(usage) => {
            eprintln!("{usage}");
            return ExitCode::from(2);
        }
    };
    // The workspace's one log style: the environment's filter, format and colours (none where
    // standard error is no terminal), a bad setting failing the start.
    let style = match agentrun_telemetry::LogStyle::from_env() {
        Ok(style) => style,
        Err(error) => {
            eprintln!("agentrund: {error}");
            return ExitCode::FAILURE;
        }
    };
    let _logs = match agentrun_telemetry::init(
        command.service(),
        env!("CARGO_PKG_VERSION"),
        &style,
        command.log_writer(),
    ) {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("agentrund: {error}");
            return ExitCode::FAILURE;
        }
    };
    match run(command) {
        Ok(code) => code,
        Err(error) => {
            // The message names only the outermost step (a component's failure is shown as the
            // step it broke); the virtual stack below it carries the cause.
            eprintln!("agentrund: {error}\n{error:?}");
            ExitCode::FAILURE
        }
    }
}

fn manager(adopt: bool) -> Result<Arc<Manager>, DaemonError> {
    Manager::from_env(adopt)
        .map(Arc::new)
        .map_err(DaemonError::refused)
}

fn run(command: Command) -> Result<ExitCode, DaemonError> {
    match command {
        Command::Doctor {
            config,
            json,
            proofs,
        } => {
            let configuration = config.as_deref().map(control::load).transpose()?;
            let (report, passed) = doctor::doctor(configuration.as_ref(), json, proofs);
            println!("{report}");
            Ok(if passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        Command::Check { config } => {
            let configuration = control::load(&config)?;
            control::cpu_catalog(&configuration)?;
            println!("{}: valid", config.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::SetupHost { config, dry } => {
            let configuration = match config {
                Some(config) => control::load(&config)?,
                None => NodeConfiguration::default(),
            };
            let (plan, applied) = setup::setup_host(&configuration, dry)?;
            let (lines, went_well) = setup::told(&plan, &applied, dry);
            for line in lines {
                println!("{line}");
            }
            Ok(match went_well {
                true => ExitCode::SUCCESS,
                false => ExitCode::FAILURE,
            })
        }
        Command::Dev { root, listen } => {
            let profile = DevProfile { root, listen };
            let configuration = profile.configuration();
            control::mint_dev_ticket_key(&configuration)?;
            serve_control(configuration, true)
        }
        Command::Run { config } => serve_control(control::load(&config)?, false),
        Command::Remote { config } => {
            let configuration = control::load(&config)?;
            remote::run(
                &configuration,
                manager(true)?,
                CancellationToken::new(),
                RunMode::UNIT,
            )?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Net { config } => {
            let asked = net::Asked::catch()?;
            let configuration = control::load(&config)?;
            // The network process's inherited listeners are adopted by owner ingress.
            net::run(
                &configuration,
                Some(&config),
                manager(false)?,
                CancellationToken::new(),
                RunMode::UNIT,
                Some(asked),
            )?;
            Ok(ExitCode::SUCCESS)
        }
        Command::ToolkitBuild {
            operation,
            out,
            work,
            source,
            owner,
            max_image_bytes,
            confinement,
        } => {
            children::confine(&confinement)?;
            let report = children::toolkit_build(
                &mut children::tar_of(std::io::stdin().lock(), &source)?,
                operation,
                &out,
                &work,
                owner,
                max_image_bytes,
            )?;
            print_report(&report)
        }
        Command::LayerEncode {
            plan,
            out,
            direct_out,
            confinement,
        } => {
            let files = children::open_encode(&plan, &out, &direct_out)?;
            children::confine(&confinement)?;
            let report = children::layer_encode(files)?;
            print_report(&report)
        }
        Command::WarmUp {
            config,
            templates,
            toolkits,
        } => {
            let report = warmup::run(&control::load(&config)?, templates, toolkits)?;
            print_report(&report)?;
            Ok(if report.complete {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        Command::RemoteAsk { socket, ask } => match ask {
            command::RemoteAsk::Serving => match remote::ask_serving(&socket) {
                Ok(true) => {
                    println!("serving");
                    Ok(ExitCode::SUCCESS)
                }
                Ok(false) => {
                    println!("recovering");
                    Ok(ExitCode::FAILURE)
                }
                Err(reason) => {
                    println!("not answering: {reason}");
                    Ok(ExitCode::FAILURE)
                }
            },
            command::RemoteAsk::CloseBackings => {
                let closed = remote::close_backings(&socket).map_err(DaemonError::refused)?;
                for backing in &closed.closed {
                    println!("closed {backing}");
                }
                println!("released {} stocked devices", closed.released);
                Ok(ExitCode::SUCCESS)
            }
        },
        Command::Claims { config, delete } => {
            let system_dir = control::load(&config)?.node.system_dir.clone();
            if let Some(name) = delete {
                println!("deleted {}", claims::delete(&system_dir, &name)?);
                return Ok(ExitCode::SUCCESS);
            }
            let unreadable = claims::unreadable(&system_dir)?;
            for claim in &unreadable {
                println!("{claim}");
            }
            println!("{} claims do not read", unreadable.len());
            Ok(if unreadable.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        Command::MountServer { dir } => {
            agentrun_mount_server::daemon::run(&dir, CancellationToken::new())
                .map_err(|error| DaemonError::refused(format!("the mount server: {error}")))?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Egress {
            settings,
            id,
            socket,
        } => {
            if egress::orphaned(&settings) {
                // The node that installed this worker is gone: an exit the unit does not
                // restart, so a removed node leaves no unit starting forever.
                eprintln!(
                    "{} is gone: the worker's node was removed",
                    settings.display()
                );
                return Ok(ExitCode::from(egress::ORPHANED_EXIT));
            }
            egress::run(
                &settings,
                id,
                &socket,
                manager(false)?,
                CancellationToken::new(),
                RunMode::UNIT,
            )?;
            Ok(ExitCode::SUCCESS)
        }
    }
}

/// Prints a child's report as one JSON line.
fn print_report<T: serde::Serialize>(report: &T) -> Result<ExitCode, DaemonError> {
    let line = serde_json::to_string(report)
        .map_err(|error| DaemonError::refused(format!("the report: {error}")))?;
    println!("{line}");
    Ok(ExitCode::SUCCESS)
}

/// Runs the control process over the backend the node file names until a stop signal.
fn serve_control(configuration: NodeConfiguration, dev: bool) -> Result<ExitCode, DaemonError> {
    let manager = manager(true)?;
    let prober = HostProber::new(backend::probe_context(Some(&configuration)));
    let kind = backend::choose(&configuration, dev, |kind| {
        kind.capability()
            .is_some_and(|capability| prober.probe(capability).present)
    })?;
    let lanes = control::host_lanes(&configuration);
    if matches!(
        kind,
        BackendKind::Firecracker | BackendKind::CloudHypervisor
    ) {
        // Every VMM is spawned from the spawn block, whose numbers are the lowest: reserved
        // before the runtime, the store and the listeners open anything, two slots for every
        // thread that may spawn, under a descriptor limit raised first.
        let need = control::descriptor_need(&configuration, &lanes);
        if let Err(error) = control::raise_descriptor_limit(need) {
            if !dev {
                return Err(error);
            }
            tracing::warn!(%error, "the development profile runs on");
        }
        // Sized while the process has one thread: a table that grows later stands every thread
        // still for a grace period of the kernel's read-copy-update.
        if let Err(error) = agentrun_remote::process::size_descriptor_table(need) {
            tracing::warn!(%error, "the descriptor table keeps its size");
        }
        // A thread the kernel refuses fails whatever it was for, at the busiest moment.
        let cpus = std::thread::available_parallelism()
            .map_or(1, |cpus| u32::try_from(cpus.get()).unwrap_or(u32::MAX));
        let checked = control::thread_bound(&configuration, &lanes, cpus)
            .check(&agentrun_remote::bound::host_thread_limits());
        if let Err(error) = checked {
            if !dev {
                return Err(DaemonError::refused(error.to_string()));
            }
            tracing::warn!(%error, "the development profile runs on");
        }
        let threads = control::spawn_threads(&configuration, &lanes);
        agentrun_vmm_driver::jail::spawn::SpawnBlock::reserve_at_start(threads)
            .map_err(|error| DaemonError::refused(format!("the spawn block: {error}")))?;
    }
    let threads = usize::try_from(configuration.node.runtime_threads.max(1)).unwrap_or(1);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(threads)
        .max_blocking_threads(control::runtime_blocking_threads(&lanes))
        .enable_all()
        .build()
        .map_err(|error| DaemonError::refused(format!("the runtime cannot start: {error}")))?;
    let served = runtime.block_on(async move {
        let stop = CancellationToken::new();
        tokio::spawn({
            let stop = stop.clone();
            async move {
                remote::stopped(CancellationToken::new(), true).await;
                stop.cancel();
            }
        });
        match kind {
            BackendKind::Simulated => {
                control::serve::<SimBackend>(configuration, manager, stop).await
            }
            BackendKind::Firecracker => {
                control::serve::<FirecrackerDriver>(configuration, manager, stop).await
            }
            BackendKind::CloudHypervisor => {
                control::serve::<CloudHypervisorDriver>(configuration, manager, stop).await
            }
        }
    });
    // The stop drained the engine's calls; a blocking call still running holds the exit for a
    // second at most.
    runtime.shutdown_timeout(std::time::Duration::from_secs(1));
    served?;
    Ok(ExitCode::SUCCESS)
}
