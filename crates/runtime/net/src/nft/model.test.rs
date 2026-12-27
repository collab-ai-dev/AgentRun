use super::*;
use crate::nft::expr::{Expr, MetaKey, REG_1, SetRef, Verdict};
use crate::nft::netlink::{attrs, find, split};

fn table() -> TableRef {
    TableRef::inet("ar_hub")
}

/// The type and attributes of each message.
fn messages(transaction: &Transaction) -> Vec<(u16, u16, Vec<u8>)> {
    transaction
        .encode()
        .iter()
        .map(|message| {
            let parsed = split(message).unwrap();
            assert_eq!(parsed.len(), 1);
            let payload = parsed[0].payload;
            (
                parsed[0].kind & 0xff,
                parsed[0].flags,
                payload[4..].to_vec(),
            )
        })
        .collect()
}

#[test]
fn statements_render_as_nft_reads_them() {
    let mut transaction = Transaction::new();
    transaction
        .push(Command::AddTable {
            table: TableRef::inet("ar_marks_n"),
            comment: Some("v1:n:1:2:3".into()),
        })
        .push(Command::AddChain {
            table: table(),
            name: "slot".into(),
            base: Some(BaseChain::new(
                ChainType::Filter,
                Hook::Prerouting,
                -450,
                false,
            )),
        })
        .push(Command::AddChain {
            table: table(),
            name: "direct".into(),
            base: None,
        })
        .push(Command::FlushChain {
            table: table(),
            name: "slot".into(),
        })
        .push(Command::AddSet {
            table: table(),
            set: SetDecl::set("guest_open", &[DataType::Mark], "type mark;"),
        })
        .push(Command::AddElements {
            table: table(),
            set: "guest_open".into(),
            items: vec![Item::key(Value::mark(0x0010_0001))],
        })
        .push(Command::FlushSet {
            table: table(),
            name: "snat4".into(),
            map: true,
        })
        .push(Command::DestroyChain {
            table: table(),
            name: "x".into(),
        });
    let text = transaction.render();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[0],
        "add table inet ar_marks_n { comment \"v1:n:1:2:3\"; }"
    );
    assert_eq!(
        lines[1],
        "add chain inet ar_hub slot { type filter hook prerouting priority -450; policy accept; }"
    );
    assert_eq!(lines[2], "add chain inet ar_hub direct");
    assert_eq!(lines[3], "flush chain inet ar_hub slot");
    assert_eq!(lines[4], "add set inet ar_hub guest_open { type mark; }");
    assert_eq!(
        lines[5],
        "add element inet ar_hub guest_open { 0x00100001 }"
    );
    assert_eq!(lines[6], "flush map inet ar_hub snat4");
    assert_eq!(lines[7], "destroy chain inet ar_hub x");
}

#[test]
fn a_base_chain_encodes_its_hook_policy_and_type() {
    let mut transaction = Transaction::new();
    transaction.push(Command::AddChain {
        table: table(),
        name: "input".into(),
        base: Some(BaseChain::new(ChainType::Filter, Hook::Input, 0, true)),
    });
    let encoded = messages(&transaction);
    assert_eq!(encoded[0].0, MSG_NEWCHAIN);
    assert_eq!(encoded[0].1 & 0x400, 0x400);
    let attrs = attrs(&encoded[0].2).unwrap();
    assert_eq!(find(&attrs, 1).unwrap().str(), Some("ar_hub"));
    assert_eq!(find(&attrs, 3).unwrap().str(), Some("input"));
    assert_eq!(find(&attrs, 5).unwrap().be32(), Some(0));
    assert_eq!(find(&attrs, 7).unwrap().str(), Some("filter"));
    let hook = super::super::netlink::attrs(find(&attrs, 4).unwrap().value).unwrap();
    assert_eq!(hook[0].be32(), Some(1));
    assert_eq!(hook[1].be32(), Some(0));
}

#[test]
fn a_concatenated_map_declares_its_fields() {
    let mut transaction = Transaction::new();
    transaction.push(Command::AddSet {
        table: table(),
        set: SetDecl {
            interval: true,
            ..SetDecl::set(
                "direct_tcp4",
                &[DataType::Ipv4, DataType::InetService],
                "type ipv4_addr . inet_service; flags interval;",
            )
        },
    });
    let encoded = messages(&transaction);
    let attrs = attrs(&encoded[0].2).unwrap();
    assert_eq!(find(&attrs, 3).unwrap().be32(), Some(0x4 | 0x80));
    assert_eq!(find(&attrs, 4).unwrap().be32(), Some((7 << 6) | 13));
    assert_eq!(find(&attrs, 5).unwrap().be32(), Some(8));
    let desc = super::super::netlink::attrs(find(&attrs, 9).unwrap().value).unwrap();
    let concat = super::super::netlink::attrs(desc[0].value).unwrap();
    assert_eq!(concat.len(), 2);
}

#[test]
fn a_verdict_map_element_and_a_comment_encode() {
    let mut transaction = Transaction::new();
    transaction.push(Command::AddElements {
        table: table(),
        set: "dispatch4".into(),
        items: vec![
            Item::entry(
                Value::new([10, 240, 0, 3], "10.240.0.3"),
                ElementData::Verdict(Verdict::Jump("f_ab".into())),
            ),
            Item::Key {
                key: Value::mark(0x0010_0001),
                data: None,
                comment: Some("2:aa:bb".into()),
            },
        ],
    });
    assert_eq!(
        transaction.render(),
        "add element inet ar_hub dispatch4 { 10.240.0.3 : jump f_ab, 0x00100001 comment \"2:aa:bb\" }\n"
    );
    let encoded = messages(&transaction);
    assert_eq!(encoded[0].0, MSG_NEWSETELEM);
    let attrs = attrs(&encoded[0].2).unwrap();
    let elements = super::super::netlink::attrs(find(&attrs, 3).unwrap().value).unwrap();
    assert_eq!(elements.len(), 2);
    let second = super::super::netlink::attrs(elements[1].value).unwrap();
    let comment = find(&second, 6).unwrap().value;
    assert_eq!(comment[0], 0);
    assert_eq!(usize::from(comment[1]), "2:aa:bb".len() + 1);
}

#[test]
fn many_elements_split_into_several_messages() {
    let mut transaction = Transaction::new();
    transaction.push(Command::DestroyElements {
        table: table(),
        set: "open".into(),
        items: (0..600u32)
            .map(|mark| Item::key(Value::mark(0x8000_0000 | mark)))
            .collect(),
    });
    let encoded = messages(&transaction);
    assert_eq!(encoded.len(), 3);
    assert!(encoded.iter().all(|m| m.0 == MSG_DESTROYSETELEM));
}

#[test]
fn a_rule_with_an_anonymous_interval_set_declares_it_first() {
    let rule = Rule {
        text: "meta mark { 1-2 } drop".into(),
        exprs: vec![
            Expr::Meta {
                key: MetaKey::Mark,
                dreg: REG_1,
            },
            Expr::Lookup {
                set: SetRef::Anonymous(0),
                sreg: REG_1,
                dreg: None,
                invert: false,
            },
            Expr::Verdict(Verdict::Drop),
        ],
        sets: vec![AnonymousSet {
            key: vec![DataType::Mark],
            interval: true,
            items: vec![Item::Range {
                first: 1u32.to_ne_bytes().to_vec(),
                end: Some(3u32.to_ne_bytes().to_vec()),
                text: "1-2".into(),
            }],
        }],
    };
    let mut transaction = Transaction::new();
    transaction.push(Command::AddRule {
        table: table(),
        chain: "output".into(),
        rule,
    });
    let encoded = messages(&transaction);
    let kinds: Vec<u16> = encoded.iter().map(|m| m.0).collect();
    assert_eq!(kinds, vec![MSG_NEWSET, MSG_NEWSETELEM, MSG_NEWRULE]);
    let set = attrs(&encoded[0].2).unwrap();
    assert_eq!(find(&set, 2).unwrap().str(), Some("__set%d"));
    assert_eq!(find(&set, 3).unwrap().be32(), Some(0x1 | 0x2 | 0x4));
    let id = find(&set, 10).unwrap().be32();
    let elements = attrs(&encoded[1].2).unwrap();
    assert_eq!(find(&elements, 4).unwrap().be32(), id);
    // The zero end, the interval's start and its end.
    let list = super::super::netlink::attrs(find(&elements, 3).unwrap().value).unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(encoded[2].1 & 0x800, 0x800);
}

#[test]
fn an_elements_dump_reads_back_the_keys_and_comments_an_add_wrote() {
    let mut tx = Transaction::new();
    tx.push(Command::AddElements {
        table: table(),
        set: "binding_states".into(),
        items: vec![
            Item::Key {
                key: Value::mark(0x0100_0002),
                data: None,
                comment: Some("2:0000000000000003:80000001:a:00ff".into()),
            },
            Item::key(Value::mark(7)),
        ],
    });
    // The kernel answers a dump with the messages an add sends.
    let encoded = tx.encode();
    let datagram = &encoded[0];
    let message = &split(datagram).unwrap()[0];
    let elements = parse_elements(message.payload).unwrap();
    assert_eq!(
        elements,
        vec![
            DumpedElement {
                key: 0x0100_0002u32.to_ne_bytes().to_vec(),
                comment: Some("2:0000000000000003:80000001:a:00ff".into()),
            },
            DumpedElement {
                key: 7u32.to_ne_bytes().to_vec(),
                comment: None,
            },
        ]
    );
    let request = elements_request(&table(), "binding_states", 9);
    let sent = &split(&request).unwrap()[0];
    assert_eq!(sent.kind & 0xff, MSG_GETSETELEM);
    assert_eq!(sent.sequence, 9);
    let fields = attrs(&sent.payload[4..]).unwrap();
    assert_eq!(find(&fields, 2).unwrap().str(), Some("binding_states"));
    // One element is asked for by its key, and no listing.
    let request = element_request(&table(), "binding_states", &7u32.to_ne_bytes(), 9);
    let sent = &split(&request).unwrap()[0];
    assert_eq!((sent.kind & 0xff, sent.sequence), (MSG_GETSETELEM, 9));
    assert_eq!(sent.flags & crate::nft::netlink::NLM_F_DUMP, 0);
    let asked = parse_elements(sent.payload).unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].key, 7u32.to_ne_bytes());
}
