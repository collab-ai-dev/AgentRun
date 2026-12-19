# cargo and rustc with no network (--offline, the user's own CARGO_HOME): a new crate made with the
# default version control (git init), a unit test appended beside its hello-world main, then built,
# tested and run; the first failing step ends the workload with its status (set -e).
set -e
cd "$(mktemp -d)"
cargo new -q hello
cd hello
cat >> src/main.rs <<'RS'

#[test]
fn t() {
    assert_eq!(1 + 1, 2);
}
RS
cargo build -q --offline
cargo test -q --offline
cargo run -q --offline
