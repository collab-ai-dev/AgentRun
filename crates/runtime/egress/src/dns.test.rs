use std::net::Ipv4Addr;

use super::*;
use crate::support::{https_with_ech, response, wire_name};

fn query(name: &str, qtype: u16) -> Vec<u8> {
    build_query(0x1234, name, qtype)
}

#[test]
fn a_query_parses_with_its_edns_payload() {
    let plain = query("Allowed.Test", rtype::A);
    let parsed = parse_query(&plain).unwrap();
    assert_eq!(parsed.question.name, "allowed.test");
    assert_eq!(parsed.udp_bound(), CLASSIC_UDP_BYTES);
    let mut edns = plain.clone();
    edns[11] = 1; // one additional record
    edns.extend_from_slice(&[0, 0, 41, 0x10, 0x00, 0, 0, 0, 0, 0, 0]);
    assert_eq!(parse_query(&edns).unwrap().udp_bound(), 4_096);
    assert_eq!(parse_query(&plain[..5]).unwrap_err(), DnsRefusal::Malformed);
    let mut two = plain.clone();
    two[5] = 2;
    assert_eq!(parse_query(&two).unwrap_err(), DnsRefusal::Question);
}

#[test]
fn a_response_follows_aliases_and_keeps_the_smallest_ttl() {
    let message = query("www.example.com", rtype::A);
    let answer = response(
        &message,
        rcode::NOERROR,
        &[
            (
                "www.example.com",
                rtype::CNAME,
                300,
                wire_name("edge.example.net"),
            ),
            ("edge.example.net", rtype::A, 60, vec![192, 0, 2, 7]),
            ("other.example", rtype::A, 5, vec![198, 51, 100, 1]),
        ],
    );
    let parsed = parse_response(&answer).unwrap();
    check_answers(&parse_query(&message).unwrap(), &parsed).unwrap();
    let chain = chain_of("www.example.com", &parsed.answers).unwrap();
    let there = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7));
    assert_eq!(
        chain,
        Chain {
            aliases: vec!["edge.example.net".into()],
            addresses: vec![there],
            ttl: 60,
        }
    );
    assert_eq!(parsed.addresses.len(), 2, "every answer address is judged");
}

/// `answer` with its records moved to the section whose count is at `count`.
fn in_section(mut answer: Vec<u8>, count: usize) -> Vec<u8> {
    let records = [answer[6], answer[7]];
    answer[6..8].fill(0);
    answer[count..count + 2].copy_from_slice(&records);
    answer
}

#[test]
fn addresses_of_every_section_are_seen_and_those_of_another_class_are_none() {
    let message = query("a.test", rtype::A);
    let address = vec![198, 51, 100, 1];
    let records = [("ns.test", rtype::A, 5, address)];
    let answer = response(&message, rcode::NOERROR, &records);
    for count in [6, 8, 10] {
        let parsed = parse_response(&in_section(answer.clone(), count)).unwrap();
        assert_eq!(parsed.addresses.len(), 1);
        // Beside the answers it makes nobody a member of the name.
        assert!(
            chain_of("a.test", &parsed.answers)
                .unwrap()
                .addresses
                .is_empty()
        );
    }
    let mut chaos = answer.clone();
    let class = answer.len() - 4 - 2 - 4 - 2;
    chaos[class..class + 2].copy_from_slice(&3u16.to_be_bytes());
    assert!(parse_response(&chaos).unwrap().addresses.is_empty());
}

#[test]
fn an_answer_that_two_readers_may_read_two_ways_is_refused() {
    let message = query("a.test", rtype::A);
    let alias = |target| ("a.test", rtype::CNAME, 1, wire_name(target));
    let chain = |answers: &[crate::support::Answer<'_>]| {
        let answer = response(&message, rcode::NOERROR, answers);
        alias_chain("a.test", &parse_response(&answer).unwrap().answers)
    };
    assert_eq!(chain(&[alias("b.test"), alias("b.test")]).unwrap().len(), 2);
    assert_eq!(
        chain(&[alias("b.test"), alias("c.test")]),
        Err(DnsRefusal::Chain)
    );
    let own = ("a.test", rtype::A, 1, vec![192, 0, 2, 1]);
    assert_eq!(chain(&[own, alias("b.test")]), Err(DnsRefusal::Chain));
    let mut longer = response(&message, rcode::NOERROR, &[]);
    longer.push(0);
    assert_eq!(parse_response(&longer).unwrap_err(), DnsRefusal::Trailing);
}

#[test]
fn an_answer_is_known_by_its_id_and_its_question() {
    let message = query("a.test", rtype::A);
    let parsed = parse_query(&message).unwrap();
    let answer = response(&message, rcode::NOERROR, &[]);
    assert!(parsed.is_answered_by(&message, &answer));
    let mut shouted = answer.clone();
    shouted[13] = b'A';
    assert!(parsed.is_answered_by(&message, &shouted));
    // A server that could not read the query repeats none.
    let mut header = answer[..12].to_vec();
    header[4..6].fill(0);
    assert!(parsed.is_answered_by(&message, &header));
    let other_id = response(&build_query(0x1235, "a.test", rtype::A), 0, &[]);
    let other_name = response(&query("b.test", rtype::A), 0, &[]);
    for other in [&other_id, &other_name, &message, &answer[..11].to_vec()] {
        assert!(!parsed.is_answered_by(&message, other));
    }
}

#[test]
fn a_cycle_or_too_many_aliases_is_refused() {
    let message = query("a.test", rtype::A);
    let cycle = response(
        &message,
        rcode::NOERROR,
        &[
            ("a.test", rtype::CNAME, 1, wire_name("b.test")),
            ("b.test", rtype::CNAME, 1, wire_name("a.test")),
        ],
    );
    let parsed = parse_response(&cycle).unwrap();
    assert_eq!(
        alias_chain("a.test", &parsed.answers).unwrap_err(),
        DnsRefusal::Chain
    );
    let mut long = Vec::new();
    let names: Vec<String> = (0..=MAX_ALIASES + 1)
        .map(|i| format!("n{i}.test"))
        .collect();
    for pair in names.windows(2) {
        long.push((pair[0].as_str(), rtype::CNAME, 1, wire_name(&pair[1])));
    }
    let chain = response(&query("n0.test", rtype::A), rcode::NOERROR, &long);
    let parsed = parse_response(&chain).unwrap();
    assert_eq!(
        alias_chain("n0.test", &parsed.answers).unwrap_err(),
        DnsRefusal::Chain
    );
}

#[test]
fn a_mismatched_answer_is_refused() {
    let message = query("a.test", rtype::A);
    let parsed_query = parse_query(&message).unwrap();
    let mut answer = response(&message, rcode::NOERROR, &[]);
    answer[0] ^= 1;
    assert_eq!(
        check_answers(&parsed_query, &parse_response(&answer).unwrap()).unwrap_err(),
        DnsRefusal::Mismatch
    );
    let other = response(&query("b.test", rtype::A), rcode::NOERROR, &[]);
    assert_eq!(
        check_answers(&parsed_query, &parse_response(&other).unwrap()).unwrap_err(),
        DnsRefusal::Mismatch
    );
}

#[test]
fn an_ech_configuration_is_found_and_withheld_to_header_and_question() {
    let message = query("site.test", rtype::HTTPS);
    let answer = response(
        &message,
        rcode::NOERROR,
        &[("site.test", rtype::HTTPS, 60, https_with_ech())],
    );
    let parsed = parse_response(&answer).unwrap();
    assert!(parsed.ech);
    let query = parse_query(&message).unwrap();
    let withheld = withheld(&message, &query, &parsed);
    let reparsed = parse_response(&withheld).unwrap();
    assert!(reparsed.answers.is_empty());
    assert_eq!(reparsed.rcode, rcode::NOERROR);
    assert_eq!(reparsed.question, Some(query.question.clone()));
    let mut no_ech = https_with_ech();
    no_ech.truncate(10);
    let plain = response(
        &message,
        rcode::NOERROR,
        &[("site.test", rtype::HTTPS, 60, no_ech)],
    );
    assert!(!parse_response(&plain).unwrap().ech);
}

/// What cannot be read may hold a configuration, wherever it is.
#[test]
fn a_service_binding_that_cannot_be_read_counts_as_one_with_ech() {
    let message = query("site.test", rtype::HTTPS);
    let whole = https_with_ech();
    let cut = whole[..8].to_vec();
    let mut compressed = whole.clone();
    compressed.splice(2..3, [0xc0, 12]);
    for data in [whole, cut, compressed, vec![0], Vec::new()] {
        let records = [("site.test", rtype::HTTPS, 60, data)];
        let answer = response(&message, rcode::NOERROR, &records);
        for count in [6, 8, 10] {
            assert!(
                parse_response(&in_section(answer.clone(), count))
                    .unwrap()
                    .ech
            );
        }
    }
}

#[test]
fn refused_keeps_the_id_and_question() {
    let message = query("denied.test", rtype::AAAA);
    let parsed = parse_query(&message).unwrap();
    let answer = parse_response(&refused(&message, &parsed)).unwrap();
    assert_eq!(answer.rcode, rcode::REFUSED);
    assert_eq!(answer.id, 0x1234);
    assert_eq!(answer.question, Some(parsed.question));
}

#[test]
fn a_forward_pointer_is_malformed() {
    let mut message = query("a.test", rtype::A);
    message[2] = 0x81;
    message[7] = 1;
    message.extend_from_slice(&[0xc0, 0xff, 0, 1, 0, 1, 0, 0, 0, 1, 0, 4, 1, 2, 3, 4]);
    assert_eq!(parse_response(&message).unwrap_err(), DnsRefusal::Malformed);
}
