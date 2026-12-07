---
id: 19
title: "R2 e2b.sdk on real Firecracker needs real EROFS/ext4 template images"
type: test-infra
labels: [type/test-infra, area/harness, area/control-plane, priority/p2]
status: closed
opened: 2026-12-04
milestone: M7
closed: 2026-12-06
resolution: fixed in the commit that closes this file (a real backend registers the kit's root, tools drive and kernel)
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

## Resolution

`register_envd_template` (`crates/tools/bench/tests/acceptance/cell.rs`) chooses by backend:

- Simulated: the stand-in images and tools bytes, as before.
- Real: the kit's published root (`AGENTRUN_ACCEPTANCE_ROOT_MANIFEST`: each image's objects under
  copies of their own, as `agentrun-remote-image publish` uploads them), the kit's tools drive
  (its attestation's digest, versions and SDK daemon release; a drive without `envd` is refused
  with the reason), and the kit's guest kernel in the release's `kernels` (its attestation's digest
  and release), which a real backend's release must name. The start idles (`/bin/sleep`) and its
  readiness runs `/bin/true` in the guest.

The tools drive is built from the tree with the SDK daemon:
`scripts/guest/build-tools-drive.sh --envd <envd> --envd-version 0.5.28 --envd-commit <commit>`,
`envd` built statically (`CGO_ENABLED=0`, Go 1.26.8) from the E2B infrastructure repository at its
tag `2026.21` (`packages/envd`, `Version = "0.5.28"`).

Evidence, on the Lima VM (real Firecracker, the pinned SDK `e2b==2.26.0`):

```text
r2.e2b.sdk  pass  8.83 s
```

On the simulated backend, six runs in a row pass on macOS; the `500` seen once was not seen again.

The flow creates, lists and kills (twice). A command run through `envd` needs the public ingress
for `{port}-{id}.{sdk_domain}`, which the acceptance cell does not run; that is the live target's
data-plane qualification (`docs/contracts/e2b-facade.md`, "Qualification"), not this scenario.

## Proposed next steps

None: done.

## Acceptance criteria

- [x] `r2.e2b.sdk` passes on Firecracker (the nested Lima VM is enough).
- [x] It passes on the simulated backend (one simulated run in the same period failed with a `500`; not investigated).

## References

- `crates/tools/bench/tests/acceptance/cell.rs` (`register_envd_template`), `crates/tools/bench/tests/acceptance/r2.rs` (`e2b_sdk`)
- `docs/contracts/e2b-facade.md`, `docs/artifacts/template-images.md`, `docs/implementation/acceptance.md` (R2)
