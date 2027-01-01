---
id: 71
title: "The API answers a node's rejection as invalid_request with its code only: the detail that names the code a phase rewrote is dropped, and three retryable host faults ended in a 400"
type: bug
labels: [type/bug, area/control-plane, priority/p2]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in be8036e3 and 6e1fb4dd"
---

## Summary

In run 4 on Cloud Hypervisor, `r2.cell-lifecycle.boot`, `.exec`, `.kill` and `r2.replica-loss` got
`400 invalid_request: a node refused the create: InvalidRequest`. The node's own log shows only retryable host
faults for those creates (`network_unavailable`, issue 0069), which should end in a 503. The API's message
carries the rejection's code and drops its detail, and the cell logs no placement decision, so the code the
node or the phase rule rewrote to `invalid_request` cannot be read anywhere.

## Environment

- Commit: `b6f9ce9` plus the working tree of issues 0053 to 0070 (`feat/linuxvm`)
- Host: bare-metal x86_64 KVM, Ubuntu 26.04, kernel 7.0, 240 CPUs
- Backend: Cloud Hypervisor v55 with AgentRun's series; full acceptance run 4, `--test-threads 1`

## Steps to reproduce

1. Run `r2.cell-lifecycle.boot` on a real backend so its first creates reach a node within a second of its
   `READY=1` (issue 0069).
2. Read the client's answer and the node's control log.

## Expected behavior

Three host faults end the create with 503 (`Unplaced::HostFaults`, "the nodes tried failed the create"), and
any 400 for a node's rejection names the refusal's detail, including the original code where a phase rule
rewrote it.

## Actual behavior

```text
create by boot: 400 invalid_request: a node refused the create: InvalidRequest
```

The node's log (`arxVdok6-control.log`) for the same create:

```text
18:36:45.174 bind the control listener and send READY=1 step=17
18:36:45.563 operation ... ended network_unavailable: no egress worker place for ar1-...-bnz4...: the egress worker supervisor is not running yet
18:36:45.591 operation ... ended network_unavailable: no egress worker place for ar1-...-5x4c...: the egress worker supervisor is not running yet
18:36:45.591 operation ... ended network_unavailable: no egress worker place for ar1-...-h3t3...: no egress worker version is active
```

## Logs and evidence

Above. The cell runs in the node's process and logs nothing of the attempts.

## Analysis

- The node answers `NetworkUnavailable` as `Failed { HostFault, NetworkUnavailable }`
  (`crates/runtime/node-api/src/placement.rs` `failure_of`), which the engine retries
  (`crates/control-plane/placement/src/engine.rs`, `NodeReply::Failed`) and ends with
  `Unplaced::HostFaults` (503).
- The engine fails with `Reason::Rejected` only for a node's `invalid_request`, `duplicate_conflict` or
  `sender_mismatch` rejection, or for a request it finds invalid itself (zero size, past `not_after`, bad
  constraints).
- A code illegal in its phase is read as `invalid_request` on both sides
  (`crates/runtime/launch/src/refusal.rs` `Refusal::in_phase`, which keeps the original code in the detail;
  `crates/common/placement-wire/src/convert.rs` `rejection`). For example, `capacity_unavailable` is legal only
  in a direct create.
- `crates/control-plane/api/src/create.rs` answers `Reason::Rejected(code)` with `"a node refused the create:
  {code:?}"`: the detail is not carried that far.
- Hypothesis, not verified: a fourth attempt went through an offer, and the node refused it with a code
  illegal in `create_with_offer`, which became `invalid_request`.

## Proposed next steps

1. Carry the rejection's detail into `Reason::Rejected` and the API's message.
2. Log the engine's terminal decision of a create (reason, node, attempt count) at `info`.
3. An engine test: three `HostFault` replies, then the path the engine takes, asserting a 503.
4. Fix whatever the reproduction shows.

## Acceptance criteria

- [x] A 400 for a node's rejection names the refusal's detail.
- [x] Creates refused by a node's host faults alone end in 503, never 400.
- [x] The cell logs each create's terminal decision.

## Fix (2026-12-08)

**The real path to the 400.** It is not the host faults. A host fault on a direct create is retried, and ends `Unplaced::HostFaults` (503). The new engine test shows this on a one-node cell, three creates each failed `network_unavailable`.

The 400 comes from the **offer path of any networked create**:

- The node priced a wait ticket's ready offer with `native_network: false` (`crates/runtime/node-api/src/placement/offers.rs`).
- The create that redeems the offer is charged its row's network slot. `CapacityLedger::redeem_offer` requires the two charges to be equal, so it refused with `invalid_request` "the create's charge (… 1 network slots) differs from its offer's (… 0 network slots)".
- That refusal is settled to the cell, which failed the create with `Reason::Rejected(InvalidRequest)`.
- Nothing journals it, which fits the run: no node failure in the log, and two VM launches on `areCWdOv`.
- The engine takes tickets when no node is immediate, which is likely after the host faults of issue 0069.

The new node-api test reproduces it: with the old charge it fails with exactly that rejection.

**Changes**

- `crates/runtime/node-api/src/placement/offers.rs` and `placement.rs`:
  - The ticket's room includes the network slot that its resource vector asks for (`native_network_slots`). This is the root cause.
  - A create with a live offer that is refused for room answers `node_fault`, not `invalid_request`. This follows sandbox-lab's `runtime_rejection`: the offer promised the room.
  - `check_create` answers in the phase of its caller, so the offer path answers in `create_with_offer`.
- `crates/control-plane/placement/src/engine.rs`:
  - Each attempt keeps the phase it was sent in. A `create_settled` and a query's answer are read in that phase, no longer always as a direct create. Before, a legal offer refusal such as `offer_invalid_or_expired` became `invalid_request` and a 400.
  - `Reason::Rejected { code, detail }` carries the node's detail. For the engine's own refusals, the detail says why.
  - `settle` logs each create's end at `info`: "a create is placed" or "a create is not placed", with the operation, the reason, the node and the attempt count.
- `crates/common/placement-wire/src/convert.rs` (`rejection`): when a phase rewrites a code to `invalid_request`, the detail names the original code ("X is not legal in <phase>: …"). `RejectionPhase::as_str` and `Display` were added in `agentrun-scheduling`.
- `crates/control-plane/api/src/create.rs`: the answer is "the create was refused: <code>: <detail>".

**Why there is no per-node network flag.** A node whose egress has just failed is not made to look unavailable for networked creates. That would need a new fact field, and the ceiling is fixed at start. It is no longer needed:

- Issue 0069's fix keeps a node from being ready before a group has a place.
- A later `network_unavailable` is a host fault. It is retried elsewhere, and the fault board trips the node after two.

**Design pages changed**

- `docs/node/admission-and-capacity.md`:
  - A ticket's room includes the network slot.
  - The rewritten detail names its code.
  - An offer's capacity refusal answers `node_fault`.
  - A settlement is read in its attempt's phase.
- `docs/contracts/placement.md`: the use of `detail`, and the rewrite naming its code.
- `docs/control-plane/scheduling.md`: a final refusal's 400 message, the phase rule, and the log of each create's end.

No wire field was needed.

**Tests** (x86_64 VM and macOS; clippy `-D warnings` clean)

- Engine:
  - `creates_a_lone_node_fails_for_want_of_its_network_end_unplaced_host_faults_never_invalid`
  - `an_offered_create_s_settlement_is_read_in_the_offer_s_phase`
  - `a_direct_create_s_settlement_names_the_code_its_phase_rewrote`
  - `each_create_s_end_is_logged_with_its_reason_its_node_and_its_attempts`. It needs `tracing-subscriber` as a dev-dependency of `agentrun-cp-placement`; `Cargo.lock` gains that one line.
  - `a_final_refusal_fails_the_create` now checks that the detail is carried.
- node-api:
  - `a_networked_create_redeems_the_offer_its_ticket_held_and_is_not_refused_as_invalid`
  - `a_code_illegal_in_its_phase_is_read_as_invalid_request` (extended).
- placement-wire: `a_code_illegal_in_its_phase_reads_as_invalid_request` (extended).
- API: `every_unplaced_create_has_its_public_answer` (the message).
- `cargo test` passes for `agentrun-scheduling`, `agentrun-placement-wire`, `agentrun-cp-placement`, `agentrun-cp-api`, `agentrun-cp-sim` and `agentrun-node-api`.

**Still owed:** the acceptance run of `r2.cell-lifecycle.*` and `r2.replica-loss` on Cloud Hypervisor.

### Follow-up (2026-12-08, run 7)

The fix priced every ticket that asks for a network slot with that slot. A node with no native network
(the simulated backend) gives the create's row no network, so the create is charged no slot. Its
redemption was then refused the other way round: "the create's charge (… 0 network slots) differs from its
offer's (… 1 network slots)". `r2.cell-lifecycle.*` failed on the simulated backend in the workspace tests,
on a different subset each run (only a create that redeems a ready offer meets the check).

- `crates/runtime/node-api/src/placement/offers.rs`: the ticket's room holds a network slot only where the
  ticket asks for one **and** the node runs a native network, as the create's row does.
- `crates/runtime/node-api/tests/placement.rs`: the networked-offer test runs on both kinds of node
  (`a_node_with_no_native_network_offers_a_networked_ticket_no_network_slot`). It fails with the
  acceptance's message when the node's setting is ignored.
- `r2.cell-lifecycle` (simulated): 11 passed, twice.

### Follow-up (2026-12-24)

The detail no longer reaches the tenant: it is text that another process wrote, and may name a path of the
host, a CPU template or a provider's address. The API answers one fixed text, and the line `a create was not
placed` carries the reason with its detail, the operation, the request ID and the nodes tried. The first half
of this issue (the detail can be read nowhere) is closed by that line; the acceptance run above is still owed.

## References

- Issue 0069 (the window that produced the host faults)
- `crates/control-plane/api/src/create.rs`, `crates/control-plane/placement/src/engine.rs`,
  `crates/runtime/node-api/src/placement.rs`, `crates/common/scheduling/src/refusal.rs`
