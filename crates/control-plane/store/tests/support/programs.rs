//! The store's programs that its tests start: where the run's environment says they are, else
//! where Cargo built them. An account that a test run is handed to may not reach the target
//! directory, so the caller copies them for it and names the copies.

fn at(variable: &str, built: &str) -> String {
    std::env::var(variable).unwrap_or_else(|_| built.to_owned())
}

pub fn store() -> String {
    at(
        "CARGO_BIN_EXE_agentrun-store",
        env!("CARGO_BIN_EXE_agentrun-store"),
    )
}

pub fn maintenance() -> String {
    at(
        "CARGO_BIN_EXE_agentrun-store-maintenance",
        env!("CARGO_BIN_EXE_agentrun-store-maintenance"),
    )
}
