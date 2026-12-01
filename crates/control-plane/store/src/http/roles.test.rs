use super::*;

fn token(c: char) -> String {
    std::iter::repeat_n(c, 24).collect()
}

#[test]
fn each_token_names_its_own_role() {
    let tokens = Tokens::new(token('a'), token('b'), token('c'), token('d')).unwrap();
    assert_eq!(tokens.role_of(&token('a')), Some(AccessRole::ApiServer));
    assert_eq!(tokens.role_of(&token('b')), Some(AccessRole::AdminWorker));
    assert_eq!(tokens.role_of(&token('c')), Some(AccessRole::Collector));
    assert_eq!(tokens.role_of(&token('d')), Some(AccessRole::Scraper));
    assert_eq!(tokens.role_of(&token('e')), None);
    assert_eq!(tokens.role_of(""), None);
    assert_eq!(format!("{tokens:?}"), "Tokens(..)");
}

#[test]
fn no_two_roles_share_a_token_and_a_token_is_long_enough() {
    assert!(Tokens::new(token('a'), token('a'), token('c'), token('d')).is_err());
    assert!(Tokens::new(token('a'), token('b'), token('c'), token('a')).is_err());
    assert!(Tokens::new("short".to_owned(), token('b'), token('c'), token('d')).is_err());
}

#[test]
fn comparison_needs_equal_lengths_and_bytes() {
    assert!(same(b"abc", b"abc"));
    assert!(!same(b"abc", b"abd"));
    assert!(!same(b"abc", b"abcd"));
}
