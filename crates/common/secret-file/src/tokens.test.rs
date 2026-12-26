use std::os::unix::fs::PermissionsExt;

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

fn file(bytes: &[u8]) -> tempfile::NamedTempFile {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), bytes).unwrap();
    std::fs::set_permissions(file.path(), std::fs::Permissions::from_mode(0o400)).unwrap();
    file
}

#[test]
fn a_file_holds_one_token_and_a_refusal_names_the_file_alone() {
    let token = Token::read(file(format!("{A}\n").as_bytes()).path()).unwrap();
    assert!(token.is(A));
    assert_eq!(format!("{token:?}"), "Token(..)");
    for bytes in [
        &b""[..],
        b"short",
        b"two tokens-in-one-file-0001",
        b"\xff\xfe-not-text-at-all",
    ] {
        let file = file(bytes);
        let error = Token::read(file.path()).unwrap_err().to_string();
        assert!(error.contains(file.path().to_str().unwrap()), "{error}");
        assert!(!error.contains("tokens-in-one-file"), "{error}");
    }
}

/// A cell of a few thousand nodes has more tokens than another secret file may hold.
#[test]
fn a_file_holds_the_tokens_of_thousands_of_nodes() {
    let line = |n: usize| format!("node-{n:05}={n:064}\n");
    let text: String = (0..5_000).map(line).collect();
    assert!(text.len() as u64 > crate::MAX_SECRET_BYTES);
    let tokens = NodeTokens::read(file(text.as_bytes()).path()).unwrap();
    assert_eq!(tokens.len(), 5_000);
    let more = "x".repeat(usize::try_from(crate::MAX_SECRET_LIST_BYTES).unwrap() + 1);
    assert!(NodeTokens::read(file(more.as_bytes()).path()).is_err());
}

#[test]
fn a_replaced_token_is_replaced_in_every_clone() {
    let (token, nodes) = (
        Token::parse(A).unwrap(),
        NodeTokens::parse(&format!("n={A}")).unwrap(),
    );
    let (same, seen) = (token.clone(), nodes.clone());
    let in_use = same.get();
    token.replace(&Token::parse(B).unwrap());
    nodes.replace(&NodeTokens::parse(&format!("n={B} m={A}")).unwrap());
    assert!(same.is(B));
    assert_eq!(&*in_use, A, "a call under way keeps its own");
    assert_eq!(seen.of("n").as_deref(), Some(B));
    assert_eq!(seen.len(), 2);
}
