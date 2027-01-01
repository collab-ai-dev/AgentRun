---
id: 65
title: "A Cloud Hypervisor restore takes the saved \"Host\" CPU profile for a profile file and refuses every checkpoint of a node without one"
type: bug
labels: [type/bug, area/vmm, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in 4f658982"
---

## Summary

Cloud Hypervisor saves `cpus.profile` in a checkpoint's `config.json` as `"Host"` when no profile
applies, and as `{"File": "<path>"}` otherwise. The node's restore rewrite treated any non-null
`profile` as a profile file. So on a node with no CPU profile it refused every checkpoint
("the checkpoint has a CPU profile and this node applies none"). A node with a profile had the
same mismatch in the other direction: the rewrite and `vm.create` sent a bare path string, which
the VMM does not accept as a profile. Fixed in the working tree by the agent that ran the x86_64
regression.

## Environment

- Host: x86_64 bare-metal KVM, kernel 7.0, Ubuntu 26.04; Cloud Hypervisor v55 with AgentRun's
  series; a node file that names no CPU profile.

## Steps to reproduce

1. A Cloud Hypervisor kit on x86_64, with issue 0064's capture fixes.
2. `acceptance --exact r1.lifecycle.pause-resume-memory`.

## Expected behavior

A checkpoint and a node that both have no profile restore. Where a node applies a profile, the
rewrite names this node's file (`docs/vmm/cloud-hypervisor.md`, "`cpus.profile` becomes this
node's profile file"). The VMM's API names a profile file as `{"File": path}`
(`upstream/cloud-hypervisor/vmm/src/api/openapi/cloud-hypervisor.yaml`, `CpuProfileConfig`).

## Actual behavior

```text
resume: 503 internal: ... ended vmm_failed: the VMM failed to restore
1: restore failed (not_applied): the VMM ch-...-2 was ended: restore is unsupported:
   the checkpoint has a CPU profile and this node applies none
```

## Logs and evidence

As above. After the fix, `r1.lifecycle.pause-resume-memory` and `r1.lifecycle.rollback` pass on
Cloud Hypervisor on the x86_64 host.

## Analysis

`CpuProfileConfig` on x86_64 is `enum { Host, File(PathBuf) }` with serde's external tagging
(`upstream/cloud-hypervisor/arch/src/x86_64/cpu_profile/mod.rs`). Other architectures have only
`Host`. The node's unit test used a bare path string as the saved profile, so it encoded the same
misreading.

## Proposed next steps

Working tree (not committed):

1. `crates/vmm/cloud-hypervisor/src/restore.rs`: a saved `"Host"` counts as no profile
   (`HOST_PROFILE`); a node's profile is written as `{"File": path}` (`profile_value`).
2. `crates/vmm/cloud-hypervisor/src/api/model.rs`: `CpusConfig::profile` serializes as
   `{"File": path}` (`profile_file`).
3. Tests: `restore.test.rs` (`"Host"` restores where the node has none, and is refused where it
   has one; a `File` profile is rewritten to this node's) and `api/model.test.rs`.

## Acceptance criteria

- [x] A checkpoint of a node with no profile restores on Cloud Hypervisor (x86_64).
- [x] A node with a CPU profile boots and restores on Cloud Hypervisor (no run has one yet). Issue 0076
      gives a node its catalog. On the VM (2026-12-08), a Cloud Hypervisor node pinned a template that
      hides RDSEED and passed `r1.lifecycle.` 12 of 12, snapshot, rollback and fork-8 included. A
      snapshot's `config.json` saved `cpus.profile = {"File": "<node>/run/cpu-profiles/05b0f7f4….json"}`,
      and each restore rewrote it to the file of the node it ran on. The same set passed 12 of 12 with no
      catalog. Issue 0076's "On the VM" has the evidence.

## Review against sandbox-lab (2026-12-08)

Sandbox-lab's `rebind_cpu_profile` (`crates/vmm/cloudhv/src/driver/snapshot.rs:670-692`) counts a saved profile
only where `profile.get("File")` exists, refuses a mismatch either way, and boots with `{"File": path}`
(`driver.rs:1091`); its ruleset grants the profile directory read (`driver.rs:3095-3104`; its issue 516).

Verdict: equivalent behaviour; sandbox-lab's positive match is safer (an unknown shape is never taken for a
profile and rewritten).

Recommendation: in `crates/vmm/cloud-hypervisor/src/restore.rs` `ConfigRewrite::apply`, match `{"File": _}`
positively and refuse any other shape that is not `"Host"`. Separately, the daemon never sets
`cpu_profile_dir` and `read_only_dirs` (`crates/runtime/daemon/src/backend.rs`) leaves it out, so a node that
does apply a profile would meet EACCES under the jail: add the directory to the ruleset when it is set.

## Fix (2026-12-08)

- `restore.rs` `saved_profile`: none, `null` and `"Host"` count as no profile. Only `{"File": <string>}`
  is a profile. Any other shape is refused, whether or not this node applies a profile. This is tested in
  `restore.test.rs`.
- `spawn.rs` `plan_ruleset` grants read on `cpu_profile_dir` where one is set, whoever sets it. This is
  tested in `spawn.test.rs`. The daemon still sets no `cpu_profile_dir`, so the daemon is unchanged on
  this point.
- `docs/vmm/cloud-hypervisor.md` lists the saved profile shapes.
- Issue 0076 (2026-12-08): the daemon sets `cpu_profile_dir` to `<node.run_dir>/cpu-profiles` where
  `[cpu] templates` names a catalog. The driver makes the directory before any VMM spawns, so the
  ruleset's grant names a path that exists.

## References

- `crates/vmm/cloud-hypervisor/src/restore.rs` (`ConfigRewrite::apply`, `HOST_PROFILE`, `profile_value`)
- `crates/vmm/cloud-hypervisor/src/api/model.rs` (`CpusConfig`, `profile_file`)
- Issues 0064, 0066
