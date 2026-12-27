# Network policies

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | A tenant's egress policy as a contract: the policy document, its rules, its canonical bytes and content digest, a selection of versions, the version routes (publish, read, list, retire, revoke), the tenant catalog and its bounds |
| Owner area | contracts |
| Depends on | [contracts/api/README.md](README.md), [node/network/enforcement.md](../../node/network/enforcement.md#policy-representation), [control-plane/store.md](../../control-plane/store.md) |

## The document

A finite immutable policy with no recursive references. **Explicit denies override every grant.** The serialized input and its normalized
form each fit 1 MiB.

| Field | Rule |
|---|---|
| `allow.mode` | `unrestricted`, `none` or `rules`; `rules` present and nonempty only for `rules` (at most 1,024) |
| `deny` | At most 1,024 rules |
| `audit` | `none` (absent), `metadata` or `full` |

A **rule**: `transport` (`any`, `tcp`, `udp`, `icmp`, `icmpv6`) and at least one nonempty `domains` (at most 16,384; exact names or
`*.` suffixes) or `cidrs` (at most 16,384) list, and optional `ports` (at most 1,024 ranges `{first, last}`, TCP and UDP only). Fields are
conjunctive; entries within a list are alternatives. **A domain matches authenticated proxy evidence, never a guest-supplied name without
verification of the destination address**; opaque TLS exposes the ClientHello name only, and a rule does not constrain encrypted HTTP
authorities.

## Canonical bytes

The content digest is `sha256:` of the canonical bytes:

| Part | Encoding |
|---|---|
| Header | `6167656e7472756e2d6e6574776f726b2d706f6c6963790002` (`agentrun-network-policy`, `0x00`, format 2) |
| Allow | `u8` tag (`unrestricted` 0, `none` 1, `rules` 2), then the allow rules for tag 2 only |
| Deny | The deny rules |
| Audit | `u8` (`none` 0, `metadata` 1, `full` 2) |
| A rules list | `u32` count, then rules |
| A rule | `u8` transport (`any` 0, `tcp` 1, `udp` 2, `icmp` 3, `icmpv6` 4), the domain list, the CIDR list, the port list |
| A list | `u32` count, then entries |
| A domain | `u8` kind (`exact` 0, `subdomains` 1), `u32` ASCII length, the bytes |
| A CIDR | `u8` family (4 or 6), the 4 or 16 network address bytes, `u8` prefix length |
| A range | `u16` first, `u16` last |

Integers are unsigned big-endian; no padding, terminator or trailing byte. **Normalization** before encoding: domains in lowercase IDNA ASCII
without a terminal dot, nonempty labels of letters, digits and interior hyphens, exact patterns before suffixes, then by ASCII name; CIDRs with
host bits cleared, IPv4-mapped IPv6 unmapped, covered or adjacent ranges merged, sorted by family, address, prefix; port ranges merged on overlap
and adjacency, sorted; rules sorted by transport tag, domain list, CIDR list, port list; identical selectors and rules once. Owner, policy ID,
version, state and catalog revision are excluded from the bytes.

## Selection

A sandbox's `network.policy` is a selection: `restrictions` (at most 16 references, intersecting), `grants` (at most 16, one union intersected
with every restriction), and optional `inline` content (intersecting). At most 16 named references in all, each pinned to an exact version: no
floating or recursive reference. The tenant's ceiling intersects all of it; the node's deny set and every explicit deny win. A request names a
selection, never a digest the server would compute. A missing `grants` list is neutral; **an explicitly empty `grants` list allows nothing**. A
reference is `{policy_id, version}`.

## Matching

| Case | Rule |
|---|---|
| A domain pattern | `example.com` matches that name only; `*.example.com` matches every deeper name and **not** the apex. `*` is allowed only as a whole leading label. An IP address is refused, alone or behind `*.`: a flow to an address proves no name, so the rule would match nothing; a network selector holds it |
| A DNS query | A query name passes a layer whose rules carry no domains (only CIDRs or ports): the answers are then judged, each address against that layer's CIDRs. DNS ignores a rule's transport and ports |
| A deny rule and DNS | A deny acts on a DNS query only where its transport is `any`; a CIDR deny acts once the answer's addresses are known |
| Ports | `ports` restrict TCP and UDP only: a rule with ports and transport `any`, `icmp` or `icmpv6` is refused at publish and at restore |
| ICMP | Judged by transport and destination range only |
| Unicode names | A trailing dot is stripped; a lowercase letters-digits-hyphens ASCII name with no `--` at label positions 3 and 4 is taken as is; every other name is mapped by UTS #46 (nontransitional processing, `UseSTD3ASCIIRules` false, hyphens allowed, length checked after) to Punycode ASCII, then lowercased and checked for length and labels |
| Addresses | The canonical form of [node/network/enforcement.md](../../node/network/enforcement.md#the-deny-set) applies before any match |

## Version routes

| Route | Body | Answer |
|---|---|---|
| `PUT /v1/network-policies/{policy_id}/versions/{version}` | The document | `201` with the record; `200` when the same content is already that version (content-idempotent); `409` when the version holds other content |
| `GET /v1/network-policies/{policy_id}/versions/{version}` | — | The exact version, its digest and its state (`active`, `retired`, `revoked`) |
| `GET /v1/network-policies` | `cursor`, `limit`, `policy_id?` | The tenant's versions |
| `DELETE /v1/network-policies/{policy_id}/versions/{version}` | idempotency key | `200`: **retired**: no new selection may reference it; running sandboxes keep it |
| `POST /v1/network-policies/{policy_id}/versions/{version}/revoke` | idempotency key | `200` with irreversible revocation evidence: no new reference, and every running binding that pins it is closed: the sandbox runs on with no network until a network policy update gives it another ([node/network/enforcement.md](../../node/network/enforcement.md#a-policy-that-is-revoked-under-a-sandbox)) |

`policy_id` matches `^[a-z][a-z0-9_-]{0,63}$`; `version` matches `^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$`. Publication of another version never
changes a running sandbox's pins. A tenant holds at most 10,000 versions, 10,000 contents and 100,000 changes; its catalog carries an `auth_epoch`
and a revision.

## Vectors

`vectors/network-policy/` holds documents with their canonical bytes and digest (normalization of every field kind, the empty `none` policy,
`unrestricted` with denies), and invalid documents: `rules` with no rules, a rule with neither domains nor CIDRs, ports on `icmp`, a domain with an
empty label, a domain that is an IP address, a CIDR with a bad prefix, and an oversize document.
