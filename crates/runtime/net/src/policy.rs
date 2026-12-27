//! The node's policy table, `ar_policy_<node id>`: one static table in the root namespace in
//! which a sandbox is data. Each component document compiles once into three chains named by
//! its digest; each effective digest into a deny chain and a filter chain that compose them; a
//! binding is elements keyed by its generation's transit addresses.

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use agentrun_network_policy::{
    AllowMode, CanonicalPolicy, FORWARD_SOURCE, Family, MatchRule, PolicyDigest, Transport,
};

use crate::deny::{AddressRange, DenySet, bits};
use crate::digest::digest_hex;
use crate::ipam::SlotGeneration;
use crate::marks::{AdmissionMark, GenerationMark, MarkRange};
use crate::names::{HostNames, IfName, LOOPBACK};
use crate::nft::build::{
    AddressSource, PROTO_ICMP, PROTO_ICMPV6, PROTO_TCP, PROTO_UDP, RuleBuilder, address_bytes,
};
use crate::nft::expr::{CT_REPLY, Expr, NAT_RANDOM_FULLY, Verdict};
use crate::nft::model::{
    BaseChain, ChainType, Command, DataType, ElementData, Hook, Item, Rule, SetDecl, TableRef,
    Transaction, Value,
};

/// The idle digests whose chains a process keeps before it deletes the oldest.
pub const IDLE_DIGESTS: usize = 8;

/// The generations one purge transaction takes.
pub const PURGE_BATCH: usize = 16;

/// `established,related`.
pub const CT_ESTABLISHED_RELATED: u32 = 0x2 | 0x4;
/// `invalid,untracked`.
pub const CT_INVALID_UNTRACKED: u32 = 0x1 | 0x40;

/// The counter of the packets an egress worker sent to a destination of the deny set: above 0 a
/// worker's verdict was wrong, or a worker of an earlier start serves on under the lists of then.
pub const DENIED_DIALS: &str = "denied_dials";

/// What the policy table is built from.
#[derive(Clone, Debug)]
pub struct PolicyTableSettings {
    /// The node's names.
    pub names: HostNames,
    /// The transit pools.
    pub pools: Vec<agentrun_network_policy::Cidr>,
    /// Whether the IPv4 pool is masqueraded.
    pub masquerade_v4: bool,
    /// Whether the IPv6 pool is masqueraded (`nat66`).
    pub masquerade_v6: bool,
    /// The node's deny set. Its NAT64 prefixes are dropped as a destination of forwarded traffic:
    /// no egress worker judges the address such a packet's destination embeds.
    pub deny: Arc<DenySet>,
    /// The node's admission marks: what is sent with one is an egress worker's.
    pub marks: MarkRange,
    /// The node's own resolver, which the workers ask wherever it is.
    pub resolver: SocketAddr,
}

/// A binding: one generation bound to an effective digest and its composition.
#[derive(Clone, Debug)]
pub struct Binding {
    /// The generation.
    pub generation: SlotGeneration,
    /// The effective digest.
    pub digest: PolicyDigest,
    /// The restrictions (inline content and the tenant's ceiling among them).
    pub restrictions: Vec<Arc<CanonicalPolicy>>,
    /// The grants; `None` where the selection names none.
    pub grants: Option<Vec<Arc<CanonicalPolicy>>>,
}

impl Binding {
    fn components(&self) -> Vec<&Arc<CanonicalPolicy>> {
        let mut seen = HashSet::new();
        self.restrictions
            .iter()
            .chain(self.grants.iter().flatten())
            .filter(|policy| seen.insert(*policy.digest()))
            .collect()
    }
}

/// The two transactions a bind may take: the elements alone where the digest's chains are
/// written already, and the chains with the elements otherwise or after a refusal.
#[derive(Clone, Debug)]
pub struct BindPlan {
    /// The elements alone, where this process wrote the digest's chains.
    pub elements: Option<Transaction>,
    /// The chains not yet prepared, then the elements.
    pub full: Transaction,
}

/// The phase a live update's evidence records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidencePhase {
    /// `s`: staged; no permission changed.
    Staged,
    /// `a`: committed.
    Committed,
    /// `c`: closed.
    Closed,
}

impl EvidencePhase {
    const fn letter(self) -> char {
        match self {
            EvidencePhase::Staged => 's',
            EvidencePhase::Committed => 'a',
            EvidencePhase::Closed => 'c',
        }
    }

    fn of(letter: &str) -> Option<Self> {
        match letter {
            "s" => Some(EvidencePhase::Staged),
            "a" => Some(EvidencePhase::Committed),
            "c" => Some(EvidencePhase::Closed),
            _ => None,
        }
    }
}

/// A live update's kernel evidence: two elements keyed by the generation mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// The run fence, 32 bytes.
    pub fence: [u8; 32],
    /// The operation, 16 bytes.
    pub operation: [u8; 16],
    /// The binding revision.
    pub revision: u64,
    /// The admission mark.
    pub mark: AdmissionMark,
    /// The phase.
    pub phase: EvidencePhase,
    /// The effective digest.
    pub digest: PolicyDigest,
}

impl Evidence {
    /// The fence element's comment: `2:<fence hex>:<operation hex>`.
    pub fn fence_comment(&self) -> String {
        format!(
            "2:{}:{}",
            hex::encode(self.fence),
            hex::encode(self.operation)
        )
    }

    /// The state element's comment: `2:<revision %016x>:<mark %08x>:<phase>:<digest hex>`.
    pub fn state_comment(&self) -> String {
        format!(
            "2:{:016x}:{:08x}:{}:{}",
            self.revision,
            self.mark.get(),
            self.phase.letter(),
            digest_hex(&self.digest)
        )
    }

    /// Reads the evidence back from the two comments; `None` where either does not parse.
    pub fn parse(fence: &str, state: &str, range: crate::marks::MarkRange) -> Option<Evidence> {
        let mut parts = fence.split(':');
        let (Some("2"), Some(fence_hex), Some(operation_hex), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return None;
        };
        let mut fence = [0u8; 32];
        hex::decode_to_slice(fence_hex, &mut fence).ok()?;
        let mut operation = [0u8; 16];
        hex::decode_to_slice(operation_hex, &mut operation).ok()?;
        let fields: Vec<&str> = state.split(':').collect();
        let ["2", revision, mark, phase, digest] = fields[..] else {
            return None;
        };
        if revision.len() != 16 || mark.len() != 8 {
            return None;
        }
        let mark = AdmissionMark::new(range, u32::from_str_radix(mark, 16).ok()?).ok()?;
        Some(Evidence {
            fence,
            operation,
            revision: u64::from_str_radix(revision, 16).ok()?,
            mark,
            phase: EvidencePhase::of(phase)?,
            digest: PolicyDigest::parse(&format!("sha256:{digest}")).ok()?,
        })
    }
}

#[derive(Clone, Debug)]
struct DigestState {
    components: Vec<PolicyDigest>,
    bindings: usize,
}

/// The policy table of one control process: what it has written and what is bound.
#[derive(Debug)]
pub struct PolicyTable {
    settings: PolicyTableSettings,
    table: TableRef,
    components: HashSet<PolicyDigest>,
    digests: HashMap<PolicyDigest, DigestState>,
    idle: VecDeque<PolicyDigest>,
    bindings: HashMap<GenerationMark, (SlotGeneration, PolicyDigest)>,
}

/// The name of a component chain.
pub fn component_chain(document: &PolicyDigest, suffix: char) -> String {
    format!("c_{}_{suffix}", digest_hex(document))
}

/// The name of a digest's deny chain.
pub fn deny_chain(digest: &PolicyDigest) -> String {
    format!("d_{}", digest_hex(digest))
}

/// The name of a digest's filter chain.
pub fn filter_chain(digest: &PolicyDigest) -> String {
    format!("f_{}", digest_hex(digest))
}

/// The name of a live update's hold chain.
pub fn hold_chain(generation: GenerationMark, serial: u64) -> String {
    format!("hold_{:08x}_{serial:016x}", generation.get())
}

impl PolicyTable {
    /// The table of `settings`, nothing written yet.
    pub fn new(settings: PolicyTableSettings) -> Self {
        let table = TableRef::inet(settings.names.policy_table());
        PolicyTable {
            settings,
            table,
            components: HashSet::new(),
            digests: HashMap::new(),
            idle: VecDeque::new(),
            bindings: HashMap::new(),
        }
    }

    /// The table.
    pub fn table(&self) -> &TableRef {
        &self.table
    }

    fn uplink_wildcard(&self) -> String {
        format!("{}*", self.settings.names.uplink_prefix())
    }

    fn rule(&self, chain: &str, rule: Rule) -> Command {
        Command::AddRule {
            table: self.table.clone(),
            chain: chain.into(),
            rule,
        }
    }

    /// The install, applied in place: the table, its base chains (added then flushed), the
    /// regular chain `from_jail`, the verdict maps and sets (only added, so their elements
    /// survive), and the rules.
    pub fn install(&self) -> Transaction {
        let mut tx = Transaction::new();
        let table = self.table.clone();
        tx.push(Command::AddTable {
            table: table.clone(),
            comment: None,
        });
        let base = [
            ("prefilter", ChainType::Filter, Hook::Prerouting, -300),
            ("input", ChainType::Filter, Hook::Input, -500),
            ("forward", ChainType::Filter, Hook::Forward, -500),
            ("output", ChainType::Filter, Hook::Output, -300),
            ("postrouting", ChainType::Nat, Hook::Postrouting, 100),
        ];
        for (name, kind, hook, priority) in base {
            tx.push(Command::AddChain {
                table: table.clone(),
                name: name.into(),
                base: Some(BaseChain::new(kind, hook, priority, false)),
            });
            tx.push(Command::FlushChain {
                table: table.clone(),
                name: name.into(),
            });
        }
        tx.push(Command::AddChain {
            table: table.clone(),
            name: "from_jail".into(),
            base: None,
        });
        tx.push(Command::FlushChain {
            table: table.clone(),
            name: "from_jail".into(),
        });
        for (name, key, text) in [
            ("predispatch4", DataType::Ipv4, "type ipv4_addr : verdict;"),
            ("dispatch4", DataType::Ipv4, "type ipv4_addr : verdict;"),
            ("predispatch6", DataType::Ipv6, "type ipv6_addr : verdict;"),
            ("dispatch6", DataType::Ipv6, "type ipv6_addr : verdict;"),
        ] {
            tx.push(Command::AddSet {
                table: table.clone(),
                set: SetDecl::map(name, &[key], DataType::Verdict, text),
            });
        }
        let sets: [(&str, &[DataType], &str); 6] = [
            (
                "ident4",
                &[DataType::IfName, DataType::Ipv4],
                "type ifname . ipv4_addr;",
            ),
            (
                "ident6",
                &[DataType::IfName, DataType::Ipv6],
                "type ifname . ipv6_addr;",
            ),
            ("src4", &[DataType::Ipv4], "type ipv4_addr;"),
            ("src6", &[DataType::Ipv6], "type ipv6_addr;"),
            ("binding_fences", &[DataType::Mark], "type mark;"),
            ("binding_states", &[DataType::Mark], "type mark;"),
        ];
        for (name, key, text) in sets {
            tx.push(Command::AddSet {
                table: table.clone(),
                set: SetDecl::set(name, key, text),
            });
        }
        tx.push(Command::AddCounter {
            table: table.clone(),
            name: DENIED_DIALS.into(),
        });
        for command in self.install_rules().into_iter().chain(self.output()) {
            tx.push(command);
        }
        tx
    }

    /// The install after a refused one: the table deleted and installed again, atomically. It
    /// fails closed; recovery binds every live sandbox again.
    pub fn install_fresh(&self) -> Transaction {
        let mut tx = Transaction::new();
        tx.push(Command::AddTable {
            table: self.table.clone(),
            comment: None,
        });
        tx.push(Command::DeleteTable {
            table: self.table.clone(),
        });
        tx.append(self.install());
        tx
    }

    fn install_rules(&self) -> Vec<Command> {
        let w = self.uplink_wildcard();
        let families = [Family::V4, Family::V6];
        let mut out = Vec::new();
        // prefilter
        out.push(
            self.rule(
                "prefilter",
                RuleBuilder::new()
                    .iifname(&w, false)
                    .verdict(Verdict::Return)
                    .build(),
            ),
        );
        for family in families {
            out.push(
                self.rule(
                    "prefilter",
                    RuleBuilder::new()
                        .nfproto(family)
                        .iifname_saddr_in(family, &format!("ident{}", suffix(family)), false)
                        .verdict(Verdict::Drop)
                        .build(),
                ),
            );
        }
        for family in families {
            out.push(
                self.rule(
                    "prefilter",
                    RuleBuilder::new()
                        .nfproto(family)
                        .address_vmap(
                            AddressSource::PacketSource,
                            family,
                            &format!("predispatch{}", suffix(family)),
                        )
                        .build(),
                ),
            );
        }
        // from_jail
        out.push(
            self.rule(
                "from_jail",
                RuleBuilder::new()
                    .ct_state(CT_ESTABLISHED_RELATED, "established,related")
                    .verdict(Verdict::Accept)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "from_jail",
                RuleBuilder::new()
                    .l4proto(PROTO_ICMPV6, true)
                    .icmp_types(
                        true,
                        &[(135, "nd-neighbor-solicit"), (136, "nd-neighbor-advert")],
                        false,
                    )
                    .verdict(Verdict::Accept)
                    .build(),
            ),
        );
        out.push(self.rule(
            "from_jail",
            RuleBuilder::new().verdict(Verdict::Drop).build(),
        ));
        // input
        out.push(
            self.rule(
                "input",
                RuleBuilder::new()
                    .iifname(&w, true)
                    .verdict(Verdict::Jump("from_jail".into()))
                    .build(),
            ),
        );
        for family in families {
            out.push(
                self.rule(
                    "input",
                    RuleBuilder::new()
                        .nfproto(family)
                        .address_in_set(
                            AddressSource::PacketSource,
                            family,
                            &format!("src{}", suffix(family)),
                            true,
                        )
                        .verdict(Verdict::Drop)
                        .build(),
                ),
            );
        }
        for pool in &self.settings.pools {
            out.push(
                self.rule(
                    "input",
                    RuleBuilder::new()
                        .iifname(LOOPBACK, false)
                        .address_in(
                            AddressSource::PacketDestination,
                            pool.family(),
                            &[AddressRange::of(*pool)],
                            true,
                        )
                        .verdict(Verdict::Drop)
                        .build(),
                ),
            );
        }
        // forward
        for family in families {
            out.push(
                self.rule(
                    "forward",
                    RuleBuilder::new()
                        .oifname(&w, true)
                        .ct_state(CT_ESTABLISHED_RELATED, "established,related")
                        .ct_direction(CT_REPLY)
                        .nfproto(family)
                        .address_vmap(
                            AddressSource::PacketDestination,
                            family,
                            &format!("dispatch{}", suffix(family)),
                        )
                        .build(),
                ),
            );
        }
        out.push(
            self.rule(
                "forward",
                RuleBuilder::new()
                    .oifname(&w, true)
                    .verdict(Verdict::Drop)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "forward",
                RuleBuilder::new()
                    .iifname(&w, false)
                    .verdict(Verdict::Return)
                    .build(),
            ),
        );
        out.push(
            self.rule(
                "forward",
                RuleBuilder::new()
                    .ct_state(CT_INVALID_UNTRACKED, "invalid,untracked")
                    .verdict(Verdict::Drop)
                    .build(),
            ),
        );
        for prefix in self.settings.deny.nat64() {
            out.push(
                self.rule(
                    "forward",
                    RuleBuilder::new()
                        .address_in(
                            AddressSource::PacketDestination,
                            Family::V6,
                            &[AddressRange::of(prefix.cidr())],
                            true,
                        )
                        .verdict(Verdict::Drop)
                        .build(),
                ),
            );
        }
        for family in families {
            out.push(
                self.rule(
                    "forward",
                    RuleBuilder::new()
                        .nfproto(family)
                        .address_vmap(
                            AddressSource::PacketSource,
                            family,
                            &format!("dispatch{}", suffix(family)),
                        )
                        .build(),
                ),
            );
        }
        out.push(self.rule("forward", RuleBuilder::new().verdict(Verdict::Drop).build()));
        // postrouting
        out.push(
            self.rule(
                "postrouting",
                RuleBuilder::new()
                    .iifname(&w, false)
                    .verdict(Verdict::Return)
                    .build(),
            ),
        );
        for pool in &self.settings.pools {
            let masquerade = match pool.family() {
                Family::V4 => self.settings.masquerade_v4,
                Family::V6 => self.settings.masquerade_v6,
            };
            if !masquerade {
                continue;
            }
            let range = [AddressRange::of(*pool)];
            out.push(
                self.rule(
                    "postrouting",
                    RuleBuilder::new()
                        .address_in(AddressSource::PacketSource, pool.family(), &range, true)
                        .l4proto_in(&[PROTO_TCP, PROTO_ICMP, PROTO_ICMPV6], true)
                        .word("masquerade fully-random")
                        .expr(Expr::Masq {
                            flags: NAT_RANDOM_FULLY,
                        })
                        .build(),
                ),
            );
            out.push(
                self.rule(
                    "postrouting",
                    RuleBuilder::new()
                        .address_in(AddressSource::PacketSource, pool.family(), &range, true)
                        .word("masquerade")
                        .expr(Expr::Masq { flags: 0 })
                        .build(),
                ),
            );
        }
        out
    }

    /// What an egress worker may not reach whatever it judged: a second line behind its own
    /// verdict, which a fault of the worker does not cross. The first rule is all that the host's
    /// own packets pay. It holds no tenant's rule, and a worker of an older version meets the
    /// deny set of the node's present start here.
    fn output(&self) -> Vec<Command> {
        let settings = &self.settings;
        let mut rules = vec![
            RuleBuilder::new()
                .mark_masked(settings.marks.mask(), settings.marks.prefix(), false)
                .verdict(Verdict::Return),
        ];
        let resolver = settings.resolver;
        if settings.deny.denies(resolver.ip()) {
            let (family, address) = bits(resolver.ip());
            let only = AddressRange {
                family,
                first: address,
                last: address,
            };
            rules.push(
                RuleBuilder::new()
                    .address_in(AddressSource::PacketDestination, family, &[only], true)
                    .l4proto_in(&[PROTO_TCP, PROTO_UDP], true)
                    .destination_port(resolver.port())
                    .verdict(Verdict::Accept),
            );
        }
        for family in [Family::V4, Family::V6] {
            let denied = settings.deny.on_the_wire(family);
            let mut rule = RuleBuilder::new().address_in(
                AddressSource::PacketDestination,
                family,
                &denied,
                true,
            );
            // The servers of live mounts are on loopback. By its source and not by its
            // destination, or a wrong verdict would reach the servers of every sandbox.
            if family == Family::V4 {
                let forwards = [IpAddr::V4(FORWARD_SOURCE)];
                rule = rule.address_not_in_list(AddressSource::PacketSource, family, &forwards);
            }
            rules.push(rule.counted(DENIED_DIALS).verdict(Verdict::Drop));
        }
        let rules = rules.into_iter();
        rules
            .map(|rule| self.rule("output", rule.build()))
            .collect()
    }

    /// The three chains of a component document: its denies (`drop`), its allows as a
    /// restriction (`return`, then a final `drop`) and as a grant (`accept`). A rule that names a
    /// domain is left out: no packet carries domain evidence.
    pub fn component_chains(&self, policy: &CanonicalPolicy) -> Vec<Command> {
        let digest = policy.digest();
        let document = policy.document();
        let mut out = Vec::new();
        let chains = [
            (component_chain(digest, 'd'), Verdict::Drop),
            (component_chain(digest, 'r'), Verdict::Return),
            (component_chain(digest, 'g'), Verdict::Accept),
        ];
        for (name, _) in &chains {
            out.push(Command::AddChain {
                table: self.table.clone(),
                name: name.clone(),
                base: None,
            });
            out.push(Command::FlushChain {
                table: self.table.clone(),
                name: name.clone(),
            });
        }
        for rule in document.deny() {
            for compiled in compile_rule(rule, Verdict::Drop) {
                out.push(self.rule(&chains[0].0, compiled));
            }
        }
        for (name, verdict) in &chains[1..] {
            match document.allow().mode() {
                AllowMode::Unrestricted => {
                    out.push(self.rule(name, RuleBuilder::new().verdict(verdict.clone()).build()));
                }
                AllowMode::None => {}
                AllowMode::Rules => {
                    for rule in document.allow().rules() {
                        for compiled in compile_rule(rule, verdict.clone()) {
                            out.push(self.rule(name, compiled));
                        }
                    }
                }
            }
        }
        out.push(self.rule(
            &chains[1].0,
            RuleBuilder::new().verdict(Verdict::Drop).build(),
        ));
        out
    }

    /// The two chains of an effective digest.
    pub fn digest_chains(&self, binding: &Binding) -> Vec<Command> {
        let d = deny_chain(&binding.digest);
        let f = filter_chain(&binding.digest);
        let mut out = Vec::new();
        for name in [&d, &f] {
            out.push(Command::AddChain {
                table: self.table.clone(),
                name: name.clone(),
                base: None,
            });
            out.push(Command::FlushChain {
                table: self.table.clone(),
                name: name.clone(),
            });
        }
        for family in [Family::V4, Family::V6] {
            let ranges: Vec<AddressRange> = self.settings.deny.family(family).copied().collect();
            if ranges.is_empty() {
                continue;
            }
            out.push(
                self.rule(
                    &d,
                    RuleBuilder::new()
                        .address_in(AddressSource::PacketDestination, family, &ranges, true)
                        .verdict(Verdict::Drop)
                        .build(),
                ),
            );
            out.push(
                self.rule(
                    &f,
                    RuleBuilder::new()
                        .address_in(AddressSource::CtOriginalDestination, family, &ranges, true)
                        .verdict(Verdict::Drop)
                        .build(),
                ),
            );
        }
        for component in binding.components() {
            out.push(
                self.rule(
                    &f,
                    RuleBuilder::new()
                        .verdict(Verdict::Jump(component_chain(component.digest(), 'd')))
                        .build(),
                ),
            );
        }
        for restriction in &binding.restrictions {
            out.push(
                self.rule(
                    &f,
                    RuleBuilder::new()
                        .verdict(Verdict::Jump(component_chain(restriction.digest(), 'r')))
                        .build(),
                ),
            );
        }
        match &binding.grants {
            None => out.push(self.rule(&f, RuleBuilder::new().verdict(Verdict::Accept).build())),
            Some(grants) => {
                for grant in grants {
                    out.push(
                        self.rule(
                            &f,
                            RuleBuilder::new()
                                .verdict(Verdict::Jump(component_chain(grant.digest(), 'g')))
                                .build(),
                        ),
                    );
                }
                out.push(self.rule(&f, RuleBuilder::new().verdict(Verdict::Drop).build()));
            }
        }
        out
    }

    /// A binding's elements: for each transit address, its predispatch and dispatch verdicts,
    /// its identity on the uplink, and its source entry.
    pub fn binding_elements(
        &self,
        generation: &SlotGeneration,
        digest: &PolicyDigest,
    ) -> Vec<Command> {
        let uplink = self.settings.names.uplink_root();
        let mut out = Vec::new();
        for address in generation.transit() {
            let family = match address {
                IpAddr::V4(_) => Family::V4,
                IpAddr::V6(_) => Family::V6,
            };
            let key = address_value(address);
            for (map, chain) in [
                ("predispatch", deny_chain(digest)),
                ("dispatch", filter_chain(digest)),
            ] {
                out.push(Command::AddElements {
                    table: self.table.clone(),
                    set: format!("{map}{}", suffix(family)),
                    items: vec![Item::entry(
                        key.clone(),
                        ElementData::Verdict(Verdict::Jump(chain)),
                    )],
                });
            }
            out.push(Command::AddElements {
                table: self.table.clone(),
                set: format!("ident{}", suffix(family)),
                items: vec![Item::key(ident_value(&uplink, address))],
            });
            out.push(Command::AddElements {
                table: self.table.clone(),
                set: format!("src{}", suffix(family)),
                items: vec![Item::key(key)],
            });
        }
        out
    }

    /// The removal of a binding's elements by key, and its evidence; an absent element is no
    /// error.
    pub fn unbind_elements(&self, generation: &SlotGeneration) -> Vec<Command> {
        let uplink = self.settings.names.uplink_root();
        let mut out = Vec::new();
        for address in generation.transit() {
            let family = match address {
                IpAddr::V4(_) => Family::V4,
                IpAddr::V6(_) => Family::V6,
            };
            let key = address_value(address);
            for set in ["predispatch", "dispatch", "src"] {
                out.push(Command::DestroyElements {
                    table: self.table.clone(),
                    set: format!("{set}{}", suffix(family)),
                    items: vec![Item::key(key.clone())],
                });
            }
            out.push(Command::DestroyElements {
                table: self.table.clone(),
                set: format!("ident{}", suffix(family)),
                items: vec![Item::key(ident_value(&uplink, address))],
            });
        }
        for set in ["binding_fences", "binding_states"] {
            out.push(Command::DestroyElements {
                table: self.table.clone(),
                set: set.into(),
                items: vec![Item::key(Value::mark(generation.mark().get()))],
            });
        }
        out
    }

    /// Plans a bind. The elements alone go first where this process wrote the digest's chains;
    /// a refusal (or chains not written) sends the full transaction.
    pub fn plan_bind(&self, binding: &Binding) -> BindPlan {
        let elements = self.binding_elements(&binding.generation, &binding.digest);
        let written = self.digests.contains_key(&binding.digest);
        let mut full = Transaction::new();
        for component in binding.components() {
            // After a refusal of the elements alone, every chain goes once more.
            if written || !self.components.contains(component.digest()) {
                for command in self.component_chains(component) {
                    full.push(command);
                }
            }
        }
        for command in self.digest_chains(binding) {
            full.push(command);
        }
        for command in &elements {
            full.push(command.clone());
        }
        BindPlan {
            elements: written.then(|| {
                let mut tx = Transaction::new();
                for command in elements {
                    tx.push(command);
                }
                tx
            }),
            full,
        }
    }

    /// Records a bind the kernel applied.
    pub fn bound(&mut self, binding: &Binding) {
        for component in binding.components() {
            self.components.insert(*component.digest());
        }
        let state = self
            .digests
            .entry(binding.digest)
            .or_insert_with(|| DigestState {
                components: binding
                    .components()
                    .iter()
                    .map(|policy| *policy.digest())
                    .collect(),
                bindings: 0,
            });
        state.bindings += 1;
        self.idle.retain(|digest| *digest != binding.digest);
        let mark = binding.generation.mark();
        if let Some((_, previous)) = self
            .bindings
            .insert(mark, (binding.generation, binding.digest))
        {
            self.release_digest(previous);
        }
    }

    /// Unbinds a generation: the removal of its elements, and the chain deletions of digests
    /// that fell out of the idle window, each a transaction of its own (a refusal is ignored:
    /// the kernel refuses a chain an element still jumps to).
    pub fn unbind(&mut self, generation: &SlotGeneration) -> (Transaction, Vec<Transaction>) {
        let mut tx = Transaction::new();
        for command in self.unbind_elements(generation) {
            tx.push(command);
        }
        let mut deletions = Vec::new();
        if let Some((_, digest)) = self.bindings.remove(&generation.mark()) {
            deletions = self.release_digest(digest);
        }
        (tx, deletions)
    }

    fn release_digest(&mut self, digest: PolicyDigest) -> Vec<Transaction> {
        let Some(state) = self.digests.get_mut(&digest) else {
            return Vec::new();
        };
        state.bindings = state.bindings.saturating_sub(1);
        if state.bindings > 0 {
            return Vec::new();
        }
        self.idle.push_back(digest);
        let mut out = Vec::new();
        while self.idle.len() > IDLE_DIGESTS {
            let Some(old) = self.idle.pop_front() else {
                break;
            };
            out.extend(self.delete_digest(old));
        }
        out
    }

    fn delete_digest(&mut self, digest: PolicyDigest) -> Vec<Transaction> {
        let Some(state) = self.digests.remove(&digest) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for chain in [filter_chain(&digest), deny_chain(&digest)] {
            out.push(self.delete_chain(chain));
        }
        let still: HashSet<PolicyDigest> = self
            .digests
            .values()
            .flat_map(|other| other.components.iter().copied())
            .collect();
        for component in state.components {
            if !still.contains(&component) && self.components.remove(&component) {
                for suffix in ['d', 'r', 'g'] {
                    out.push(self.delete_chain(component_chain(&component, suffix)));
                }
            }
        }
        out
    }

    fn delete_chain(&self, name: String) -> Transaction {
        let mut tx = Transaction::new();
        tx.push(Command::DeleteChain {
            table: self.table.clone(),
            name,
        });
        tx
    }

    /// The seal at start, one transaction: the chains of every live binding written again, the
    /// maps and identity sets flushed (not the evidence sets), every live binding's elements
    /// added. Records the bindings.
    pub fn seal(&mut self, live: &[Binding]) -> Transaction {
        let mut tx = Transaction::new();
        let mut components = HashSet::new();
        let mut digests = HashSet::new();
        for binding in live {
            for component in binding.components() {
                if components.insert(*component.digest()) {
                    for command in self.component_chains(component) {
                        tx.push(command);
                    }
                }
            }
            if digests.insert(binding.digest) {
                for command in self.digest_chains(binding) {
                    tx.push(command);
                }
            }
        }
        for (name, map) in [
            ("predispatch4", true),
            ("predispatch6", true),
            ("dispatch4", true),
            ("dispatch6", true),
            ("ident4", false),
            ("ident6", false),
            ("src4", false),
            ("src6", false),
        ] {
            tx.push(Command::FlushSet {
                table: self.table.clone(),
                name: name.into(),
                map,
            });
        }
        for binding in live {
            for command in self.binding_elements(&binding.generation, &binding.digest) {
                tx.push(command);
            }
        }
        self.components.clear();
        self.digests.clear();
        self.bindings.clear();
        self.idle.clear();
        for binding in live {
            self.bound(binding);
        }
        tx
    }

    /// The sweep of chains at start, given every chain of the table: each `hold_` chain, then
    /// each digest chain no live binding names (longest name first), then each component chain
    /// no live binding names. One transaction each; a refusal is ignored.
    pub fn sweep_chains<'a>(&self, chains: impl IntoIterator<Item = &'a str>) -> Vec<Transaction> {
        let live_digests: HashSet<String> = self.digests.keys().map(digest_hex).collect();
        let live_components: HashSet<String> = self.components.iter().map(digest_hex).collect();
        let mut holds = Vec::new();
        let mut digest_chains = Vec::new();
        let mut component_chains = Vec::new();
        for chain in chains {
            if chain.starts_with("hold_") {
                holds.push(chain.to_string());
            } else if let Some(hex) = digest_chain_hex(chain) {
                if !live_digests.contains(hex) {
                    digest_chains.push(chain.to_string());
                }
            } else if let Some(hex) = component_chain_hex(chain)
                && !live_components.contains(hex)
            {
                component_chains.push(chain.to_string());
            }
        }
        digest_chains.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        holds
            .into_iter()
            .chain(digest_chains)
            .chain(component_chains)
            .map(|chain| self.delete_chain(chain))
            .collect()
    }

    /// The purge of generations a failed release left, [`PURGE_BATCH`] a transaction.
    pub fn purge(&self, generations: &[SlotGeneration]) -> Vec<Transaction> {
        generations
            .chunks(PURGE_BATCH)
            .map(|chunk| {
                let mut tx = Transaction::new();
                for generation in chunk {
                    for command in self.unbind_elements(generation) {
                        tx.push(command);
                    }
                }
                tx
            })
            .collect()
    }

    /// A live update's stage: the new digest's chains where absent, a hold chain that jumps to
    /// them so no release deletes them meanwhile, and the evidence `staged`.
    pub fn stage(&self, binding: &Binding, serial: u64, evidence: &Evidence) -> Transaction {
        let mut tx = Transaction::new();
        if !self.digests.contains_key(&binding.digest) {
            for component in binding.components() {
                if !self.components.contains(component.digest()) {
                    for command in self.component_chains(component) {
                        tx.push(command);
                    }
                }
            }
            for command in self.digest_chains(binding) {
                tx.push(command);
            }
        }
        let hold = hold_chain(binding.generation.mark(), serial);
        tx.push(Command::AddChain {
            table: self.table.clone(),
            name: hold.clone(),
            base: None,
        });
        tx.push(Command::FlushChain {
            table: self.table.clone(),
            name: hold.clone(),
        });
        for chain in [deny_chain(&binding.digest), filter_chain(&binding.digest)] {
            tx.push(self.rule(
                &hold,
                RuleBuilder::new().verdict(Verdict::Jump(chain)).build(),
            ));
        }
        for command in self.evidence(binding.generation.mark(), evidence) {
            tx.push(command);
        }
        tx
    }

    /// The release of a live update's hold chain.
    pub fn drop_hold(&self, generation: GenerationMark, serial: u64) -> Transaction {
        let mut tx = Transaction::new();
        tx.push(Command::DestroyChain {
            table: self.table.clone(),
            name: hold_chain(generation, serial),
        });
        tx
    }

    /// The commit of a live update in the root, one transaction: the old dispatch and identity
    /// elements destroyed and the new ones added, the old mark destroyed and the new one added
    /// in the claim table's `open` set, and the evidence `committed`.
    pub fn commit_update(
        &self,
        claim: &TableRef,
        next: &Binding,
        previous_mark: AdmissionMark,
        evidence: &Evidence,
    ) -> Transaction {
        let mut tx = Transaction::new();
        for command in self.unbind_elements(&next.generation) {
            if let Command::DestroyElements { set, .. } = &command
                && set.starts_with("binding_")
            {
                continue;
            }
            tx.push(command);
        }
        for command in self.binding_elements(&next.generation, &next.digest) {
            tx.push(command);
        }
        tx.push(Command::DestroyElements {
            table: claim.clone(),
            set: "open".into(),
            items: vec![Item::key(Value::mark(previous_mark.get()))],
        });
        tx.push(Command::AddElements {
            table: claim.clone(),
            set: "open".into(),
            items: vec![Item::key(Value::mark(evidence.mark.get()))],
        });
        for command in self.evidence(next.generation.mark(), evidence) {
            tx.push(command);
        }
        tx
    }

    /// The evidence elements, each written destroy-then-add, never by a flush of the set.
    pub fn evidence(&self, generation: GenerationMark, evidence: &Evidence) -> Vec<Command> {
        let mut out = Vec::new();
        for (set, comment) in [
            ("binding_fences", evidence.fence_comment()),
            ("binding_states", evidence.state_comment()),
        ] {
            out.push(Command::DestroyElements {
                table: self.table.clone(),
                set: set.into(),
                items: vec![Item::key(Value::mark(generation.get()))],
            });
            out.push(Command::AddElements {
                table: self.table.clone(),
                set: set.into(),
                items: vec![Item::Key {
                    key: Value::mark(generation.get()),
                    data: None,
                    comment: Some(comment),
                }],
            });
        }
        out
    }

    /// A live update's close, one transaction: every mark of `marks` destroyed in the claim
    /// table's `open` set, the hold chain released, and the evidence `closed`.
    pub fn close_update(
        &self,
        claim: &TableRef,
        generation: GenerationMark,
        marks: &[AdmissionMark],
        serial: u64,
        evidence: &Evidence,
    ) -> Transaction {
        let mut tx = Transaction::new();
        for mark in marks {
            tx.push(Command::DestroyElements {
                table: claim.clone(),
                set: "open".into(),
                items: vec![Item::key(Value::mark(mark.get()))],
            });
        }
        tx.push(Command::DestroyChain {
            table: self.table.clone(),
            name: hold_chain(generation, serial),
        });
        for command in self.evidence(generation, evidence) {
            tx.push(command);
        }
        tx
    }

    /// The undo of a live update the kernel never committed, one transaction: the next mark
    /// destroyed in the claim table's `open` set, the hold chain released, and the evidence
    /// written back as `restored` states the binding that stands.
    pub fn abandon_update(
        &self,
        claim: &TableRef,
        generation: GenerationMark,
        next: AdmissionMark,
        serial: u64,
        restored: &Evidence,
    ) -> Transaction {
        let mut tx = Transaction::new();
        tx.push(Command::DestroyElements {
            table: claim.clone(),
            set: "open".into(),
            items: vec![Item::key(Value::mark(next.get()))],
        });
        tx.push(Command::DestroyChain {
            table: self.table.clone(),
            name: hold_chain(generation, serial),
        });
        for command in self.evidence(generation, restored) {
            tx.push(command);
        }
        tx
    }

    /// Whether a digest's chains are written in this process.
    pub fn written(&self, digest: &PolicyDigest) -> bool {
        self.digests.contains_key(digest)
    }

    /// The digests whose chains are written.
    pub fn digests(&self) -> impl Iterator<Item = &PolicyDigest> {
        self.digests.keys()
    }
}

/// The evidence of `generation`, whose elements of the `binding_fences` and `binding_states`
/// sets `element` looks up by set and key; `None` where either is absent or does not parse.
pub fn read_evidence<E>(
    generation: GenerationMark,
    range: crate::marks::MarkRange,
    mut element: impl FnMut(
        &'static str,
        &[u8],
    ) -> std::result::Result<Option<crate::nft::model::DumpedElement>, E>,
) -> std::result::Result<Option<Evidence>, E> {
    let key = Value::mark(generation.get()).bytes;
    let mut comment = |set| Ok(element(set, &key)?.and_then(|element| element.comment));
    let (Some(fence), Some(state)) = (comment("binding_fences")?, comment("binding_states")?)
    else {
        return Ok(None);
    };
    Ok(Evidence::parse(&fence, &state, range))
}

fn suffix(family: Family) -> char {
    match family {
        Family::V4 => '4',
        Family::V6 => '6',
    }
}

fn address_value(address: IpAddr) -> Value {
    Value::new(address_bytes(address), address.to_string())
}

fn ident_value(uplink: &IfName, address: IpAddr) -> Value {
    let mut bytes = uplink.key().to_vec();
    bytes.extend_from_slice(&address_bytes(address));
    Value::new(bytes, format!("\"{uplink}\" . {address}"))
}

fn digest_chain_hex(chain: &str) -> Option<&str> {
    let rest = chain
        .strip_prefix("d_")
        .or_else(|| chain.strip_prefix("f_"))?;
    let (hex, tail) = rest.split_at_checked(64)?;
    let suffix_ok = tail.is_empty()
        || tail
            .strip_prefix("_a")
            .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()));
    (is_hex(hex) && suffix_ok).then_some(hex)
}

fn component_chain_hex(chain: &str) -> Option<&str> {
    let rest = chain.strip_prefix("c_")?;
    let (hex, tail) = rest.split_at_checked(64)?;
    (is_hex(hex) && matches!(tail, "_d" | "_r" | "_g")).then_some(hex)
}

fn is_hex(text: &str) -> bool {
    text.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Compiles one rule of a document: nothing for a rule that names a domain; otherwise one rule
/// for each family its networks hold, matching the original protocol, the original
/// destination and ports.
pub fn compile_rule(rule: &MatchRule, verdict: Verdict) -> Vec<Rule> {
    if rule.has_domains() {
        return Vec::new();
    }
    let proto = match rule.transport() {
        Transport::Any => None,
        Transport::Tcp => Some(PROTO_TCP),
        Transport::Udp => Some(PROTO_UDP),
        Transport::Icmp => Some(PROTO_ICMP),
        Transport::Icmpv6 => Some(PROTO_ICMPV6),
    };
    let mut out = Vec::new();
    for family in [Family::V4, Family::V6] {
        if (proto == Some(PROTO_ICMP) && family == Family::V6)
            || (proto == Some(PROTO_ICMPV6) && family == Family::V4)
        {
            continue;
        }
        let ranges: Vec<AddressRange> = rule
            .cidrs()
            .iter()
            .filter(|cidr| cidr.family() == family)
            .map(|cidr| AddressRange::of(*cidr))
            .collect();
        if ranges.is_empty() {
            continue;
        }
        let mut builder = RuleBuilder::new();
        if let Some(proto) = proto {
            builder = builder.ct_original_protocol(proto);
        }
        builder = builder.address_in(
            AddressSource::CtOriginalDestination,
            family,
            &crate::deny::merge(ranges),
            true,
        );
        if !rule.ports().is_empty() {
            builder = builder.ct_original_ports(rule.ports());
        }
        out.push(builder.verdict(verdict.clone()).build());
    }
    out
}

#[cfg(test)]
#[path = "policy.test.rs"]
mod tests;
