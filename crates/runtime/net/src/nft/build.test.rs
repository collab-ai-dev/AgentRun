use agentrun_network_policy::{Cidr, Family, PortRange};

use super::*;
use crate::deny::AddressRange;
use crate::nft::expr::{CmpOp, Expr, PayloadBase, Verdict};

fn range(text: &str) -> AddressRange {
    AddressRange::of(Cidr::parse(text).unwrap())
}

#[test]
fn a_wildcard_compares_its_prefix_and_a_name_its_nul() {
    let rule = RuleBuilder::new()
        .iifname("at1ab*", false)
        .verdict(Verdict::Return)
        .build();
    assert_eq!(rule.text, "iifname != \"at1ab*\" return");
    assert_eq!(
        rule.exprs[1],
        Expr::Cmp {
            op: CmpOp::Neq,
            sreg: 1,
            data: b"at1ab".to_vec()
        }
    );
    let rule = RuleBuilder::new().iifname("lo", true).build();
    assert_eq!(
        rule.exprs[1],
        Expr::Cmp {
            op: CmpOp::Eq,
            sreg: 1,
            data: b"lo\0".to_vec()
        }
    );
}

#[test]
fn a_network_compares_the_bytes_its_prefix_covers() {
    let rule = RuleBuilder::new()
        .address_in(
            AddressSource::PacketDestination,
            Family::V4,
            &[range("10.0.0.0/8")],
            true,
        )
        .build();
    assert_eq!(rule.text, "meta nfproto ipv4 ip daddr 10.0.0.0/8");
    assert_eq!(
        rule.exprs[2],
        Expr::Payload {
            base: PayloadBase::Network,
            offset: 16,
            len: 1,
            dreg: 1
        }
    );
    assert_eq!(
        rule.exprs[3],
        Expr::Cmp {
            op: CmpOp::Eq,
            sreg: 1,
            data: vec![10]
        }
    );
    // A prefix that ends inside a byte is masked.
    let rule = RuleBuilder::new()
        .address_in(
            AddressSource::PacketSource,
            Family::V4,
            &[range("172.16.0.0/12")],
            false,
        )
        .build();
    assert_eq!(rule.text, "meta nfproto ipv4 ip saddr != 172.16.0.0/12");
    assert!(matches!(&rule.exprs[3], Expr::Bitwise { mask, .. } if mask == &vec![0xff, 0xf0]));
    assert_eq!(
        rule.exprs[4],
        Expr::Cmp {
            op: CmpOp::Neq,
            sreg: 1,
            data: vec![172, 16]
        }
    );
    // A conntrack address loads the whole address.
    let rule = RuleBuilder::new()
        .address_in(
            AddressSource::CtOriginalDestination,
            Family::V6,
            &[range("2001:db8::/32")],
            true,
        )
        .build();
    assert_eq!(
        rule.text,
        "meta nfproto ipv6 ct original ip6 daddr 2001:db8::/32"
    );
    assert!(matches!(&rule.exprs[3], Expr::Bitwise { mask, .. } if mask.len() == 16));
}

#[test]
fn several_networks_become_an_interval_set() {
    let rule = RuleBuilder::new()
        .address_in(
            AddressSource::PacketDestination,
            Family::V4,
            &[range("10.0.0.0/8"), range("192.168.0.0/16")],
            true,
        )
        .verdict(Verdict::Drop)
        .build();
    assert_eq!(
        rule.text,
        "meta nfproto ipv4 ip daddr { 10.0.0.0/8, 192.168.0.0/16 } drop"
    );
    assert_eq!(rule.sets.len(), 1);
    assert!(rule.sets[0].interval);
    assert_eq!(rule.sets[0].items.len(), 2);
}

#[test]
fn ports_are_a_comparison_or_an_interval_set() {
    let one = RuleBuilder::new()
        .ct_original_ports(&[PortRange::single(443).unwrap()])
        .build();
    assert_eq!(one.text, "ct original proto-dst 443");
    assert_eq!(
        one.exprs[1],
        Expr::Cmp {
            op: CmpOp::Eq,
            sreg: 1,
            data: vec![1, 187]
        }
    );
    let many = RuleBuilder::new()
        .ct_original_ports(&[
            PortRange::single(80).unwrap(),
            PortRange::new(8000, 65535).unwrap(),
        ])
        .build();
    assert_eq!(many.text, "ct original proto-dst { 80, 8000-65535 }");
    let crate::nft::model::Item::Range { end, .. } = &many.sets[0].items[1] else {
        panic!("an interval");
    };
    assert_eq!(*end, None);
}

#[test]
fn interval_text_names_networks_and_ranges() {
    assert_eq!(range_text(&range("10.0.0.1/32")), "10.0.0.1");
    assert_eq!(range_text(&range("10.0.0.0/8")), "10.0.0.0/8");
    let odd = AddressRange {
        family: Family::V4,
        first: 1,
        last: 6,
    };
    assert_eq!(range_text(&odd), "0.0.0.1-0.0.0.6");
}
