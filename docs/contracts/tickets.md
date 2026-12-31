# Capability tickets

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The one offline-verifiable data-plane credential: its format, claims, profiles, verification order, the verifier's cache, issuers and keys, rotation, lifetimes and what a ticket survives |
| Owner area | contracts |
| Depends on | [contracts/identity.md](identity.md#sandbox-id), [security/keys-and-credentials.md](../security/keys-and-credentials.md), [node/network/ingress.md](../node/network/ingress.md) |

## Format

One format serves standalone and managed deployments. A ticket is `atk1.<payload>.<signature>`: base64url (no padding)
of the canonical JSON claims, and of an Ed25519 signature over exactly those payload bytes; at most 8 KiB in all.

| Claim | Meaning |
|---|---|
| `ver` | Claims version, 1; another version is refused by number |
| `kid` | The signing key's ID: 1 to 128 characters of `[A-Za-z0-9._-]` |
| `profile` | `connect`: the agent stream, every port, and a desktop guest's screen, pointer and elements; `ingress`: one port through the path ingress; `port`: a raw stream to one guest port and nothing else, for what leaves the caller's hands, such as a browser's desktop link |
| `tenant` | Must equal the tenant the `sandbox_id` encodes |
| `sandbox_id` | The one sandbox granted |
| `port` | Present on an `ingress` and a `port` ticket only, 1 to 65535 |
| `iat` | Issue time, Unix seconds, for audit; refuses nothing |
| `exp` | Expiry, Unix seconds |

No other claim is allowed: a payload with an unknown claim is refused as malformed. The signer writes the claims as canonical JSON; a verifier verifies
the payload bytes **as received** and never re-encodes them.

**A ticket names no node, run, epoch or connection limit.** It survives pause, resume, rollback, archive, migration and a
cross-node restore. A killed sandbox has no route on any node and its ID is never reused, so its tickets reach nothing.

## Verification

One verifier, run by the public ingress and by owner ingress:

1. Check the length and the `atk1` prefix; decode both parts.

2. Parse the claims; a payload of another `ver` is refused as that version (`unsupported_capability_version`).

3. Check the shape: no unknown claim, the `kid` characters, the tenant against the `sandbox_id`, a port exactly on an `ingress` and a `port` ticket, integer
`iat` and `exp`. Every refusal of steps 1 to 5 is `invalid_capability`.

4. Find the public key by `kid`; an unknown `kid` is refused.

5. Verify the Ed25519 signature over the payload bytes.

6. Refuse the ticket past `exp` plus the configured clock skew (`tickets.clock_skew_secs`, 30): `capability_expired`.

7. Match the request: same profile, same sandbox, an operation the profile allows, the ticket's port where it names one.

**The cache.** A ticket that passed steps 1 to 6 is remembered under the SHA-256 of its whole token, in a fixed table of 4,096
places (512 buckets of 8) per key set. The next request with the same token takes the remembered claims through step 6 again,
against its own time, and then step 7. A token longer than 1,024 bytes, or not of the ticket shape, takes the full check without a
digest, so a refusal costs no more than a check. The table keeps no token, only claims. A reload with another key set builds an empty
table, so a ticket of a removed key is refused from the next request; a reload with the same keys keeps the table.
A bucket's readers share its lock, and each place has a mark that a request sets; a full bucket gives up an expired ticket first, else the
first place its hand meets without a mark, so a ticket in use stays while others come by once.
Measured (M-23, M-101): the full check 41.1 to 41.2 us; a remembered ticket 823 to 1,125 ns; one ticket on 64 threads 10.5 us;
a pool too large for the table costs at most 1 us more than the full check. A copy-on-write table lost: a hit took 430 ns at
64 threads, but a miss 60 us against 42 us for the full check. With one ticket on eight threads, the mark and the shared lock took 23 % off
a check. Evidence (AgentRun): M-358.

Neither verifier holds tenant state: tenant authorization happens at issue. A revoked tenant gets no further ticket, and its issued
tickets run to `exp`.

## Issuers and keys

| Deployment | Signer | Seed |
|---|---|---|
| Managed | API servers only; issuing reads no owner and no store | The API servers' configured seed |
| Standalone | The node's control process | `auth.ticket_seed_file`; a standalone node refuses to start unless `auth.ticket_keys` lists its public half |

A seed file holds the 32-byte Ed25519 seed as unpadded base64url text (surrounding whitespace ignored); it is a regular file, not a symlink, of mode
0600 or 0400 and at most 16 KiB. A public key is 32 bytes as unpadded base64url: inline in `ticket_keys = [{kid, public_key}]` on the public ingress,
or in a file named by `auth.ticket_keys = [{kid, public_key_file}]` on a node.

A managed node signs nothing. The network process verifies with the public keys in `auth.ticket_keys` and never reads a seed (the
process that parses every guest's egress must not mint tickets); its unit makes the seed file inaccessible. A key rotates by adding its
public half to every verifier, signing with it, and removing the old half once the longest ticket lifetime has passed; `SIGHUP` reloads
the network process's keys without cutting a connection.

| Lifetime | Bound |
|---|---|
| `connect` | `api_server.ticket_ttl_secs` (300) |
| `ingress` | The request's `ttl_secs`, at most 86,400 |
| `port` | The request's `ttl_secs`, 60 to 86,400; 28,800 where it names none, a working day in which a page may reconnect |

## Issue routes

A create's and a take's answers carry the first `connect` ticket; `POST /v1/sandboxes/{id}/connect` answers a renewed `connect` ticket and no endpoint; `POST /v1/sandboxes/{id}/ingress {port, ttl_secs}` answers an `ingress` ticket and the public ingress URL that carries it, `https://<port>-<id>.<browser domain>/?cap=<ticket>` where the cell has a browser domain, else `<ingress endpoint>/sandbox/{id}/{port}/?cap=<ticket>`, which is for programs and not for browsers ([contracts/api/sandboxes.md](api/sandboxes.md#tickets)); `POST /v1/sandboxes/{id}/ports/{port}/ticket {ttl_secs}` answers a `port` ticket. Each checks that the
caller's tenant owns the sandbox from the ID alone; neither reads the owner, and resume and rollback issue none.

## Vectors

`vectors/tickets/` holds valid tickets of each profile with their verifying keys and expected claims, and invalid ones: another `ver`, an unknown
`kid`, a tenant that does not match the ID, a port on a `connect` ticket, none on a `port` ticket, another port under the signature, an unknown profile, an unknown claim, a `kid` outside its characters, a flipped signature
byte, a ticket signed by another key, an expired ticket inside and outside the skew, an oversize token, and a token of the wrong shape. The checker's
Ed25519 is RFC 8032's and checks itself against the RFC's first test vector.
