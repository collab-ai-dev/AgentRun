//! The proof of a host before a node makes anything on it: in a network namespace of its own,
//! which no path names and which goes with the proof, the kernel is asked for all that the hub,
//! a slot and the sweep ask of it later, with the node's own requests.

use crate::error::Result;

/// What the kernel answered.
#[derive(Debug)]
pub struct NetworkProof {
    /// Whether nf_tables destroys the elements of a set, those that are not there included.
    pub destroys: Result<()>,
    /// Whether the hub, a slot's TAP, elements and gate, and a sweep's pass are made and undone.
    pub builds: Result<()>,
}

/// Proves the network of `plan` with the hub's `tables`. Needs Linux and root.
#[cfg(not(target_os = "linux"))]
pub fn prove_network(
    _plan: &crate::plan::HubPlan,
    _tables: &crate::hub::HubTables,
) -> Result<NetworkProof> {
    crate::error::UnsupportedSnafu {
        what: "network namespaces",
    }
    .fail()
}

#[cfg(target_os = "linux")]
pub use linux::prove_network;

#[cfg(target_os = "linux")]
mod linux {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use agentrun_rtnl::NetlinkSocket;
    use snafu::ResultExt;

    use super::NetworkProof;
    use crate::error::{Result, RtnlSnafu};
    use crate::exchange::{apply_alone, link_named};
    use crate::hub::{HubTables, SlotElements};
    use crate::ipam::SlotGeneration;
    use crate::links::{FwmarkRule, LinkSetup, NewDummy};
    use crate::marks::{MarkRange, Zone};
    use crate::names::{IfName, LOOPBACK, STEER};
    use crate::nft::model::{Command, DataType, Item, SetDecl, TableRef, Transaction, Value};
    use crate::plan::{HubPlan, TPROXY_RULE_PRIORITY};
    use crate::sweep::SweepPass;
    use crate::sys::{
        NetNamespace, NetlinkQuery, NfSocket, TapQueue, kernel_has_ipv6, sweep_hub, write_sysctl,
    };

    /// The TAP of the proof, alone in its namespace.
    const TAP: &str = "proof0";
    /// The table and the set of the proof of the destroy.
    const PROOF: &str = "proof";

    pub fn prove_network(plan: &HubPlan, tables: &HubTables) -> Result<NetworkProof> {
        plan.check_kernel(kernel_has_ipv6())?;
        let scratch = NetNamespace::scratch()?;
        scratch.run(|| {
            let mut nf = NfSocket::root();
            NetworkProof {
                destroys: destroys(&mut nf),
                builds: builds(plan, tables, &mut nf),
            }
        })
    }

    fn destroys(nf: &mut NfSocket) -> Result<()> {
        let table = TableRef::inet(PROOF);
        let mut all = Transaction::new();
        all.push(Command::AddTable {
            table: table.clone(),
            comment: None,
        });
        all.push(Command::AddSet {
            table: table.clone(),
            set: SetDecl::set(PROOF, &[DataType::Mark], "type mark;"),
        });
        all.push(Command::AddElements {
            table: table.clone(),
            set: PROOF.into(),
            items: vec![Item::key(Value::mark(1))],
        });
        // The second was never there: a delete of it would refuse the whole.
        all.push(Command::DestroyElements {
            table,
            set: PROOF.into(),
            items: vec![Item::key(Value::mark(1)), Item::key(Value::mark(2))],
        });
        apply_alone(nf, &all, "a set element's destroy (Linux 6.3)")
    }

    fn builds(plan: &HubPlan, tables: &HubTables, nf: &mut NfSocket) -> Result<()> {
        plan.hub_sysctls(kernel_has_ipv6())
            .iter()
            .try_for_each(write_sysctl)?;
        let mut rtnl = NetlinkSocket::open().context(RtnlSnafu)?;
        rtnl.execute(&NewDummy {
            name: &IfName::new(STEER)?,
            mtu: plan.mtu,
        })
        .context(RtnlSnafu)?;
        for name in [LOOPBACK, STEER] {
            let index = link_named(&mut rtnl, name)?.unwrap_or(1);
            rtnl.execute(&LinkSetup {
                index,
                mac: None,
                mtu: None,
                up: true,
            })
            .context(RtnlSnafu)?;
        }
        for (v6, mark, table) in plan.tproxy_rules() {
            rtnl.execute(&FwmarkRule {
                v6,
                priority: TPROXY_RULE_PRIORITY,
                mark,
                mask: u32::MAX,
                table,
            })
            .context(RtnlSnafu)?;
        }
        apply_alone(nf, &tables.install(), "the hub's tables")?;
        plan.conntrack_sysctls().iter().try_for_each(write_sysctl)?;
        let queue = TapQueue::create(&IfName::new(TAP)?, plan.tap())?;
        // Of a slot nobody has: its addresses are for documents.
        let slot = SlotElements {
            tap: queue.name().clone(),
            index: queue.index(),
            generation: SlotGeneration {
                zone: Zone::new(1)?,
                subnet: 1,
                transit_v4: plan.ipv4.map(|_| Ipv4Addr::new(192, 0, 2, 1)),
                transit_v6: plan
                    .ipv6
                    .map(|_| Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1)),
            },
        };
        apply_alone(nf, &tables.build(&slot), "a slot's elements")?;
        if let Some(gate) = MarkRange::DEFAULT.mark(1) {
            let open = tables.open(gate, slot.generation.mark(), Some(1));
            apply_alone(nf, &open, "a slot's gate")?;
            let shut = tables.close(gate, slot.generation.mark());
            apply_alone(nf, &shut, "a slot's gate")?;
        }
        apply_alone(nf, &tables.destroy_slot(&slot), "a slot's destroy")?;
        queue.destroy()?;
        sweep_hub(
            &mut NetlinkQuery::sock_diag()?,
            &mut NetlinkQuery::conntrack()?,
            &SweepPass::new(vec![slot.generation]),
        )
        .map(drop)
    }
}
