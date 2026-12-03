---
id: 19
title: "R2 e2b.sdk on real Firecracker needs real EROFS/ext4 template images"
type: test-infra
labels: [type/test-infra, area/harness, area/control-plane, priority/p2]
status: open
opened: 2026-12-04
milestone: M7
---

## Summary

`r2.e2b.sdk` registers an envd template whose root images are fake: files of the right size with
their first 4 KiB filled with one byte value. On the simulated backend that is enough; on real
Firecracker the guest kernel tries to mount them, and the guest panics about 4 s after boot, so the
create fails and the scenario never reaches the SDK's calls.

## What is not validated

The pinned E2B SDK (`e2b==2.26.0`) creating, listing, running in and killing a real guest through
the cell's E2B facade.

## Current environment and why it falls short

- `crates/tools/bench/tests/acceptance/cell.rs`, `register_envd_template`: builds `layer.erofs`
  (2 MiB, filled with `0x10`) and `upper.ext4` (8 MiB, filled with `0x20`), encodes them with
  `RemoteImage::encode` as an overlay lower and upper, and registers the version with
  `envd_version`.
- A real guest needs a mountable EROFS lower and ext4 upper holding the agent and `envd`.

## Required environment

Real template images built by the harness (or fetched from the guest image pipeline): an EROFS
lower with the guest userland and `envd`, an ext4 upper made by `mkfs.ext4`, for the host's
architecture.

## Evidence

Firecracker backend on the Lima VM, two runs:

```text
r2.e2b.sdk  fail  38.8 s  the E2B flow failed: ... e2b.exceptions.SandboxException: 503: the nodes tried failed the create; ...
r2.e2b.sdk  fail  36.7 s  (rerun, same)
```

The guest panic about 4 s after boot is reported from the guest console; the console log was not
kept.

## Proposed next steps

1. Build real images in the harness (reuse the guest image pipeline for the root used by the R1
   scenarios, add `envd`).
2. Keep the fake images for the simulated backend only, chosen by backend.

## Acceptance criteria

- [ ] `r2.e2b.sdk` passes on Firecracker (the nested Lima VM is enough).
- [ ] It passes on the simulated backend (one simulated run in the same period failed with a `500`; not investigated).

## References

- `crates/tools/bench/tests/acceptance/cell.rs` (`register_envd_template`), `crates/tools/bench/tests/acceptance/r2.rs` (`e2b_sdk`)
- `docs/contracts/e2b-facade.md`, `docs/artifacts/template-images.md`, `docs/implementation/acceptance.md` (R2)
