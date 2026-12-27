use agentrun_network_policy::{Cidr, Family};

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
