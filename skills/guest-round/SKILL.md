---
name: guest-round
description: Run AgentRun's drills with guests that are not plain Linux (Android today) on a Linux/KVM host, beside the drills every branch runs, and say what each result proves. Use after a change of a guest agent, of the guest wire, of the Cloud Hypervisor or Firecracker series, of the desktop routes, or of anything that asks a guest what it is.
argument-hint: "[commit=COMMIT] [base=COMMIT] [systems=android]"
---

# A round with the other guest systems

`docs/guest/README.md` says what each system admits. How a run is prepared, compared with its base and reported is in
`skills/cell-regression/SKILL.md`; this text says only what these guests add. Where it differs from the design, the design wins. Nobody
has run the round from this text yet: a step that is wrong is a defect of this file, so correct it with the run.

## 1. What exists

| System | Drill | What the operator brings |
|---|---|---|
| Android | `android` and `cell-android` of `scripts/regression.sh`; `scripts/android-acceptance.sh` alone for more than one image | The kernel of the Android recipe, and an OCI layout with one 64-bit Redroid image |
| Windows | None yet | An image, its agent disk and the firmware; none can come from this repository |
| macOS | None yet | The same, signed with a certificate that stays the same from build to build |

Without its inputs a drill is `SKIP` in `regression.tsv`, with the reason. A `SKIP` is no pass: name it in the report. For Windows and macOS say
"not run", whatever the unit tests show: they prove an agent against a stand-in of its system and never against the system.

## 2. Before a guest boots

Two checks need no image, and find most of what a change breaks:

- The tests of the three agents run one list of wire scenarios (`agentrun-wire-scenarios`). A rule that one agent keeps and another does not
  fails there: `cargo test -p agentrun-linux-agent -p agentrun-windows-agent -p agentrun-wire-scenarios`, and on a Mac
  `cargo test -p agentrun-macos-agent`.
- `scripts/ci.sh --list` names the gates of the other targets (`clippy:…`): the Windows agent and the browser's crates compile nowhere else.

## 3. The inputs

- Take each input once, copy it, and give every run the copy: an image or a binary that is built again beside a run leaves a verdict that
  belongs to nothing. One target directory for each tree, for the same reason.
- `docs/guest/android.md` says how the kernel and the template are made. The scripts pull no image: the layout is the operator's, pinned by
  digest.
- The scratch image must be on a disk that takes direct writes. A guest that writes through the host's page cache has that cache charged to
  its VMM, whose memory limit then ends it.

## 4. The run

Run the guest drills after the drills of `skills/cell-regression/SKILL.md` have passed with Linux guests: a defect of the node shows there in a
minute, and here after a boot of twenty seconds or more. Once for each network profile, since Android learns its addresses in another way on each:

```sh
sudo -E scripts/regression.sh --source PROFILE --drills android,cell-android --lanes 1 \
  --android-kernel VMLINUX --android-oci LAYOUT --report-dir DIR
```

One lane: these guests take 4 GiB and more each, and a boot that shares its CPUs misses its bound.

## 5. What a result means

| The report says | Look at |
|---|---|
| The create ends at the boot bound | The guest's console log in the report. It says whether the kernel, the agent or the system's own start stopped |
| The node does not start | Its kernel check: the message names the options that the kernel lacks |
| A screenshot of one color | The display was asleep or the system had not drawn yet. Judge a pointer by the pixels it changed, never by its status code |
| An operation is refused with `unsupported_combination` | The system does not take it, by design; `docs/guest/README.md` has the table. A drill that expected it is wrong |
| `memory-events-<node>.txt` counts a kill | A guest or its VMM met a memory limit: section 3, then the shape |
| Passes here, fails at the base | An improvement or a race. Run both again before you say which |

## 6. The report

As in `skills/cell-regression/SKILL.md`, and for each system: the image's digest and the kernel's, the network profile, and every step that
did not run with its reason. A figure of these runs (a boot, a resume) is one reading on a host that others share: give it as
that, and take measurements with the levels of `docs/implementation/benchmarks.md` ("Guests of another system").
