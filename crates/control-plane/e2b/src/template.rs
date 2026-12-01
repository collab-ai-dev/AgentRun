//! The E2B `templateID` of a create, as a native template reference.

use agentrun_domain::TemplatePin;
use agentrun_identity::{TemplateName, TemplateVersion, TenantId, parse_u64_text};
use snafu::ResultExt;

use crate::error::{InvalidIdentitySnafu, Result, invalid};

const FIELD: &str = "templateID";

/// Parses a `templateID`: `name` or `owner/name`, either with `:N` (N at least 1) naming a version, which
/// the native spelling writes `owner/name@N`. A bare name is the caller's own template. Anything else is
/// refused, `base:latest` included.
pub fn template_pin(text: &str, caller: TenantId) -> Result<TemplatePin> {
    let (name, version) = match text.rsplit_once(':') {
        Some((name, digits)) => {
            let n = parse_u64_text("template version", digits)
                .context(InvalidIdentitySnafu { field: FIELD })?;
            let Ok(n) = u32::try_from(n) else {
                return invalid(format!("{FIELD}: the version {n} is out of range"));
            };
            if n == 0 {
                return invalid(format!("{FIELD}: a version is 1 or more"));
            }
            (name, Some(n))
        }
        None => (text, None),
    };
    let name = if name.contains('/') {
        TemplateName::parse(name)
    } else {
        TemplateName::new(caller, name)
    }
    .context(InvalidIdentitySnafu { field: FIELD })?;
    match version {
        None => Ok(TemplatePin::Latest(name)),
        Some(n) => TemplateVersion::new(name, n)
            .map(TemplatePin::Version)
            .context(InvalidIdentitySnafu { field: FIELD }),
    }
}

#[cfg(test)]
#[path = "template.test.rs"]
mod tests;
