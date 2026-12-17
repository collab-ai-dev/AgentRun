# cargo and rustc with no network (--offline, a fresh CARGO_HOME): a new crate built, its unit test
# run, and the program run with its output checked (set -e).
set -euo pipefail
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; cd "$d"; export CARGO_HOME="$d/cargo-home" CARGO_NET_OFFLINE=true
cargo new -q --vcs none hello; cd hello
printf 'fn add(a: u64, b: u64) -> u64 {\n    a + b\n}\n\nfn main() {\n    println!("sum {}", (1..=100).fold(0, add));\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn adds() {\n        assert_eq!(super::add(2, 3), 5);\n    }\n}\n' > src/main.rs
cargo build -q --offline; cargo test -q --offline; test "$(cargo run -q --offline)" = "sum 5050"
