//! The kernel as the native network drives it: the slots' TAPs in the hub, the hub's and the
//! root namespace's nf_tables transactions, the sweep's dumps and deletes, and the hub's
//! namespace descriptor each `Admit` carries.
//!
//! [`HubKernel`] is the seam every decision is tested through; the host's is built at start over
//! the hub the node makes or finds (Linux only). Every kernel change is a netlink request the
//! node sends itself: no slot's build, recycle, release or sweep starts a program.

use std::fmt::Debug;
use std::net::IpAddr;
use std::os::fd::OwnedFd;

use agentrun_error::BoxError;
use agentrun_net::nft::model::{DumpedElement, TableRef, Transaction};
use agentrun_net::{
    EpochProof, HubLook, IfName, LinkCounters, MarkRange, Purge, Purged, Refusal, SweepPass,
    Trimmed,
};

/// A slot's TAP queue: the descriptor that made the TAP, held for the slot's whole life.
pub trait SlotQueue: Send + Sync + Debug {
    /// The TAP's index in the hub.
    fn index(&self) -> u32;
    /// A copy of the queue to lend one VMM.
    fn lend(&self) -> Result<OwnedFd, BoxError>;
    /// A recycle: drops what waits on the queue and sets its header size and offloads again.
    fn reset(&self) -> Result<(), BoxError>;
    /// Removes the TAP, then closes the queue.
    fn destroy(self: Box<Self>) -> Result<(), BoxError>;
    /// Holds `queue`, a copy taken back from the VMM the queue was lent to, where this slot
    /// holds none yet; answers whether it was kept. A slot that holds its queue drops the copy.
    fn take_back(&self, queue: OwnedFd) -> Result<bool, BoxError> {
        drop(queue);
        Ok(false)
    }
}

/// The kernel of the hub and the root namespace.
pub trait HubKernel: Send + Sync + Debug {
    /// Makes a slot's TAP in the hub with `mtu`, keeping the queue that made it.
    fn make_tap(&self, name: &IfName, mtu: u32) -> Result<Box<dyn SlotQueue>, BoxError>;
    /// Attaches to the TAP of a slot taken over at a restart.
    fn attach_tap(&self, name: &IfName) -> Result<Box<dyn SlotQueue>, BoxError>;
    /// Finds the TAP of a held slot taken over at a restart by its name, attaching nothing: a
    /// VMM that outlived the restart may still hold its one queue. The queue attaches at its
    /// first need (the run's next lend, or the slot's recycle, once that VMM is gone); with none
    /// attached the TAP is destroyed by its index.
    fn find_tap(&self, name: &IfName) -> Result<Box<dyn SlotQueue>, BoxError>;
    /// Applies one transaction to the hub's tables.
    fn hub(&self, transaction: &Transaction, what: &'static str) -> Result<(), BoxError>;
    /// Applies one transaction to the root namespace's tables (the policy and claim tables).
    fn root(&self, transaction: &Transaction, what: &'static str) -> Result<(), BoxError>;
    /// The names of the hub's links.
    fn links(&self) -> Result<Vec<IfName>, BoxError>;
    /// Deletes the conntrack entries `purge` names, the hub's and the root's, those of the
    /// `uplink` addresses kept. Answers how many went.
    fn purge(&self, purge: &Purge, uplink: &[IpAddr]) -> Result<Purged, BoxError>;
    /// Deletes what a sweep pass's generations left: the hub's sockets and conntrack entries,
    /// then the root's conntrack entries from their transit addresses. Answers what the kernel
    /// refused to delete; everything else of the pass is gone.
    fn sweep(&self, pass: &SweepPass) -> Result<Vec<Refusal>, BoxError>;
    /// How full the hub's connection tracking table is and whose new flows were refused: three
    /// requests that walk no table, over a socket kept for them.
    fn look(&self) -> Result<HubLook, BoxError>;
    /// Takes `excess` entries that carry no connection from the hub's table, those of the guests
    /// that hold the most: seconds for millions of entries, over sockets kept for it.
    fn trim(&self, excess: u64) -> Result<Trimmed, BoxError>;
    /// A copy of the hub's namespace descriptor.
    fn hub_namespace(&self) -> Result<OwnedFd, BoxError>;
    /// The counters of the TAP `name` of the hub now, as the host counts them: read on the
    /// calling thread, entering no namespace.
    fn tap_counters(&self, name: &IfName) -> Result<LinkCounters, BoxError>;
    /// The element of `set` in the root namespace's `table` whose key is `key`, with its
    /// comment: what a live update's evidence is read back from.
    fn root_element(
        &self,
        table: &TableRef,
        set: &str,
        key: &[u8],
    ) -> Result<Option<DumpedElement>, BoxError>;
    /// The proof that nothing of the epoch of `range` is left: in the root namespace and in the
    /// hub, the TCP connections whose mark lies in `range` destroyed, then every TCP and UDP
    /// socket of the range still there listed.
    fn epoch_sockets(&self, range: MarkRange) -> Result<EpochProof, BoxError>;
}

#[cfg(target_os = "linux")]
pub use linux::LinuxHub;

#[cfg(target_os = "linux")]
mod linux {
    use std::net::IpAddr;
    use std::os::fd::OwnedFd;
    use std::sync::Arc;

    use agentrun_error::BoxError;
    use agentrun_net::nft::model::{TableRef, Transaction};
    use agentrun_net::sys::{HubThreads, NetNamespace, NetlinkQuery, NfSocket, TapQueue};
    use agentrun_net::{
        HubLook, HubPlan, HubTables, IfName, JoinedSocket, LinkCounters, LinkView, Purge, Purged,
        Refusal, SweepPass, Trimmed,
    };

    use super::{HubKernel, SlotQueue};

    fn boxed(error: agentrun_net::NetError) -> BoxError {
        BoxError::new(error)
    }

    /// The host's hub: its namespace, the kept threads that work in it, and a netfilter socket
    /// for each of the hub and the root namespace. Each socket joins the transactions waiting for
    /// it: they go to the kernel as one batch, not each alone under the socket's lock.
    pub struct LinuxHub {
        hub: Arc<NetNamespace>,
        threads: Arc<HubThreads>,
        hub_tables: JoinedSocket<NfSocket>,
        root_tables: JoinedSocket<NfSocket>,
        /// The hub's links, taken at the first read of a TAP's counters.
        links: parking_lot::Mutex<Option<Arc<LinkView>>>,
        /// The socket of the looks at the hub. A socket that failed is closed and made again at
        /// the next use; a close waits for the hub's nf_tables lock, so none is closed that works.
        looks: parking_lot::Mutex<Option<NetlinkQuery>>,
        /// The socket of the looks at the policy table's counters, kept likewise.
        root_looks: parking_lot::Mutex<Option<NetlinkQuery>>,
        policy_table: TableRef,
        /// The sockets of a trim: one dumps while the other deletes.
        trims: parking_lot::Mutex<Option<(NetlinkQuery, NetlinkQuery)>>,
        /// The sockets of a sweep: the hub's for its connections and for its table, and the root
        /// namespace's for its table.
        sweeps: parking_lot::Mutex<Option<(NetlinkQuery, NetlinkQuery, NetlinkQuery)>>,
    }

    impl std::fmt::Debug for LinuxHub {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("LinuxHub")
                .field("hub", &self.hub.identity())
                .finish_non_exhaustive()
        }
    }

    impl LinuxHub {
        /// Makes the hub at the first start, and ensures it over what is there at every later
        /// one: its settings, links, routes and base tables, every slot's elements kept.
        pub fn ensure(plan: &HubPlan, tables: &HubTables) -> Result<LinuxHub, BoxError> {
            let hub = Arc::new(agentrun_net::sys::ensure_hub(plan, tables).map_err(boxed)?);
            let path = format!("{}/{}", crate::topology::NETNS_DIR, plan.names.hub());
            let threads = Arc::new(HubThreads::new(Arc::clone(&hub)));
            let destroys = threads
                .run(agentrun_net::sys::destroys_sockets)
                .map_err(boxed)?;
            match destroys {
                Ok(true) => {}
                Ok(false) => tracing::error!(
                    "this kernel destroys no socket (it is built without CONFIG_INET_DIAG_DESTROY): once a guest's TCP connection outlives its slot, no sweep ends and no network address is given out again"
                ),
                Err(error) => {
                    tracing::warn!(%error, "it was not learnt whether this kernel destroys a socket");
                }
            }
            Ok(LinuxHub {
                threads,
                hub_tables: JoinedSocket::new(
                    NfSocket::hub(path, hub.identity()),
                    "the hub's tables",
                ),
                root_tables: JoinedSocket::new(NfSocket::root(), "the root namespace's tables"),
                links: parking_lot::Mutex::new(None),
                looks: parking_lot::Mutex::new(None),
                root_looks: parking_lot::Mutex::new(None),
                policy_table: TableRef::inet(plan.names.policy_table()),
                trims: parking_lot::Mutex::new(None),
                sweeps: parking_lot::Mutex::new(None),
                hub,
            })
        }
    }

    impl LinuxHub {
        /// A netfilter socket of the hub, usable from any thread.
        fn query(&self) -> Result<NetlinkQuery, BoxError> {
            self.threads
                .run(NetlinkQuery::conntrack)
                .map_err(boxed)?
                .map_err(boxed)
        }
    }

    /// Runs `job` over the kept sockets of `kept`, made where there are none; where the job fails
    /// they are closed, on a thread of its own.
    fn over_kept<S: Send + 'static, T>(
        kept: &parking_lot::Mutex<Option<S>>,
        make: impl FnOnce() -> Result<S, BoxError>,
        job: impl FnOnce(&mut S) -> Result<T, agentrun_net::NetError>,
    ) -> Result<T, BoxError> {
        let mut kept = kept.lock();
        let mut sockets = match kept.take() {
            Some(sockets) => sockets,
            None => make()?,
        };
        match job(&mut sockets) {
            Ok(done) => {
                *kept = Some(sockets);
                Ok(done)
            }
            Err(error) => {
                agentrun_net::close_aside(sockets);
                Err(boxed(error))
            }
        }
    }

    /// Counts a change of `table` that the kernel or its socket refused.
    fn told<T>(
        table: agentrun_net::ConnectionTable,
        done: Result<T, agentrun_net::NetError>,
    ) -> Result<T, BoxError> {
        done.map_err(|error| {
            agentrun_net::NET_METRICS.refused_transaction(table);
            boxed(error)
        })
    }

    /// A TAP queue whose removal runs in the hub.
    #[derive(Debug)]
    struct HubTap {
        queue: TapQueue,
        threads: Arc<HubThreads>,
    }

    impl SlotQueue for HubTap {
        fn index(&self) -> u32 {
            self.queue.index()
        }

        fn lend(&self) -> Result<OwnedFd, BoxError> {
            self.queue.lend().map_err(boxed)
        }

        fn reset(&self) -> Result<(), BoxError> {
            self.queue.drain().map_err(boxed)?;
            self.queue.reset().map_err(boxed)
        }

        fn destroy(self: Box<Self>) -> Result<(), BoxError> {
            let HubTap { queue, threads } = *self;
            threads
                .run(move || queue.destroy())
                .map_err(boxed)?
                .map_err(boxed)
        }
    }

    /// A held slot's TAP found by its name at a restart: its queue is a copy taken back from the
    /// adopted VMM, or attached at the first need.
    #[derive(Debug)]
    struct HeldTap {
        name: IfName,
        index: u32,
        queue: parking_lot::Mutex<Option<TapQueue>>,
        threads: Arc<HubThreads>,
    }

    impl HeldTap {
        /// Runs `work` on the queue, attaching it first where no queue is attached yet.
        fn with_queue<T>(
            &self,
            work: impl FnOnce(&TapQueue) -> Result<T, BoxError>,
        ) -> Result<T, BoxError> {
            let mut queue = self.queue.lock();
            if queue.is_none() {
                let name = self.name.clone();
                let attached = self
                    .threads
                    .run(move || TapQueue::attach(&name))
                    .map_err(boxed)?
                    .map_err(boxed)?;
                *queue = Some(attached);
            }
            match queue.as_ref() {
                Some(queue) => work(queue),
                None => Err(BoxError::new(crate::DaemonError::refused(
                    "a held slot's queue is not attached".to_owned(),
                ))),
            }
        }
    }

    impl SlotQueue for HeldTap {
        fn index(&self) -> u32 {
            self.index
        }

        fn lend(&self) -> Result<OwnedFd, BoxError> {
            self.with_queue(|queue| queue.lend().map_err(boxed))
        }

        fn reset(&self) -> Result<(), BoxError> {
            self.with_queue(|queue| {
                queue.drain().map_err(boxed)?;
                queue.reset().map_err(boxed)
            })
        }

        fn take_back(&self, taken: OwnedFd) -> Result<bool, BoxError> {
            let mut queue = self.queue.lock();
            if queue.is_some() {
                return Ok(false);
            }
            // The kernel reads the copy's TAP back from the descriptor wherever it is asked, so
            // no hub thread is needed.
            let held = TapQueue::taken_back(&self.name, self.index, taken).map_err(boxed)?;
            *queue = Some(held);
            Ok(true)
        }

        fn destroy(self: Box<Self>) -> Result<(), BoxError> {
            let HeldTap {
                index,
                queue,
                threads,
                ..
            } = *self;
            let queue = queue.into_inner();
            threads
                .run(move || match queue {
                    Some(queue) => queue.destroy(),
                    None => TapQueue::destroy_index(index),
                })
                .map_err(boxed)?
                .map_err(boxed)
        }
    }

    impl LinuxHub {
        /// The view of the hub's links. The hub stays the same namespace while this process
        /// lives, so one view serves every read.
        fn link_view(&self) -> Result<Arc<LinkView>, BoxError> {
            let mut links = self.links.lock();
            if let Some(view) = links.as_ref() {
                return Ok(Arc::clone(view));
            }
            let view = self
                .threads
                .run(LinkView::of_current_namespace)
                .map_err(boxed)?
                .map_err(boxed)?;
            let view = Arc::new(view);
            *links = Some(Arc::clone(&view));
            Ok(view)
        }
    }

    impl HubKernel for LinuxHub {
        fn tap_counters(&self, name: &IfName) -> Result<LinkCounters, BoxError> {
            self.link_view()?.counters(name).map_err(boxed)
        }

        fn make_tap(&self, name: &IfName, mtu: u32) -> Result<Box<dyn SlotQueue>, BoxError> {
            let name = name.clone();
            let queue = self
                .threads
                .run(move || TapQueue::create(&name, mtu))
                .map_err(boxed)?
                .map_err(boxed)?;
            Ok(Box::new(HubTap {
                queue,
                threads: Arc::clone(&self.threads),
            }))
        }

        fn attach_tap(&self, name: &IfName) -> Result<Box<dyn SlotQueue>, BoxError> {
            let name = name.clone();
            let queue = self
                .threads
                .run(move || TapQueue::attach(&name))
                .map_err(boxed)?
                .map_err(boxed)?;
            Ok(Box::new(HubTap {
                queue,
                threads: Arc::clone(&self.threads),
            }))
        }

        fn find_tap(&self, name: &IfName) -> Result<Box<dyn SlotQueue>, BoxError> {
            let found = name.clone();
            let index = self
                .threads
                .run(move || TapQueue::find(&found))
                .map_err(boxed)?
                .map_err(boxed)?;
            Ok(Box::new(HeldTap {
                name: name.clone(),
                index,
                queue: parking_lot::Mutex::new(None),
                threads: Arc::clone(&self.threads),
            }))
        }

        fn hub(&self, transaction: &Transaction, what: &'static str) -> Result<(), BoxError> {
            let done = self.hub_tables.apply_as(transaction, what);
            told(agentrun_net::ConnectionTable::Hub, done)
        }

        fn root(&self, transaction: &Transaction, what: &'static str) -> Result<(), BoxError> {
            let done = self.root_tables.apply_as(transaction, what);
            told(agentrun_net::ConnectionTable::Root, done)
        }

        fn links(&self) -> Result<Vec<IfName>, BoxError> {
            self.link_view()?.names().map_err(boxed)
        }

        fn purge(&self, purge: &Purge, uplink: &[IpAddr]) -> Result<Purged, BoxError> {
            let owned = purge.clone();
            let mut purged = self
                .threads
                .run(move || agentrun_net::sys::purge_hub(&owned))
                .map_err(boxed)?
                .map_err(boxed)?;
            let root = agentrun_net::sys::purge_root(purge, uplink).map_err(boxed)?;
            purged.deleted += root.deleted;
            purged.refused.extend(root.refused);
            Ok(purged)
        }

        fn look(&self) -> Result<HubLook, BoxError> {
            let look = over_kept(&self.looks, || self.query(), agentrun_net::look_at_hub)?;
            let denied = over_kept(
                &self.root_looks,
                || NetlinkQuery::conntrack().map_err(boxed),
                |query| query.counters(&self.policy_table),
            );
            let denied = match denied {
                Ok(counters) => counters.into_iter(),
                Err(error) => {
                    tracing::debug!(%error, "the policy table's counters were not read");
                    Vec::new().into_iter()
                }
            };
            Ok(HubLook {
                root_entries: agentrun_net::sys::conntrack_entries(),
                denied_dials: denied
                    .filter(|(name, _)| name == agentrun_net::DENIED_DIALS)
                    .map(|(_, packets)| packets)
                    .next(),
                ..look
            })
        }

        fn trim(&self, excess: u64) -> Result<Trimmed, BoxError> {
            over_kept(
                &self.trims,
                || Ok((self.query()?, self.query()?)),
                |(dumps, deletes)| agentrun_net::trim_hub(dumps, deletes, excess),
            )
        }

        fn sweep(&self, pass: &SweepPass) -> Result<Vec<Refusal>, BoxError> {
            // Kept over the passes: a pass that opened and closed its sockets held up every
            // create of the node for each close, a few times a second in a burst of kills.
            let make = || {
                let diag = self.threads.run(NetlinkQuery::sock_diag).map_err(boxed)?;
                let root = NetlinkQuery::conntrack().map_err(boxed)?;
                Ok((diag.map_err(boxed)?, self.query()?, root))
            };
            let entries = self.threads.run(agentrun_net::sys::conntrack_entries);
            let entries = entries.map_err(boxed)?.unwrap_or(0);
            over_kept(&self.sweeps, make, |(diag, hub, root)| {
                let mut refused = agentrun_net::sys::sweep_hub(diag, hub, pass)?;
                refused.extend(agentrun_net::sys::sweep_root(root, pass, entries)?);
                Ok(refused)
            })
        }

        fn root_element(
            &self,
            table: &agentrun_net::nft::model::TableRef,
            set: &str,
            key: &[u8],
        ) -> Result<Option<agentrun_net::nft::model::DumpedElement>, BoxError> {
            over_kept(
                &self.root_looks,
                || NetlinkQuery::conntrack().map_err(boxed),
                |query| query.element(table, set, key),
            )
        }

        fn epoch_sockets(
            &self,
            range: agentrun_net::MarkRange,
        ) -> Result<agentrun_net::EpochProof, BoxError> {
            // Only sockets marked within the range are the epoch's, in the hub as on the host:
            // a socket outside it (another range's, a server the node runs) is never cut.
            let marks = agentrun_net::host_marks(range);
            let host = agentrun_net::sys::sweep_epoch_sockets(Some(marks)).map_err(boxed)?;
            let hub = self
                .threads
                .run(move || agentrun_net::sys::sweep_epoch_sockets(Some(marks)))
                .map_err(boxed)?
                .map_err(boxed)?;
            Ok(agentrun_net::EpochProof { host, hub })
        }

        fn hub_namespace(&self) -> Result<OwnedFd, BoxError> {
            rustix::io::fcntl_dupfd_cloexec(self.hub.fd(), 0).map_err(|errno| {
                BoxError::new(crate::DaemonError::io(
                    "copy the hub's namespace descriptor",
                    crate::topology::NETNS_DIR,
                    std::io::Error::from(errno),
                ))
            })
        }
    }
}
