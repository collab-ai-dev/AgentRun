//! The launchd daemon: launchd runs the agent from the agent disk's volume whenever its path
//! exists (`KeepAlive` on a `PathState`), as an interactive process, with its standard error in
//! a log file and a descriptor limit the agent's bounds need. Image preparation installs the
//! property list this module writes (`--launchd-plist`).

use agentrun_agent_state::AgentBounds;

/// The daemon's label, the agent's signing identifier.
pub const LABEL: &str = "run.agent.agentrun-agent-macos";

/// Where the agent disk's volume holds the agent.
pub const AGENT_PATH: &str = "/Volumes/ARAGENT/agentrun-agent-macos";

/// Where the property list is installed.
pub const PLIST_PATH: &str = "/Library/LaunchDaemons/run.agent.agentrun-agent-macos.plist";

/// The daemon's log: the agent's standard error.
pub const LOG_PATH: &str = "/var/log/agentrun-agent-macos.log";

/// Text as a property list's character data.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The daemon's property list: the agent at `agent_path`, its log at `log_path`, and `files`
/// descriptors.
pub fn plist(agent_path: &str, log_path: &str, files: u64) -> String {
    let agent = escape(agent_path);
    let log = escape(log_path);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{agent}</string>
	</array>
	<key>KeepAlive</key>
	<dict>
		<key>PathState</key>
		<dict>
			<key>{agent}</key>
			<true/>
		</dict>
	</dict>
	<key>ProcessType</key>
	<string>Interactive</string>
	<key>StandardErrorPath</key>
	<string>{log}</string>
	<key>SoftResourceLimits</key>
	<dict>
		<key>NumberOfFiles</key>
		<integer>{files}</integer>
	</dict>
	<key>HardResourceLimits</key>
	<dict>
		<key>NumberOfFiles</key>
		<integer>{files}</integer>
	</dict>
</dict>
</plist>
"#
    )
}

/// The installed daemon's property list.
pub fn daemon_plist() -> String {
    plist(AGENT_PATH, LOG_PATH, AgentBounds::DEFAULT.descriptor_need())
}

#[cfg(test)]
#[path = "launchd.test.rs"]
mod tests;
