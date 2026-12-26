# Keys and credentials

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Every credential of the system: who presents it, to whom, who checks it and what it grants; the one-secret-one-identity rule; secret files; rotation; the ticket keys; the owner lease key; node identities; transport identities |
| Owner area | security |
| Depends on | [security/isolation.md](isolation.md), [contracts/tickets.md](../contracts/tickets.md), [contracts/api/admin.md](../contracts/api/admin.md#roles) |

## Credential directions

| Credential | Presented by | To | Grants |
|---|---|---|---|
| Tenant bearer | A client | API servers (or a standalone node) | The tenant's routes; checked with the tenant's `auth_epoch` at every route |
| Tenant E2B key | An E2B SDK | API servers | The facade's calls for that tenant |
| Node admin token | An operator | A node's admin routes | Node administration; never tenant ownership |
| `nodeIdentity` | A node | API servers | Registration, archive commits, handoffs, peer discovery, policy sync: what a node asks of the cell |
| `nodeControl` | API servers, the admin worker, the collector | A node | Node verbs, the fact stream and the placement channel: what the cell asks of a node |
| Service tokens | The public ingress, the warm controller, the migrator, a metrics scraper | API servers | Their own routes only |
| Store role tokens | API servers, the admin worker, the collector, a scraper | The control store | The store routes of the caller's role only |
| Metrics token | A metrics scraper | A process's own metrics listener, where other hosts reach it | Its metrics ([operations/metrics.md](../operations/metrics.md#where-metrics-are-served)) |
| Capability ticket | A client | The public ingress, owner ingress | One sandbox's data plane: all of it (`connect`), or one port of it (`ingress` over HTTP, `port` as a raw stream). A link for a browser never carries a `connect` ticket ([contracts/tickets.md](../contracts/tickets.md)) |
| Forwarded metadata key | The public ingress | Owner ingress | That this request, client address and scheme passed a public ingress |
| SDK daemon credential | Owner ingress | The guest's SDK daemon | The daemon's calls; never seen by a client |
| Toolkit source key | A tenant, in a build request; the admin worker, sending a build again | The building node | Reading the toolkit's source objects |
| Toolkit seal key | Nobody: the API servers (`[toolkits] seal_key_file`) and the admin worker (`--toolkit-seal-key-file`) hold it | — | Sealing a toolkit build's source into its operation record, and opening it to send the build again ([node/toolkits-and-exports.md](../node/toolkits-and-exports.md#build)) |
| Peer range identity | A node's remote process | Another node's remote process | Peer reads, by membership ([contracts/peer-transport.md](../contracts/peer-transport.md)) |
| Owner lease key | The node's control process (`<system_dir>/owner.key`, 32 random bytes, 0600) | Itself, after a restart | The HMAC-SHA256 owner claim each VMM keeps, verified when a restarted control process adopts the VMM ([node/restart-and-adoption.md](../node/restart-and-adoption.md#owner-lease)) |
| Peer uid | Node processes | Each other | The node channels (`SO_PEERCRED`) |

## Rules

1. **One secret is one identity.** API servers refuse to start, and a reload refuses itself whole, when two identities hold one secret: tenants, node identities, the `nodeControl`
role, every service role, E2B keys, the store token and the toolkit seal keys are each their own. The store refuses to start when two of its roles share a token.

2. `nodeIdentity` and `nodeControl` never mix: each is its own file on the node and its own entry per node on the API servers. A node identity proves its `node_id`, not its tag;
the store binds the tag at first registration.

3. **Every secret file** is a regular file of at most 16 KiB, with no group or other permission, opened without following a symlink; a process refuses a start or a reload that
finds one outside these rules. A file that lists every node's control token may have 1 MiB. `agentrun-secret-file` holds the rule; [Secret files in pods](#secret-files-in-pods) says how a pod meets it.

4. A process reads every secret at its start and again on `SIGHUP`, and installs the new tables whole. **Rotation needs no restart**: add the new token, reload, move every holder to
it, remove the old one, reload. A role token file of the control store holds one token to a line, the oldest first, and the store counts the requests
of each (`agentrun_control_store_role_requests_total{role,token}`): the old line goes once its count stands still. The admin worker and the collector also look at their secret files every 5 s, and
take a change by themselves.

5. A credential never appears in a log, a metric, a record, a command line or an error; types that hold one print no secret, the generated
models of a request or an answer among them ([implementation/build.md](../implementation/build.md#code-generation)). The one record
that holds a credential holds it sealed: a running toolkit build's operation keeps its source key under the toolkit seal key (AES-256-GCM, bound to the
operation), and the store erases it when the operation ends, so at rest only a seal key's holders read it, and only while the build
runs ([decisions/open-questions-node.md](../decisions/open-questions-node.md#the-cells-side-of-toolkits-and-exports)).

## Secret files in pods

A kubelet mounts a Secret as links into a directory of its present version, owned by root and readable by the pod's group: no option of the volume makes files that rule 3 takes, and rule 3 stays
as it is, because other accounts exist on a node's host. A pod copies its Secret into memory instead:

| Part | It is |
|---|---|
| Volume `secrets-in` | The Secret, `defaultMode: 0440`, with the pod's `fsGroup`; mounted by the init container alone |
| Volume `secrets` | An `emptyDir` in memory, `sizeLimit: 8Mi` |
| Init container | The process's own image and account, with `--install-secrets <secrets-in> --into <secrets>` |
| Main container | Mounts `secrets` read-only |

`--install-secrets` comes before everything else a process does: it reads no configuration and needs no other flag. It copies each file that a name of the directory leads to, at most 1 MiB each and
4 MiB in all (a Secret also holds certificate chains; the bound of 16 KiB is checked where a secret is read), writes nothing when one is refused, and prints the names. A copy has mode 0400 and takes
its place by a rename, so a second run in the same pod succeeds. **A new secret in a pod needs a rollout**: the copy is made once in a pod's life, so the pod template carries a digest of the Secret as an
annotation.

## Ticket keys

API servers sign tickets with an Ed25519 seed; every verifier (the public ingress, each node's network process) holds the public halves by `kid`. A standalone node signs its own with
`auth.ticket_seed_file` and refuses to start unless its own public half is listed. A key rotates by adding its public half everywhere, signing with it, and removing the old half once the
longest ticket lifetime has passed. The network process never reads a seed.

An API server takes a new `ticket.signing_key_id` and seed file at `SIGHUP`. It refuses another seed under the key ID in use, because the verifiers would refuse every ticket,
and a key that `ticket.verifier_keys` does not list. Keep that list equal to the ingress's `ticket_keys`: it is what stops an API server from signing with a key that
no verifier holds yet.

## Forwarded metadata key

The public ingress seals the forwarded metadata with one key and owner ingress holds one or two: its file has one key a line, the newer one first, and either one opens a request. So the key of a
cell changes with no refused request, nodes before proxies ([operations/runbooks.md](../operations/runbooks.md#rotate-the-forwarded-metadata-key)). `agentrun_net_forwarded_total{key}` counts the
requests by the line that opened them, and the old key stays as long as `second` grows. A file that holds no key, more than two, or one key twice is refused at the start and at a reload, and a
reload installs the ticket keys and these together or neither.

A request's metadata is good for `forwarded_metadata_max_age_secs`, under whichever key. **Who holds the key may claim any client address and scheme** towards every node of the cell, and still
needs a ticket for each sandbox: the key is a statement about the path, not a grant.

## Transport

Each process that serves or dials TLS has an identity of its own: a certificate, its key, and the CA its peers' certificates chain to (`tls` in each configuration; `--tls-*` for the
store). The public ingress's identity serves its dials to API servers and owners, never the public listener. A node's data-plane listener has its own identity, not the control
process's. Peer reads use the node's range identity (`<system_dir>/range-identity.key`), an Ed25519 key shown as a raw public key.

**A renewed certificate needs no restart and no signal.** A process looks at its three files each 60 s, and at `SIGHUP`, and takes them when one changed. It takes a certificate and a key that belong
together and that are valid now, or none: a pair that is half written is refused, the old one stays in use, and the next change is tried again. New connections present the new certificate; an open
one keeps its own. Session tickets stay good under a new certificate and end with the CA: a resumed session shows no certificate again, so a client of a CA that was taken away would otherwise go on
by resuming for hours. A certificate with less than a fifth of its life left is reported once an hour.
