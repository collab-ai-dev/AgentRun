# Node vectors

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The node's own record vectors |
| Owner area | node |
| Depends on | [node/restart-and-adoption.md](../../node/restart-and-adoption.md#owner-lease), [vectors/README.md](../README.md) |

| File | Holds |
|---|---|
| `owner-lease.valid.json` | A test key (`key_hex`) and owner claims, each with `verifies` or `refused`: a claim with a tenant, one without, and one whose generation was changed after signing |
