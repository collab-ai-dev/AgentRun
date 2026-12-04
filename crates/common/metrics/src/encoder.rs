//! The one encoder of the Prometheus text exposition format.

use std::fmt::Write as _;

use crate::family::{HistogramSample, MetricFamily, Sample};
use crate::registry::Registry;

/// Writes a registry in the classic Prometheus text exposition format (version 0.0.4).
///
/// Families come in the order of their names, each with its `# HELP` and `# TYPE` lines, then
/// one line per series in series order; every series is written, at zero too. A histogram writes
/// its cumulative `_bucket` lines with an `le` label last and `+Inf` at the end, then `_sum` and
/// `_count`. Help text escapes `\` and line feeds; label values also escape `"`. A value of a
/// family with a scale above 1 is written as an exact decimal of `raw / scale`.
///
/// No other code of the workspace writes this format.
#[derive(Debug, Default)]
pub struct TextEncoder {
    buf: String,
}

impl TextEncoder {
    /// The `Content-Type` of the text this encoder writes.
    pub const CONTENT_TYPE: &'static str = "text/plain; version=0.0.4; charset=utf-8";

    /// An encoder with an empty buffer.
    pub const fn new() -> Self {
        Self { buf: String::new() }
    }

    /// Encodes every family of `registry` and returns the text. The encoder keeps its buffer, so
    /// the next encode reuses its capacity.
    pub fn encode(&mut self, registry: &Registry) -> &str {
        self.buf.clear();
        let buf = &mut self.buf;
        registry.visit(&mut |family| write_family(buf, family));
        &self.buf
    }

    /// Encodes every family of `registry` into a new string.
    pub fn encode_to_string(registry: &Registry) -> String {
        let mut encoder = Self::new();
        encoder.encode(registry);
        encoder.buf
    }
}

fn write_family(out: &mut String, family: &dyn MetricFamily) {
    let descriptor = family.descriptor();
    let name = descriptor.name();
    let scale = descriptor.scale();
    out.push_str("# HELP ");
    out.push_str(name);
    out.push(' ');
    escape_help(out, descriptor.help());
    out.push_str("\n# TYPE ");
    out.push_str(name);
    out.push(' ');
    out.push_str(family.kind().as_str());
    out.push('\n');

    family.visit(&mut |series, sample| match sample {
        Sample::Counter(raw) => {
            write_series(out, name, "", family, series, None);
            write_unsigned(out, raw, scale);
            out.push('\n');
        }
        Sample::Gauge(raw) => {
            write_series(out, name, "", family, series, None);
            write_signed(out, raw, scale);
            out.push('\n');
        }
        Sample::Histogram(histogram) => {
            write_histogram(out, name, family, series, &histogram, scale)
        }
    });
}

fn write_histogram(
    out: &mut String,
    name: &str,
    family: &dyn MetricFamily,
    series: usize,
    histogram: &HistogramSample<'_>,
    scale: u64,
) {
    let mut cumulative = 0u64;
    for (edge, count) in histogram.edges.iter().zip(histogram.counts) {
        cumulative = cumulative.wrapping_add(*count);
        write_series(out, name, "_bucket", family, series, Some(Le::Edge(*edge)));
        let _ = write!(out, "{cumulative}");
        out.push('\n');
    }
    cumulative = cumulative.wrapping_add(histogram.overflow);
    write_series(out, name, "_bucket", family, series, Some(Le::Inf));
    let _ = write!(out, "{cumulative}");
    out.push('\n');
    write_series(out, name, "_sum", family, series, None);
    write_unsigned(out, histogram.sum, scale);
    out.push('\n');
    write_series(out, name, "_count", family, series, None);
    let _ = write!(out, "{cumulative}");
    out.push('\n');
}

/// The `le` label of a bucket line.
enum Le {
    Edge(f64),
    Inf,
}

/// Writes `name<suffix>{labels} ` (the braces only when there is a label).
fn write_series(
    out: &mut String,
    name: &str,
    suffix: &str,
    family: &dyn MetricFamily,
    series: usize,
    le: Option<Le>,
) {
    out.push_str(name);
    out.push_str(suffix);
    let names = family.label_names();
    if !names.is_empty() || le.is_some() {
        out.push('{');
        for (index, label) in names.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push_str(label);
            out.push_str("=\"");
            escape_label_value(out, family.label_value(series, index));
            out.push('"');
        }
        if let Some(le) = le {
            if !names.is_empty() {
                out.push(',');
            }
            out.push_str("le=\"");
            match le {
                Le::Edge(edge) => write_float(out, edge),
                Le::Inf => out.push_str("+Inf"),
            }
            out.push('"');
        }
        out.push('}');
    }
    out.push(' ');
}

fn escape_help(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
}

fn escape_label_value(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
}

fn write_float(out: &mut String, value: f64) {
    if value.is_nan() {
        out.push_str("NaN");
    } else if value == f64::INFINITY {
        out.push_str("+Inf");
    } else if value == f64::NEG_INFINITY {
        out.push_str("-Inf");
    } else {
        let _ = write!(out, "{value}");
    }
}

fn write_signed(out: &mut String, raw: i64, scale: u64) {
    if raw < 0 {
        out.push('-');
    }
    write_unsigned(out, raw.unsigned_abs(), scale);
}

/// Writes `raw / scale`: an integer when the scale is 1, an exact decimal when it is a power of
/// ten, and the nearest float otherwise.
fn write_unsigned(out: &mut String, raw: u64, scale: u64) {
    if scale <= 1 {
        let _ = write!(out, "{raw}");
        return;
    }
    let Some(digits) = decimal_digits(scale) else {
        write_float(out, raw as f64 / scale as f64);
        return;
    };
    let (whole, part) = (raw / scale, raw % scale);
    let _ = write!(out, "{whole}");
    if part != 0 {
        let mut text = format!("{part:0digits$}");
        while text.ends_with('0') {
            text.pop();
        }
        out.push('.');
        out.push_str(&text);
    }
}

/// The exponent of a power of ten, or `None` for any other number.
fn decimal_digits(mut scale: u64) -> Option<usize> {
    let mut digits = 0;
    while scale > 1 {
        if !scale.is_multiple_of(10) {
            return None;
        }
        scale /= 10;
        digits += 1;
    }
    Some(digits)
}

#[cfg(test)]
#[path = "encoder.test.rs"]
mod tests;
