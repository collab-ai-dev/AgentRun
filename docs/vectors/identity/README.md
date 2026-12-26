# Identity vectors

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The identity vectors and how to read them |
| Owner area | contracts |
| Depends on | [contracts/identity.md](../../contracts/identity.md), [vectors/README.md](../README.md) |

| File | Holds |
|---|---|
| `sandbox-id.valid.json` | Each `text` with its `expect`: `tenant`, `id_hex` (the 128-bit value, big-endian) and `tag` |
| `sandbox-id.invalid.json` | Each `text` with the refusal the validation order gives first |
| `derived.valid.json` | Each derivation's named inputs (UUIDs as UUID text, integers as numbers) and its expected identity |
| `request-digest.valid.json` | Each route and body with its expected semantic digest; the first two bodies differ only in field order and a null, and share a digest |
