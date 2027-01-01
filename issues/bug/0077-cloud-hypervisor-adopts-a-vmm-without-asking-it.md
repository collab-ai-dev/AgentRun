---
id: 77
title: "Cloud Hypervisor adopts a VMM without asking it: a hung VMM is adopted, a paused VM is adopted running"
type: bug
labels: [type/bug, area/vmm, area/node, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in 56cec67e"
---

## Summary

A restarted node's Cloud Hypervisor driver adopted each surviving VMM without a single API call. It
checked the claim and the process and opened a pidfd, then set the handle's phase to `Running`
whatever the VM's state. A VMM whose process lives but whose API does not answer was adopted as
healthy. A VM paused when the node stopped was adopted as running, and a later shed was then tried
on a paused guest. The Firecracker driver reads the instance state at adoption and refuses anything
but running or paused. Sandbox-lab's Cloud Hypervisor driver pings the VMM (`vmm.ping`) before it
adopts it.

## Environment

- Host: x86_64, KVM, the acceptance kit of run 7 (Cloud Hypervisor v55 with AgentRun's series).

## Steps to reproduce

1. `acceptance --exact v01.idempotency-and-restart --test-threads 1` on Cloud Hypervisor.

## Expected behavior

Step (d) stops the node's VMMs before the restart. The adoption then waits on its VMM, so a route
asked during inventory answers 503 with `Retry-After: 1`.

## Actual behavior

```text
---- v01.idempotency-and-restart ----
during inventory a route answers 200 {"anchors_unread":false,...,"state":"running",...}
```

The restart's control log shows the adoption ending 2 ms after `take inventory` (`adopted: 1`). No
call reached the stopped VMM. Run 5 passed this scenario because its probe fell, by chance, in the
36 ms between the listener's bind and the end of inventory.

## Fix (2026-12-08)

- `crates/vmm/cloud-hypervisor/src/driver.rs` `adopt`: before the VM's share and leaf are taken, the
  driver reads `vm.info` within one control request. `Running` is adopted running, `Paused` is
  adopted suspended (as Firecracker maps its paused instance). Any other state, or no answer, is
  `AdoptionRefused`, naming the state or the error.
- Tests (`tests/driver.rs`): `an_adopted_vm_stands_where_its_vmm_says` (a suspended VM is adopted
  suspended, and `vm.info` was asked) and
  `a_vmm_that_does_not_answer_or_whose_vm_is_not_live_is_not_adopted` (`Shutdown` is refused, and so
  is a VMM whose socket is closed).
- Design: `docs/vmm/README.md` ("Discovery and adoption") states the question and its answers.

## Acceptance criteria

- [x] An adoption asks the VMM; a VMM that does not answer, or a VM neither running nor paused, is
      refused; a paused VM is adopted suspended (unit tests).
- [x] `v01.idempotency-and-restart` and a full Cloud Hypervisor acceptance run pass on the x86_64
      host with the fix. (Run 7's rerun: 73 passed, 0 failed, 51 ignored; no adoption refused in its
      408 log files. Run 7 without the fix failed only `v01`.)

## References

- `docs/vmm/README.md` ("Discovery and adoption"), `docs/node/restart-and-adoption.md`
- `crates/vmm/firecracker/src/driver.rs` `adopt` (the instance state)
- sandbox-lab `crates/vmm/cloudhv/src/driver.rs` `adopt` (`vmm.ping`)
