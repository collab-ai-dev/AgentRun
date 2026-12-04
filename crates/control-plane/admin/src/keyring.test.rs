#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

const A: &str = "token-of-node-a-0001";
const B: &str = "token-of-node-b-0002==";

#[test]
fn each_node_has_its_own_token() {
    let tokens = NodeTokens::parse(&format!("node-a={A}\n  node-b={B}\t")).unwrap();
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens.of("node-a").as_deref(), Some(A));
    assert_eq!(
        tokens.of("node-b").as_deref(),
        Some(B),
        "a token may hold '='"
    );
    assert_eq!(tokens.of("node-c"), None);
    assert!(tokens.holds(A));
    assert!(!tokens.holds("token-of-node-c-0003"));
}

#[test]
fn a_bad_table_is_refused_whole_and_never_quotes_a_token() {
    let secret = "a-secret-that-never-prints";
    for text in [
        String::new(),
        "  \n ".to_owned(),
        secret.to_owned(),
        format!("Node-A={secret}"),
        format!("node-a={secret} node-a={A}"),
        format!("node-a={secret} node-b={secret}"),
        "node-a=short".to_owned(),
        format!("node-a={}", "x".repeat(TOKEN_MAX_BYTES + 1)),
        format!("node-a={secret}\u{7f}"),
    ] {
        let error = NodeTokens::parse(&text).unwrap_err();
        assert!(!format!("{error}").contains(secret), "{error}");
        assert!(!format!("{error:?}").contains(secret), "{error:?}");
    }
}

#[test]
fn the_tokens_never_print() {
    let tokens = NodeTokens::parse(&format!("node-a={A}")).unwrap();
    let text = format!("{tokens:?}");
    assert!(!text.contains(A), "{text}");
    assert!(text.contains("nodes: 1"), "{text}");
}
