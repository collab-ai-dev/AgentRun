//! Maps of IDs between a user namespace and the guest: their form, their text, and the ping range
//! that lets the sentry's group make echo sockets.

use serde::Deserialize;

use crate::error::{Error, refused};

/// The ID the sentry runs as inside a user namespace; each map must hold it.
pub const SENTRY_ID: u32 = 65_533;
/// The most lines the guest kernel takes in one map.
pub const MAX_LINES: usize = 340;

/// One line of a map: `size` IDs from `container` inside are `host` and up outside.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub struct IdMap {
    #[serde(rename = "containerID")]
    pub container: u32,
    #[serde(rename = "hostID")]
    pub host: u32,
    pub size: u32,
}

impl IdMap {
    /// A line.
    pub const fn new(container: u32, host: u32, size: u32) -> IdMap {
        IdMap {
            container,
            host,
            size,
        }
    }
}

/// Refuses a map that the guest kernel would refuse for its form: no line or more than 340, a line
/// of size 0, or a line whose first ID plus its size passes 4,294,967,295 on either side.
pub fn check_form(map: &[IdMap], what: &str) -> Result<(), Error> {
    if map.is_empty() || map.len() > MAX_LINES {
        return Err(refused(format!(
            "{what} has {} lines: a map holds 1 to {MAX_LINES}",
            map.len()
        )));
    }
    for line in map {
        if line.size == 0 {
            return Err(refused(format!(
                "{what}: the line {} {} 0 maps no ID",
                line.container, line.host
            )));
        }
        let size = u64::from(line.size);
        if u64::from(line.container) + size > u64::from(u32::MAX)
            || u64::from(line.host) + size > u64::from(u32::MAX)
        {
            return Err(refused(format!(
                "{what}: the line {} {} {} passes the last ID",
                line.container, line.host, line.size
            )));
        }
    }
    Ok(())
}

/// The outside ID of an inside ID, if the map holds it.
pub fn outside(map: &[IdMap], inside: u32) -> Option<u32> {
    map.iter().find_map(|line| {
        let offset = inside.checked_sub(line.container)?;
        (offset < line.size).then(|| line.host + offset)
    })
}

/// Refuses a map that leaves out the sentry's ID.
pub fn check_sentry_id(uid: &[IdMap], gid: &[IdMap]) -> Result<(), Error> {
    if outside(uid, SENTRY_ID).is_none() || outside(gid, SENTRY_ID).is_none() {
        return Err(refused(format!(
            "the container's user namespace does not map {SENTRY_ID}, the id that the sentry runs as in it"
        )));
    }
    Ok(())
}

/// The text the guest kernel takes: one `containerID hostID size` line each, with a newline.
pub fn format(map: &[IdMap]) -> String {
    let mut text = String::with_capacity(map.len() * 24);
    for line in map {
        text.push_str(&format!("{} {} {}\n", line.container, line.host, line.size));
    }
    text
}

/// Parses a map as the guest kernel writes it (padded columns): `None` when a line does not hold
/// exactly three numbers.
pub fn parse(text: &str) -> Option<Vec<IdMap>> {
    let mut map = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.is_empty() {
            continue;
        }
        let [c, h, s] = fields.as_slice() else {
            return None;
        };
        map.push(IdMap::new(
            c.parse().ok()?,
            h.parse().ok()?,
            s.parse().ok()?,
        ));
    }
    Some(map)
}

/// A map sorted, for comparing two maps.
pub fn sorted(map: &[IdMap]) -> Vec<IdMap> {
    let mut out = map.to_vec();
    out.sort_unstable();
    out
}

/// The ping range that holds `group` and keeps every other group: a range that holds it stays,
/// an empty one (low above high) becomes that ID alone, another grows to hold it.
pub fn ping_range(low: u32, high: u32, group: u32) -> (u32, u32) {
    if low > high {
        return (group, group);
    }
    (low.min(group), high.max(group))
}

/// Parses `ping_group_range`: two numbers.
pub fn parse_ping_range(text: &str) -> Option<(u32, u32)> {
    let mut fields = text.split_whitespace();
    let low = fields.next()?.parse().ok()?;
    let high = fields.next()?.parse().ok()?;
    fields.next().is_none().then_some((low, high))
}

#[cfg(test)]
#[path = "idmap.test.rs"]
mod tests;
