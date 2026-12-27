# Network enforcement

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The kernel rulesets that judge a guest's traffic: the hub's elements and packet path, the node's policy table, the deny set, how a policy is represented on a node, admissions and marks, the claim and the mark ledger, open and close, the release behind a pause, epoch retirement, live policy updates, and trusted direct routes |
| Owner area | node |
| Depends on | [node/network/topology.md](topology.md), [contracts/api/network-policies.md](../../contracts/api/network-policies.md), [node/store.md](../store.md) |

## Kernel enforcement

Two rulesets judge a guest's traffic, and neither depends on a process: the hub's tables
(`inet ar_hub`, `netdev ar_steer`) and the node's policy table in the root namespace. **No slot has a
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
closed as `nft` closes it. A batch is wrapped in `NFNL_MSG_BATCH_BEGIN` and `NFNL_MSG_BATCH_END`, every message asks for an
acknowledgement, and the kernel applies or refuses it whole. Removals use `NFT_MSG_DESTROYSETELEM` and destroy-chain
(Linux 6.3), for which an absent object is no error. The encoder writes and reads nothing but acknowledgements and a one-key
lookup. **The conformance test**, privileged, builds the same plans once with this encoder and once with `ip`, `sysctl`,
`nsenter` and `nft -f` of the rendered text, and compares `nft list` of both results.

A slot's change is one transaction of the hub over a netlink socket the control process keeps in the
hub. **No transaction adds a key an earlier one removed** (such an element waits for a grace period
under the hub's nf_tables lock, which every slot's change takes); a TAP's mark and zone move within one
transaction instead. The kept socket is never closed after a removal on the caller's path, because that
close waits for the removal's grace period. Its receive buffer is 4 MiB (`SO_RCVBUFFORCE`, else `SO_RCVBUF`): the kernel
queues every acknowledgement of a batch before the process reads one, counts each at buffer size and refuses the batch
with `ENOBUFS` past the buffer, which a batch of 320 element messages met at the host's default (observed, not measured).
A gate batch holds 1 to 16 elements; a purge holds 16 generations, at most 160 messages a transaction.
The kernel also refuses, with `EMSGSIZE`, a batch past the socket's send buffer (212,992 bytes at the host's
default), and a batch cannot go in parts: the buffer grows to that batch (`SO_SNDBUFFORCE`, else `SO_SNDBUF`),
which goes once more.

**Joined transactions.** The control process keeps one netfilter socket each for the policy table, the
root's gates, the hub's gates and the ruleset of each namespace it changes. The transactions that wait
for one socket go to the kernel as one batch:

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
the refused one fails.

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

3. `generation` (mangle): give an unmarked connection the packet's generation mark; for a packet-profile
binding, a trusted TCP selector sets the direct-route bit before conntrack confirmation.

4. `datagrams` (prerouting, -149): send admitted UDP to its generation's transparent listener, keeping
the original destination; drop UDP mappings with the direct-route bit; hand an echo request within its rates to
the hub's own stack (`guest_icmp`, `guest_ping`), where the generation's worker takes it.

5. `interception` (dstnat): drop the first packet of a flow past its TAP's rate (below); send TCP without a pinned
direct route to the generation's listener; translate pings of the gateway to the listener address.

6. `input`: accept translated traffic, and UDP and ICMP marked for the hub's own stack; `local_source` (input, srcnat)
translates their source by generation, so identical guest tuples of two slots stay apart.

7. `forward`: permit pinned trusted TCP toward the uplink and established replies; drop everything else a TAP
sends. **No TAP can forward to another TAP.**

8. `translate` (postrouting, srcnat): translate forwarded direct traffic by generation.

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
makes the entry again, and TCP connections not open yet or closed. Open connections (bounded by the egress worker), trusted
direct flows and entries of no zone stay. A trim that found nothing waits 20 s, each further one twice as long, to 5 min.
A TCP connection not open yet, or closed, leaves the table after 30 s instead of the kernel's 60 to 120 s.

The hub's table `inet` holds these base chains; `guest_icmp`, `guest_ping`, `direct`, `dns` and `inspected` are regular chains jumped to. A second table, `netdev`, holds one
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
| `translate` | postrouting (nat), srcnat (100) | accept |
| `toguest` | postrouting, 300 | accept |

**Interception.** A binding's slot sits in `intercept_dns` (profile `packet`) or `intercept_inspected` (`http_tls_sni`). `interception` sends a slot of
`intercept_inspected` through `inspected` then `dns`, and a slot of `intercept_dns` through `dns`; `dns` translates **every** TCP flow (not only port 53)
to the generation's listener, so the worker judges every TCP flow of both profiles. `datagrams` sends the UDP of both sets to the transparent listener.
Only a slot of `intercept_dns` may take the direct route: `generation` jumps `direct` for its TCP, and `toguest` drops a direct flow of any other slot.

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

A forwarded reply arrives on the uplink in the default zone; its reply tuple names the generation's unique
transit address, so it finds its own connection. The hub translates it back and routes it to the steer
device; `toguest` (postrouting, 300) gives it its connection's generation mark and drops it unless the
generation is in `guest_open`. The hub's `output` chain drops what the hub would route out of a TAP,
drops a listener's packet whose admission mark is not in `open`, and limits each generation's ICMP errors.
`slot` admits an IPv6 source that is the guest's address, the EUI-64 link-local address of the guest MAC or `::`. A guest may solicit a router only
from `::` to `ff02::2` at hop limit 255 (`input` accepts one per second per TAP after a burst of 4; it drops every other solicitation); an IPv6-only
guest's agent sends its one solicitation from `::`. Where the node's resolver is IPv6, the slot's egress worker answers with one advertisement from the
EUI-64 link-local address of the gateway MAC (bound transparently, so the hub needs no address of its own) to `ff02::1` out of the TAP at hop limit 255
(router lifetime 0, no prefix, an RDNSS option of infinite lifetime naming the resolver), at most once a second per TAP; `output` lets only a router
advertisement leave by a TAP. The hub itself sets `accept_ra=0` and `router_solicitations=0`.

Two guests with one address that send from one port to one destination are told apart by their zones in
the hub and by their transit addresses past it; their intercepted flows are two connections because their
listener ports differ.

#### The hub's rules

`T` is `"at<tag>*"`, the hub's TAPs; `L4` is `192.0.0.8` and `L6` `100::1`; `DIRECT` is `ct mark & 0x400000 != 0`.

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

3. The trusted-route sets:

   - `direct_tcp4` (`type ipv4_addr . inet_service; flags interval`) and `direct_tcp6`, each flushed and refilled.

   - Selectors are grouped by port; each port's networks are aggregated, then one element `<net> . <port>` is written for each. nft refuses overlapping concatenated ranges, so ports are aggregated one at a time.

4. Base chains, in this order:

| Chain | Type and hook | Priority | Policy |
|---|---|---|---|
| `bounds` | filter prerouting | −460 | accept |
| `slot` | filter prerouting | −450 | accept |
| `generation` | filter prerouting | mangle | accept |
| `datagrams` | filter prerouting | −149 | accept |
| `local_source` | nat input | srcnat | accept |
| `interception` | nat prerouting | dstnat | accept |
| `guest_icmp`, `guest_ping`, `direct`, `dns`, `inspected` | regular | — | — |
| `input` | filter input | filter | **drop** |
| `forward` | filter forward | filter | **drop** |
| `output` | filter output | filter | accept |
| `translate` | nat postrouting | srcnat | accept |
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

   4. `iifname T DIRECT meta mark != @intercept_dns drop`

   5. `iifname T meta mark @intercept_dns meta l4proto tcp jump direct`

- **direct**

   1. `ct status confirmed return`

   2. `meta l4proto tcp ip daddr . tcp dport @direct_tcp4 ct mark set ct mark | 0x400000`

   3. the same for `ip6` and `@direct_tcp6`

- **datagrams**

   1. `iifname != T return`

   2. `meta l4proto { icmp, ipv6-icmp } jump guest_icmp`

   3. `meta l4proto != udp return`

   4. `DIRECT drop`

   5. For each family, in order:

      - `ip daddr L4 drop`;

      - for the set `intercept_dns`, then for `intercept_inspected`: `meta nfproto ipv4 meta l4proto udp meta mark @<set> tproxy ip to L4 : meta mark map @listen_port meta mark set 0x200000 accept`.

   6. A final unconditional `drop`.

- **guest_icmp,** per family: `ip daddr <gateway4> return`, `ip daddr L4 drop`, `icmp type echo-request jump guest_ping`; IPv6: the same with `ip6` and `icmpv6`.

- **guest_ping**

   1. `add @echoes { iif limit rate over 10/second burst 20 packets } drop`

   2. `limit rate over 1000/second burst 1000 packets drop`

   3. for the set `intercept_dns`, then for `intercept_inspected`: `meta mark @<set> meta mark set 0x200000 accept`

   4. A final unconditional `drop`.

- **interception**

   1. `iifname != T return`

   2. `DIRECT return`

   3. for TCP, then for every other protocol: `meta l4proto tcp meta mark @own_tcp update @refused { iifname } counter name refused_tcp drop`, then `meta l4proto tcp meta mark != @own_tcp add @new_tcp { iif limit rate over 500/second burst 2000 packets } update @refused { iifname } counter name refused_tcp drop`; the others with `!= tcp`, `ct mark`, `@own_datagrams`, `@new_datagrams` and `refused_datagrams`

   4. `meta mark @intercept_inspected jump inspected`

   5. `meta mark @intercept_dns jump dns`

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

- **forward**

   1. `ct state invalid drop`

   2. `DIRECT meta l4proto udp drop` (both directions)

   3. `iifname T oifname "hup" meta l4proto tcp DIRECT accept`

   4. `iifname T drop`

   5. `iifname "hup" oifname "steer0" ct state established,related accept`

- **output**

   1. IPv6 profiles only: `oifname T icmpv6 type nd-router-advert accept`

   2. `oifname T drop`

   3. `meta mark & <range mask> == <range prefix> meta mark != @open drop`

   4. `meta mark 0x200000 meta l4proto { icmp, ipv6-icmp } drop`

   5. `icmp type { destination-unreachable, time-exceeded, parameter-problem } add @errors { meta mark limit rate over 50/second burst 20 packets } drop`

   6. `icmpv6 type { destination-unreachable, packet-too-big, time-exceeded, parameter-problem } <same limit> drop`

- **translate**

   1. `iifname T oifname "hup" meta nfproto ipv4 snat ip to meta mark map @snat4`

   2. the same with `ipv6` and `@snat6`

- **toguest**

   1. `oifname "steer0" ct mark != 0 meta mark set ct mark & 0xffbfffff`

   2. `oifname "steer0" DIRECT meta mark != @intercept_dns drop`

   3. `oifname "steer0" meta mark != @guest_open drop`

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

   - the hub's open: `open[admission mark]` + `guest_open[generation]` (one batch), and before them, for a sandbox with a rate of its own, `own_tcp[generation]` and `own_datagrams[generation]`; the close destroys all four;

   - the hub's transfer: destroy the old `open[mark]` and add the new one;

   - the host gate: root `open[mark]`.

   - Keys are the u32 in native byte order. An `ifname` key is 16 bytes, zero-padded.

   - Closing a hub that is gone counts as done; opening one is an error.

- **Seal at start,** in one batch:

   - flush the maps `slot_mark`, `slot_zone`, `snat4`, `snat6`, `listen_port`, the sets `intercept_dns`, `intercept_inspected`, `own_tcp`, `own_datagrams`, and the steer table's `steer`;

   - add `build` of every live and stocked slot, and `bind` of every bound one with the rate of its own, one set's elements joined, 256
     a message (4,096 slots are some 100 messages, not 25,000, and as many acknowledgements);

   - `guest_open` and `open` are left alone.

## The policy table

`ar_policy_<node id>` is one static table for the whole node; a sandbox is data in it.

| Chain | Rule |
|---|---|
| `prefilter` (prerouting) | Ignore every interface but the uplink's root end; drop a source not in `ident4`/`ident6` for its interface; jump through `predispatch4`/`predispatch6`, by source, to the digest's deny chain |
| `input` | Send every packet from the uplink to `from_jail`; drop a packet claiming a transit address from another interface; drop a packet to the transit pools arriving on any interface but `lo` |
| `from_jail` | For a packet from the hub to the node itself: accept established or related state and IPv6 neighbour discovery; drop the rest |
| `forward` | Check established replies against the original tuple and dispatch by destination; drop unsolicited replies, invalid state and direct NAT64 traffic; dispatch by source through `dispatch4`/`dispatch6`; terminal drop |
| `output` | Return every packet without a mark of the node's range; drop what an egress worker sends to the deny set, and count it |
| `postrouting` | Masquerade forwarded TCP and control protocols with `fully-random` |

| Element set | Key | Value |
|---|---|---|
| `predispatch4`, `predispatch6` | Transit address | Jump to `d_<digest>`: the deny set |
| `dispatch4`, `dispatch6` | Transit address | Jump to `f_<digest>`: the packet rules of the policy layers |
| `ident4`, `ident6` | Uplink name and transit address | — |
| `src4`, `src6` | Transit address | — |
| `fences`, `states` | Generation mark | —; the element's comment is the activation's evidence |

**How a composition becomes chains.** A binding's composition is restrictions, optional grants, and the components both are
made of ([contracts/api/network-policies.md](../../contracts/api/network-policies.md)). Each component document gets three
chains, named by the document's digest in hex, shared by every composition that names the document and not written again
when another binding already prepared them:

| Chain | Rules |
|---|---|
| `c_<doc>_d` | The document's deny rules, each with verdict `drop` |
| `c_<doc>_r` | The document's allow rules with verdict `return`, then a final `drop` |
| `c_<doc>_g` | The document's allow rules with verdict `accept` |

`allow: unrestricted` is one rule with no match; `allow: none` adds no rule. **A rule that names any domain is left out of the
kernel**, even where it also names networks: an uninspected packet carries no domain evidence and the rule's dimensions are
conjunctive, so matching only its networks would over-permit ICMP and trusted direct TCP. A rule's matches are the
`ct original` protocol (none for `any`), its destination networks split by family, truncated, sorted and deduplicated (one
rule for each family that has any), and its sorted, deduplicated destination ports.

A digest's two chains then compose the documents:

1. `d_<digest>` drops by destination each range of the node's deny set.

2. `f_<digest>` drops on `ct original` destination in each range of the deny set; jumps to the `d` chain of every
component, once per document; jumps to the `r` chain of each restriction; then, with no grants list, `accept`, and
otherwise jumps to the `g` chain of each grant and ends with `drop`.

A release removes chains most-dependent first: `f`, then `d`, then the component chains no binding names.

A digest's chains are written once per process and shared by every sandbox bound to it:

| Change | Transaction |
|---|---|
| The first bind of a digest in a process | The digest's chains and the binding's elements together |
| A later bind | The elements alone; a refusal sends the chains once more |
| A release | `destroy element` of the binding's elements and activation marks (an absent element is no error) |
| A digest falls out of the last 8 idle digests | `delete chain`, one each; the kernel refuses a chain an element still jumps to |

A transaction the kernel refuses fails the bind or release; the node starts no `nft` in its place. At
start, recovery seals the table to exactly the live bindings in one transaction and removes chains no
live binding names. A transit address with no dispatch element meets the terminal drop: an unclaimed
stocked slot, a released sandbox and a topology no create has taken send nothing.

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

- **Install, in order:**

   1. `add table inet ar_policy_<node>`.

   2. Base chains, each added then flushed:

      - `prefilter`: filter prerouting **−300**, accept;

      - `input`: filter input **−500**, accept;

      - `forward`: filter forward **−500**, accept;

      - `output`: filter output **−300**, accept;

      - `postrouting`: nat postrouting srcnat, accept.

   3. The regular chain `from_jail`.

   4. Verdict maps `predispatch4` and `dispatch4` (`ipv4_addr : verdict`), and `predispatch6` and `dispatch6` (`ipv6_addr : verdict`).

   5. Sets:

      - `ident4` (`ifname . ipv4_addr`) and `ident6` (`ifname . ipv6_addr`);

      - `src4` and `src6`;

      - `binding_fences` and `binding_states` (`type mark`).

   6. The counter `denied_dials`, which keeps what it counted.

- **Rules:**

   - **prefilter**

      1. `iifname != W return` (the only rule the host's own traffic pays)

      2. `meta nfproto ipv4 iifname . ip saddr != @ident4 drop`

      3. the IPv6 rule with `@ident6`

      4. `meta nfproto ipv4 ip saddr vmap @predispatch4`

      5. the IPv6 rule with `@predispatch6`

   - **from_jail**

      1. `ct state established,related accept`

      2. `meta l4proto ipv6-icmp icmpv6 type { nd-neighbor-solicit, nd-neighbor-advert } accept`

      3. `drop`

   - **input**

      1. `iifname W jump from_jail`

      2. `meta nfproto ipv4 ip saddr @src4 drop`

      3. the IPv6 rule with `@src6`

      4. for each transit pool: `iifname != "lo" ip|ip6 daddr <pool> drop`

   - **forward**

      1. `oifname W ct state established,related ct direction reply meta nfproto ipv4 ip daddr vmap @dispatch4`

      2. the same for IPv6 with `@dispatch6`

      3. `oifname W drop`

      4. `iifname != W return`

      5. `ct state invalid,untracked drop`

      6. for each NAT64 prefix: `ip6 daddr <prefix> drop`

      7. `meta nfproto ipv4 ip saddr vmap @dispatch4`

      8. the IPv6 rule with `@dispatch6`

      9. `drop`

   - **output**

      1. `meta mark & <mask> != <prefix> return` (the only rule the host's own packets pay)

      2. where the deny set holds the node's resolver: `<ip|ip6> daddr <address> meta l4proto { tcp, udp } th dport <port> accept`

      3. `ip daddr { <the deny set> } ip saddr != 127.77.0.2 counter name "denied_dials" drop`

      4. `ip6 daddr { <the deny set, and its IPv4 part under each NAT64 prefix> } counter name "denied_dials" drop`

   - **postrouting**

      1. `iifname != W return`

      2. For each masquerade source: `<ip|ip6> saddr <pool> meta l4proto { tcp, icmp, ipv6-icmp } masquerade fully-random`, then `<ip|ip6> saddr <pool> masquerade`.

   - **Masquerade sources.** Both pools are, the IPv6 one as `nat66`. The plan takes each pool with or without it; the daemon sets both, and no key
turns one off: routed IPv6, whose guests leave the host under a globally routed prefix, is not built.

- **A binding's elements.** For each transit address A of the generation, with the interface = the uplink root end:

   - `predispatch[A]` = `jump d_<hex>`;

   - `dispatch[A]` = `jump f_<hex>`;

   - `ident[<uplink root end> . A]`;

   - `src[A]`.

   - A removal names keys only. `unbind` also destroys `binding_fences[gen]` and `binding_states[gen]`.

   - The digest must be `sha256:` plus 64 lowercase hex characters; the interface must start with the node's link prefix, or the bind is refused.

- **Bind.** If the digest's chains are already written in this process, send the elements alone. If that fails, or the chains are not written, send one transaction: the chains (component chains not yet prepared), then the elements.

- **Rebind** (a digest change on a closed admission). Destroy the old elements first, then bind the new ones. In between, the address meets the terminal drop. On error the binding owns nothing. Rebinding an unbound binding is an error.

- **Start.**

   1. Refuse if `nft list tables inet` shows another node's `ar_policy_<id>` whose tag equals ours.

   2. Apply the install in place.

   3. If that fails, apply `delete table inet ar_policy_<node>` plus the install, atomically. This is fail-closed; recovery rebinds every live sandbox.

   4. After an in-place install, try `delete chain … intercept` (a retired chain).

   5. **Seal**, in one transaction: flush the four maps and `ident4`, `ident6`, `src4`, `src6` (not the evidence sets), then add every live binding's elements.

   6. **Sweep chains:** `delete chain` each `hold_<iface>_<16 hex>` first; then each `d_`/`f_<64 hex>` (optionally with the suffix `_a<digits>`) that no live digest names, longest name first; then each `c_<64 hex>_{d,r,g}`. A refusal is ignored.

- **Purge.** At most 16 generations a transaction, each destroying all of the elements above.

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

- The kernel's rules hold the new set for every guest from that start: the seal writes the chains of
each live digest again from the set the control process read, under the name the digest has, and
`output` drops what any worker sends to it. **A range that was added is closed to every running guest at once**,
its open flows too: their packets are dropped, and they end by their own timeouts.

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
40, 48, 56, 64 or 96, none overlapping another or a trusted direct route. **A site whose translator has a prefix of its own names it there**: without it
the metadata service and the private networks behind the translator are public IPv6 addresses to the node. The prefixes are part of the deny set, so of
its digest and of a worker's version. The policy table drops them as a destination of forwarded traffic. Link-local and loopback are denied by range. The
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

- The **effective digest** names the composition, the inspection profile, the node's deny set and the DNS servers: a pair
of a policy and a server list has kernel chains of its own, and `d_<digest>` holds the deny set, so a change of the deny
set is a new digest. It is SHA-256 over `"sandbox-effective-network\0\x02"`, the composition digest, one byte (1 where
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

A pause writes the inline document its guest ran under into the checkpoint's closure, as the member
`network-policy`, before the seal; a resume or restore that holds no document of that digest reads it from
the closure, checked against the digest its request names, and reads the control plane only where the
closure carries none.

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
them out; a successor burns the reserved block. A ledger from another host boot starts a fresh epoch.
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

1. Allocate a mark and record the admission `open` in `native_admissions`. A start into a slot that
stands, pooled or stocked, writes this record in the same transaction as its network's `prepared`
journal, before it arms the slot ([topology.md](topology.md#build-adopt-and-release)); a start that
builds its slot writes it alone once the slot is armed. A record replaces only a retired admission.
The record names the run's slot, its TAP, generation and plan digest, which a control process that was
killed leaves nowhere else ([topology.md](topology.md#restart)); it costs a start no write of its own.
"Recorded `open`" means the gates may be open. A failure before step 3 releases the network, which
closes this admission; a close whose elements are absent cuts nothing and still queues the `Retire`. A close cuts the
host's gate whatever the hub answered, since either alone stops the guest's traffic to the outside, and it is done
when both are cut.

2. Queue an `Admit` with the hub's namespace descriptor for the slot's egress worker, and the TAP's
counters as the control process reads them while it writes the message
([egress-workers.md](egress-workers.md#usage)). **The open waits for no answer.** The answer is kept beside the
admission's place, and a start whose guest mounts through the worker's listeners waits for it before it asks the
guest ([node/mounts.md](../mounts.md#live-mounts)).

3. Add the admission's mark to the hub's `open` set and the generation's mark to `guest_open`.

4. Add the mark to the root `open` set.

5. A close records `closing`, removes the hub's elements, then the root's, records `retired`, and queues a
`Retire`.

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
live mounts it could not be asked for without a network. Until then its network status is `pending` with the reason, and
`native_runs_without_network` counts it. A restart finds such runs by their records. An admission that is recorded open
and that the network plane did not take back is stated again as it is, so what its worker serves goes on. A binding that a failed policy update
closed is not opened this way: an update or a resume repairs it.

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

1. **Stage.** Write the new digest's chains, if absent, and a hold chain `hold_<generation mark %08x>_<serial %016x>` that
jumps to the new `d_` and `f_` chains, so no release can delete them while the update runs (the hold goes when the
preparation drops; a start removes leftover `hold_*` chains). Write the kernel evidence with phase `staged`. No
permission has changed yet.

2. **Prepare the worker.** Send `PolicyTransfer` with phase `PREPARE` and wait for its acknowledgement: the egress worker
gives the new mark to its listeners and to every flow that the new policy does not deny, and cuts nothing, so an update given
up here costs no connection ([egress-workers.md](egress-workers.md#a-live-update-in-the-worker)). A repair (the old admission is not open) instead cuts the old
admission and prepares a closed one. **A preparation that leaves less than 1 s of the update's budget, or a quarter of it
where that is less, ends the update here**: the binding that stood stays, where a commit with no time for its publication
would end in a closed network.

3. **Commit, under the sandbox's gate.** Transfer the hub gate of the slot's generation; then, in one root transaction,
destroy the old dispatch and identity elements, add the new ones, `destroy` the old mark and `add` the new mark in the
marks table's `open` set, and write the evidence `committed`.

4. **Publish.** Record the update `transferring`, send `PolicyTransfer` with phase `PUBLISH`, and report `applied` once the
worker acknowledges: it has cut the flows that the new policy denies, whose mark passed no gate since the commit, and judges by
the new policy. Local records settle afterward. The acknowledgement of a publication, or of an update given up, is
waited for at least 1 s, whatever the budget left.

**The evidence** is two elements keyed by the generation mark (`0x%08x`), in the sets `binding_fences` and
`binding_states`, each written destroy-then-add and never by a flush of the set. The fence element's comment is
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
Recovery reads kernel evidence before rebuilding dispatch: a proven commit wins over an older local row; an
unproven activation stays closed. A commit whose publication nobody saw is recorded under its digest and revision and
reported `transferring`, with `last_applied_revision` the one before, until the worker serves the replacement; no
missing answer of a worker closes it, and a further restart binds it as any other run. An update rechecks each established connection's actual target and aliases
without another DNS lookup. A live update keeps the DNS servers; a node refuses an update that changes them.

## Trusted direct routes

An operator may send selected TCP through kernel forwarding with fully random SNAT
(`network.native.trusted_direct`: up to 256 TCP/CIDR selectors and 4,096 destination ports in total). Only a
`packet`-profile sandbox uses them; HTTP/TLS inspection, domain rules and audit stay on the workers. **A
trusted route grants no permission**: the sandbox's packet rules, the deny set and the admission gates still
apply. Selectors live in two shared interval sets by family; the conntrack mark holds the routing bit, so
routing adds no per-flow allocation. Confirmed flows keep their routing choice; removing a selector affects
new connections only. Selectors that overlap a NAT64 prefix, and UDP selectors, are refused. Direct routing
avoids proxy sockets, pipes and copies, but keeps conntrack and SNAT costs; fully random SNAT reduces, and does
not remove, the unconfirmed-tuple collision race.
