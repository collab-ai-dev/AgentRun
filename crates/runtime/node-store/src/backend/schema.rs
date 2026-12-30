//! The schema of each database. A change of a table or an index fails the layout test until
//! the database's layout number moves.

/// The shard schema. Every shard holds every table; only shard 0 holds the mark epoch's row.
///
/// A sandbox row is indexed only by its key, its creating and its taking operation, and an
/// ended row by age and by the time its end is reported (partial indexes), so a step of a live
/// row writes its row's page and no index page. The statement has its part in that: a column a
/// statement sets is written to its indexes, whether or not its value changed, so a step sets
/// only what a step may change (`step_row`), and so does a rewrite of an operation
/// (`step_operation`).
pub(crate) const SHARD_SCHEMA: &str = "
CREATE TABLE sandboxes (
    sandbox_id TEXT PRIMARY KEY NOT NULL,
    placement_operation_id TEXT UNIQUE,
    take_operation_id TEXT UNIQUE,
    state TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    seq TEXT NOT NULL,
    owed_at INTEGER,
    body BLOB NOT NULL
);
CREATE INDEX sandboxes_ended ON sandboxes (updated_at) WHERE state = 'terminal_local';
CREATE INDEX sandboxes_owed ON sandboxes (owed_at) WHERE owed_at IS NOT NULL;

CREATE TABLE operations (
    operation_id TEXT PRIMARY KEY NOT NULL,
    request_operation_id TEXT,
    completed_at INTEGER,
    seq TEXT,
    body BLOB NOT NULL
);
CREATE INDEX operations_request ON operations (request_operation_id)
    WHERE request_operation_id IS NOT NULL;
CREATE INDEX operations_in_flight ON operations (completed_at);

CREATE TABLE restore_refusals (
    sandbox_id TEXT PRIMARY KEY NOT NULL,
    tenancy INTEGER NOT NULL,
    keep_until INTEGER NOT NULL
);
CREATE INDEX restore_refusals_keep_until ON restore_refusals (keep_until);

CREATE TABLE restore_attempts (
    sandbox_id TEXT PRIMARY KEY NOT NULL,
    tenancy INTEGER NOT NULL,
    digest TEXT NOT NULL,
    keep_until INTEGER NOT NULL,
    failure TEXT
);
CREATE INDEX restore_attempts_keep_until ON restore_attempts (keep_until);

CREATE TABLE create_cancellations (
    sandbox_id TEXT PRIMARY KEY NOT NULL,
    placement_operation_id TEXT,
    keep_until INTEGER NOT NULL,
    ended TEXT
);
CREATE INDEX create_cancellations_keep_until ON create_cancellations (keep_until);
CREATE INDEX create_cancellations_placement ON create_cancellations (placement_operation_id)
    WHERE placement_operation_id IS NOT NULL;

CREATE TABLE network_resources (
    sandbox_id TEXT PRIMARY KEY NOT NULL,
    state TEXT NOT NULL,
    generation INTEGER NOT NULL,
    body BLOB NOT NULL
);

CREATE TABLE native_admissions (
    sandbox_id TEXT PRIMARY KEY NOT NULL,
    generation INTEGER NOT NULL,
    mark INTEGER NOT NULL,
    phase TEXT NOT NULL,
    body BLOB NOT NULL
);

CREATE TABLE native_marks (
    id INTEGER PRIMARY KEY NOT NULL CHECK (id = 1),
    epoch INTEGER NOT NULL,
    boot_id TEXT NOT NULL,
    high_water INTEGER NOT NULL,
    retiring TEXT NOT NULL
);

CREATE TABLE metadata (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);
";

/// The node database's schema.
pub(crate) const NODE_SCHEMA: &str = "
CREATE TABLE artifacts (
    artifact_id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    body BLOB NOT NULL
);

CREATE TABLE templates (
    name TEXT PRIMARY KEY NOT NULL,
    registered_at INTEGER NOT NULL,
    body BLOB NOT NULL
);

CREATE TABLE metadata (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

CREATE TABLE node_identity (
    node_id TEXT PRIMARY KEY NOT NULL,
    node_tag TEXT NOT NULL,
    accepted INTEGER NOT NULL
);

CREATE TABLE archives (
    sandbox_id TEXT PRIMARY KEY NOT NULL,
    artifact_id TEXT NOT NULL,
    stage TEXT NOT NULL,
    attempt INTEGER NOT NULL,
    next_at INTEGER NOT NULL,
    body BLOB NOT NULL,
    class INTEGER NOT NULL
);
CREATE INDEX archives_class_next_at ON archives (class, next_at);
CREATE INDEX archives_artifact ON archives (artifact_id);

CREATE TABLE memory_encodes (
    artifact_id TEXT PRIMARY KEY NOT NULL,
    sandbox_id TEXT NOT NULL,
    owner TEXT NOT NULL,
    body BLOB NOT NULL
);
CREATE UNIQUE INDEX memory_encodes_pausing ON memory_encodes (sandbox_id) WHERE owner = 'pause';

CREATE TABLE kept_copies (
    artifact_id TEXT PRIMARY KEY NOT NULL
        REFERENCES artifacts (artifact_id) ON DELETE CASCADE,
    kept_at INTEGER NOT NULL,
    ask_at INTEGER,
    body BLOB NOT NULL
);
CREATE INDEX kept_copies_kept_at ON kept_copies (kept_at) WHERE ask_at IS NULL;
CREATE INDEX kept_copies_ask_at ON kept_copies (ask_at) WHERE ask_at IS NOT NULL;

CREATE TABLE failure_reports (
    operation_id TEXT PRIMARY KEY NOT NULL,
    due_at INTEGER NOT NULL,
    body BLOB NOT NULL
);
CREATE INDEX failure_reports_due_at ON failure_reports (due_at);

CREATE TABLE publication_intents (
    artifact_id TEXT PRIMARY KEY NOT NULL,
    phase TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    ended_at INTEGER,
    body BLOB NOT NULL
);
CREATE INDEX publication_intents_phase ON publication_intents (phase);
CREATE INDEX publication_intents_ended ON publication_intents (ended_at)
    WHERE ended_at IS NOT NULL;

CREATE TABLE rootfs_cuts (
    operation_id TEXT PRIMARY KEY NOT NULL,
    sandbox_id TEXT NOT NULL,
    phase TEXT NOT NULL,
    body BLOB NOT NULL
);
CREATE INDEX rootfs_cuts_phase ON rootfs_cuts (phase);
CREATE INDEX rootfs_cuts_sandbox ON rootfs_cuts (sandbox_id);

CREATE TABLE rootfs_heads (
    sandbox_id TEXT PRIMARY KEY NOT NULL,
    execution_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    body BLOB NOT NULL
);

CREATE TABLE rootfs_objects (
    digest TEXT PRIMARY KEY NOT NULL,
    recorded_at INTEGER NOT NULL,
    body BLOB NOT NULL
);
CREATE INDEX rootfs_objects_recorded_at ON rootfs_objects (recorded_at);

CREATE TABLE mount_sessions (
    session_id TEXT PRIMARY KEY NOT NULL,
    opened_at INTEGER NOT NULL,
    body BLOB NOT NULL
);

CREATE TABLE mount_attachments (
    sandbox_id TEXT NOT NULL,
    mount_name TEXT NOT NULL,
    session_id TEXT NOT NULL,
    body BLOB NOT NULL,
    PRIMARY KEY (sandbox_id, mount_name)
);
CREATE INDEX mount_attachments_session ON mount_attachments (session_id);

CREATE TABLE mount_pins (
    sandbox_id TEXT NOT NULL,
    mount_name TEXT NOT NULL,
    digest TEXT NOT NULL,
    pinned_at INTEGER NOT NULL,
    PRIMARY KEY (sandbox_id, mount_name, digest)
);

CREATE TABLE replicas (
    sandbox_id TEXT PRIMARY KEY NOT NULL,
    tenancy INTEGER NOT NULL,
    round INTEGER NOT NULL,
    held_artifact TEXT,
    flight_artifact TEXT,
    next_at INTEGER NOT NULL,
    committed_at INTEGER,
    body BLOB NOT NULL
);
CREATE INDEX replicas_next_at ON replicas (next_at);
CREATE INDEX replicas_held_artifact ON replicas (held_artifact) WHERE held_artifact IS NOT NULL;
CREATE INDEX replicas_flight_artifact ON replicas (flight_artifact)
    WHERE flight_artifact IS NOT NULL;

CREATE TABLE condemnations (
    origin_id TEXT NOT NULL,
    condemnation_id INTEGER NOT NULL,
    acknowledged INTEGER NOT NULL,
    body BLOB NOT NULL,
    PRIMARY KEY (origin_id, condemnation_id)
);

CREATE TABLE custody (
    attempt_id TEXT PRIMARY KEY NOT NULL,
    phase TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    released_at INTEGER,
    body BLOB NOT NULL
);
CREATE INDEX custody_released_at ON custody (released_at) WHERE released_at IS NOT NULL;

CREATE TABLE custody_checkpoints (
    artifact_id TEXT PRIMARY KEY NOT NULL,
    attempt_id TEXT NOT NULL REFERENCES custody (attempt_id) ON DELETE CASCADE,
    body BLOB NOT NULL
);
CREATE INDEX custody_checkpoints_attempt ON custody_checkpoints (attempt_id);
";

/// The tables another incarnation forgets in the node database, in one transaction: every
/// sandbox record. A root-disk checkpoint that the origin has stays, with where it is; one that
/// was accepted and that the origin does not have is lost with the files that held it, and its row
/// says so to who asks.
pub(crate) const FORGET_SANDBOXES: &str = "
DELETE FROM archives;
DELETE FROM failure_reports;
DELETE FROM memory_encodes WHERE owner = 'pause';
DELETE FROM mount_pins;
DELETE FROM mount_attachments;
DELETE FROM mount_sessions;
UPDATE rootfs_cuts SET phase = 'lost' WHERE phase IN ('captured', 'releasing', 'encoded');
DELETE FROM rootfs_cuts WHERE phase NOT IN ('sealed', 'lost');
DELETE FROM rootfs_heads;
DELETE FROM rootfs_objects;
DELETE FROM replicas;
";

/// What a host reboot forgets besides, in the same transaction: each row that says a file is held
/// here. No file is synced, so one written before the reboot can have its length and pages of
/// zeros. A custody that was released stays: it answers a call that comes again.
pub(crate) const FORGET_FILES: &str = "
DELETE FROM artifacts;
DELETE FROM kept_copies;
DELETE FROM memory_encodes;
DELETE FROM custody WHERE released_at IS NULL;
";

/// Ends each publication that a host reboot (at `?1`, Unix milliseconds) cut short, or whose root
/// only this node held: the files it would send are not trusted. Its body names the reason.
pub(crate) const END_PUBLICATIONS: &str = "
UPDATE publication_intents
SET phase = 'failed', updated_at = ?1, ended_at = ?1,
    body = CAST(json_set(CAST(body AS TEXT),
        '$.reason', 'host_reset: the host was reset before the publication was stored',
        '$.held_root', NULL, '$.copies', json('[]')) AS BLOB)
WHERE json_valid(CAST(body AS TEXT))
  AND (phase IN ('encoding', 'sending', 'blocked')
       OR json_extract(CAST(body AS TEXT), '$.held_root') IS NOT NULL)
";

/// Says of each publication that its files are not held here any more.
pub(crate) const PUBLICATIONS_NOT_HELD: &str = "
UPDATE publication_intents
SET body = CAST(json_set(CAST(body AS TEXT), '$.reclaimed', json('true')) AS BLOB)
WHERE json_valid(CAST(body AS TEXT))
";
