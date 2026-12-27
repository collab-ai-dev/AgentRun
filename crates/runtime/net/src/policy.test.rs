use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::NodeId;
use agentrun_network_policy::{CanonicalPolicy, Cidr, PolicyDigest};

use super::*;
use crate::deny::DenySet;
use crate::ipam::{Ipam, IpamSettings};
use crate::marks::MarkRange;
use crate::names::HostNames;

fn settings() -> PolicyTableSettings {
    PolicyTableSettings {
        names: HostNames::new(NodeId::parse("node-a").unwrap()),
        pools: vec![
            Cidr::parse("10.240.0.0/16").unwrap(),
            Cidr::parse("fd42:7362:6e61::/48").unwrap(),
        ],
        masquerade_v4: true,
        masquerade_v6: true,
        deny: Arc::new(DenySet::new(&[], &[], &[]).unwrap()),
        marks: MarkRange::DEFAULT,
        resolver: "1.1.1.1:53".parse().unwrap(),
    }
}

fn policy(json: &str) -> Arc<CanonicalPolicy> {
    Arc::new(CanonicalPolicy::from_json(json.as_bytes()).unwrap())
}

fn generations(count: usize) -> Vec<crate::ipam::SlotGeneration> {
    let mut ipam = Ipam::new(&IpamSettings {
        ipv4_pool: Some(Cidr::parse("10.240.0.0/16").unwrap()),
        ipv6_pool: Some(Cidr::parse("fd42:7362:6e61::/48").unwrap()),
        max_network_slots: 64,
        pooled_jails: 0,
        reuse_delay: Duration::from_secs(30),
    })
    .unwrap();
    let now = std::time::Instant::now();
    (0..count).map(|_| ipam.allocate(now).unwrap()).collect()
}

fn slice_policy() -> Arc<CanonicalPolicy> {
    policy(
        r#"{"allow": {"mode": "rules", "rules": [
              {"transport": "any", "domains": ["allowed.test"]},
              {"transport": "tcp", "cidrs": ["198.51.100.0/24", "2001:db8::/32"], "ports": [{"first": 443, "last": 443}]},
              {"transport": "icmp", "cidrs": ["0.0.0.0/0", "::/0"]}
            ]},
            "deny": [{"transport": "any", "cidrs": ["203.0.113.0/24"]}]}"#,
    )
}

fn binding(
    generation: crate::ipam::SlotGeneration,
    restrictions: Vec<Arc<CanonicalPolicy>>,
) -> Binding {
    let digests: Vec<PolicyDigest> = restrictions.iter().map(|p| *p.digest()).collect();
    Binding {
        generation,
        digest: crate::digest::composition_digest(&digests, None),
        restrictions,
        grants: None,
    }
}

#[test]
fn the_install_holds_every_base_chain_and_set() {
    let table = PolicyTable::new(settings());
    let text = table.install().render();
    assert!(text.starts_with("add table inet ar_policy_node-a\n"));
    assert!(text.contains(
        "add chain inet ar_policy_node-a prefilter { type filter hook prerouting priority -300; policy accept; }"
    ));
    assert!(text.contains(
        "add chain inet ar_policy_node-a postrouting { type nat hook postrouting priority 100; policy accept; }"
    ));
    assert!(text.contains("add map inet ar_policy_node-a dispatch4 { type ipv4_addr : verdict; }"));
    assert!(text.contains("add set inet ar_policy_node-a ident6 { type ifname . ipv6_addr; }"));
    let tag = table.settings.names.tag();
    assert!(text.contains(&format!(
        "add rule inet ar_policy_node-a prefilter iifname != \"av{tag}*\" return"
    )));
    assert!(text.contains("meta nfproto ipv4 iifname . ip saddr != @ident4 drop"));
    assert!(text.contains("meta nfproto ipv6 ip6 saddr vmap @predispatch6"));
    assert!(text.contains(&format!(
        "forward oifname \"av{tag}*\" ct state established,related ct direction reply meta nfproto ipv4 ip daddr vmap @dispatch4"
    )));
    assert!(text.contains("meta nfproto ipv6 ip6 daddr 64:ff9b::/96 drop"));
    assert!(text.contains(
        "meta nfproto ipv4 ip saddr 10.240.0.0/16 meta l4proto { tcp, icmp, ipv6-icmp } masquerade fully-random"
    ));
    assert!(text.contains("iifname != \"lo\" meta nfproto ipv4 ip daddr 10.240.0.0/16 drop"));
    // Every statement encodes.
    assert!(table.install().encode().len() > 40);
    let fresh = table.install_fresh().render();
    assert!(fresh.starts_with(
        "add table inet ar_policy_node-a\ndelete table inet ar_policy_node-a\nadd table"
    ));
}

/// What a marked packet meets on its way out, whatever the worker that sent it judged.
#[test]
fn a_worker_reaches_no_denied_destination_but_the_resolver_and_the_servers_of_live_mounts() {
    let output = |settings: PolicyTableSettings| {
        let text = PolicyTable::new(settings).install().render();
        let start = "add rule inet ar_policy_node-a output ";
        let rules = text.lines().filter_map(|line| line.strip_prefix(start));
        rules.map(str::to_owned).collect::<Vec<String>>()
    };
    let rules = output(settings());
    assert_eq!(
        rules[0], "meta mark & 0x80000000 != 0x80000000 return",
        "the only rule the host's own packets pay"
    );
    let [_, v4, v6] = &rules[..] else {
        panic!("{rules:?}")
    };
    assert!(v4.starts_with("meta nfproto ipv4 ip daddr { "), "{v4}");
    assert!(v4.contains(" 127.0.0.0/8, "), "{v4}");
    let from = "ip saddr != 127.77.0.2 counter name \"denied_dials\" drop";
    assert!(v4.ends_with(from), "{v4}");
    // The well-known form of 169.254.0.0/16 and of 10.0.0.0/8 lie in one range each.
    assert!(v6.contains(" 64:ff9b::a9fe:0/112, "), "{v6}");
    assert!(v6.contains(" 64:ff9b::a00:0/104, "), "{v6}");
    assert!(v6.ends_with("} counter name \"denied_dials\" drop"), "{v6}");

    let own = PolicyTableSettings {
        marks: MarkRange::new(0x8001_0000, 0xffff_0000).unwrap(),
        resolver: "127.0.0.53:5353".parse().unwrap(),
        ..settings()
    };
    let rules = output(own.clone());
    assert_eq!(rules[0], "meta mark & 0xffff0000 != 0x80010000 return");
    assert_eq!(
        rules[1],
        "meta nfproto ipv4 ip daddr 127.0.0.53 meta l4proto { tcp, udp } th dport 5353 accept"
    );
    assert_eq!(rules.len(), 4);
    assert!(PolicyTable::new(own).install().encode().len() > 40);
}

#[test]
fn a_component_compiles_to_three_chains_without_domain_rules() {
    let table = PolicyTable::new(settings());
    let slice = slice_policy();
    let hex = crate::digest::digest_hex(slice.digest());
    let tx = {
        let mut tx = Transaction::new();
        for command in table.component_chains(&slice) {
            tx.push(command);
        }
        tx
    };
    let text = tx.render();
    let r = format!("c_{hex}_r");
    let g = format!("c_{hex}_g");
    let d = format!("c_{hex}_d");
    assert!(text.contains(&format!(
        "add rule inet ar_policy_node-a {d} meta nfproto ipv4 ct original ip daddr 203.0.113.0/24 drop"
    )));
    assert!(text.contains(&format!(
        "{r} ct original protocol tcp meta nfproto ipv4 ct original ip daddr 198.51.100.0/24 ct original proto-dst 443 return"
    )));
    assert!(text.contains(&format!(
        "{g} ct original protocol tcp meta nfproto ipv6 ct original ip6 daddr 2001:db8::/32 ct original proto-dst 443 accept"
    )));
    // ICMP matches IPv4 only, the whole range by protocol alone.
    assert!(text.contains(&format!(
        "{r} ct original protocol icmp meta nfproto ipv4 ct original ip daddr 0.0.0.0/0 return"
    )));
    assert!(!text.contains("allowed.test"));
    assert!(text.ends_with(&format!("add rule inet ar_policy_node-a {r} drop\n")));
    let none = policy(r#"{"allow": {"mode": "none"}, "deny": []}"#);
    let open = policy(r#"{"allow": {"mode": "unrestricted"}, "deny": []}"#);
    let count = |p: &CanonicalPolicy| {
        table
            .component_chains(p)
            .iter()
            .filter(|c| matches!(c, Command::AddRule { .. }))
            .count()
    };
    assert_eq!(count(&none), 1);
    assert_eq!(count(&open), 3);
}

#[test]
fn a_digest_composes_its_components() {
    let table = PolicyTable::new(settings());
    let slice = slice_policy();
    let grant = policy(r#"{"allow": {"mode": "unrestricted"}, "deny": []}"#);
    let gens = generations(1);
    let mut bound = binding(gens[0], vec![slice.clone()]);
    bound.grants = Some(vec![grant.clone()]);
    let mut tx = Transaction::new();
    for command in table.digest_chains(&bound) {
        tx.push(command);
    }
    let text = tx.render();
    let f = filter_chain(&bound.digest);
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with(&format!("add rule inet ar_policy_node-a {f} ")))
        .collect();
    let slice_hex = crate::digest::digest_hex(slice.digest());
    let grant_hex = crate::digest::digest_hex(grant.digest());
    assert!(lines[0].contains("ct original ip daddr {"));
    assert!(lines[1].contains("ct original ip6 daddr {"));
    assert!(lines[2].ends_with(&format!("jump c_{slice_hex}_d")));
    assert!(lines[3].ends_with(&format!("jump c_{grant_hex}_d")));
    assert!(lines[4].ends_with(&format!("jump c_{slice_hex}_r")));
    assert!(lines[5].ends_with(&format!("jump c_{grant_hex}_g")));
    assert!(lines[6].ends_with(" drop"));
    assert_eq!(lines.len(), 7);
}

#[test]
fn a_bind_sends_chains_once_then_elements_alone() {
    let mut table = PolicyTable::new(settings());
    let gens = generations(2);
    let first = binding(gens[0], vec![slice_policy()]);
    let plan = table.plan_bind(&first);
    assert!(plan.elements.is_none());
    let text = plan.full.render();
    assert!(text.contains(&format!(
        "add chain inet ar_policy_node-a {}",
        filter_chain(&first.digest)
    )));
    let transit = gens[0].transit_v4.unwrap();
    assert!(text.contains(&format!(
        "add element inet ar_policy_node-a dispatch4 {{ {transit} : jump {} }}",
        filter_chain(&first.digest)
    )));
    let uplink = table.settings.names.uplink_root();
    assert!(text.contains(&format!(
        "add element inet ar_policy_node-a ident4 {{ \"{uplink}\" . {transit} }}"
    )));
    table.bound(&first);
    let second = binding(gens[1], vec![slice_policy()]);
    let plan = table.plan_bind(&second);
    let elements = plan.elements.unwrap().render();
    assert!(!elements.contains("add chain"));
    assert!(plan.full.render().contains("add chain"));
    table.bound(&second);
    let (unbind, deletions) = table.unbind(&gens[0]);
    assert!(deletions.is_empty());
    let text = unbind.render();
    assert!(text.contains(&format!(
        "destroy element inet ar_policy_node-a src4 {{ {transit} }}"
    )));
    assert!(text.contains("destroy element inet ar_policy_node-a binding_states"));
}

#[test]
fn idle_digests_past_eight_lose_their_chains() {
    let mut table = PolicyTable::new(settings());
    let gens = generations(IDLE_DIGESTS + 1);
    let mut deletions = Vec::new();
    for (index, generation) in gens.iter().enumerate() {
        let own = policy(&format!(
            r#"{{"allow": {{"mode": "rules", "rules": [{{"transport": "tcp", "cidrs": ["198.51.{index}.0/24"]}}]}}, "deny": []}}"#
        ));
        let bound = binding(*generation, vec![own]);
        table.bound(&bound);
        let (_, deleted) = table.unbind(generation);
        deletions.extend(deleted);
    }
    // The oldest digest goes: its two chains, then its component's three.
    assert_eq!(deletions.len(), 5);
    assert!(
        deletions[0]
            .render()
            .starts_with("delete chain inet ar_policy_node-a f_")
    );
    assert!(
        deletions[1]
            .render()
            .starts_with("delete chain inet ar_policy_node-a d_")
    );
    assert_eq!(table.digests().count(), IDLE_DIGESTS);
}

#[test]
fn the_seal_rewrites_live_bindings_and_the_sweep_removes_the_rest() {
    let mut table = PolicyTable::new(settings());
    let gens = generations(2);
    let live = vec![binding(gens[0], vec![slice_policy()])];
    let text = table.seal(&live).render();
    assert!(text.contains("flush map inet ar_policy_node-a dispatch6"));
    assert!(text.contains("flush set inet ar_policy_node-a src4"));
    assert!(!text.contains("flush set inet ar_policy_node-a binding_states"));
    assert!(table.written(&live[0].digest));
    let live_hex = crate::digest::digest_hex(&live[0].digest);
    let stale = "ab".repeat(32);
    let component = crate::digest::digest_hex(slice_policy().digest());
    let chains = [
        format!("f_{live_hex}"),
        format!("d_{stale}"),
        format!("f_{stale}_a12"),
        format!("c_{stale}_r"),
        format!("c_{component}_g"),
        "hold_00100001_0000000000000001".to_string(),
        "prefilter".to_string(),
        "intercept".to_string(),
    ];
    let sweep: Vec<String> = table
        .sweep_chains(chains.iter().map(String::as_str))
        .iter()
        .map(Transaction::render)
        .collect();
    assert_eq!(
        sweep,
        vec![
            "delete chain inet ar_policy_node-a hold_00100001_0000000000000001\n".to_string(),
            format!("delete chain inet ar_policy_node-a f_{stale}_a12\n"),
            format!("delete chain inet ar_policy_node-a d_{stale}\n"),
            format!("delete chain inet ar_policy_node-a c_{stale}_r\n"),
        ]
    );
    let purge = table.purge(&generations(20));
    assert_eq!(purge.len(), 2);
}

#[test]
fn evidence_round_trips_through_its_comments() {
    let mark = MarkRange::DEFAULT.mark(9).unwrap();
    let evidence = Evidence {
        fence: [7; 32],
        operation: [3; 16],
        revision: 12,
        mark,
        phase: EvidencePhase::Committed,
        digest: PolicyDigest::of(b"x"),
    };
    let fence = evidence.fence_comment();
    let state = evidence.state_comment();
    assert_eq!(fence.len(), 2 + 64 + 1 + 32);
    assert!(state.starts_with("2:000000000000000c:80000009:a:"));
    assert_eq!(
        Evidence::parse(&fence, &state, MarkRange::DEFAULT),
        Some(evidence.clone())
    );
    assert_eq!(Evidence::parse("1:aa:bb", &state, MarkRange::DEFAULT), None);
    let table = PolicyTable::new(settings());
    let gens = generations(1);
    let next = binding(gens[0], vec![slice_policy()]);
    let staged = table.stage(&next, 1, &evidence).render();
    assert!(staged.contains(&format!(
        "hold_{:08x}_0000000000000001",
        gens[0].mark().get()
    )));
    let claim = TableRef::inet("ar_marks_node-a");
    let previous = MarkRange::DEFAULT.mark(8).unwrap();
    let commit = table
        .commit_update(&claim, &next, previous, &evidence)
        .render();
    assert!(commit.contains("destroy element inet ar_marks_node-a open { 0x80000008 }"));
    assert!(commit.contains("add element inet ar_marks_node-a open { 0x80000009 }"));
    assert!(commit.contains(&format!("comment \"{}\"", evidence.state_comment())));
}

#[test]
fn a_close_cuts_both_marks_and_an_abandon_restates_the_binding_that_stands() {
    let table = PolicyTable::new(settings());
    let gens = generations(1);
    let generation = gens[0].mark();
    let claim = TableRef::inet("ar_marks_node-a");
    let previous = MarkRange::DEFAULT.mark(8).unwrap();
    let next = MarkRange::DEFAULT.mark(9).unwrap();
    let closed = Evidence {
        fence: [7; 32],
        operation: [3; 16],
        revision: 2,
        mark: next,
        phase: EvidencePhase::Closed,
        digest: PolicyDigest::of(b"x"),
    };
    let close = table
        .close_update(&claim, generation, &[previous, next], 4, &closed)
        .render();
    assert!(close.contains("destroy element inet ar_marks_node-a open { 0x80000008 }"));
    assert!(close.contains("destroy element inet ar_marks_node-a open { 0x80000009 }"));
    assert!(close.contains(&format!(
        "destroy chain inet ar_policy_node-a hold_{:08x}_0000000000000004",
        generation.get()
    )));
    assert!(close.contains(":c:"));
    // The evidence is written destroy-then-add, never by a flush.
    assert!(!close.contains("flush set"));
    let restored = Evidence {
        revision: 1,
        mark: previous,
        phase: EvidencePhase::Committed,
        ..closed
    };
    let abandon = table
        .abandon_update(&claim, generation, next, 4, &restored)
        .render();
    assert!(abandon.contains("destroy element inet ar_marks_node-a open { 0x80000009 }"));
    assert!(!abandon.contains("open { 0x80000008 }"));
    assert!(abandon.contains(&restored.state_comment()));
}

#[test]
fn evidence_reads_back_by_its_generation_mark() {
    use crate::nft::model::DumpedElement;
    let gens = generations(2);
    let mark = MarkRange::DEFAULT.mark(9).unwrap();
    let evidence = Evidence {
        fence: [1; 32],
        operation: [2; 16],
        revision: 5,
        mark,
        phase: EvidencePhase::Staged,
        digest: PolicyDigest::of(b"y"),
    };
    let element = |generation: GenerationMark, comment: String| DumpedElement {
        key: Value::mark(generation.get()).bytes,
        comment: Some(comment),
    };
    let fences = vec![element(gens[0].mark(), evidence.fence_comment())];
    let states = vec![
        element(gens[1].mark(), "2:garbage".into()),
        element(gens[0].mark(), evidence.state_comment()),
    ];
    let read = |generation: GenerationMark| {
        read_evidence(generation, MarkRange::DEFAULT, |set, key| {
            let elements = match set {
                "binding_fences" => &fences,
                "binding_states" => &states,
                _ => return Err(set),
            };
            Ok(elements.iter().find(|held| held.key == key).cloned())
        })
    };
    assert_eq!(read(gens[0].mark()), Ok(Some(evidence)));
    // An element of one set alone, or one that does not parse, proves nothing.
    assert_eq!(read(gens[1].mark()), Ok(None));
    // A kernel that does not answer is no evidence of anything.
    let unread = read_evidence(gens[0].mark(), MarkRange::DEFAULT, |_, _| Err("lost"));
    assert_eq!(unread, Err("lost"));
}
