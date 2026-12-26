# AGENTS.md: the documentation standard of AgentRun

| Field | Value |
|---|---|
| Status | Normative for every file under `docs/`. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How a page of this design is written, checked and kept true |
| Owner area | engineering |
| Depends on | [README.md](README.md), [glossary.md](glossary.md), [tools/check_docs.py](tools/check_docs.py) |

This file applies to every file under `docs/`. The implementing team inherits it for the documents
of the AgentRun repository. `docs/tools/check_docs.py` checks the mechanical rules below.

## 1. Principles first

AgentRun has three principles: extreme performance, extreme availability and extreme resource
density. [product/README.md](product/README.md#principles) states them and how to apply them. They
outrank every page, record, invariant and rule here. A page that blocks a faster, more available
or denser design is a candidate for reversal through [decisions/register.md](decisions/register.md).

## 2. One home for each fact

Each fact has one home. Other pages link to that home and do not copy the fact.

| Home | It holds | It does not hold |
|---|---|---|
| `product/` | What the product promises: modes, tenants, guarantees, public semantics, capabilities, releases | Mechanisms |
| `architecture/` | Deployables, failure domains, ownership flows, invariants, the Rust workspace, hot paths, budgets | Wire schemas, settings values |
| `contracts/` | Every format and wire that two components must agree on, byte for byte | Behavior that one component owns alone |
| `lifecycle/` | Every state machine of a sandbox, end to end | Byte layouts |
| `node/`, `vmm/`, `guest/`, `artifacts/`, `control-plane/` | The mechanisms of one component | Facts of another component |
| `security/` | Threat model, trust matrix, isolation layers, keys, audit | Ticket bytes (in `contracts/`) |
| `operations/` | Configuration keys, units, manifests, metrics, procedures | Design rationale |
| `implementation/` | Milestones, test strategy, acceptance, fault injection, benchmarks | Design |
| `decisions/` | Each architecture-defining decision, each deviation from sandbox-lab, open questions | Current mechanism text |
| `inventories/` | Rows that prove that nothing of sandbox-lab was dropped, each with an owning anchor | Design |
| `vectors/` | Golden vector files and their expected decodes | Prose |
| `glossary.md` | One definition for each term with a special meaning | Behavior |
| `provenance.md` | Source checkpoints, evidence categories, what was not verified | Design |

A setting has one home: [operations/configuration.md](operations/configuration.md). A page that
uses a setting names its key and links there. A page may state the value of a setting only where
the value is the design decision, for example a format constant.

## 3. Required headers

Every page starts with an H1 title and a two-column `| Field | Value |` table.

| Field | Required on | Meaning |
|---|---|---|
| `Status` | Every page | Starts with `Normative`, `Informative` or `Inventory`, and contains the sentence "Target design, implemented in this repository; known gaps are open in `issues/`" |
| `Scope` | Every page | What the page covers, in one sentence |
| `Owner area` | Every page | One word of the area list in section 9 |
| `Depends on` | Every normative page | The pages whose facts this page uses, as links |

## 4. Writing rules

The rules come from ASD-STE100, Simplified Technical English, adapted to software.

1. **English only.** Non-English text appears only as test data, labeled in English.

2. **One word, one meaning.** Use the term that [glossary.md](glossary.md) defines. Do not use a
synonym for variety. A new term goes into the glossary in the same change.

3. **Short sentences.** A descriptive sentence has 25 words or fewer where the content permits.

4. **Active voice, named actor.** Write "The remote process opens the backing", not "The backing
is opened".

5. **Present tense** for behavior, imperative for an instruction.

6. **No idioms and no emphasis words.** Do not write "simply", "just", "obviously". Use bold only
for the word that changes the behavior.

7. **Tables for lookup, numbered lists for sequences.** A paragraph has six sentences or fewer.

8. **Technical names stay as they are**: `userfaultfd`, `ublk`, `io_uring`, `cgroup`, `nf_tables`.

9. **Normative words.** "Must" and "never" state requirements. "Is", "does" and "answers" state the
designed behavior, which is also a requirement. "May" states a permission. "Should" is not used.

## 5. Normative pages are self-contained

- A normative page holds no sandbox-lab path, symbol, commit, issue number or record ID. Those
belong only in `inventories/`, `decisions/` and `provenance.md`.

- A normative page never tells the reader to reuse, follow or consult sandbox-lab. A reader must
never need it.

- A normative page names a public dependency by its project, its release and its public interface
(for example "Firecracker v1.13.1, `PUT /snapshot/load`"), never by a private path.

- A page that defines a format names its vectors under `vectors/`.

## 6. Separate claims by kind

Keep three kinds of claim apart, and label each one where it appears:

| Kind | Label | Example |
|---|---|---|
| Proposed behavior | none: the default of a normative page | "The node refuses a write past the device size." |
| sandbox-lab evidence | `Evidence (sandbox-lab):` followed by the category of [provenance.md](provenance.md#evidence-categories) | "Evidence (sandbox-lab): historical measurement, 64 restores, shared host." |
| Open qualification | `Qualification:` and the test of [implementation/](implementation/README.md) that settles it | "Qualification: the burst bench of milestone M6." |

A performance number is either a historical sandbox-lab measurement, labeled with revision, host
and workload, or "design goal, not measured". No other number is quoted.

## 7. Size and structure

- A page stays under 1,200 lines and must not exceed 1,500. `check_docs.py` warns at 1,200 and
fails above 1,500.

- A large area is a directory with a `README.md` that holds its document map.

- One H1 for each file. Do not skip heading levels.

- File names are lowercase words joined by hyphens.

- Links are relative Markdown links. `check_docs.py` checks each target file and each anchor.

- No page holds an absolute path of one machine.

## 8. Change rules for the implementing team

1. A change that alters behavior updates its owning page in the same change.

2. A change of a contract changes its page in `contracts/`, its vectors and every producer and
consumer in one change. There is no dual protocol and no migration bridge.

3. A change that may cost performance, availability or density shows the cost and the
alternatives in [decisions/register.md](decisions/register.md), and needs the owner's approval
before code changes.

4. An open question goes into [decisions/open-questions.md](decisions/open-questions.md). Work
continues on the stated baseline.

5. A central protocol never carries a TODO.

## 9. Areas

The `Owner area` field takes one word of this list.

| Area | Meaning | Entry page |
|---|---|---|
| product | What the product is and promises | [product/README.md](product/README.md) |
| architecture | Deployables, flows, invariants, workspace, budgets | [architecture/README.md](architecture/README.md) |
| contracts | Formats, wires, identities, versioning | [contracts/README.md](contracts/README.md) |
| lifecycle | State machines of a sandbox | [lifecycle/README.md](lifecycle/README.md) |
| node | The node processes and their store | [node/README.md](node/README.md) |
| storage | Local disks and the copy-on-write engine | [node/disks/README.md](node/disks/README.md) |
| memory | Guest memory, mapping and capture | [node/memory/README.md](node/memory/README.md) |
| network | Sandbox networking, policy, ingress | [node/network/README.md](node/network/README.md) |
| vmm | VMM integration and host qualification | [vmm/README.md](vmm/README.md) |
| guest | Guest profiles, agents, the sentry, desktops | [guest/README.md](guest/README.md) |
| artifacts | Portable formats, encode, publication, collection, remote reads | [artifacts/README.md](artifacts/README.md) |
| control-plane | API servers, store, scheduling, workers, operator, gateways | [control-plane/README.md](control-plane/README.md) |
| security | Threat model, isolation, keys, credentials, audit | [security/README.md](security/README.md) |
| operations | Configuration, units, metrics, runbooks | [operations/README.md](operations/README.md) |
| engineering | Milestones, tests, benchmarks, documentation | [implementation/README.md](implementation/README.md) |
| decisions | Decision register and open questions | [decisions/README.md](decisions/README.md) |

## 10. Checks

| Tool | What it checks |
|---|---|
| `python3 docs/tools/check_docs.py` | Links and anchors, headers, page size, English text, machine paths, sandbox-lab references in normative pages, inventory anchors, the four mandatory capabilities, duplicate glossary terms; with `--source <sandbox-lab>`, completeness of the inventories |
| `python3 docs/tools/check_vectors.py` | Decodes every vector with decoders written from the layouts in the pages, and compares each result with its expected decode or refusal |

Both tools use the Python standard library only. [validation/checks.md](validation/checks.md)
records each run with its exact command and result.
