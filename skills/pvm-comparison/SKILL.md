---
name: pvm-comparison
description: Bring up a PVM host, or a VM that stands for one, run what only such a host can show, and compare a guest under PVM with one under hardware KVM. Use after a change of the PVM layer, of a VMM's restore path, of the guest kernels or of placement by the kind of KVM, and before anything is said about PVM's cost.
argument-hint: "[host=pvm|simulated] [what=qualify|compare]"
---

# A PVM host, and the comparison with hardware KVM

`docs/vmm/pvm.md` says what PVM is here and what runs on it, and the runbook "Make a PVM host" of `docs/operations/runbooks.md` how a real host
is made. Where this text differs, those win. Nobody has run it yet from this text: correct what is wrong with the run.

## 1. A host

- **A real one**: the runbook. It decides on Meltdown first; the choice belongs to the host's owner.
- **One that stands for it**, on a bare-metal KVM host whose own kernel does not change: `scripts/pvm-sim-host.sh prepare`, then `start --mode
  pvm`. The VM hides the hardware virtualization, so a node in it runs on PVM alone. `start --mode vtx` shows it again: the same VM then is the
  other side of the comparison. Its first boot configures the VM and takes minutes. Install the PVM kernel in it by the runbook.

`scripts/doctor.sh` must pass `kvm-pvm`, and `agentrund --doctor --json` must show a `kvm_abi` that ends with `-pvm`. If either does not, stop:
every run after it would measure or qualify something else.

## 2. Qualify

```sh
sudo -E scripts/regression.sh --source PROFILE --drills guest-health,capture-trim,paged-device,class,scratch-disk --report-dir DIR
sudo -E scripts/pvm-acceptance.py --agentrund BIN --config FILE --hardware-kernel VMLINUX --regression DIR --bench BENCH \
  --also HAND --output REPORT
```

`BENCH` is the report of section 3. The second program prints a line for each check; the head of the script says how a check that no script
takes (a second host, another TSC rate, CPUID in the guest's user mode) is written by hand into `HAND`. A check without a line is
`not-run`, and the release scenario does not pass with one.

## 3. Compare

```sh
sudo target/release/agentrun-bench-kvm-guest --help       # its options and their defaults
```

- Run it three times in each mode of the **same VM**, with the same VMM, tools drive and root. The guest kernels differ by necessity: PVM's is of
  the 6.12 line. The report names the loaded KVM modules, both kernels and the inputs' digests: check them before the numbers.
- Judge the ratio of the two modes, not a figure of one. Give each workload's own: a system call, a page fault and a fork cost
  very different amounts, and one total hides that.
- Secondary page tables are counted for the whole host: no other guest may run.
- Leave one of the start's optimizations out at a time with `--without`. One that does not pay under PVM is a finding, and no reason to change
  the default from a single run.

## 4. Report

The host and whether it stands for another; the Meltdown state and whether the mitigation is off; the KVM modules; both guest kernels; three runs
of each mode with their spread; every check of section 2 with its state, `not-run` included. Say "in a VM on one host" with every number that
comes from the simulated one: it is no cloud VM, and nobody has compared the two.
