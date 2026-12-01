use super::*;

#[test]
fn an_installation_creates_or_updates_a_stopped_service() {
    assert_eq!(install_step(None).unwrap(), InstallStep::Create);
    assert_eq!(
        install_step(Some(ServiceState::Stopped)).unwrap(),
        InstallStep::Update
    );
}

#[test]
fn a_running_service_is_not_reinstalled() {
    for state in [
        ServiceState::Running,
        ServiceState::StartPending,
        ServiceState::StopPending,
        ServiceState::Paused,
    ] {
        let error = install_step(Some(state)).unwrap_err();
        assert!(error.to_string().contains(state.name()), "{error}");
    }
}

#[test]
fn the_service_runs_the_agent_from_its_disk() {
    assert_eq!(
        binary_path(),
        r#""C:\Program Files\AgentRun\agent\agentrun-agent-windows.exe" --service"#
    );
}
