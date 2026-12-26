//! The log style a process starts with, and the one subscriber that writes its log.

use std::ffi::OsString;
use std::fmt::{self, Write as _};
use std::io::{self, IsTerminal};
use std::sync::{Arc, OnceLock};

use snafu::{OptionExt, ResultExt, ensure};
use tracing::{Event, Subscriber};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::format::{self, FormatEvent, FormatFields, Writer};
use tracing_subscriber::fmt::time::{FormatTime, SystemTime};
use tracing_subscriber::fmt::{FmtContext, MakeWriter};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{Layer, Registry};

use crate::error::{
    AlreadyInitializedSnafu, EmptyFilterSnafu, Error, InvalidFilterSnafu, InvalidFormatSnafu,
    InvalidSwitchSnafu, NotUnicodeSnafu,
};
use crate::lossy::{LossyLine, LossyWriter};

const RUST_LOG: &str = "RUST_LOG";
const AGENTRUN_LOG: &str = "AGENTRUN_LOG";
const FORMAT: &str = "AGENTRUN_LOG_FORMAT";
const ANSI: &str = "AGENTRUN_LOG_ANSI";
const LOCATION: &str = "AGENTRUN_LOG_LOCATION";
const TARGET: &str = "AGENTRUN_LOG_TARGET";
const THREADS: &str = "AGENTRUN_LOG_THREADS";

/// How each line is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogFormat {
    /// Compact text, one line per event: the default.
    Compact,
    /// One JSON object per line.
    Json,
    /// Text over several lines, for a person at a terminal.
    Pretty,
}

impl LogFormat {
    /// The format's name, as `AGENTRUN_LOG_FORMAT` spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            LogFormat::Compact => "compact",
            LogFormat::Json => "json",
            LogFormat::Pretty => "pretty",
        }
    }
}

impl fmt::Display for LogFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The style of a process's log, read once from its environment at start.
///
/// | Variable | Meaning | Default |
/// |---|---|---|
/// | `RUST_LOG`, else `AGENTRUN_LOG` | The filter; empty or invalid fails the start | `agentrun=info,warn` |
/// | `AGENTRUN_LOG_FORMAT` | `compact`, `json` or `pretty` | `compact` |
/// | `AGENTRUN_LOG_ANSI` | Colours; never for JSON | on where standard error is a terminal |
/// | `AGENTRUN_LOG_LOCATION` | The file and line of each event | off |
/// | `AGENTRUN_LOG_TARGET` | The target of each event | on |
/// | `AGENTRUN_LOG_THREADS` | The thread name of each event | off |
///
/// A switch takes `1`, `true`, `yes` or `on`, or `0`, `false`, `no` or `off`; anything else fails
/// the start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogStyle {
    /// The filter directives.
    pub filter: String,
    /// The variable the filter came from; `None` for the default.
    pub filter_variable: Option<&'static str>,
    /// How each line is written.
    pub format: LogFormat,
    /// Whether lines carry ANSI colours.
    pub ansi: bool,
    /// Whether lines carry the file and line of their event.
    pub location: bool,
    /// Whether lines carry the target of their event.
    pub target: bool,
    /// Whether lines carry the name of the thread that logged.
    pub threads: bool,
}

impl LogStyle {
    /// The filter when neither variable names one.
    pub const DEFAULT_FILTER: &'static str = "agentrun=info,warn";

    /// The style the process's environment names.
    pub fn from_env() -> Result<Self, Error> {
        Self::from_lookup(
            |name| std::env::var_os(name),
            std::io::stderr().is_terminal(),
        )
    }

    /// The style that `lookup` names, as the environment would; `stderr_is_terminal` decides the
    /// colours where no variable does.
    pub fn from_lookup(
        lookup: impl Fn(&str) -> Option<OsString>,
        stderr_is_terminal: bool,
    ) -> Result<Self, Error> {
        let text = |variable: &'static str| -> Result<Option<String>, Error> {
            lookup(variable)
                .map(|value| {
                    value
                        .into_string()
                        .ok()
                        .context(NotUnicodeSnafu { variable })
                })
                .transpose()
        };
        let switch = |variable: &'static str, default: bool| -> Result<bool, Error> {
            match text(variable)? {
                None => Ok(default),
                Some(value) => parse_switch(variable, value),
            }
        };

        let (filter, filter_variable) = match text(RUST_LOG)? {
            Some(value) => (value, Some(RUST_LOG)),
            None => match text(AGENTRUN_LOG)? {
                Some(value) => (value, Some(AGENTRUN_LOG)),
                None => (Self::DEFAULT_FILTER.to_owned(), None),
            },
        };
        if let Some(variable) = filter_variable {
            ensure!(!filter.trim().is_empty(), EmptyFilterSnafu { variable });
            parse_filter(variable, &filter)?;
        }

        let format = match text(FORMAT)? {
            None => LogFormat::Compact,
            Some(value) => match value.as_str() {
                "compact" => LogFormat::Compact,
                "json" => LogFormat::Json,
                "pretty" => LogFormat::Pretty,
                _ => {
                    return InvalidFormatSnafu {
                        variable: FORMAT,
                        value,
                    }
                    .fail();
                }
            },
        };
        let ansi = switch(ANSI, stderr_is_terminal)? && format != LogFormat::Json;
        Ok(Self {
            filter,
            filter_variable,
            format,
            ansi,
            location: switch(LOCATION, false)?,
            target: switch(TARGET, true)?,
            threads: switch(THREADS, false)?,
        })
    }

    /// The filter of this style.
    pub fn env_filter(&self) -> Result<EnvFilter, Error> {
        parse_filter(self.filter_variable.unwrap_or(AGENTRUN_LOG), &self.filter)
    }

    /// The formatting layer of this style, writing to `writer`, every line naming `process`.
    pub fn layer<S, W>(&self, process: &str, writer: W) -> Box<dyn Layer<S> + Send + Sync>
    where
        S: Subscriber + for<'a> LookupSpan<'a>,
        W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
    {
        let base = tracing_subscriber::fmt::layer()
            .with_writer(writer)
            .with_target(self.target)
            .with_file(self.location)
            .with_line_number(self.location)
            .with_thread_names(self.threads);
        match self.format {
            LogFormat::Compact => base
                .compact()
                .with_ansi(self.ansi)
                .with_timer(ProcessTime::new(process))
                .boxed(),
            LogFormat::Pretty => base
                .pretty()
                .with_ansi(self.ansi)
                .with_timer(ProcessTime::new(process))
                .boxed(),
            LogFormat::Json => {
                let inner = format::format()
                    .json()
                    .flatten_event(true)
                    .with_current_span(false)
                    .with_span_list(true)
                    .with_target(self.target)
                    .with_file(self.location)
                    .with_line_number(self.location)
                    .with_thread_names(self.threads);
                base.json()
                    .with_ansi(false)
                    .event_format(ProcessJson::new(process, inner))
                    .boxed()
            }
        }
    }

    /// The one subscriber of this style: its filter and its formatting layer over a registry.
    pub fn subscriber<W>(
        &self,
        process: &str,
        writer: W,
    ) -> Result<Box<dyn Subscriber + Send + Sync>, Error>
    where
        W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
    {
        let filter = self.env_filter()?;
        Ok(Box::new(
            Registry::default()
                .with(filter)
                .with(self.layer(process, writer)),
        ))
    }
}

fn parse_filter(variable: &'static str, value: &str) -> Result<EnvFilter, Error> {
    EnvFilter::builder()
        .parse(value)
        .context(InvalidFilterSnafu {
            variable,
            value: value.to_owned(),
        })
}

fn parse_switch(variable: &'static str, value: String) -> Result<bool, Error> {
    match value.as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => InvalidSwitchSnafu { variable, value }.fail(),
    }
}

/// Where the process's log goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogWriter {
    /// Straight to standard error: the thread that logs writes its line.
    Stderr,
    /// Through the lossy writer's queue to standard error: the thread that logs never waits, and
    /// an event that finds the queue full is dropped and counted. The queue has a thread, and a
    /// process that restricts itself does so with one thread: until the process calls
    /// [`start_log_writer`] its lines go straight to standard error.
    Lossy,
}

/// The process's lossy writer, where [`init`] chose one: empty until [`start_log_writer`].
static LOSSY: OnceLock<OnceLock<LossyWriter>> = OnceLock::new();

/// Starts the lossy writer's thread, where [`init`] chose [`LogWriter::Lossy`]: from then on no
/// thread that logs waits. A second call does nothing.
pub fn start_log_writer() -> Result<(), Error> {
    if let Some(lossy) = LOSSY.get()
        && lossy.get().is_none()
    {
        // Of two calls at once, the later writer stops as it drops.
        let _ = lossy.set(LossyWriter::stderr()?);
    }
    Ok(())
}

/// What [`init`] leaves the process: dropping it writes out the lossy writer's queue and stops
/// its thread.
#[must_use = "dropping the guard stops the lossy log writer"]
pub struct LogGuard {
    lossy: bool,
}

impl LogGuard {
    /// Writes out the queued events and stops the lossy writer, if there is one.
    pub fn flush(&self) {
        if self.lossy
            && let Some(lossy) = LOSSY.get().and_then(OnceLock::get)
        {
            lossy.stop();
        }
    }
}

impl Drop for LogGuard {
    fn drop(&mut self) {
        self.flush();
    }
}

impl fmt::Debug for LogGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LogGuard")
            .field("lossy", &self.lossy)
            .finish()
    }
}

/// The writer of a process that logs through the lossy writer once that has started.
struct Lossy(&'static OnceLock<LossyWriter>);

/// One event's writer, before the lossy writer has started and after.
enum LossyOrStraight<'a> {
    Straight(io::Stderr),
    Lossy(LossyLine<'a>),
}

impl io::Write for LossyOrStraight<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            LossyOrStraight::Straight(stderr) => stderr.write(buf),
            LossyOrStraight::Lossy(line) => line.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            LossyOrStraight::Straight(stderr) => stderr.flush(),
            LossyOrStraight::Lossy(line) => line.flush(),
        }
    }
}

impl<'a> MakeWriter<'a> for Lossy {
    type Writer = LossyOrStraight<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        match self.0.get() {
            Some(lossy) => LossyOrStraight::Lossy(lossy.make_writer()),
            None => LossyOrStraight::Straight(io::stderr()),
        }
    }
}

/// Installs the process's one subscriber with `style`, writing through `writer`, and logs the
/// first line, `logging initialized`, with the service, its version, the pid, the filter, the
/// format and the switches. Fails when a subscriber is already installed.
pub fn init(
    service: &'static str,
    version: &'static str,
    style: &LogStyle,
    writer: LogWriter,
) -> Result<LogGuard, Error> {
    let lossy = writer == LogWriter::Lossy;
    let subscriber = match writer {
        LogWriter::Stderr => style.subscriber(service, io::stderr)?,
        LogWriter::Lossy => style.subscriber(service, Lossy(LOSSY.get_or_init(OnceLock::new)))?,
    };
    tracing::subscriber::set_global_default(subscriber).context(AlreadyInitializedSnafu)?;
    tracing::info!(
        service,
        version,
        pid = std::process::id(),
        filter = %style.filter,
        format = style.format.as_str(),
        ansi = style.ansi,
        location = style.location,
        log_target = style.target,
        threads = style.threads,
        lossy,
        "logging initialized"
    );
    Ok(LogGuard { lossy })
}

/// The time of a text line, followed by the process's name.
#[derive(Clone, Debug)]
struct ProcessTime {
    process: Arc<str>,
}

impl ProcessTime {
    fn new(process: &str) -> Self {
        Self {
            process: Arc::from(process),
        }
    }
}

impl FormatTime for ProcessTime {
    fn format_time(&self, w: &mut Writer<'_>) -> fmt::Result {
        SystemTime.format_time(w)?;
        w.write_char(' ')?;
        w.write_str(&self.process)
    }
}

/// A JSON line with the process's name as its first field.
#[derive(Debug)]
struct ProcessJson<F> {
    /// The `"process":"<name>"` member, escaped once.
    member: String,
    inner: F,
}

impl<F> ProcessJson<F> {
    fn new(process: &str, inner: F) -> Self {
        let mut member = String::from("\"process\":");
        push_json_string(&mut member, process);
        Self { member, inner }
    }
}

impl<S, N, F> FormatEvent<S, N> for ProcessJson<F>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
    F: FormatEvent<S, N>,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let mut line = String::new();
        self.inner
            .format_event(ctx, Writer::new(&mut line), event)?;
        match line.strip_prefix('{') {
            Some(rest) => {
                writer.write_char('{')?;
                writer.write_str(&self.member)?;
                if !rest.starts_with('}') {
                    writer.write_char(',')?;
                }
                writer.write_str(rest)
            }
            None => writer.write_str(&line),
        }
    }
}

/// Appends `text` as a JSON string.
fn push_json_string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
#[path = "log.test.rs"]
mod tests;
