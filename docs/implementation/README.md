# Implementation

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How a team builds AgentRun from this design: the order of work, what proves each step, and the pages of this area |
| Owner area | engineering |
| Depends on | [product/releases.md](../product/releases.md), [architecture/workspace.md](../architecture/workspace.md) |

| Page | Holds |
|---|---|
| [build.md](build.md) | The toolchain, dependency catalog, build profiles, allocator, lints, code generation, VMM and guest image builds, container images, and the verification gates in order: everything a first clone needs |
| [milestones.md](milestones.md) | The milestones inside each release, their contents and exit criteria |
| [test-strategy.md](test-strategy.md) | Test levels, rules, models, interoperability tests, reporting |
| [acceptance.md](acceptance.md) | The acceptance scenarios a release must pass |
| [fault-injection.md](fault-injection.md) | Where faults are injected and what each proves |
| [benchmarks.md](benchmarks.md) | The benches and populations that measure each design goal |

## How to read the design to build it

1. [docs/README.md](../README.md#reading-paths)'s reading path "A new developer" gives the order of pages.

2. Contracts first: every wire format, record and route of [contracts/](../contracts/README.md) and [artifacts/formats.md](../artifacts/formats.md) is built with its vectors before the code that
uses it.

3. Each milestone ends when its acceptance scenarios pass on the host it names; a scenario that cannot run is reported as not run, never as passed.

4. A value labeled "design goal, not measured" is built as stated and measured by its bench before the release that depends on it.
