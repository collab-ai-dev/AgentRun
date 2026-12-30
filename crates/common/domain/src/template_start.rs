//! What a template's start may declare.
//!
//! A version never changes, so a start that no node can run would stay a version whose every
//! create fails: the API server checks a start before it asks the store, the store checks one
//! that reaches it another way, and a node checks one that its own files declare.

use agentrun_api::models;

use snafu::ResultExt;

use crate::error::{EncodeSnafu, IdentitySnafu, Result, invalid};
use crate::limits::{TEMPLATE_START_BYTES_MAX, check_env};

/// The most bytes of one argument of a command.
const ARGUMENT_BYTES_MAX: usize = 4_096;

/// The most arguments of a command.
const ARGUMENTS_MAX: usize = 256;

/// The most bytes of a path a probe or a hook asks for.
const PATH_BYTES_MAX: usize = 2_048;

/// The most commands a start has its startup build run.
const PRIME_COMMANDS_MAX: usize = 32;

/// The most milliseconds those commands may take together: a build holds its guest for them
/// twice.
const PRIME_MS_MAX: u64 = 600_000;

/// The names of a hook's fields, for the refusals.
struct Point {
    argv: &'static str,
    port: &'static str,
    path: &'static str,
    timeout: &'static str,
    mode: &'static str,
    on_expiry_abort: &'static str,
}

const BEFORE_CHECKPOINT: Point = Point {
    argv: "start.hooks.before_checkpoint.action.argv",
    port: "start.hooks.before_checkpoint.action.port",
    path: "start.hooks.before_checkpoint.action.path",
    timeout: "start.hooks.before_checkpoint.timeout_ms",
    mode: "start.hooks.before_checkpoint.mode",
    on_expiry_abort: "start.hooks.before_checkpoint.on_expiry_abort",
};

const AFTER_RESTORE: Point = Point {
    argv: "start.hooks.after_restore.action.argv",
    port: "start.hooks.after_restore.action.port",
    path: "start.hooks.after_restore.action.path",
    timeout: "start.hooks.after_restore.timeout_ms",
    mode: "start.hooks.after_restore.mode",
    on_expiry_abort: "start.hooks.after_restore.on_expiry_abort",
};

/// Refuses a start that no create could run. A refusal names the field and the rule.
pub fn check_template_start(start: &models::TemplateStart) -> Result<()> {
    check_command("start.argv", &start.argv)?;
    check_env(start.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))?;
    let id = start.environment_reader_gid.unwrap_or(0);
    if id >= u64::from(u32::MAX) {
        return invalid("start.environment_reader_gid", "below 4,294,967,295");
    }
    if start.cwd.as_deref().is_some_and(holds_nul) {
        return invalid("start.cwd", "it holds no NUL");
    }
    if start.user.as_deref().is_some_and(holds_nul) {
        return invalid("start.user", "it holds no NUL");
    }
    if let Some(stop) = &start.stop {
        check_command("start.stop.argv", &stop.argv)?;
        within(
            "start.stop.timeout_ms",
            stop.timeout_ms,
            (100, 60_000),
            "100 to 60,000",
        )?;
    }
    if let Some(mib) = start.dev_shm_mib {
        within("start.dev_shm_mib", mib, (1, 1_048_576), "1 to 1,048,576")?;
    }
    check_readiness(&start.readiness)?;
    if let Some(liveness) = &start.liveness {
        check_liveness(liveness, start.restart)?;
    }
    if let Some(hooks) = &start.hooks {
        if let Some(hook) = &hooks.before_checkpoint {
            check_before_checkpoint(hook)?;
        }
        if let Some(hook) = &hooks.after_restore {
            check_after_restore(hook)?;
        }
    }
    if let Some(prime) = &start.prime {
        check_prime(prime)?;
    }
    check_sentry(start)?;
    let value = serde_json::to_value(start).context(EncodeSnafu {
        what: "template start",
    })?;
    let encoded = agentrun_identity::canon(&value).context(IdentitySnafu { what: "start" })?;
    if encoded.len() > TEMPLATE_START_BYTES_MAX {
        // Every create of the version carries it beside what the caller sends.
        return invalid("start", "at most 65,536 bytes as JSON");
    }
    Ok(())
}

fn check_readiness(readiness: &models::TemplateReadiness) -> Result<()> {
    within(
        "start.readiness.period_ms",
        readiness.period_ms,
        (100, 60_000),
        "100 to 60,000",
    )?;
    within(
        "start.readiness.timeout_secs",
        readiness.timeout_secs,
        (1, 1_800),
        "1 to 1,800",
    )?;
    match &readiness.probe {
        models::ReadinessProbe::ExecReadiness(probe) => {
            check_command("start.readiness.probe.argv", &probe.argv)
        }
        models::ReadinessProbe::TcpReadiness(probe) => {
            check_port("start.readiness.probe.port", probe.port)
        }
        models::ReadinessProbe::HttpReadiness(probe) => {
            check_port("start.readiness.probe.port", probe.port)?;
            check_path("start.readiness.probe.path", &probe.path)
        }
    }
}

fn check_liveness(
    liveness: &models::TemplateLiveness,
    restart: Option<models::TemplateRestart>,
) -> Result<()> {
    if matches!(restart, None | Some(models::TemplateRestart::Never)) {
        return invalid(
            "start.liveness",
            "a probe that fails restarts the application: restart is on_failure or always",
        );
    }
    within(
        "start.liveness.period_ms",
        liveness.period_ms,
        (1_000, 600_000),
        "1,000 to 600,000",
    )?;
    within(
        "start.liveness.timeout_ms",
        liveness.timeout_ms,
        (100, 60_000),
        "100 to 60,000",
    )?;
    if liveness.timeout_ms > liveness.period_ms {
        return invalid("start.liveness.timeout_ms", "at most the period");
    }
    within(
        "start.liveness.failure_threshold",
        liveness.failure_threshold,
        (1, 100),
        "1 to 100",
    )?;
    if liveness.initial_delay_ms.is_some_and(|ms| ms > 3_600_000) {
        return invalid("start.liveness.initial_delay_ms", "at most 3,600,000");
    }
    match &liveness.probe {
        models::TemplateLivenessProbe::TcpReadiness(probe) => {
            check_port("start.liveness.probe.port", probe.port)
        }
        models::TemplateLivenessProbe::HttpReadiness(probe) => {
            check_port("start.liveness.probe.port", probe.port)?;
            check_path("start.liveness.probe.path", &probe.path)
        }
    }
}

/// The commands of a startup build.
fn check_prime(commands: &[models::TemplatePrimeCommand]) -> Result<()> {
    if commands.is_empty() || commands.len() > PRIME_COMMANDS_MAX {
        return invalid("start.prime", "1 to 32 commands");
    }
    for command in commands {
        check_command("start.prime.argv", &command.argv)?;
        within(
            "start.prime.timeout_ms",
            command.timeout_ms,
            (100, PRIME_MS_MAX),
            "100 to 600,000",
        )?;
    }
    let together: u64 = (commands.iter())
        .map(|command| u64::from(command.timeout_ms))
        .sum();
    if together > PRIME_MS_MAX {
        return invalid(
            "start.prime",
            "at most 600,000 ms for its commands together",
        );
    }
    Ok(())
}

/// The hook before a capture: the capture waits for it, so it is synchronous.
fn check_before_checkpoint(hook: &models::TemplateHook) -> Result<()> {
    let point = &BEFORE_CHECKPOINT;
    check_action(point, &hook.action)?;
    within(
        point.timeout,
        hook.timeout_ms,
        (100, 600_000),
        "100 to 600,000",
    )?;
    if hook.mode != models::TemplateHookMode::Sync {
        return invalid(point.mode, "a capture waits for no async hook: sync");
    }
    if hook.on_expiry_abort.is_some() && hook.on_failure != models::TemplateHookFailure::Abort {
        return invalid(
            point.on_expiry_abort,
            "a hook whose failure is ignored aborts nothing: on_failure is abort",
        );
    }
    Ok(())
}

/// The hook after a restore.
fn check_after_restore(hook: &models::TemplateHook) -> Result<()> {
    let point = &AFTER_RESTORE;
    check_action(point, &hook.action)?;
    within(
        point.timeout,
        hook.timeout_ms,
        (100, 60_000),
        "100 to 60,000",
    )?;
    if hook.mode == models::TemplateHookMode::Async
        && hook.on_failure != models::TemplateHookFailure::Ignore
    {
        return invalid(
            point.mode,
            "nothing waits for an async hook, so its failure ends nothing: on_failure is ignore",
        );
    }
    if hook.on_expiry_abort.is_some() {
        return invalid(
            point.on_expiry_abort,
            "an expiry captures, it restores nothing",
        );
    }
    Ok(())
}

fn check_action(point: &Point, action: &models::TemplateHookAction) -> Result<()> {
    match action {
        models::TemplateHookAction::ExecReadiness(exec) => check_command(point.argv, &exec.argv),
        models::TemplateHookAction::HttpReadiness(http) => {
            check_port(point.port, http.port)?;
            check_path(point.path, &http.path)
        }
    }
}

fn check_sentry(start: &models::TemplateStart) -> Result<()> {
    let Some(options) = &start.sentry_options else {
        return Ok(());
    };
    if start.sentry != Some(true) {
        return invalid("start.sentry_options", "named only with sentry: true");
    }
    if options.indirect_branch_barrier == Some(true) && options.cpu_mitigations != Some(true) {
        return invalid(
            "start.sentry_options.indirect_branch_barrier",
            "the kernel gives none without cpu_mitigations",
        );
    }
    Ok(())
}

fn holds_nul(text: &str) -> bool {
    text.as_bytes().contains(&0)
}

fn check_command(field: &'static str, argv: &[String]) -> Result<()> {
    if argv.is_empty() || argv.len() > ARGUMENTS_MAX {
        return invalid(field, "1 to 256 arguments");
    }
    for argument in argv {
        if argument.is_empty() || argument.len() > ARGUMENT_BYTES_MAX {
            return invalid(field, "an argument is 1 to 4,096 bytes");
        }
        if holds_nul(argument) {
            return invalid(field, "an argument holds no NUL");
        }
    }
    Ok(())
}

fn check_port(field: &'static str, port: u32) -> Result<()> {
    within(field, port, (1, 65_535), "1 to 65,535")
}

/// The target of a request line: what no agent has to quote.
fn check_path(field: &'static str, path: &str) -> Result<()> {
    if !path.starts_with('/') || path.len() > PATH_BYTES_MAX {
        return invalid(field, "1 to 2,048 bytes that start with /");
    }
    if !path.bytes().all(|byte| (0x21..=0x7e).contains(&byte)) {
        return invalid(field, "printable ASCII without a space");
    }
    Ok(())
}

fn within<T: Into<u64>>(
    field: &'static str,
    value: T,
    (least, most): (u64, u64),
    rule: &'static str,
) -> Result<()> {
    if !(least..=most).contains(&value.into()) {
        return invalid(field, rule);
    }
    Ok(())
}

#[cfg(test)]
#[path = "template_start.test.rs"]
mod tests;
