use agentrun_node_store::{ClaimTable, StoredClaim};

use super::{claimed_directory, ended_phases};

fn claim(body: &str) -> StoredClaim {
    StoredClaim {
        table: ClaimTable::Artifacts,
        key: "x".to_owned(),
        state: "checkpoint".to_owned(),
        body: body.as_bytes().to_vec(),
    }
}

#[test]
fn a_claim_names_its_directory_or_does_not_read() {
    let named = claim(r#"{"directory": "/data/snapshots/a", "size": 1}"#);
    assert_eq!(claimed_directory(&named).unwrap(), "/data/snapshots/a");
    for body in ["", "{", "{}", r#"{"directory": null}"#, "[1]"] {
        assert!(claimed_directory(&claim(body)).is_err(), "{body:?}");
    }
}

#[test]
fn a_job_claims_until_it_ended() {
    assert_eq!(ended_phases(), ["ready", "failed", "cancelled"]);
}
