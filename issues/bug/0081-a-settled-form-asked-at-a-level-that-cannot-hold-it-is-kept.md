---
id: 81
title: "A settled form asked at a level that cannot hold it is kept, not refused: flat_disk at head or hot, flat_memory below full"
type: bug
labels: [type/bug, area/control-plane, priority/p3]
status: closed
opened: 2026-12-09
closed: 2027-01-01
milestone: M8
resolution: "fixed in b5eaea10"
---

## Summary

The public contract refuses "a settled form at a level that does not take it"
(`specs/openapi/public.yaml`, `TemplateDistributionRequest`). The design names the levels each form
takes: `flat_disk` at `disk` and `full`, `flat_memory` at `full` (`docs/control-plane/templates.md`,
Distribution).

The code accepted both forms at every level:

- The API passed an explicit ask on to the store (`asked_flat_disk`).
- The store kept it (`crates/control-plane/store/src/logic/templates.rs`, `distribute`).
- Each node then ignored the form below its level.

So `PUT .../distribution {"level": "hot", "flat_disk": true}` answered `200`, and the record named a
form no node would ever settle. The cell's `flat_disk_nodes` count for that template stayed at 0.

## Sandbox-lab

sandbox-lab's API server passes the ask on as asked, "for the store to refuse". Its store's
`Asked::of_request` refuses both cases as invalid, and its table enforces the same rule with a
`CHECK` on `flat_disk` and `flat_memory`:

- "a laid-out disk is asked only at the disk and full levels, which hold every layer it is laid out
  from";
- "flat memory is asked only at the full level, which holds every generation of the memory a flat
  image is decoded from".

## Fix (2026-12-09)

- **The store refuses the request.** `distribute` refuses with `invalid_request` and sandbox-lab's
  reasons in two cases:
  - `flat_disk` asked at any level but `disk` or `full`, or with no level;
  - `flat_memory` asked at any level but `full`.

  The API turns the refusal into a public `400`, with the store's reason.
- **The API is unchanged.** It still defaults `flat_disk` to true at `disk` and `full`, and passes an
  explicit ask on as asked. Its comment now says the store refuses what a level cannot hold.
- **The table checks the rule too, as sandbox-lab's does.**
  - `template_names` keeps `flat_disk` and `flat_memory` as integer columns, no longer in a JSON
    `body`.
  - The schema can now declare a check (`Check::FlagWhere` in
    `crates/control-plane/store/src/schema.rs`). Both backends render it as a `CHECK` constraint,
    and the canonical text names it, so it is part of the pinned layout.
  - `template_names` declares two checks: `flat_disk` is 0, or 1 at `disk` or `full`; `flat_memory`
    is 0, or 1 at `full`.
  - Unlike sandbox-lab's `CHECK`, which a null level passes (SQL treats `NULL IN (...)` as unknown),
    this condition also refuses a form with no level.
  - The store layout moves from 1 to 2. As the design settles (`docs/decisions/open-questions.md`,
    Store layout migration), a database of layout 1 is refused at open and rebuilt; there is no
    migration chain. So no record of the old shape survives.
- **The nodes keep their own level checks** (`asks_flat_disk`, `HeldStartup::ready`).
- **Design.**
  - `docs/control-plane/templates.md` (Distribution) now states the refusal.
  - `docs/control-plane/store.md` (Schema) now describes checks. Its `template_names` row named a
    `hold_laid_out` column the code never had; it now names the two columns and their check.

### Tests

- `templates_are_registered_read_distributed_and_deleted_by_version`
  (`crates/control-plane/store/tests/routes.rs`) checks that the store refuses five requests with
  `400 invalid_request`:
  - `flat_disk` at `hot`, at `head` and with no level;
  - `flat_memory` at `disk` and at `hot`.
- `a_row_that_breaks_a_check_is_refused_and_nothing_of_the_transaction_stays`
  (`crates/control-plane/store/src/backend/sqlite.test.rs`) writes rows straight through the
  backend, past the logic:
  - SQLite refuses six insert cases and one update, and keeps nothing of their transactions. The
    cases are `flat_disk` at `hot`, at `head` and with no level; `flat_memory` at `disk` and with
    no level; and a flag of 2.
  - It keeps the four valid rows.
  - The refusal must be the database's `CHECK constraint`, not some other error.
- `a_row_that_breaks_a_check_is_refused_as_on_sqlite` (`crates/control-plane/store/tests/postgres.rs`)
  runs the same cases on PostgreSQL; the refusal must name a `check constraint`.
- `the_declared_tables_are_the_pinned_layout` pins layout 2. `a_check_names_its_values_and_refuses_a_null`
  pins the condition text.
- The suites of `agentrun-cp-store`, `agentrun-cp-api` and `agentrun-cp-sim` pass.
- Workspace clippy and the format, code-rules, doc-references and persistence-boundaries gates pass.

### Verification on PostgreSQL (x86_64 host, 2026-12-09)

- PostgreSQL 18.6 is installed from Ubuntu 26.04's packages (`postgresql-18`). The package's
  default cluster was dropped and its service disabled: the gate starts a cluster of its own.
- `python3 scripts/verify.py --only store-postgres`, run as root, passes. It runs 144 store tests on
  PostgreSQL, across 10 test executables, and none reports that it did not run. These include:
  - the new check test;
  - the layout test;
  - `templates_are_registered_read_distributed_and_deleted_by_version`;
  - the TLS transport's test.
- In an earlier run of the same tests, the server's log holds seven
  `new row for relation "template_names" violates check constraint "template_names_check"`: the
  six inserts and the update.
- **A gate fix this needed.** The gate ran `initdb`, `pg_ctl` and the tests as the caller.
  `initdb` and the server refuse root, and every run on the host is root, so the gate could not run
  there.
  - As root, it now builds the store's tests as root. It runs the cluster, and each test executable
    copied into its scratch directory, as an unprivileged account: `AGENTRUN_TEST_POSTGRES_ACCOUNT`,
    default `postgres`.
  - A caller that is not root runs as before.
  - `docs/implementation/build.md` (gate 18) states it.
  - The gate's own check proves that it reads the test executables from cargo's messages.

## References

- Sandbox-lab: `crates/control-plane/store/src/backend/logic/templates.rs` (`Asked::of_request`, and
  the `CHECK`s on `flat_disk` and `flat_memory`), `crates/control-plane/api-server/src/service/templates.rs`
  (`Flat::asked`).
- Issue 0080: the levels a node holds whole.
