use super::*;

#[test]
fn the_daemon_runs_the_agent_while_its_path_exists() {
    let plist = daemon_plist();
    assert!(plist.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"));
    assert!(plist.contains("<string>run.agent.agentrun-agent-macos</string>"));
    assert!(plist.contains(
        "<key>PathState</key>\n\t\t<dict>\n\t\t\t<key>/Volumes/ARAGENT/agentrun-agent-macos</key>\n\t\t\t<true/>"
    ));
    assert!(plist.contains("<key>ProcessType</key>\n\t<string>Interactive</string>"));
    assert!(plist.contains("<string>/var/log/agentrun-agent-macos.log</string>"));
    let files = AgentBounds::DEFAULT.descriptor_need();
    assert_eq!(
        plist
            .matches(&format!("<integer>{files}</integer>"))
            .count(),
        2
    );
    assert!(PLIST_PATH.ends_with(&format!("{LABEL}.plist")));
}

#[test]
fn paths_are_escaped_as_character_data() {
    let plist = plist("/Volumes/A&B/<agent>", "/var/log/x", 1);
    assert!(plist.contains("<string>/Volumes/A&amp;B/&lt;agent&gt;</string>"));
    assert!(!plist.contains("A&B"));
}
