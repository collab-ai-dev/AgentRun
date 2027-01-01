# Network enforcement

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The kernel rulesets that judge a guest's traffic: the hub's elements and packet path, the node's policy table, the deny set, how a policy is represented on a node, admissions and marks, the claim and the mark ledger, open and close, the release behind a pause, epoch retirement, live policy updates, and what a trusted direct route must hold to |
| Owner area | node |
| Depends on | [node/network/topology.md](topology.md), [contracts/api/network-policies.md](../../contracts/api/network-policies.md), [node/store.md](../store.md) |

## Kernel enforcement

Three rulesets hold a guest's traffic, and none depends on a process: the hub's tables
(`inet ar_hub`, `netdev ar_steer`), and in the root namespace the node's claim table, which holds the gate of what
its egress workers send, and its policy table. **No slot and no policy has a
chain or rule of its own**: a slot, a binding and an admission are elements of sets, so a change of one
slot never makes the kernel re-check the whole table at commit.

| Hub element set | Key | Value | Written by |
|---|---|---|---|
| `slot_mark`, `slot_zone` | TAP name | Generation mark, conntrack zone | The slot's build and recycle |
| `guest_open` | Generation mark | — | The admission's open and close |
| `open` | Admission mark | — | The admission's open and close |
| `intercept_dns`, `intercept_inspected` | Generation mark | — | The binding of a create or take; gone with its release |
| `snat4`, `snat6` | Generation mark | Transit address | The slot's build and recycle |
| `listen_port` | Generation mark | Listener port (the zone) | The slot's build and recycle |
| `steer` | Generation mark | TAP | The slot's build and recycle |
| `new_tcp`, `new_datagrams` | Input interface index | — | The kernel, from the packets of new flows; 60 s |
| `refused` | TAP name | — | The kernel, from the packets past the rate of new flows; 60 s |
| `own_tcp`, `own_datagrams` | Generation mark, each element with a rate of its own | — | The admission's open and close, for a sandbox whose create named a rate |

**The in-process encoder.** The node writes nf_tables from its own process; no `nft` starts on a create's or a release's
path. Each transaction is held as the statements `nft -f` would read, and goes to the kernel as the nf_tables messages that
nftables 1.0.9 sends for that text, with the dependencies it adds: a port match is preceded by a match of its protocol
(unless the rule matched it already), an address match by a match of its family, and a source-MAC match by a match of the
interface's link type. A set of one port or address becomes a comparison; a network compares the bytes its prefix covers, or
the masked address where the prefix ends inside a byte; a set of networks or port ranges is an interval set, merged and
closed as `nft` closes it. A batch is wrapped in `NFNL_MSG_BATCH_BEGIN` and `NFNL_MSG_BATCH_END`, and the kernel applies or
refuses it whole. **Its last message alone asks for an acknowledgement**: the kernel answers after the commit, in the messages'
order, and names a message that it refuses whether it was asked or not, so one datagram stands for a batch of a thousand
messages. Removals use `NFT_MSG_DESTROYSETELEM` and destroy-chain
(Linux 6.3), for which an absent object is no error. The encoder writes and reads nothing but acknowledgements and a one-key
lookup. **The conformance test**, privileged, builds the same plans once with this encoder and once with `ip`, `sysctl`,
`nsenter` and `nft -f` of the rendered text, and compares `nft list` of both results.

A slot's change is one transaction of the hub over a netlink socket the control process keeps in the
hub. **No transaction adds a key an earlier one removed** (such an element waits for a grace period
under the hub's nf_tables lock, which every slot's change takes); a TAP's mark and zone move within one
transaction instead. The kept socket is never closed after a removal on the caller's path, because that
close waits for the removal's grace period. Its receive buffer is 4 MiB (`SO_RCVBUFFORCE`, else `SO_RCVBUF`): the kernel
queues every answer to a batch before the process reads one, and counts each at buffer size (a batch of 320 element messages,
each acknowledged, met `ENOBUFS` at the host's default; observed, not measured).
A gate batch holds 1 to 16 elements; a purge holds 16 generations, at most 160 messages a transaction.
The kernel also refuses, with `EMSGSIZE`, a batch past the socket's send buffer (212,992 bytes at the host's
default), and a batch cannot go in parts: the buffer grows to that batch (`SO_SNDBUFFORCE`, else `SO_SNDBUF`),
which goes once more.

**Joined transactions.** The control process keeps three netfilter sockets: one for the root namespace's
gates and evidence, one for what a start and an end wait for in the hub (bindings, gates, live updates), and one for the
slots' own work there (builds, recycles, destructions, sweeps). The kernel applies one batch of a namespace at a time, so a
gate waits for at most one batch of the slots' work, which is bounded to 256 messages for that, and never for its queue. The
transactions that wait for one socket go to the kernel as one batch:

1. A caller appends its transaction to the socket's queue, in arrival order, and tries the socket.

2. The caller that finds the socket free **leads**. It takes waiting transactions from the head of the
queue, up to 1,024 messages in all (a first transaction above that bound goes alone), sends them as
one batch, and answers each. It repeats until its own transaction is answered, then lets the socket
go and tells the head of the queue to lead.

3. A caller that finds the socket held waits for its own answer, not for the socket. Told to lead, it
goes back to step 2.

4. Transactions keep their arrival order, and each keeps its messages in order. Order holds per socket
only, as before.

5. A batch the kernel refuses applied nothing: the leader sends each of its transactions alone, and only
the refused one fails. An error the kernel names for the batch itself (`EPERM`, a stale generation) is the refusal of every
transaction in it.

6. A leader lets the socket go before it wakes those it answers, and hands on the lead whatever ended it: one that panics
answers its batch as unknown, makes the socket anew and tells the next to lead.

A caller's own batch keeps its bounds (a gate change holds 1 to 16 elements). A socket the kernel
answered with an error is closed on a reaper thread, since a close waits for the namespace's nf_tables
lock, and a new one is made at the next send; for the hub, the new socket opens the hub by path and checks
its identity. An unanswered send fails after 2 s. Nothing of the queue is persisted: after a process
death each caller's record decides, as for any transaction. A receive-side `ENOBUFS` loses
acknowledgements, not the batch: the leader then sends each part alone, which every transaction of a
slot tolerates because each is idempotent (adds, and removals of elements that exist). The 1,024-message
bound is a design goal, not measured. Evidence (sandbox-lab): historical measurement M-278: in a burst of
1,000 creates a transaction waited 63.8 ms at the median for its socket, 125 s in all, while the kernel
spent 17 ms on all 2,430; joined, 1.25 ms and 2.8 s.

### The hub's packet path

A frame from a TAP passes, in order:

1. `bounds` (prerouting, priority -460): drop a TAP's fragments past its rate, before reassembly holds
them. The hub's limits (`network.native.hub.*`, the owner's values): `fragments_per_second` 1,000, `fragment_burst`
200, a fragment queue's 2 s and the 256 MiB of all of them, which the hub's own `ipfrag_time`, `ipfrag_high_thresh` and
`ipfrag_low_thresh` (three quarters of the high) take for both families, and `nf_conntrack_frag6_timeout`, `_high_thresh` and
`_low_thresh` for the queue in which connection tracking reassembles IPv6 before the stack does (written after the hub's tables,
which load it). Each pair is written as low 0, high, low, since the kernel refuses a high below the low it holds; `errors_per_second` 50 with `error_burst` 20. Each
limit is a dynamic set of size 65,535 with `timeout 60s` (`fragments` and `solicitations` keyed by input interface index,
`errors` by generation mark), applied as `add @<set> { <key> limit rate over <N>/second burst <B> packets } drop`. A fragment queue is
about 2.5 KB (measured in a prototype), so about 50 flooding slots fill 256 MiB; with the kernel's shared limits
instead, the isolation checks that one guest's fragments cannot starve another's failed.

2. `slot` (prerouting, -450, before defragmentation): drop a frame whose source MAC is not the guest MAC
and a packet whose source is not the guest's address; set the generation mark and the conntrack zone of
the original direction from the TAP's elements; drop a packet whose mark is not in `guest_open`.

3. `generation` (mangle): drop every transport but TCP, UDP and ICMP, and give an unmarked connection the packet's
generation mark.

4. `datagrams` (prerouting, -149): send admitted UDP to its generation's transparent listener, keeping
the original destination; hand an echo request within its rates to the hub's own stack (`guest_icmp`, `guest_ping`), where the generation's worker takes it.

5. `interception` (dstnat): drop the first packet of a flow past its TAP's rate (below); send TCP to the
generation's listener; translate pings of the gateway to the listener address.

6. `input`: accept translated traffic, and UDP and ICMP marked for the hub's own stack; `local_source` (input, srcnat)
translates their source by generation, so identical guest tuples of two slots stay apart.

7. `forward`: drop everything. **No TAP can forward to another TAP**, to the uplink or to the host: what a guest sends
ends in the hub or in its worker's sockets. The one exception is the operator's own list of
[trusted direct routes](#trusted-direct-routes), empty by default.

8. `toguest` (postrouting): give a packet for a guest its connection's mark, by which the steer device finds the TAP, and
drop it where that generation's gate is not open.

**New flows.** All guests of a node share the hub's connection tracking table, and a full table drops the new flows of every
one of them. A TAP opens at most `network.native.hub.flows_per_second` (500) TCP connections a second past a burst of
`flow_burst` (2,000), and as many flows of every other protocol beside them, so a guest that spent the one still resolves
names. The rule stands in the nat chain, which sees the first packet of a flow alone: no packet of a flow under way is
looked at, and a packet dropped there leaves no entry. A dropped SYN is sent again by the guest's kernel, so a guest past
its rate opens connections late and not never. `flow_burst` and four seconds of the rate fit the 4,096 connections a
worker's listener holds, or the settings are refused. The refused packets are counted in the hub's named counters
`refused_tcp` and `refused_datagrams`, which outlive the node's process, and their TAPs are in `refused` for a minute.

**A sandbox's own rate.** A create may name `limits.flows.new_per_sec`. The rate stands in `own_tcp` and `own_datagrams`, in
the element of its generation, with a burst of four seconds of it: a packet that finds its element is judged by that one
alone, and the node's two rules pass over it. A datagram is looked up by its connection's mark, since its packet mark is that
of the local delivery by then. The elements are written in the transaction that opens the guest's gate and go in the one that
closes it, for an element that is left behind would hold the next run of its mark, and adding one that exists changes nothing.
The seal at start empties both sets and writes those of the runs that live, from their rows. The rate is part of the
sandbox's limits, which its row holds: a resume, a restore elsewhere, a fork's child and a live policy update keep it, no
resize changes it, and a create that names limits of flows takes no warm stock.

**The table's end.** A rate bounds how fast entries come and not how many there are. Every 5 s the maintenance thread reads
how full the table is, the two counters and `refused`: three requests that walk no table. It exports them, and names at most
16 sandboxes a minute in the log. From three quarters of `nf_conntrack_max` on, a thread of its own takes the table back to
half: one dump counts what each guest's zone holds, a second one deletes from those that hold the most down to one level,
never below the 512 entries each slot has. Only entries that carry no connection go: datagram flows, whose next datagram
makes the entry again, and TCP connections not open yet or closed. Open connections (bounded by the egress worker)
and entries of no zone stay. A trim that found nothing waits 20 s, each further one twice as long, to 5 min.
A TCP connection not open yet, or closed, leaves the table after 30 s instead of the kernel's 60 to 120 s.

The hub's table `inet` holds these base chains; `guest_icmp`, `guest_ping`, `dns` and `inspected` are regular chains jumped to. A second table, `netdev`, holds one
chain `egress` on the steer device (priority 0, accept).

| Chain | Hook, priority | Policy |
|---|---|---|
| `bounds` | prerouting, -460 | accept |
| `slot` | prerouting, -450 | accept |
| `generation` | prerouting, mangle (-150) | accept |
| `datagrams` | prerouting, -149 | accept |
| `interception` | prerouting (nat), dstnat (-100) | accept |
| `local_source` | input (nat), srcnat (100) | accept |
| `input` | input, filter (0) | **drop** |
| `forward` | forward, filter (0) | **drop** |
| `output` | output, filter (0) | accept |
| `toguest` | postrouting, 300 | accept |

**Interception.** A binding's slot sits in `intercept_dns` (profile `packet`) or `intercept_inspected` (`http_tls_sni`). `interception` sends a slot of
`intercept_inspected` through `inspected` then `dns`, and a slot of `intercept_dns` through `dns`; `dns` translates **every** TCP flow (not only port 53)
to the generation's listener, so the worker judges every TCP flow of both profiles. `datagrams` sends the UDP of both sets to the transparent listener.

**ICMP.** `generation` admits TCP, UDP and the family's ICMP only, and **no ICMP of a guest is forwarded**. Of what a guest sends:

- an echo request to the gateway is translated to the listener's address, and the hub answers it;

- an echo request to any other address goes to the hub's own stack with the mark `0x200000`, where the raw socket that the
  generation's worker holds on the TAP takes it with the address the guest named
  ([egress-workers.md](egress-workers.md#pings)). A TAP may send 10 a second past a burst of 20, so that no guest keeps its
  worker awake, and all TAPs together 1,000 a second; one past either is dropped. The hub's kernel would answer such a request
  too: its answer takes the request's mark (`fwmark_reflect`), by which `output` drops it;

- a router solicitation and neighbour discovery are the link's, and are accepted as below;

- every other type is dropped: a guest's ICMP error, a timestamp or an address mask request has no use past the hub.

`output` limits each generation's ICMP errors.

**Transparent proxy routing** (in the hub's namespace): `ip rule add priority 100 fwmark 0x200000/0xffffffff lookup 100`, with
`local 0.0.0.0/0 dev lo table 100` and `local ::/0 dev lo table 100`, so a datagram marked for its listener, and an echo request, is delivered locally.

The hub's own answers to a guest go to its transit address: the reply tuple names it, so the answer finds its own
connection, is translated back and routed to the steer device. `toguest` (postrouting, 300) gives it its connection's
generation mark and drops it unless the generation is in `guest_open`. The hub's `output` chain drops what the hub would route out of a TAP,
drops a listener's packet whose admission mark is not in `open`, and limits each generation's ICMP errors.
`slot` admits an IPv6 source that is the guest's address, the EUI-64 link-local address of the guest MAC or `::`. A guest may solicit a router only
from `::` to `ff02::2` at hop limit 255 (`input` accepts one per second per TAP after a burst of 4; it drops every other solicitation); an IPv6-only
Android guest's agent sends its one solicitation from `::`. On a node of such guests, whose resolver is IPv6, the slot's egress worker answers with one advertisement from the
EUI-64 link-local address of the gateway MAC (bound transparently, so the hub needs no address of its own) to `ff02::1` out of the TAP at hop limit 255
(router lifetime 0, no prefix, an RDNSS option of infinite lifetime naming the resolver), at most once a second per TAP; `output` lets only a router
advertisement leave by a TAP. The hub itself sets `accept_ra=0` and `router_solicitations=0`.

Two guests with one address that send from one port to one destination are told apart in the hub by their
zones and, in its own stack, by their transit addresses; their intercepted flows are two connections because their
listener ports differ.

#### The hub's rules

`T` is `"at<tag>*"`, the hub's TAPs; `L4` is `192.0.0.8` and `L6` `100::1`.

**Install** (one `nft -f`). Chains are added then flushed; sets and maps are only added, so their elements survive.

1. `add table inet ar_hub`.

2. Sets and maps, in this order:

   - `guest_open` and `open` (`type mark`);

   - `slot_mark` (`typeof iifname : meta mark`) and `slot_zone` (`typeof iifname : ct zone`);

   - `intercept_dns` and `intercept_inspected` (`type mark`);

   - `snat4` (`type mark : ipv4_addr`) and `snat6` (`type mark : ipv6_addr`);

   - `listen_port` (`type mark : inet_service`);

   - `fragments` (`type iface_index`), `errors` (`type mark`) and `solicitations` (`type iface_index`), each `size 65535; flags dynamic,timeout; timeout 60s`;

   - `echoes` (`type iface_index`), as those three;

   - `new_tcp` and `new_datagrams` (`type iface_index`) and `refused` (`type ifname`), as those three;

   - `own_tcp` and `own_datagrams` (`type mark; size 65535; flags dynamic`), whose elements hold a rate of their own and stay until they are removed;

   - the counters `refused_tcp` and `refused_datagrams`.

3. Base chains, in this order:

| Chain | Type and hook | Priority | Policy |
|---|---|---|---|
| `bounds` | filter prerouting | −460 | accept |
| `slot` | filter prerouting | −450 | accept |
| `generation` | filter prerouting | mangle | accept |
| `datagrams` | filter prerouting | −149 | accept |
| `local_source` | nat input | srcnat | accept |
| `interception` | nat prerouting | dstnat | accept |
| `guest_icmp`, `guest_ping`, `dns`, `inspected` | regular | — | — |
| `input` | filter input | filter | **drop** |
| `forward` | filter forward | filter | **drop** |
| `output` | filter output | filter | accept |
| `toguest` | filter postrouting | 300 | accept |

**Rules, chain by chain, in order:**

- **bounds**

   1. `iifname != T return`

   2. `ip frag-off & 0x3fff != 0 add @fragments { iif limit rate over 1000/second burst 200 packets } drop`

   3. `exthdr frag exists <same> drop`

- **slot**

   1. `iifname != T return`

   2. `ether saddr != 02:53:42:00:00:02 drop`

   3. `meta nfproto ipv4 ip saddr != <guest4> drop` (on a profile with no IPv4: `meta nfproto ipv4 drop`)

   4. `meta nfproto ipv6 ip6 saddr != { <guest6>, <EUI-64 link-local of 02:53:42:00:00:02>, :: } drop` (no IPv6: `meta nfproto ipv6 drop`)

   5. `meta mark set iifname map @slot_mark`

   6. `ct original zone set iifname map @slot_zone`

   7. `meta mark != @guest_open drop`

- **generation**

   1. `iifname T meta nfproto ipv4 meta l4proto != { tcp, udp, icmp } drop`

   2. the IPv6 rule with `ipv6-icmp`

   3. `iifname T ct mark 0 ct mark set meta mark`

- **datagrams**

   1. `iifname != T return`

   2. `meta l4proto { icmp, ipv6-icmp } jump guest_icmp`

   3. `meta l4proto != udp return`

   4. For each family, in order:

      - `ip daddr L4 drop`;

      - for the set `intercept_dns`, then for `intercept_inspected`: `meta nfproto ipv4 meta l4proto udp meta mark @<set> tproxy ip to L4 : meta mark map @listen_port meta mark set 0x200000 accept`.

   5. A final unconditional `drop`.

- **guest_icmp,** per family: `ip daddr <gateway4> return`, `ip daddr L4 drop`, `icmp type echo-request jump guest_ping`; IPv6: the same with `ip6` and `icmpv6`.

- **guest_ping**

   1. `add @echoes { iif limit rate over 10/second burst 20 packets } drop`

   2. `limit rate over 1000/second burst 1000 packets drop`

   3. for the set `intercept_dns`, then for `intercept_inspected`: `meta mark @<set> meta mark set 0x200000 accept`

   4. A final unconditional `drop`.

- **interception**

   1. `iifname != T return`

   2. for TCP, then for every other protocol: `meta l4proto tcp meta mark @own_tcp update @refused { iifname } counter name refused_tcp drop`, then `meta l4proto tcp meta mark != @own_tcp add @new_tcp { iif limit rate over 500/second burst 2000 packets } update @refused { iifname } counter name refused_tcp drop`; the others with `!= tcp`, `ct mark`, `@own_datagrams`, `@new_datagrams` and `refused_datagrams`

   3. `meta mark @intercept_inspected jump inspected`

   4. `meta mark @intercept_dns jump dns`

- **inspected:** `jump dns`.

- **dns,** per family:

   1. `meta nfproto ipv4 meta l4proto tcp dnat ip to L4 : meta mark map @listen_port`

   2. `ip daddr <gateway4> icmp type echo-request dnat ip to L4`

   3. IPv6: the same with `ip6`, `icmpv6` and `[100::1]`.

- **local_source,** per family: `iifname T meta nfproto ipv4 meta l4proto { udp, icmp } meta mark 0x200000 snat ip to ct mark map @snat4` (and `ipv6-icmp` with `@snat6`). The key is the conntrack mark, because the packet mark now holds `0x200000`.

- **input**

   1. `iifname "lo" accept`

   2. `ct state established,related accept`

   3. `iifname T meta l4proto { udp, icmp, ipv6-icmp } meta mark 0x200000 accept`

   4. `iifname "hup" icmpv6 type { nd-neighbor-solicit, nd-neighbor-advert } accept`

   5. `iifname T ct status dnat accept`

   6. IPv6 profiles only. Let `S` = `iifname T ip6 saddr :: ip6 daddr ff02::2 ip6 hoplimit 255 icmpv6 type nd-router-solicit`; then `S add @solicitations { iif limit rate over 1/second burst 4 packets } drop`, followed by `S accept`.

- **forward:** no rule; the policy drops. The rules of a node with direct routes are [below](#the-rules-of-the-direct-routes).

- **output**

   1. IPv6 profiles only: `oifname T icmpv6 type nd-router-advert accept`

   2. `oifname T drop`

   3. `meta mark & <range mask> == <range prefix> meta mark != @open drop`

   4. `meta mark 0x200000 meta l4proto { icmp, ipv6-icmp } drop`

   5. `icmp type { destination-unreachable, time-exceeded, parameter-problem } add @errors { meta mark limit rate over 50/second burst 20 packets } drop`

   6. `icmpv6 type { destination-unreachable, packet-too-big, time-exceeded, parameter-problem } <same limit> drop`

- **toguest**

   1. `oifname "steer0" ct mark != 0 meta mark set ct mark`

   2. `oifname "steer0" meta mark != @guest_open drop`

#### The rules of the direct routes

The start adds them where `network.native.trusted_direct` names anything, and removes the three chains where it does not. The
maps `direct_0` to `direct_7` (`type mark : mark`; as many as the selectors need, 32 to each) hold a generation's
permissions; `direct_open` (`type mark; size 65535; flags dynamic`) counts its open flows.

- **interception,** after the rates of new flows: `meta l4proto tcp jump direct`. A flow that is admitted there meets no rule that
  would send it to the worker; any other goes on to them.

- **forward**

   1. `iifname "hup" oifname "steer0" ct direction reply ct state established,related accept`

   2. `iifname T oifname "hup" meta l4proto tcp ct direction original jump direct`

- **direct** (regular)

   1. per family, where a selector holds one: `ip daddr { <the node's own addresses> } return`

   2. per selector: `ip daddr <network> meta l4proto tcp th dport { <ports> } meta mark map @direct_<n> & <bit> != 0 goto direct_flow`

- **direct_flow** (regular)

   1. `ct state new oifname "hup" add @direct_open { meta mark ct count over <limit> } update @refused { iifname } counter name refused_direct drop`.
      A first packet passes here in `interception` too, where it has no way out yet: counted in both, a flow would be two to
      the kernel, which looks for one it has counted only once in a clock tick.

   2. `accept`

- **direct_source** (nat postrouting, srcnat), per family: `oifname "hup" meta nfproto ipv4 meta l4proto tcp snat ip to ct mark map @snat4 fully-random`

The bind adds the generation's words, a retirement destroys them and its element of `direct_open`.

**The steer table.** `add table netdev ar_steer`, then:

- `add map … steer { type mark : iface_index; }` (the value is an interface index, not a name);

- `add chain … egress { type filter hook egress device "steer0" priority 0; policy accept; }`;

- the single rule `ether saddr set <gateway MAC> ether daddr set 02:53:42:00:00:02 fwd to meta mark map @steer`.

**Element writes** (all in-process, one transaction each).

- **Build:**

   - `slot_mark[tap]` = generation mark and `slot_zone[tap]` = zone;

   - for each transit address, `snat4` or `snat6[mark]` = that address;

   - `listen_port[mark]` = zone;

   - the steer table's `steer[mark]` = TAP index.

- **Bind:** `intercept_inspected[mark]` when inspected, otherwise `intercept_dns[mark]`.

- **Retire:** destroy both intercept elements, `guest_open[mark]`, `own_tcp[mark]` and `own_datagrams[mark]`, both `snat` elements, `listen_port[mark]` and `steer[mark]`.

- **Regenerate:** in one transaction, remove the TAP's keys, add the TAP's keys under the new generation, build the new generation, retire the old one.

- **Gates:**

   - the hub's open, one batch: the bind of a run that is not bound yet, then `open[admission mark]` + `guest_open[generation]`, and before them, for a sandbox with a rate of its own, `own_tcp[generation]` and `own_datagrams[generation]`; the close destroys all four;

   - the hub's transfer: destroy the old `open[mark]` and add the new one;

   - the host gate: root `open[mark]`. An open writes it first and the hub's last, so that the guest's first packet finds its worker's way out open; a close cuts the hub's first.

   - Keys are the u32 in native byte order. An `ifname` key is 16 bytes, zero-padded.

   - Closing a hub that is gone counts as done; opening one is an error.

- **Seal at start,** in one batch:

   - flush the maps `slot_mark`, `slot_zone`, `snat4`, `snat6`, `listen_port`, the sets `intercept_dns`, `intercept_inspected`, `own_tcp`, `own_datagrams`, `guest_open` and `open`, and the steer table's `steer`;

   - add `build` of every live and stocked slot, and `bind` of every bound one with its gates and the rate of its own, one set's elements joined, 256
     a message (4,096 slots are some 100 messages, not 25,000);

   - a second transaction leaves in the claim table's `open` set the marks of the same runs alone. A run that ended while no control
     process ran left its gates open, and a worker that serves it still would go on sending for it.

## The policy table

`ar_policy_<node id>` is one static table for the whole node. **The start writes it whole, in one transaction, and
nothing writes it again**: it names no sandbox, no policy and no update, so no create, update or release touches it, and
its cost does not grow with the policies in use. It holds what is so for every sandbox:

| Chain | Rule |
|---|---|
| `input` | Send every packet from the uplink to `from_hub`; drop a packet from or to the transit pools that arrives on any other interface but `lo` |
| `from_hub` | For a packet from the hub to the node itself: accept established or related state and IPv6 neighbour discovery; drop the rest |
| `forward` | Drop what comes from the uplink or would leave by it: the workers carry all that a guest sends, but what goes by a [trusted direct route](#trusted-direct-routes) |
| `output` | Return every packet without a mark of the node's range; drop what an egress worker sends to the deny set, and count it |

**A tenant's rules are its egress worker's to judge.** Every TCP and UDP flow and every ping of a guest ends in its worker,
which judges it by the binding's composition ([contracts/api/network-policies.md](../../contracts/api/network-policies.md));
no rule of the kernel names a policy. What the kernel holds of a sandbox is its gates, its slot's elements and the
profile's interception set, all of them elements of sets. A binding is one element of the hub: a run with none has no
interception, so nothing of its guest reaches a listener, and a transaction the kernel refuses fails the bind.

**Dialing from the host.** Egress workers dial from the host namespace, so no packet rule sees what a
proxy dials. Before it dials a destination policy allowed, a worker asks the kernel whether the node
holds the address (by binding it) and refuses the flow if it does.

**The kernel keeps a worker's sockets out of the deny set too**, as a second line behind the worker's own verdict: a TCP, UDP
or DNS packet with an admission mark whose destination is in the set is dropped in `output` and counted
(`agentrun_native_denied_dials_total`). The worker parses what guests send, and this rule bounds what an error in it opens.

- The set in the kernel is that of the control process's last start, also for a worker that started under earlier lists.

- Two exceptions: the node's own resolver (`network.native.dns_resolver`) by address and port, written only where the set holds it, and
what is sent from `127.77.0.2`. A worker binds that source for the server of a live mount and for no other connection, so a wrong
verdict reaches no mount server; it refuses an admission whose forward does not lead to `127.0.0.0/8`.

- An IPv4 network of the set is also dropped under each NAT64 prefix. Behind a prefix of /40 to /64 the reserved octet lies between
the bits of the address: the kernel holds the form with that octet zero, as a translator writes it, and the worker judges the others.

- It holds no tenant's rule, and it is no sandbox for a worker: the process holds `CAP_SYS_ADMIN` to enter the hub, and code that
runs with it can do more than open a socket.

### Rules and install

`W` is `"av<tag>*"`, the uplink root end's prefix.

**Install**, one transaction at each start, before anything of a guest runs: `add table inet ar_policy_<node>`, `delete table`
and `add table`, so that whatever an earlier start left goes with it; the counter `denied_dials`; the chains and their rules.
The start refuses first where another node's `ar_policy_<id>` derives the same tag. The kernel shows either the earlier table
or this one, whole, and a worker that serves on through a restart is never without the rule of the deny set.

| Chain | Type and hook | Priority | Policy |
|---|---|---|---|
| `input` | filter input | −500 | accept |
| `forward` | filter forward | −500 | accept |
| `output` | filter output | −300 | accept |
| `from_hub` | regular | — | — |

- **from_hub**

   1. `ct state established,related accept`

   2. `meta l4proto ipv6-icmp icmpv6 type { nd-neighbor-solicit, nd-neighbor-advert } accept`

   3. `drop`

- **input**

   1. `iifname W jump from_hub`

   2. for each transit pool: `iifname != "lo" ip|ip6 saddr <pool> drop`, then `iifname != "lo" ip|ip6 daddr <pool> drop`

- **forward**

   1. `iifname W drop`

   2. `oifname W drop`

   Of a node with direct routes instead:

   1. `iifname W jump direct`

   2. `oifname W ct direction reply ct state established,related accept`

   3. `oifname W drop`

- **direct** (regular, of a node with direct routes)

   1. per transit pool: `ip saddr != <pool> drop`

   2. `ct state established accept`: the hub judged the packet

   3. per selector: `ip daddr <network> meta l4proto tcp th dport { <ports> } accept`

   4. `drop`

- **leaves** (nat postrouting, srcnat, of a node with direct routes), per transit pool: `oifname != W ip saddr <pool> masquerade fully-random`

- **output**

   1. `meta mark & <mask> != <prefix> return` (the only rule the host's own packets pay)

   2. where the deny set holds the node's resolver: `<ip|ip6> daddr <address> meta l4proto { tcp, udp } th dport <port> accept`

   3. `ip daddr { <the deny set> } ip saddr != 127.77.0.2 counter name "denied_dials" drop`

   4. `ip6 daddr { <the deny set, and its IPv4 part under each NAT64 prefix> } counter name "denied_dials" drop`

## The deny set

| Part | Ranges | Opened by |
|---|---|---|
| The node's own | `0.0.0.0/8`, `127.0.0.0/8`, `169.254.0.0/16`, `::/128`, `::1/128`, `fe80::/10` | Nothing |
| The private ranges | `10.0.0.0/8`, `100.64.0.0/10`, `172.16.0.0/12`, `192.168.0.0/16`, `fc00::/7` | The parts `network.internal_allow_file` names; a range outside them is refused at start |
| The operator's | What `network.deny_always_file` lists | Nothing: it wins over the allow file |
| Multicast and broadcast | `224.0.0.0/4`, `255.255.255.255/32`, `ff00::/8` | Nothing ([D-19](../../decisions/register.md#deviations-from-sandbox-lab)) |

The node merges them into the fewest non-overlapping ranges (the kernel holds them as an interval set).
Each process reads both files once, at its start. **The public ranges of the node's other networks are
the operator's to deny**: a guest can ask a proxy for a public host on the node's network unless the deny
file names it.

**A changed file and the guests that run.** A start under a changed file moves no binding: a running
guest keeps its digest, its binding revision, its admission and its egress worker group, and the start
cuts none of its flows.

- The kernel's rule holds the new set for every guest from that start: `output` drops what any worker sends to it. **A range
that was added is closed to every running guest at once**, its open flows too: their packets are dropped, and they end by
their own timeouts.

- An egress worker judges under the contents its version snapshotted
([egress-workers.md](egress-workers.md#groups-and-versions)) until the execution ends: a range that was taken out of the
lists opens for a running guest with its next worker. Its audit records an allowed flow to a range that was
added, under the digest of the earlier set; the flow then reaches nobody. The new contents
judge the executions placed once a group of the new version is prepared, which the control process
logs; an execution placed in the first moments of the start, before that, a new epoch's readmission
among them, is placed in a group of the earlier version.

- A guest whose flows must end at once, with a reset and a record, is killed, or its policy is updated to deny the range
([live policy updates](#live-policy-updates)).

**Canonical form of a destination.** Before a worker judges a destination against the deny set or a policy, it reduces an IPv4-mapped IPv6 address
(`::ffff:a.b.c.d`) to the IPv4 address, for every flow, DNS answer and policy or deny CIDR (a mapped network becomes IPv4; a mapped prefix shorter than
/96 is refused). Under a NAT64 prefix it also extracts the embedded IPv4 address (RFC 6052), whatever the reserved octet holds: **a deny of either
address wins**, and an allow may match either. The prefixes are `64:ff9b::/96`, always, and those of `network.nat64`, a list of IPv6 prefixes of length 32,
40, 48, 56, 64 or 96, none overlapping another. **A site whose translator has a prefix of its own names it there**: without it
the metadata service and the private networks behind the translator are public IPv6 addresses to the node. The prefixes are part of the deny set, so of
its digest and of a worker's version. Link-local and loopback are denied by range. The
kernel rules match the raw destination; the canonical form is the worker's, which judges every TCP and UDP flow.

## Policy representation

A sandbox's network input names an **egress mode** (`native`), an adapter profile version, an
**inspection profile** fixed for the run (`packet`: addresses, transport and ports; `http_tls_sni`: also
the HTTP authority and the TLS ClientHello name), a **policy selection**, and optionally its DNS servers
([contracts/api/network-policies.md](../../contracts/api/network-policies.md) holds the documents, their
canonical bytes and the API):

- A selection names at most 16 references, each pinned to an exact tenant policy version, as
**restrictions** (which intersect) and **grants** (one union, intersected with every restriction), plus
optional **inline** content, which intersects. The tenant's ceiling intersects all of it. **Every
explicit deny of every component, and the node's deny set, wins.**

- The control plane resolves references into immutable content pins. The node validates the tenant's
metadata independently of content availability; a cached object alone grants no authority. Tenant
authority follows the tenant's `auth_epoch`, independent of the catalog cursor. A start whose binding names an older epoch than
the tenant's scope is refused `network_unavailable`: the ceiling changes only with the epoch, so an older epoch is an older
ceiling.

- The **effective digest** names the composition, the inspection profile, the node's deny set and the DNS servers: a change
of any of them is a new digest. It is SHA-256 over `"sandbox-effective-network\0\x02"`, the composition digest, one byte (1 where
the profile inspects), the deny set's digest, and the DNS servers' canonical bytes only where servers are named (a
network without servers hashes a fixed number of bytes, so no list is read as an empty list). The composition digest is
SHA-256 over `"sandbox-network-composition\0\x01"`, the count and the sorted, deduplicated digests of the restrictions,
one byte for whether grants are present, and where they are the count and the sorted digests of the grants. Counts are
u32 big-endian.

- A `packet`-profile binding (no inspection) is refused when any component of its composition holds a rule with a domain,
because packet rules cannot enforce a domain selector, and when its audit level is not `none`, because packet rules
cannot record each flow.

- The audit level is content: a composition records at the highest level of its documents, so a
restriction or grant can turn audit on and no document can turn it off.

On the node, each content object is compiled once into its canonical bytes, held by digest and kept in the node's policy
directory: `contents/<digest>`, beside the bindings (`bindings/<effective digest>.json`) and the tenants' scopes
(`scopes/<tenant>.json`). A start whose document the node holds under the digest its binding names compiles nothing. **A hit
performs no I/O**: no RPC, file write or persistence barrier. A bounded background worker polls the tenant catalogs and receives
preparation hints; a create miss synchronizes within that request's deadline. Retirement prevents new references; revocation
also closes affected running bindings. An egress worker holds a policy only while an admission runs under it
([egress-workers.md](egress-workers.md#the-policies-of-a-worker)).

- **On file before a run names them.** Before an admission is recorded, its binding and the contents it names are on file, each
written whole by a rename and with no disk sync: the first run of a policy pays two small writes, on a thread that may block, and
every later one a lookup. A control process that is killed at any moment leaves no run whose policy its successor cannot tell.
What cannot be written is logged and tried again by the maintenance pass; the start goes on.

- **A start reads names, not policies.** The control process reads the scopes and the names of the other files before it serves. A
content or a binding is read at its first use, so the start's time does not grow with the policies the node ever saw.

- **A file is judged against its name.** A content's bytes must hash to it. A binding holds all that its effective digest is computed
from, the digest of the deny set it was bound under included, and that digest must be its name; so must its version and its
members be known ones, in at most 16 KiB. One that is not is **not held**: a content comes from the tenant's catalog again, and a
binding from the network that the run's row states. A run whose inline document is lost with its file stays denied until a live update,
and the start names it in the log.

- **Dropped when unused.** Every 10 minutes the node drops the bindings and contents that no row, warm profile, tenant's scope or
kept binding names and that nothing used for an hour, on file and in memory; one that is named and unused for an hour leaves the
memory alone.

**A checkpoint carries its run's inline document.** Every capture of a run under an inline policy (a pause, a snapshot, a fork's
source, a move's stop) writes the document's canonical bytes into the checkpoint as `network-policy` before its seal, and they are
published with its files, mostly inside the publication root. A startup build's checkpoint carries none: what starts from it is bound
by its own network. A restore, or a fork's child, that holds no document of the digest its request names looks in this order, within
its budget:

1. The files of the checkpoint, where the node holds it; else the checkpoint's publication root, which the restore reads anyway and
   reads once for both. It has at most half the budget.
2. The cell, as the content of that digest.

Bytes of another digest are not taken from either. So such a restore starts while the control plane's store is away. Only the digest
that the control plane authorized makes a document count: a checkpoint's file grants nothing by itself. A restore whose document neither
has is refused, and its guest never runs under another policy.

### The synchronization worker

- **The pass:** every 1 s, with missed ticks skipped, on the blocking lane's `PolicyMaintenance` loop, in this order:

   1. Persist up to 256 pending contents, those a synchronization fetched and those a start could not write.

   2. Persist up to 256 pending bindings, each after its contents.

   3. Persist up to 256 dirty tenant scopes, each to `<policy_directory>/scopes/<tenant>.json` by writing `.<tenant>.pending` and renaming it. A failed write is re-queued. A pass that wrote for 50 ms leaves the rest to the next.

   4. If a control-plane source is attached, take up to 4 preparation hints, each synchronized with a 5 s deadline; a failed hint is put back.

   5. Visit up to 4 tenants round-robin from a cursor. Each synchronizes with a 5 s deadline, then fetches up to 16 active versions whose content is not cached.

   6. Then run the live-update maintenance.

- **Sync gate:** at most 8 tenants synchronize at once, and one sync per tenant. At most 128 waiters; one past that is refused `network_unavailable` ("waiter limit reached"), and so is one whose deadline passes.

- **Compiling** runs on the thread of the start that needs it, with no gate of its own: a document at the bound of 1 MiB takes a few
milliseconds of one CPU, and no start whose document is held compiles.

## Admissions and marks

An **admission** is one lifetime of one run's permission to use the network, named by a **mark**: a 32-bit
socket mark with the reserved top bit, unique within a network epoch.

| Mark | Bits | Where |
|---|---|---|
| Admission | `prefix \| ordinal`: the top bit `0x80000000` always set; the ordinal from 1 up to the complement of `mask` | Socket marks of the network account |
| Generation | `0x00100000 \| zone` (the 16-bit conntrack zone); never the top bit | Packet marks set by `slot` |
| Local UDP | exactly `0x00200000` | The transparent UDP listener's packets |
| Direct route | `0x00400000` | The **conntrack** mark only; cleared toward the guest |

`network.native.marks` is `{prefix, mask}` (u32 each; both default `0x80000000`): the mask must hold the top bit, be one contiguous run of high bits
and not be `0xffffffff`; the prefix must lie inside the mask and hold the top bit. A node refuses its start otherwise.

| Field | Meaning |
|---|---|
| `network_epoch` | The epoch the mark was handed out in |
| `sandbox_id`, `generation` | The sandbox and the run of its network record |
| `admission` | The count of admissions within that generation, from 1 |
| `mark` | The socket mark |
| `policy_digest` | The effective digest, fixed for the admission's life |

Phases `preparing` → `open` → `closing` → `retired`, never back; an unknown phase reads as `closing`. A run
that goes on after its network closed gets another admission with another mark.

### Claim and ledger

1. At start, the control process takes a `flock` in `network.native.claim_directory`, reads every
`ar_marks_*` table's comment, and refuses a mark range or network account another node holds.

2. It installs `ar_marks_<node id>` in one transaction: the `open` set, a `marks` output chain that drops
a packet carrying a mark of the node's range not in `open`, and a `role` output chain that drops an
original-direction packet from the network account with no mark of the range.

3. The allocator reserves marks 1,024 at a time in the node database's `native_marks` row before it hands
them out; a successor burns the reserved block. The start that takes the middle of a block records the next one, without
the lock every start takes its mark under, so no other waits for the write. A ledger from another host boot starts a fresh
epoch. **A record that does not read, or that is gone while admissions are recorded, hands out no mark**: each networked
start is refused with that reason, since an epoch begun anew would give a guest a mark that another still holds open.
Exhaustion refuses a create as `unavailable`; nothing wraps. The last 1,024 marks of an epoch, or the last sixteenth of
a range where that is less, are for runs that start or go on: a live policy update and the repair of a closed binding
are refused one, retryably, and leave the network that stood.

**The claim in detail.**

- **Lock:** an exclusive `flock` on `<claim_directory>/startup.lock`. The file is opened create, read-write, without truncation, and never removed: a recreated file is another lock. The lock is held only over the inspection and the install.

- **Inspection:** `nft -j list tables`, keeping `inet` tables whose name starts with the marks prefix.

- **Comment:** `v1:<node id>:<prefix>:<mask>:<net uid>`, with the numbers in decimal.

- **Refused, neither taken over nor removed:** a table with:

   - no comment, or another shape;

   - a version other than `v1`;

   - a node that does not match the table name;

   - numbers that do not parse;

   - an invalid range.

- **Refused for the node's own table:** a claim that differs from the configuration ("a node does not move its claim while its admissions may be open"). The same claim is *Recovered*: kept with whatever is open in it.

- **Refused for another node:** a range that overlaps ours (`(p1 ^ p2) & (m1 & m2) == 0`) or the same network uid.

- **Install,** one `nft -f`:

   - `add table inet ar_marks_<node> { comment "<meta>"; }`

   - `add set … open { type mark; }`

   - `add chain … marks { type filter hook output priority -300; policy accept; }` with the rule `meta mark & <mask> == <prefix> meta mark != @open drop`

   - `add chain … role { type filter hook output priority -150; policy accept; }` with the rule `meta skuid <uid> ct direction original meta mark & <mask> != <prefix> drop`

### Open and close

1. Allocate a mark and record the admission `open` in `native_admissions`. A record replaces only a retired admission.
It names the run's slot, its TAP, generation and plan digest, which a control process that was
killed leaves nowhere else ([topology.md](topology.md#restart)).
"Recorded `open`" means the gates may be open. A failure before step 4 releases the network, which
closes this admission; a close whose elements are absent cuts nothing and still queues the `Retire`. A close cuts the
host's gate whatever the hub answered, since either alone stops the guest's traffic to the outside, and it is done
when both are cut.

2. Queue an `Admit` with the hub's namespace descriptor for the slot's egress worker, and the TAP's
counters as the control process reads them while it writes the message
([egress-workers.md](egress-workers.md#usage)). **The open waits for no answer.** The answer is kept beside the
admission's place, and a start whose guest mounts through the worker's listeners waits for it before it asks the
guest ([node/mounts.md](../mounts.md#live-mounts)).

3. Add the mark to the root `open` set. Nothing comes through this gate yet, and the worker's first connection for the
guest finds it open: a SYN that the gate dropped would be sent again only after a second.

4. In one transaction of the hub: bind the slot, where the run is not bound yet; add the admission's mark to the hub's
`open` set and the generation's mark to `guest_open`. With its commit the guest has its network, everything behind it ready.

5. A close records `closing`, removes the hub's elements, then the root's, records `retired`, and queues a
`Retire`. A kill and a pause write neither: their row already says `killing` or `pausing`, under which no
run goes on, so a restart closes an admission still recorded `open` there as one recorded `closing`. The
commit that ends the run removes the record, and the commit that seals the pause records it `retired`.
Only a cut the kernel refuses is written at once, as `closing`. So a network costs a kill and a pause no
commit of its own.

6. A `retired` record is kept only while another admission may replace it. The write that commits its
sandbox's row `ended` removes it in the same transaction; the close of a start that left no run removes
it in place of recording `retired`. A record still `closing` (the kernel refused its cut) stays. At
start, recovery closes what a crash left and removes every record whose sandbox has no live row, so the
table holds no record of a sandbox that ended.

Each gate change is one nf_tables batch the kernel acknowledges; after it no further packet passes. Work in
the hub runs on threads that run nothing else, and each job enters the hub first (32 threads at most;
past 2, one ends after 10 s idle). A pause, a checkpoint and a stop close the admission before
the VMM side effect; a failed side effect reopens with another admission.

**Warm stock** holds a topology bound to its create's policy (the binding's elements and its interception
element, which permit nothing while no gate is open), and an admission only where its profile opens the
network and it is not frozen. A take under the stock's own digest that forwards no live mount and serves no toolkit keeps that
admission; any other take closes it (ending every flow of the stock), binds the take's policy and opens an
admission. A revoked version or a newer mandatory epoch closes an open stock's admission.

**A run never starts without its network, and never stays without one.** A create, a resume or a restore whose
admission does not open fails and gives back what it took; a resumed sandbox stays paused on its checkpoint and can be
resumed again. A run that goes on already is not ended for one refusal: after a snapshot or a failed pause, after a
restart that took it back, and as a new mark epoch admits it again. The node opens its network later: after 1 s, then after twice as long up to
30 s, at most 8 sandboxes a second, and never waiting for a sandbox that another call holds. Its guest then mounts the
live mounts and the exports it could not be asked for without a network ([node/mounts.md](../mounts.md#pause-and-resume)). Until then its network status is `pending` with the reason, and
`native_runs_without_network` counts it. A restart finds such runs by their records. An admission that is recorded open
and that the network plane did not take back is stated again as it is, so what its worker serves goes on. A binding that a failed policy update
closed is not opened this way: an update or a resume repairs it.

A run whose slot is gone, because the hub's namespace or the slot's TAP was removed under it, cannot have its network back: its VMM took
the slot's queue as it was spawned. The node pauses such a sandbox and resumes it at once: its memory stays, its open connections end as
at every pause, and its new run has a slot of its own. One whose guest cannot be captured now is asked again as above;
`agentrun_network_slots_lost_total` counts each try.

### A policy that is revoked under a sandbox

A binding is made as a run starts, and what its tenant may use can shrink after that. The node learns it from the
tenant's catalog, which it reads again in a round over all its tenants, four a second, and at once for a start that lacks a version.

| What changed | A running sandbox | Open warm stock |
|---|---|---|
| A version its binding pins is revoked, the ceiling's included | Its network is closed: every flow ends, the sandbox runs on, and its network status is `closed` with the reason. A network policy update opens another | Its admission is closed; a take opens its own |
| The tenant is revoked | The same | The same |
| The tenant's epoch rose, with another ceiling perhaps | Nothing: it keeps the ceiling it started under until a pause and a resume, or an update ([security/isolation.md](../../security/isolation.md#how-long-a-sandbox-keeps-a-network-ceiling)) | Its admission is closed |

- A pass each second closes at most 64 networks. It does not wait for a sandbox that another call holds, and tries that one
  again with the next pass, as it does where the kernel refused the cut.
- Every admission is judged as it opens, after its row names the policy. So a start that bound its network just before the
  revocation does not open it, and a restart judges each binding before it states it again.
- **A resume takes the tenant's present authority**: the epoch and the ceiling the API server names, or, for a resume that traffic
  asked for, those the node knows. Where they differ from what the row states, the network is bound again under a further revision.
  A ceiling the node cannot bind, and an epoch older than the one it knows, refuse the resume, retryably, and the sandbox
  stays paused.
- **A sandbox that comes back under a revoked policy comes back closed.** That holds for a resume and for a restore, of an archive or
  of a move to another node. Its data stays in reach, and nothing passes. Its live mounts are mounted once an update has opened another
  network. Only a cold boot whose application starts from a toolkit mount is refused. A new sandbox under such a policy, a fork's child
  included, is refused `network_unavailable`.

`native_networks_revoked_total` counts the networks closed this way, and `native_revocations_waiting` those that wait.

### The release behind a pause

A pause releases its sandbox's network after it answers. The admission is closed and retired before the
guest stops, so no packet passes while the release waits. The release runs once, by the first of: a
launch release worker as soon as the pause answered (and after a failure, backing off from 100 ms to
5 s), a resume of the sandbox before it plans, a kill or archive before it acts, or recovery for a
sandbox with no VMM. A caller that finds it running waits at most 5 s; a resume that finds it failed or
still running is refused `network_unavailable`, retryable.

### Epoch retirement

At start, after recovery, the node retires its epoch when at most 1/1024 of the range is left or a
retirement was left unfinished:

1. Record the epoch as retiring; close every admission.

2. Wait up to 30 s for every `Retired`.

3. In the host namespace and in the hub, destroy over sock_diag the TCP connections whose mark lies in
   the node's range (the kernel's mark condition, so a socket outside the range is never cut), then list
   every TCP and UDP socket of the range again. A UDP socket is never destroyed: its holder would send
   again under its mark, so a socket left holding one keeps the epoch retiring.

4. Start the next epoch only if no socket remains, and give each running guest an admission.

A failure leaves the epoch retiring: every admission stays closed, native creates are refused
`unavailable`, and the node reports `traffic_degraded`. A thread of its own finishes the retirement while
the node serves (asked again after 1 s doubling to 60 s; each pass closes again what an earlier one left
`closing`), and the running guests get their admissions in the next epoch, each under its sandbox's lock. A node that spends its marks while it serves refuses native
creates until it restarts: a retirement while serving would close every running guest's admission at once,
so whether to run one is an open question ([decisions/open-questions.md](../../decisions/open-questions.md#live-epoch-retirement)).

## Live policy updates

An update names the run, the node incarnation, the expected binding revision and an operation ID. The node
serializes updates per sandbox and bounds concurrent preparations across the node:

1. **Stage.** Write the kernel evidence with phase `staged`. No permission has changed yet.

2. **Prepare the worker.** Send `PolicyTransfer` with phase `PREPARE` and wait for its acknowledgement: the egress worker
gives the new mark to its listeners and to every flow that the new policy does not deny, and cuts nothing, so an update given
up here costs no connection ([egress-workers.md](egress-workers.md#a-live-update-in-the-worker)). A repair (the old admission is not open) instead cuts the old
admission and prepares a closed one. **A preparation that leaves less than 1 s of the update's budget, or a quarter of it
where that is less, ends the update here**: the binding that stood stays, where a commit with no time for its publication
would end in a closed network.

3. **Commit, under the sandbox's gate.** Transfer the hub gate of the slot's generation; then, in one transaction
of the root namespace's marks table, `destroy` the old mark and `add` the new mark in the `open` set, and write the evidence
`committed`; then move the slot between the interception sets where the new policy has the other profile (its element stays
where it is else).

4. **Publish.** Record the update `transferring`, send `PolicyTransfer` with phase `PUBLISH`, and report `applied` once the
worker acknowledges: it has cut the flows that the new policy denies, whose mark passed no gate since the commit, and judges by
the new policy. Local records settle afterward. The acknowledgement of a publication, or of an update given up, is
waited for at least 1 s, whatever the budget left.

**The evidence** is two elements keyed by the generation mark (`0x%08x`), in the sets `binding_fences` and
`binding_states` of the marks table, beside the set of open marks it is committed with. A start's install of that table keeps
their elements, and the sweep removes those of a retired generation. Each is written destroy-then-add and never by a flush of the set. The fence element's comment is
`2:<run fence, 32 bytes in hex>:<operation, 16 bytes in hex>`; the state element's comment is
`2:<revision %016x>:<mark %08x>:<phase>:<policy digest in hex>`, with phase `s` (staged), `a` (committed) or `c` (closed). A
commit transaction whose answer is lost or refused reads the evidence back: evidence equal to what it wrote means the commit
stands, because a lost acknowledgement must never be read as a rollback. Each element is asked for by its key, so the read costs the
same however many guests the node runs. A close destroys both marks from the `open` set and
writes the evidence `c`.

A failed transfer closes both marks; a later update can repair the binding with a fresh admission. The host's gate is
cut first, since which of the two marks the hub passes is not known; each step of a close is tried whatever became of
the one before it, and both admissions are retired. A failed
kernel close reports `closing` and refuses later updates until the close succeeds; only confirmed cuts report
`closed`. **The node finishes a refused close itself**: it tries again after 1 s, then after twice as long up to 30 s, at
most 8 sandboxes a second, and goes on after a restart. A resume of the sandbox meanwhile opens an admission of its own,
which such a close does not touch, and the binding then stands as recorded. An update that is given up and whose worker
does not acknowledge it costs that group's connection: the worker is dialled again at once, and the state it is sent
gives its sockets their marks back. Repeated operation IDs return the recorded outcome; a changed request with the same ID is refused.
Recovery reads kernel evidence before it binds the run again: a proven commit wins over an older local row; an
unproven activation stays closed. A commit whose publication nobody saw is recorded under its digest and revision and
reported `transferring`, with `last_applied_revision` the one before, until the worker serves the replacement; no
missing answer of a worker closes it, and a further restart binds it as any other run. An update rechecks each established connection's actual target and aliases
without another DNS lookup. A live update keeps the DNS servers; a node refuses an update that changes them.

## Trusted direct routes

An operator may name TCP that passes by the workers: the kernel forwards it from the guest's TAP through the hub and out of
the host, with no proxy socket, pipe or copy. `network.native.trusted_direct` lists the **selectors**, each a network with its
ports: `10.20.0.0/16:443,9000-9003`, `[fd12::/48]:443`. Without one (the default) nothing of a guest is forwarded anywhere, and
the tables hold no rule of this section.

**What a selector may be.** At most 256 selectors with 4,096 ports in all. A start is refused for one without ports, for one that
overlaps the deny set, a NAT64 prefix, the node's own pools or its guest link, and for one that holds port 53: a name is
always the worker's to answer.

**It grants no permission.** A selector carries a sandbox's flows only where the sandbox's policy permits **every** address and
port of it, which the control process computes as it binds the policy. All else goes through the worker, which judges it as
it judges any flow:

| Flow | Way |
|---|---|
| Of a sandbox whose policy permits a part of the selector, or denies one address of it | Worker |
| Of a profile that inspects, of a policy with domain rules or with an audit level | Worker |
| Of a sandbox with a limit of its own for open flows (`limits.flows.open`), which its worker counts | Worker |
| To an address of the node itself, as the host held them at the control process's start | Worker, which refuses it |
| Of a policy too large to compare within a fixed number of steps | Worker |
| All else to a selector | Direct |

**Every packet a guest sends is judged**, not the first alone. The permissions of a generation are one bit for each selector, in the
hub's maps `direct_0` to `direct_7` keyed by the generation mark, and each selector is a rule of the chain `direct`, which the
hub's `forward` chain asks for each packet of a guest's TAP. Of two selectors that overlap, each is asked by itself. So a
permission that goes, or a gate that closes, ends the guest's side of an open flow at its next packet, and the flow stands still until
the guest gives it up.

**A live update** narrows before it widens: the transaction that moves the hub's gate leaves the generation the routes that both
policies permit, and the one after the commit gives it those of the new policy. An update that is given up brings back those of
the policy that stands.

**Translation.** The hub gives a flow its generation's transit address (`direct_source`) and the host an address of its own way out
(`leaves`), both on ports of the kernel's own choice (`fully-random`): a port that a guest chose may be that of a flow the
host still knows of the guest that had the transit address before. Random ports make the race of two clones that send from one
port rare and do not remove it.

**Limits.** The rate of new flows holds for a direct flow as for any other. One generation holds at most
`network.native.workers.max_flows_per_sandbox` open direct flows, beside as many at its worker; the packets that would have
opened one more are counted in `refused_direct`. The kernel counts them with its connection limit (`nft_connlimit`).

**A start** writes the chains and empties the maps that they read in one transaction, and its seal gives each run that lives what its policy
permits by the list of this start. Between the two a direct flow stands still, and goes on where its permission is the same. A list
that no longer names a selector leaves no permission of it, and the host's table, written anew, no way out.

**Where the host ends forwarding.** A start reads the host's forwarding settings and the other tables' forward chains. Where
one of them would end what a guest sends past its worker, the node has no direct route until its next start, says so in the
log, and every flow goes by its worker: a flow sent the direct way would end without a word. `--doctor` warns of the same.

**The end of a flow's entries.** The host's own conntrack table holds an entry for each direct flow. The sweep that deletes a
generation's entries in the hub deletes those of the host they led to ([topology.md](topology.md#the-sweep)).

What a direct route saves against a worker has not been measured.
