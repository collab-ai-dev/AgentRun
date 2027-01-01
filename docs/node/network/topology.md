# Network topology

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The hub namespace, slots and slot generations, host-wide names, building, adopting, releasing and recycling a slot, the slot stock, the TAP queue a slot holds, the sweep of retired generations, restart takeover, host requirements and measured costs |
| Owner area | node |
| Depends on | [node/network/README.md](README.md), [vmm/jail.md](../../vmm/jail.md), [node/network/enforcement.md](enforcement.md) |

## The hub

A node has **one hub**: one network namespace that holds the TAP of every guest of the node. The hub
joins the root namespace by one veth pair, the **uplink**. The root namespace holds one link of the
node, the uplink's root end, made once: no slot's build, recycle or removal changes a link, an address
or a route there, and the host's udev hears no uevent of a TAP in the hub.

| Object | Value |
|---|---|
| Hub | `arhub-<tag>`. Made at the control process's first start and ensured at every later start over what is there (settings, links, routes, base tables), keeping every slot's elements. It holds the TAPs, the uplink's hub end, the steer device and the listener addresses, and nothing else |
| Uplink | Root end `av<tag>0000000000` (MAC `02:53:42:00:00:03`), hub end `hup` (MAC `02:53:42:00:00:04`), one queue each, made with their MTU. In the first transit subnet of each family the root end holds the first address and the hub end the second (`nodad` for IPv6); each end holds the other as a permanent neighbour. Before the root end comes up it gets `addr_gen_mode=1`, `accept_dad=0` and `router_solicitations=0`, or `disable_ipv6=1` where the profile has no IPv6, so it announces no link-local address and takes no router's advertisement |
| Routes | In the hub: the default route via the root end's address on the uplink; each guest address as a `/32` and a `/128` to `steer0` (every reply to a guest goes through the steer device to its slot's TAP); each transit pool to `steer0`. In the root namespace: each transit pool via the hub end's address |
| An earlier configuration | A start removes from the uplink's two ends and the steer device every address and every route of the node's own that the configuration does not name any more, so a pool that an operator gives up is the site's again. An address on any other link stays |
| Steer device | `steer0`, a dummy device with no ARP. The hub routes every packet for a guest to it; its `netdev` egress chain writes the gateway and guest MACs and forwards the frame to the TAP of the packet's generation mark (map `steer`) |
| Guest link | Fixed per node and snapshot ABI: an IPv4 /30 and an IPv6 /126; the guest has the first usable address, the gateway the second. **Every guest of the node has the same addresses** |
| Gateway MAC | `02:53:42:00:00:01`; every TAP presents it, so a restored guest's neighbour cache stays valid; the guest holds its gateway under it as a permanent neighbour |
| Guest MAC | `02:53:42:00:00:02`, given to the NIC on a cold boot and recorded with the guest link in a snapshot's description ([below](#the-guest-link-of-a-snapshot)) |
| TAP | `at<tag><10 hex>` in the hub, made with the virtio header, its MTU, the gateway MAC and its up state in one request, no queueing discipline of the kernel's, and **no address** (an address is an `rtnl` change that costs more with each link of the hub). Of a hub with IPv6 it loses the route of every multicast address that the kernel gives it as it comes up: the kernel inserts each beside those of all other TAPs, so each build would cost more with every TAP that keeps its own, and only a router's solicitation and its answer go by one. A node whose guests solicit a router (Android's, without IPv4) keeps it |
| Listener addresses | The hub's loopback holds `192.0.0.8` and `100::1` (a discard-only prefix). Every generation's listeners are on them, on the port of its zone; no packet with either address leaves the hub, so every node uses the same two; a transit pool or guest link that holds either is refused |
| Guest protocols | After defragmentation, TCP, UDP and ICMP for IPv4 and TCP, UDP and ICMPv6 for IPv6; every other transport is dropped |
| Translation | The hub SNATs the guest's address to its generation's transit address (`snat4`, `snat6` by generation mark); for what its own stack takes of the guest, so two guests with the same address and port stay apart. Nothing is translated on the host, where no packet of a guest arrives but those of a [trusted direct route](enforcement.md#trusted-direct-routes) |
| Neighbours | The hub resolves no guest: the steer device keeps one entry per guest address, shared by every slot, and the uplink's two entries are permanent. A slot counts no entry against the host's neighbour limits |
| Guest configuration | `agentrun_net_v1_*` kernel arguments on a fresh boot only, applied by the guest agent's network init ([contracts/guest-wire.md](../../contracts/guest-wire.md#boot-arguments)) |
| Settings | Written before anything in the hub is addressed or up; every link takes them from `default`. IPv4: forwarding, `arp_ignore` 2, `arp_accept` 0, no redirects or source routes, `rp_filter` 0 (the slot chain checks the source instead), the kernel's ICMP limits off and `fwmark_reflect` on (the hub limits each generation itself). IPv4 also `send_redirects=0` and `icmp_ratemask=0`; IPv6 `accept_ra`, `accept_redirects`, `accept_source_route` and `accept_dad` 0, `router_solicitations` 0, `addr_gen_mode=1` (no link-local address on any link of the hub: without it each TAP would take an automatic address and run duplicate address detection, an `rtnl` change per TAP) and `icmp.ratemask=0`. A hub whose profile carries no IPv6 has `disable_ipv6` on `all` and `default` before any link is made |

### The guest link of a snapshot

A guest configures its NIC once, at its boot: its addresses, its MTU and its gateway, as a permanent neighbour, then stay in its
memory. On a node of another link it would run with no network, and nothing would say why. So the link is part of what a
snapshot is restored by:

- The VM's description names it with the NIC: the guest's MAC, the MTU, the gateway's MAC, and for each family the address, its
  prefix and the gateway. A guest that its node tells the link at every start (Windows, macOS) keeps none, and only its MAC is
  compared. The resolver is not compared: the hub answers a guest's port 53 whatever address it asks.
- A restore compares it with the node's before it takes a slot or a VMM process, and refuses a difference (`unsupported`) with the
  part named. A resume from the disks alone boots a new guest, which takes the node's link.
- Its **name** is 16 hex digits of a SHA-256 over those parts. A node states the capability `guest-link.<name>`, and a snapshot's
  restore format carries the name (`guest_link`), so placement chooses no node that would refuse. Where no live node gives the
  link, the start is refused at once (`snapshot_not_restorable`).

A cell whose nodes have two MTUs or two guest subnets is therefore two groups for its snapshots, and a change of either strands
the snapshots taken before it: they resume again on a node with the old value. A move of a running sandbox asks for a node of its
own node's link, whether or not it has a NIC.

## Slots

A **slot** is one guest's TAP in the hub. It serves one **slot generation** at a time:

| Part of a generation | Value |
|---|---|
| Conntrack zone | Unique on the node |
| Generation mark | A mark derived from the zone, outside the admission marks |
| Transit addresses | One IPv4 /31 and one IPv6 /126 from the transit pools, of which the generation uses the second address of each |
| Listener port | The port of its listeners, which is its zone |

IPAM hands the four out together and takes them back together, after the sweep. **Every element of a
tenancy, in the hub and in the claim table, is keyed by its generation or by an admission's mark.** The transit pools hold room
for the generations that wait for the sweep and then for the reuse delay, beside the live slots, the
stocked slots and the uplink. Both families track the same count of subnets, the smaller of what the smaller pool offers and
`max_network_slots` + the pooled jails (the process pool's high watermark plus the jail stock's) + 1 (the uplink) +
512 × the seconds a released subnet is held (the sweep's 10 s plus the 30 s of `REUSE_DELAY`), and never more than 2^20. Zones run
from 1 to 65,535 from a round-robin cursor; zone 0 is the uplink's.

### Names

Host-wide names derive from `node.node_id`, stable across restarts, so a restarted daemon finds the hub
its live guests are in and the table their marks are open in.

| Name | Form |
|---|---|
| Policy table | `ar_policy_<node id>` |
| Claim table | `ar_marks_<node id>` |
| Hub | `arhub-<tag>`; the tag is three base-36 characters hashed from the node ID |
| Uplink's root end | `av<tag>0000000000` |
| TAP | `at<tag><10 hex>`: for a stocked slot hashed from its stock name, for a create's own slot from the sandbox ID and generation |
| Empty namespace of every VMM | `ariso-<tag>` ([vmm/jail.md](../../vmm/jail.md#network-namespace)) |

The node refuses to start beside another node's table that derives the same tag: each wildcard would
drop the other node's traffic. Two nodes on one host have two hubs, two uplinks and two tables.

## Build, adopt and release

1. A refill worker of the slot stock reserves a generation and **builds** a slot: the TAP, its link
settings, and one nf_tables transaction of its TAP's mark and zone and its generation's elements. It
keeps the descriptor that made the TAP as the slot's queue. The TAP is made with `IFF_TUN_EXCL`, so the kernel itself
refuses a name that a link has. It is made to stay (`TUNSETPERSIST`) by the build's last step: what fails before leaves no
TAP, since the descriptor closes. The TAP gets the discipline `noqueue`: a packet goes straight to the queue the VMM reads, where the kernel's
default keeps a second one before it, with a lock and a timer of its own for each guest. The takeover at a restart lists the hub's
links once, with their indexes, from a sysfs of the hub, which takes no `rtnl`. **Refills yield to starts**: they build
one slot at a time while a start runs and for 100 ms after the last, unless the stock is
below its urgent floor (a sixteenth of the low watermark, 1 to 64): a TAP's build takes `rtnl`, which is one lock for the
whole host (`scripts/trace-rtnl.sh` names who holds it and who waits; the stock itself is the answer of `GET /v1/network`).
A start counts from its begin
to its end, however it ends: a create, a resume, a rollback, a take of frozen stock and the restore a restarted node makes; a build of warm
stock is none. **The stock makes way for 5 s at most** where starts follow each other with no quiet 100 ms between them: a busy
node has one nearly always, and slots would neither be built nor destroyed as they should. A build
is slow only above 20 ms and four times the fast baseline (which drifts a sixty-fourth of the difference
toward each slower build): a slow build sets the allowed builds to half of those running (at least 1) and
holds new builds back for its lateness; every other build raises the allowance by one. The stock's
depths are measured: a stock of 64 answered only 462 and 548 of a burst of 1,000 restores, 1,024 answered
998 (M-46).

2. A create claims a pooled slot with its pooled VMM process; without one it takes a slot from the stock
and its VMM is spawned for it; a node with no stock builds the create's own slot.

3. The control process lends the VMM a copy of the slot's queue, and writes nothing. A pooled process was born with
the queue of its slot.

4. Before a guest runs, its network is open: the process records the run's admission `open`, with the slot it is on, in one
write that permits nothing by itself. It then hands the admission to the slot's egress worker, opens the host's gate, and in
one transaction of the hub binds the slot (its generation goes into the interception set of the policy's profile) and opens
the hub's gates ([enforcement.md](enforcement.md#open-and-close)).

5. On **release**, it closes the admission once, before the VMM is stopped, and passes that close to the
release, which removes the sandbox's elements and hands the slot back to the stock. A slot the
release destroys instead (no stock, a failed hand-back) is destroyed only after the VMM has exited.
A pause runs this step behind its answer ([enforcement.md](enforcement.md#the-release-behind-a-pause)).

6. A released slot is ready once its egress worker says its admission is retired and every VMM lent its queue
for the run has exited, a VMM adopted at a restart among them: a kill does not wait for the exit, and a VMM
that is still exiting holds a copy of the queue. The engine tells the network each VMM it launches or adopts
and each one's exit, by the VMM and its run, so an exit counts only against its own run's slot; a start that
launched no VMM holds nothing back
([decisions/open-questions-node.md](../../decisions/open-questions-node.md#taking-a-held-slot-over-at-a-restart)).
The run of a slot taken over at a restart may have an admission this process never heard of: where recovery did
not name it, nobody can say that it is retired, and the slot is destroyed.
The release is bookkeeping, done by the commit that ends the run: it asks the kernel nothing. What the hub still holds
of the run, its interception among it, goes in the transaction of the slot's recycle or destruction.
A refill worker destroys a slot that is not ready within 5 s, and the oldest released slot while more
than the larger of the high watermark and 64 wait. A row that pauses releases its run's slot, except where
the run's VM is held stopped for a handoff
([lifecycle/migration.md](../../lifecycle/migration.md#5-the-stop-and-hold-before-commit)): its VMM does not exit, so the slot
would be destroyed under a guest that may run on. That run keeps its slot until its VM runs again or ends.
**A release names its run**: a resume may claim before the release of the paused run is looked at, and that
claim gives the earlier slot back itself. The late release then changes nothing of the new run, neither its
slot nor its binding. A late close of an earlier run's admission cuts that admission's own mark, and leaves the gate
of the run after it open.
**Only a VM's start claims a slot.** Its VMM is born with the queue of that slot, so another would serve nobody: an
admission or a binding of a run that lost its slot is refused, and a guest whose checkpoint has no NIC has neither.

7. A refill worker **recycles** a ready slot into a stock below its high watermark, and destroys it
otherwise.

8. A recycle and a destroy retire the slot's generation; IPAM gives its zone and addresses out again only
after the sweep, and its addresses only after `REUSE_DELAY` more.

A destroy removes the TAP's mark and zone and its generation's elements in one transaction, then the TAP,
and closes the queue: one detach under `rtnl`. A TAP that is not removed is no slot's any more: its zone and addresses go
to the sweep, and it is removed again 1, 10 and then every 60 s. A step that panics ends like one that failed, and its
thread goes on. Every slot the stock does not keep waits in a queue that
the refill workers destroy from one at a time, 100 ms apart, and not while a start runs or
within 100 ms of the last (5 s at most, as the refills), unless more than 256 wait.

### The slot stock

| Setting | Default | Meaning |
|---|---|---|
| `pool.slot.low_watermark` | 1,024 | Slots the refill builds up to: the target of a quiet node |
| `pool.slot.high_watermark` | 2,048 | Slots the stock keeps, and the most its target grows to |
| `pool.slot.refill_workers` | 8 | Build, attach, recycle and destroy; 1 to 64. Measured: 1, 8 and 64 workers built 392, 2,242 and 2,111 slots a second beside 256 slots, so 8 is the peak (M-47): a build holds the kernel's one lock for links, and more workers only wait for it |
| `pool.slot.inline_builds` | 8 | Creates that may build their own slot at once; 1 to 64 |

| Event | Effect on the target |
|---|---|
| A create finds no ready slot | One more, up to the high watermark |
| The VMM process pool's refill takes a slot | None; the process pool grows its own target |
| No take for 300 s | Back to the low watermark; ready slots past it are destroyed, oldest first |

**The target says what the refill builds; the high watermark says what the stock keeps.** A slot that comes back past the target stays,
since the next create needs it: a node whose creates and releases keep pace builds and destroys nothing. A start that gets a pooled
process with its slot is a take as well; a slot that the process pool gives back unused is none. The first 300 s begin when the workers of the process
start, so the slots a restart takes over stay as long.

**Who waits for the stock waits for an event.** A worker with nothing to do sleeps until a slot is taken, comes back or is to
be destroyed; of the workers that sleep, one alone wakes for what time brings (a pace, a pause, a slot that is late). A create
is woken by the slot or the permit it can use, one create for each. An idle stock costs no wakeup.

The stock serves a create with a ready slot at once, unless as many creates wait already as slots are ready: those came
first. A create that finds none waits for the first of: a
slot a refill stocks, or an inline build permit. One whose own build failed waits on, and builds again after 100 ms. A create
that gets neither by its deadline is `unavailable`, and the answer names what failed last; so is, at once, one that finds the
address pools spent with nothing on its way back, or a node that may not make a TAP. A resume waits 10 s. What the stock holds idle never passes its high watermark, and falls to the low one on a quiet node.

## The TAP queue

**A slot holds its TAP's queue for its whole life, and its VMM inherits a copy outside the hub.** No VMM
enters the hub or opens its TAP by name.

| When | What the node does | `rtnl` |
|---|---|---|
| Build | Make the TAP with the virtio header; keep the descriptor that made it, attached; set the header size and the offloads a VMM's device offers | The build's own and two short holds |
| Start | The VMM runs in the node's empty namespace and inherits a copy at descriptor 3, after the node drops what waits on the queue. Firecracker's NIC names it `fd:3`; Cloud Hypervisor receives its copy over its API socket. A Cloud Hypervisor restore states that the queue is its owner's, so its device sends no TUN command but an offload change ([vmm/cloud-hypervisor.md](../../vmm/cloud-hypervisor.md)); a Cloud Hypervisor cold boot adds the device to a booting VM, which sends the TUN commands of attaching a queue | Firecracker and a Cloud Hypervisor restore: none where the guest acknowledges at least the offloads the node set. A Cloud Hypervisor cold boot: one short hold for each TUN command |
| Exit | The VMM's copy closes; the slot keeps the file open | None |
| Recycle | One hub transaction moves the TAP's mark and zone and every element to the new generation's keys; drain the queue after setting `O_NONBLOCK` again; set the header size and offloads again | Two short holds |
| Destroy | The TAP goes, then the queue closes | One hold, paced |

No recycle step walks a table: no conntrack dump and no socket count. A step that fails destroys the slot
and retires both generations. A slot whose VMM outlived a restart of the control process holds the copy of its
queue the new process took back from that VMM ([restart](#restart)): the VMM's exit detaches nothing and the
recycle attaches nothing, as for any other slot. Only a slot with no copy taken back holds no queue of the new
process: the VMM's exit detaches the queue, and the run's next lend or the recycle attaches to its TAP again
first, once that VMM is gone.

## The sweep

A thread of the control process deletes what retired generations left in the kernel, many generations a
pass:

1. The hub's TCP sockets on their listeners' ports, in any state, in one dump per family (a `TIME_WAIT`
would otherwise meet the first connection a later generation of the port takes from a guest of the same
address and source port).

2. The hub's conntrack entries of their zones, in one dump of the hub's table.

Before both, the pass removes what may be left of the **dirty** generations, those of which a recycle or a destruction failed,
that had a live update, or whose slot an earlier process held: their elements in the hub, and the evidence of their live
updates in the claim table. An element that still stood would let a late packet make another entry. Of every other generation
the recycle's or the destruction's own transaction removed all of it, so nothing is asked for again.
These go 16 generations a transaction: a pass of thousands in one batch outgrows the netlink socket's buffer and would fail
whole, every pass after it larger still. A chunk that fails is tried again in halves, down to the generation that
fails by itself; after 25 failed transactions the pass leaves the rest to the next one.

The host's own conntrack table holds entries of guests only where the node has
[trusted direct routes](enforcement.md#trusted-direct-routes). Each leads from an entry of the hub that went out by the uplink, so the pass
asks the host to delete those of the hub's entries it found. One that stays is logged and holds nothing back: the hub knows no
flow of it, so it carries nothing and ends by its own timeout.

Then IPAM releases them. A pass runs when 64 generations wait, when the oldest has waited 10 s, or at once
when an allocation finds the pool spent while generations wait.

Deletes go to the kernel 64 in a datagram, each acknowledged by itself, and a pass goes on past one that is
refused. An object leads to what it belongs to: a hub socket to a generation by its port, a hub entry by the
zone in its original tuple (the hub's rules set the zone of that direction alone).

| What happened | What the pass does |
|---|---|
| An object of some generations is refused, or their elements are not removed, while other generations go through | Those are **set apart**: their zones and addresses stay held, and all that is set apart is swept in one pass of its own every 10 s until the kernel lets go. Every other generation is released |
| Nothing goes through, a dump fails, or the kernel refuses for a reason of the host's (`EPERM`, or `EOPNOTSUPP` from a socket's destroy) | Nothing is set apart. Every generation waits, and the next pass comes 1 s later, then 2, 4, 8 and at most 10 s |
| The pass did not come to a generation | It goes first in the next pass, a second later |

`agentrun_native_sweep_waiting` counts the subnets that wait, those in a pass or set apart included,
`agentrun_native_sweep_waiting_seconds` how long the oldest waits (under 11 s on a sound node), and
`agentrun_native_sweep_apart` what is set apart; the log names the zones.

**The sockets of a pass stay open.** The kernel closes a bound netfilter socket, one that only asks questions included, under the
lock that every change of the namespace's rules takes, and waits there until it destroyed what earlier changes removed. So no
thread that a create waits for closes one: the sweep, the looks and the trims keep theirs, and one that failed is closed on a
thread of its own.

Every conntrack dump walks the host's whole hash table under a ctnetlink lock that
every node of the host takes, so the executor coalesces the deletes asked while one dump runs into the next
dump, and one dump answers for both families. The IPv4 sources of one dump share a dump of the whole table or take a filtered dump each, whichever
is cheaper in walked buckets. Every dump walks the buckets and passes over the entries that are not its answer (an entry costs
5 buckets to pass over, 96 to return): with W = buckets + 5 × the hub's entries, the shared dump is taken when
W + 96 × entries is below sources × (W + 5 × entries). From 20 sources on that is always so, which decides where the table's
shape cannot be read. Linux 6.8 inverts the IPv6 address match of a filtered dump, so an IPv6 source is found by a dump of the
whole table and the executor checks each entry's source itself before it deletes it.

## Restart

A control process that stops destroys no slot, stocked or held by a run: it leaves each slot in the hub and
records its generation, its plan digest and what is to be done with it in `<system_dir>/slot-stock.json`, with where its
pools go on. It records once no start runs, nothing is given out any more and its stocked VMM processes ended: those gave
their slots back, so the next process finds the queue of every stocked slot free. The
next process reads the record once, removes it, and takes the slots over before it reclaims those of earlier
processes:

1. It holds each slot's generation again before it takes the slot.

2. It takes a stocked slot as it is, up to the high watermark, and recycles a released one, where the record's plan digest
matches its own build plan. A held slot stays its run's whatever its plan: the guest goes on. One of another plan is
destroyed when its run ends.

3. It queues the other slots for paced destruction, a held slot no run takes again among them: a VMM may
still hold its queue, so it is never stocked.

4. It attaches nothing itself. The refill workers attach to the TAP of each stocked slot, whose queue the stopping process's
exit closed, beside the starts, which are served as slots become ready; a queue that another process still holds is tried
again, and after three tries the slot is destroyed. The TAP of a held slot is left alone: the VMM that outlived the stop
holds its one queue.

5. Recovery adopts each VMM that outlived the stop and takes a copy of each TAP queue back from it through its
pidfd ([vmm/README.md](../../vmm/README.md#discovery-and-adoption)); the run's slot keeps the copy the kernel
reports attached to its own TAP. The adopted VMM counts among the VMMs the slot's release waits for, its exit
detaches nothing, and the slot's recycle attaches nothing.

A control process that is killed records nothing. The next one takes the slot of each guest that runs on from the
admission record of its run ([enforcement.md](enforcement.md#open-and-close)), which names the slot, its TAP, its
generation and its plan digest, by the same steps; a run whose row is paused, being killed or ended holds none. The
killed process's stock is reclaimed, not taken over, and the refill builds another. Warm stock whose egress is
withheld has no admission, so its slot goes with the stock: recovery ends such a stock, whose guest no later slot
would reach, and its refill builds another.

The hub's seal at start already holds the binding of every guest that outlived
the stop, so its traffic is not cut while recovery takes inventory. A binding is live there where the store
records the run running with its admission open, the run's own slot was taken over, and the node holds the
policy's content. A run whose policy was being updated is left out: which digest its kernel holds is decided
when recovery settles the update, and it stays denied until then. One whose commit an earlier recovery proved is bound
like the rest.

The reclamation at start removes every TAP of the node's prefix that no record and no stock accounts for, at the
pace and after the slots queued for destruction; the seal at start makes the hub's elements exactly those of the live
and stocked slots, so such a TAP carries nothing meanwhile. The purge destroys the hub's listeners on every
port that no held generation accounts for, then the conntrack entries of every such zone: an egress worker that outlived the
control process may listen still for a run that ended, and would serve the next guest of the port as the one before. Its accept
loops end with a warning.
It ends before any generation is given out, whose port and zone they would meet. An entry the kernel does not
delete does not stop the start: the zone it names is set apart as after a sweep, and comes back once a later
pass deletes the entry. Where the purge cannot tell what is left (a dump that fails, `EPERM`), it is tried again after 100
and after 500 ms, and then the start is refused.

## Host requirements

| Requirement | Check |
|---|---|
| nf_tables that destroy elements (Linux 6.3; the node as a whole needs a later one: [vmm/host-qualification.md](../../vmm/host-qualification.md#supported-hosts)), `/dev/net/tun`, the forwarding sysctls of the profile's families | The host probe at start |
| With [trusted direct routes](enforcement.md#trusted-direct-routes): the host forwards the selectors' families, and no chain of another program drops what is forwarded, unless its table names the uplink | A warning at start and from `--doctor`, and the node has no direct route until its next start: a packet passes every chain of the forward hook, so the drop policy of another table (Docker's) ends a guest's direct traffic, whatever the node's own chain accepts. The line names the rules that let it through |
| `ip_nonlocal_bind` of the profile's families is 0 | The network process refuses to start otherwise: it asks the kernel whether the node holds an address by binding it |
| The neighbour table's hard limit (`gc_thresh3`) holds 1,024 entries of the host's own per family | Refused below. A slot adds none: the hub's few are permanent, which the limits leave out; a warning below the soft limit (`gc_thresh2`). The shipped sysctl file sets `gc_thresh1/2/3` to 4,096 / 16,384 / 32,768 for IPv4 and 4,096 / 65,536 / 131,072 for IPv6 (not measured); `gc_thresh1` stays low so the kernel collects stale entries |
| `nf_conntrack_max` holds 512 entries for each network slot (at most 2,097,152), and `tcp_tw_reuse` is 1 | A warning at start and from `--doctor`; `--setup-host` sets both ([operations/units-and-manifests.md](../../operations/units-and-manifests.md#host-setup)) |
| `net.ipv4.ping_group_range` holds the group of the network account | A warning where it names no group, at start and from `--doctor`, and one by a worker that may open no ping socket; `--setup-host` sets it. Without it no guest's ping to an address beyond the gateway is answered; all else works |
| A kernel built with `CONFIG_INET_DIAG_DESTROY` | The sweep destroys the TCP sockets a retired generation left. Without it a pass that meets one fails, and no address or zone is given out again; the start asks the kernel once and logs an error |
| The hub's sysctls | `ip_unprivileged_port_start=0` (zone ports can be below 1024), `net.core.somaxconn` 4,096 (the workers' listeners' backlog), `nf_conntrack_tcp_loose=1` (a segment of a connection the hub does not know is answered with a reset and does not go into silence: what ends a resumed guest's old connections) and the fragment limits of [enforcement.md](enforcement.md#the-hubs-packet-path). A refused one stops the start, and the error names the setting and the value |
| A kernel that runs IPv6, for a profile that carries it | Refused before anything is made, naming the boot parameter `ipv6.disable=1`. An IPv4-only profile runs on a kernel without IPv6: it writes no IPv6 setting there |
| No route of another's overlaps the node's address pools, another node's uplink among them: each node of a host has pools of its own | Refused, with the route and its link; a node whose guests may still run starts and logs it. Its own routes to pools it has no more are removed |

The start proves all of it once in a network namespace that goes with the proof
([vmm/host-qualification.md](../../vmm/host-qualification.md#how-a-feature-is-decided)), then lists the host's tables and routes; it
starts no program. The nodes of one host start one at a time, under a lock in `/run/agentrun-host`: a start that waits for another's
says so after a second and is refused after 60. `agentrund --setup-host` sets the limits and installs the files of a host
([operations/units-and-manifests.md](../../operations/units-and-manifests.md#host-setup)).

## Costs

| Quantity | Value |
|---|---|
| A slot's build | Beside 4,096 slots 3,036 a second at one worker, 3,889 at 8, 3,645 at 64 and 2,753 at 256 (M-397). The 2.5 ms and the 1,481 to 2,242 a second of M-10 are of a build that asked for the TAP's name before it was made, for which the kernel starts `modprobe` twice (2.1 to 2.2 ms), and whose TAP had a queueing discipline and a multicast route; this build has none of the three |
| A recycle | One transaction, 0.079 ms at one worker at both scales; 12,411 to 27,837 a second |
| Kernel memory of a slot (TAP and elements) | About 116 KB |
| One sweep pass | One dump of the hub's table: 37 to 46 ms for 1 to 512 zones beside 40,960 entries |
| udev CPU per uplink-like link made and removed, with the rule | 2.1 to 3.0 ms, against 7.5 ms without |

Evidence (sandbox-lab): every row is a measurement on a shared lab host, an upper bound
([provenance.md](../../provenance.md#measurements), M-10 and M-397).
