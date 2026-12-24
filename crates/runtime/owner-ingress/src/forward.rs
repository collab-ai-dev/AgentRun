//! Forwarded metadata on the internal route: the public ingress seals the client address, the
//! scheme, the request line, the `Host` and the ticket under the key both share; owner ingress
//! opens it, refuses a set out of time or not sealed, and regenerates the guest's headers.

use agentrun_ticket::{
    FORWARDED_AT_HEADER, FORWARDED_FOR_HEADER, FORWARDED_PROTO_HEADER, FORWARDED_SIGNATURE_HEADER,
    ForwardedMetadata, ForwardedScheme, ForwardingKeys,
};
use http::{HeaderMap, Uri};

use crate::refusal::Refusal;
use crate::request::Parsed;
use crate::service::{OpenedForwarded, host_of, verify_forwarded};

/// The text of a header present exactly once.
fn once<'a>(headers: &'a HeaderMap, name: &'static str) -> Result<&'a str, Refusal> {
    let mut values = headers.get_all(name).iter();
    let value = values
        .next()
        .ok_or_else(|| Refusal::invalid(format!("the forwarded metadata lacks {name}")))?;
    if values.next().is_some() {
        return Err(Refusal::invalid(format!(
            "the forwarded metadata names {name} twice"
        )));
    }
    value
        .to_str()
        .map_err(|_| Refusal::invalid(format!("the forwarded {name} is not text")))
}

/// Opens the request's forwarded metadata: each of the four headers exactly once, the time
/// within `max_age_secs` of `now`, the seal over the ten fields.
#[allow(clippy::too_many_arguments)]
pub(crate) fn open(
    headers: &HeaderMap,
    uri: &Uri,
    parsed: &Parsed,
    port: u16,
    path_and_query: &str,
    ticket: &str,
    keys: &ForwardingKeys,
    now: i64,
    max_age_secs: u32,
) -> Result<OpenedForwarded, Refusal> {
    let client = once(headers, FORWARDED_FOR_HEADER)?;
    let scheme = ForwardedScheme::parse(once(headers, FORWARDED_PROTO_HEADER)?)
        .map_err(|error| Refusal::invalid(error.to_string()))?;
    let at = ForwardedMetadata::parse_at(once(headers, FORWARDED_AT_HEADER)?)
        .map_err(|error| Refusal::invalid(error.to_string()))?;
    let signature = once(headers, FORWARDED_SIGNATURE_HEADER)?;
    let host = host_of(headers, uri);
    let metadata = ForwardedMetadata {
        at,
        client,
        scheme,
        sandbox_id: &parsed.sandbox_text,
        port,
        method: parsed.method.as_str(),
        path: path_and_query,
        host: &host,
        ticket,
    };
    verify_forwarded(&metadata, keys, signature, now, max_age_secs)?;
    Ok(OpenedForwarded {
        client: client.to_owned(),
        scheme,
        host,
    })
}

#[cfg(test)]
#[path = "forward.test.rs"]
mod tests;
