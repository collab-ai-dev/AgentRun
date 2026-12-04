//! Who a process is: root, or a user the image's `/etc/passwd` lists, with its primary group,
//! the groups `/etc/group` gives it and its home. A user the image does not list is refused.

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::RunAs;

/// A process's identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    /// The user's name.
    pub name: String,
    /// The uid.
    pub uid: u32,
    /// The primary group.
    pub gid: u32,
    /// The supplementary groups, the primary first.
    pub groups: Vec<u32>,
    /// The home directory.
    pub home: String,
}

impl Identity {
    /// Root, as the image lists it or as the kernel knows it.
    pub fn root(passwd: &str) -> Identity {
        entries(passwd).find(|entry| entry.uid == 0).map_or_else(
            || Identity {
                name: "root".to_string(),
                uid: 0,
                gid: 0,
                groups: vec![0],
                home: "/root".to_string(),
            },
            |entry| Identity {
                name: entry.name.to_string(),
                uid: 0,
                gid: entry.gid,
                groups: vec![entry.gid],
                home: entry.home.to_string(),
            },
        )
    }

    /// Whether this is root.
    pub fn is_root(&self) -> bool {
        self.uid == 0
    }
}

struct Entry<'a> {
    name: &'a str,
    uid: u32,
    gid: u32,
    home: &'a str,
}

fn entries(passwd: &str) -> impl Iterator<Item = Entry<'_>> {
    passwd.lines().filter_map(|line| {
        if line.starts_with('#') {
            return None;
        }
        let fields: Vec<&str> = line.split(':').collect();
        if fields.len() < 7 {
            return None;
        }
        Some(Entry {
            name: fields[0],
            uid: fields[2].parse().ok()?,
            gid: fields[3].parse().ok()?,
            home: fields[5],
        })
    })
}

/// The groups `/etc/group` gives `name`, after its primary group.
fn groups_of(group: &str, name: &str, primary: u32) -> Vec<u32> {
    let mut groups = vec![primary];
    for line in group.lines() {
        let fields: Vec<&str> = line.split(':').collect();
        if fields.len() < 4 {
            continue;
        }
        let Ok(gid) = fields[2].parse::<u32>() else {
            continue;
        };
        if fields[3].split(',').any(|member| member == name) && !groups.contains(&gid) {
            groups.push(gid);
        }
    }
    groups
}

/// Resolves `run_as` against the image's `passwd` and `group` texts.
pub fn resolve(run_as: Option<&RunAs>, passwd: &str, group: &str) -> Result<Identity, AgentError> {
    let name = match run_as {
        None | Some(RunAs::Root(_)) => return Ok(Identity::root(passwd)),
        Some(RunAs::User(user)) => &user.name,
    };
    let by_uid = name
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| name.parse::<u32>().ok())
        .flatten();
    let entry = entries(passwd)
        .find(|entry| entry.name == name)
        .or_else(|| by_uid.and_then(|uid| entries(passwd).find(|entry| entry.uid == uid)))
        .ok_or_else(|| agentrun_agent_core::invalid(format!("the image lists no user `{name}`")))?;
    Ok(Identity {
        name: entry.name.to_string(),
        uid: entry.uid,
        gid: entry.gid,
        groups: groups_of(group, entry.name, entry.gid),
        home: entry.home.to_string(),
    })
}

/// A process's environment: the agent's own, the request's over it, and the user's home as
/// `HOME` where none names one.
pub fn environment(
    agent: impl Iterator<Item = (String, String)>,
    request: &[(String, String)],
    identity: &Identity,
) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = agent.collect();
    for (name, value) in request {
        match env.iter_mut().find(|(held, _)| held == name) {
            Some(entry) => entry.1 = value.clone(),
            None => env.push((name.clone(), value.clone())),
        }
    }
    if !request.iter().any(|(name, _)| name == "HOME") {
        match env.iter_mut().find(|(held, _)| held == "HOME") {
            Some(entry) => entry.1 = identity.home.clone(),
            None => env.push(("HOME".to_string(), identity.home.clone())),
        }
    }
    env
}

#[cfg(test)]
#[path = "users.test.rs"]
mod tests;
