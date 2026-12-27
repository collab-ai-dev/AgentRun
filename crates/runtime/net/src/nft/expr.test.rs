use super::*;
use crate::nft::netlink::{Attrs, attrs, find};

fn encoded(expr: &Expr) -> Vec<u8> {
    let mut out = Attrs::new();
    expr.encode(&mut out, &[("__set0".to_string(), 7)]);
    out.into_bytes()
}

/// The data attributes of one encoded expression, with its name.
fn data(bytes: &[u8]) -> (String, Vec<(u16, Vec<u8>)>) {
    let elem = attrs(bytes).unwrap();
    assert_eq!(elem.len(), 1);
    assert_eq!(elem[0].kind, 1);
    let inner = attrs(elem[0].value).unwrap();
    let name = find(&inner, 1).unwrap().str().unwrap().to_string();
    let data = attrs(find(&inner, 2).unwrap().value)
        .unwrap()
        .iter()
        .map(|attr| (attr.kind, attr.value.to_vec()))
        .collect();
    (name, data)
}

#[test]
fn registers_are_named_as_nft_names_them() {
    assert_eq!(reg32(0), 1);
    assert_eq!(reg32(1), 9);
    assert_eq!(reg32(4), 2);
    assert_eq!(reg32(5), 13);
}

#[test]
fn a_meta_load_and_a_comparison_encode() {
    let (name, attrs) = data(&encoded(&Expr::Meta {
        key: MetaKey::Mark,
        dreg: REG_1,
    }));
    assert_eq!(name, "meta");
    assert_eq!(
        attrs,
        vec![
            (1, 1u32.to_be_bytes().to_vec()),
            (2, 3u32.to_be_bytes().to_vec())
        ]
    );
    let (name, attrs) = data(&encoded(&Expr::Cmp {
        op: CmpOp::Neq,
        sreg: REG_1,
        data: vec![6],
    }));
    assert_eq!(name, "cmp");
    assert_eq!(attrs[1], (2, 1u32.to_be_bytes().to_vec()));
    let value = super::super::netlink::attrs(&attrs[2].1).unwrap();
    assert_eq!(value[0].kind, 1);
    assert_eq!(value[0].value, &[6]);
}

#[test]
fn a_verdict_carries_its_code_and_chain() {
    let (name, attrs) = data(&encoded(&Expr::Verdict(Verdict::Jump("d_ab".into()))));
    assert_eq!(name, "immediate");
    assert_eq!(attrs[0], (1, 0u32.to_be_bytes().to_vec()));
    let data = super::super::netlink::attrs(&attrs[1].1).unwrap();
    assert_eq!(data[0].kind, 2);
    let verdict = super::super::netlink::attrs(data[0].value).unwrap();
    assert_eq!(verdict[0].be32(), Some((-3i32) as u32));
    assert_eq!(verdict[1].str(), Some("d_ab"));
    assert_eq!(Verdict::Return.code(), -5);
    assert_eq!(Verdict::Drop.text(), "drop");
}

#[test]
fn an_anonymous_lookup_names_its_set_by_id() {
    let (name, attrs) = data(&encoded(&Expr::Lookup {
        set: SetRef::Anonymous(0),
        sreg: REG_1,
        dreg: None,
        invert: true,
    }));
    assert_eq!(name, "lookup");
    assert_eq!(attrs[0].1, b"__set0\0\0".to_vec()[..7].to_vec());
    assert!(attrs.contains(&(4, 7u32.to_be_bytes().to_vec())));
    assert!(attrs.contains(&(5, 1u32.to_be_bytes().to_vec())));
}

#[test]
fn a_dynset_nests_its_limit() {
    let (name, attrs) = data(&encoded(&Expr::Dynset {
        set: "fragments".into(),
        sreg_key: REG_1,
        update: false,
        expr: Some(Box::new(Expr::Limit {
            rate: 1_000,
            unit_secs: 1,
            burst: 200,
            over: true,
        })),
    }));
    assert_eq!(name, "dynset");
    assert!(attrs.contains(&(3, vec![0; 4])));
    let nested = attrs.iter().find(|(kind, _)| *kind == 7).unwrap();
    let inner = super::super::netlink::attrs(&nested.1).unwrap();
    assert_eq!(inner[0].str(), Some("limit"));
    let limit = super::super::netlink::attrs(inner[1].value).unwrap();
    assert_eq!(limit[0].value, &1_000u64.to_be_bytes());
    assert_eq!(limit[4].be32(), Some(1));
}

#[test]
fn a_dynset_without_an_expression_updates_and_a_counter_is_named() {
    let (name, attrs) = data(&encoded(&Expr::Dynset {
        set: "refused".into(),
        sreg_key: REG_1,
        update: true,
        expr: None,
    }));
    assert_eq!(name, "dynset");
    assert!(attrs.contains(&(3, 1u32.to_be_bytes().to_vec())));
    assert!(!attrs.iter().any(|(kind, _)| *kind == 7));
    let (name, attrs) = data(&encoded(&Expr::Counter {
        name: "refused_tcp".into(),
    }));
    assert_eq!(name, "objref");
    assert_eq!(attrs[0], (1, 1u32.to_be_bytes().to_vec()));
    assert_eq!(attrs[1], (2, b"refused_tcp\0".to_vec()));
}
