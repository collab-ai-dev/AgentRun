use super::*;

#[test]
fn only_a_missing_name_or_an_unbound_file_is_made_anew() {
    assert_eq!(step(Found::Namespace { is_own: false }), Step::Open);
    assert_eq!(step(Found::Missing), Step::Make { removes: false });
    assert_eq!(step(Found::Unbound), Step::Make { removes: true });
    for found in [Found::Namespace { is_own: true }, Found::Other] {
        assert!(matches!(step(found), Step::Refuse(_)), "{found:?}");
    }
}
