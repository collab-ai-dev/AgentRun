use super::*;

fn token(c: char) -> String {
    std::iter::repeat_n(c, 24).collect()
}

fn role(tokens: &Tokens, token: &str) -> Option<AccessRole> {
    tokens.role_of(token).map(|known| known.role)
}

#[test]
fn each_token_names_its_own_role() {
    let tokens = Tokens::new(token('a'), token('b'), token('c'), token('d')).unwrap();
    assert_eq!(role(&tokens, &token('a')), Some(AccessRole::ApiServer));
    assert_eq!(role(&tokens, &token('b')), Some(AccessRole::AdminWorker));
    assert_eq!(role(&tokens, &token('c')), Some(AccessRole::Collector));
    assert_eq!(role(&tokens, &token('d')), Some(AccessRole::Scraper));
    assert_eq!(role(&tokens, &token('e')), None);
    assert_eq!(role(&tokens, ""), None);
    assert_eq!(format!("{tokens:?}"), "Tokens(..)");
}

#[test]
fn no_two_roles_share_a_token_and_a_token_is_visible_and_long_enough() {
    let shared = Tokens::new(token('a'), token('a'), token('c'), token('d')).unwrap_err();
    assert!(shared.to_string().contains("two roles share a token"));
    assert!(Tokens::new(token('a'), token('b'), token('c'), token('a')).is_err());
    assert!(Tokens::new("short".to_owned(), token('b'), token('c'), token('d')).is_err());
    let spaced = format!("{} {}", token('a'), token('a'));
    let error = Tokens::new(spaced, token('b'), token('c'), token('d')).unwrap_err();
    assert!(!error.to_string().contains("aaa"), "{error}");
}

#[test]
fn a_token_changes_beside_the_old_one() {
    let mut files = RoleTokens {
        api_server: vec![token('a')],
        admin_worker: vec![token('b')],
        ..RoleTokens::default()
    };
    let tokens = Tokens::of(&files).unwrap();
    // The new line is added, both are admitted, and the metrics tell them apart.
    files.api_server = tokens_of(&format!("{}\n\n  {}\n", token('a'), token('n')));
    tokens.replace(&files).unwrap();
    for (shown, slot) in [('a', TokenSlot::First), ('n', TokenSlot::Second)] {
        let known = tokens.role_of(&token(shown)).unwrap();
        assert_eq!((known.role, known.token), (AccessRole::ApiServer, slot));
    }
    // A file that does not check changes nothing, for no role.
    for broken in [vec![token('n'), token('w')], vec!["short".to_owned()]] {
        let broken = RoleTokens {
            api_server: broken,
            admin_worker: vec![token('w')],
            ..RoleTokens::default()
        };
        assert!(tokens.replace(&broken).is_err());
    }
    assert_eq!(role(&tokens, &token('b')), Some(AccessRole::AdminWorker));
    assert_eq!(role(&tokens, &token('w')), None);
    // The old line goes.
    files.api_server = vec![token('n')];
    tokens.replace(&files).unwrap();
    assert_eq!(role(&tokens, &token('a')), None);
    assert_eq!(role(&tokens, &token('n')), Some(AccessRole::ApiServer));
    // A role without a token is no caller.
    assert_eq!(role(&tokens, ""), None);
}
