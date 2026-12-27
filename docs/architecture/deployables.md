# Deployables and failure domains

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Every deployable, the state it holds, its failure domain, and what keeps working when it is lost |
| Owner area | architecture |
| Depends on | [architecture/README.md](README.md), [node/README.md](../node/README.md), [control-plane/README.md](../control-plane/README.md) |

| Deployable | State | Lost | Keeps working |
|---|---|---|---|
| Node control process | The node database and shards (durable on the node) | Lifecycle calls on its node answer retryable; transparent resumes wait | Every guest, its network and its ingress; a restart adopts the VMMs |
| Node remote process | Backing records (not synced) | Remote-backed guests stall | Guests whose bytes are local; nothing ends; a restart takes devices back |
| Node network process | None (memory) | Owner ingress sessions | Egress workers, kernel gates, guests |
| Egress worker | None (memory) | The flows and pings of its group | Other groups; a restart replays admissions |
| VMM | The guest | That guest | Everything else |
| A host | Everything on it | Its guests (replicated ones restore elsewhere; archived ones resume on demand) | The cell |
| API server replica | Memory (view, operations, catalogs) | Its in-flight requests | Other replicas; nodes; data plane |
| Control store | Durable cell state (PostgreSQL) | Store writes: archived pauses, forks, template and profile writes, registrations | Creates and takes from the last policy snapshot and catalog; running sandboxes; data plane |
| Redis | Hints, approximate quota, announcements | Freshness; quota per its degrade mode | Ownership, termination, authorization (never decided by Redis) |
| Admin worker | Tenure (in the store) | Coordinated operations stop advancing; no reap, no pushes | Creates, takes, node lifecycle |
| Collector | Tenure (in the store) | Collection pauses | Everything; no data is lost by a stopped collector |
| Public ingress | Caches (memory, a node table file) | Its connections | Other replicas; direct connect-ticket traffic |
| Durable origin | Published objects | Cross-node restores and archives of objects only it holds | Local restores; peers serve what they hold |

**No deployable is a single point of failure or control on a hot path**: replicas are interchangeable, no hot path takes a store or RPC round trip, and every degradation is bounded and
observable ([AGENTS.md](../AGENTS.md)). A cell is the unit of failure for its store; cells share nothing.
