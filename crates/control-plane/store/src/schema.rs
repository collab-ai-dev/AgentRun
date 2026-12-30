//! The schema as data: every table, its columns, its key, its unique and partial indexes, and the
//! layout number. Each backend renders its own definitions from these declarations, so a table is
//! declared once for both.
//!
//! A change of a declared table or index changes [`canonical_text`]; a test pins the digest of that
//! text for every layout number ever used, so the change fails until [`LAYOUT`] moves to a new number.

/// The layout number this build declares. A number is never used twice.
pub const LAYOUT: i64 = 9;

/// The columns that hold the stamps of the feeds, with the rows a feed reads of each. Every one is
/// the first of an index.
pub const STAMPED: [(Table, &str, &str); 4] = [
    (Table::Nodes, "stamp", ""),
    (Table::Tenants, "policy_stamp", ""),
    (Table::TemplateNames, "stamp", ""),
    (Table::Operations, "stamp", " WHERE open = 1"),
];

/// A column's type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnType {
    /// A signed 64-bit integer.
    Int,
    /// Text, ordered by bytes.
    Text,
    /// A number the database draws for a new row, higher than every one it drew before: the whole
    /// key of its table. Transactions that insert side by side draw apart and never wait for each
    /// other, so numbers may be skipped and may commit out of order; none is drawn twice.
    Serial,
}

/// One column.
#[derive(Debug)]
pub struct Column {
    pub name: &'static str,
    pub ty: ColumnType,
    pub nullable: bool,
}

/// The rows a partial index covers.
#[derive(Debug)]
pub enum Partial {
    /// Rows whose column equals the value.
    Equals(&'static str, i64),
    /// Rows whose text column equals the value.
    EqualsText(&'static str, &'static str),
    /// Rows whose text column holds another value.
    DiffersText(&'static str, &'static str),
    /// Rows whose column is not null.
    NotNull(&'static str),
}

/// One index.
#[derive(Debug)]
pub struct Index {
    pub name: &'static str,
    pub columns: &'static [&'static str],
    pub unique: bool,
    pub partial: Option<Partial>,
}

/// A reference from columns of one table to the key of another.
#[derive(Debug)]
pub struct ForeignKey {
    pub columns: &'static [&'static str],
    pub table: Table,
}

/// A rule each row of a table keeps beyond its columns' types: both backends declare it, so a
/// row that breaks it is refused by the database itself.
#[derive(Debug)]
pub enum Check {
    /// The integer column `flag` is 0, or 1 where the text column `column` holds one of `values`
    /// (never where it is null).
    FlagWhere {
        flag: &'static str,
        column: &'static str,
        values: &'static [&'static str],
    },
}

impl Check {
    /// The check's condition, one text for both backends.
    pub fn condition(&self) -> String {
        match self {
            Check::FlagWhere {
                flag,
                column,
                values,
            } => {
                let values: Vec<String> = values.iter().map(|value| format!("'{value}'")).collect();
                format!(
                    "{flag} = 0 OR ({flag} = 1 AND {column} IS NOT NULL AND {column} IN ({}))",
                    values.join(", ")
                )
            }
        }
    }
}

/// One table.
#[derive(Debug)]
pub struct TableDef {
    pub name: &'static str,
    pub columns: &'static [Column],
    pub key: &'static [&'static str],
    pub indexes: &'static [Index],
    pub foreign_keys: &'static [ForeignKey],
    pub checks: &'static [Check],
    /// Only the SQLite backend declares it (the stamp counter).
    pub sqlite_only: bool,
}

impl TableDef {
    /// The position of a column.
    pub fn position(&self, column: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.name == column)
    }

    /// The positions of the key's columns, in key order.
    pub fn key_positions(&self) -> impl Iterator<Item = usize> + '_ {
        self.key
            .iter()
            .filter_map(|k| self.columns.iter().position(|c| c.name == *k))
    }
}

const fn int(name: &'static str) -> Column {
    Column {
        name,
        ty: ColumnType::Int,
        nullable: false,
    }
}

const fn int_null(name: &'static str) -> Column {
    Column {
        name,
        ty: ColumnType::Int,
        nullable: true,
    }
}

const fn serial(name: &'static str) -> Column {
    Column {
        name,
        ty: ColumnType::Serial,
        nullable: false,
    }
}

const fn text(name: &'static str) -> Column {
    Column {
        name,
        ty: ColumnType::Text,
        nullable: false,
    }
}

const fn text_null(name: &'static str) -> Column {
    Column {
        name,
        ty: ColumnType::Text,
        nullable: true,
    }
}

const fn index(name: &'static str, columns: &'static [&'static str]) -> Index {
    Index {
        name,
        columns,
        unique: false,
        partial: None,
    }
}

const fn unique(name: &'static str, columns: &'static [&'static str]) -> Index {
    Index {
        name,
        columns,
        unique: true,
        partial: None,
    }
}

const fn partial(name: &'static str, columns: &'static [&'static str], when: Partial) -> Index {
    Index {
        name,
        columns,
        unique: false,
        partial: Some(when),
    }
}

macro_rules! tables {
    ($($variant:ident => $def:expr;)*) => {
        /// Every table of the store.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Table {
            $($variant,)*
        }

        impl Table {
            /// Every table, in creation order (a referenced table first).
            pub const ALL: &'static [Table] = &[$(Table::$variant,)*];

            /// The table's declaration.
            pub fn def(self) -> &'static TableDef {
                match self {
                    $(Table::$variant => {
                        static DEF: TableDef = $def;
                        &DEF
                    })*
                }
            }
        }
    };
}

tables! {
    StoreLayout => TableDef {
        name: "store_layout",
        columns: &[int("layout"), text("epoch"), int("stamp_offset")],
        key: &["layout"],
        indexes: &[],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    Stamps => TableDef {
        name: "stamps",
        columns: &[text("name"), int("value")],
        key: &["name"],
        indexes: &[],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: true,
    };
    Tenants => TableDef {
        name: "tenants",
        columns: &[text("tenant_id"), text("name"), int("created_at"), int("policy_stamp")],
        key: &["tenant_id"],
        indexes: &[unique("tenants_name", &["name"]), index("tenants_policy_stamp", &["policy_stamp"])],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    TenantPolicies => TableDef {
        name: "tenant_policies",
        columns: &[text("tenant_id"), text("body")],
        key: &["tenant_id"],
        indexes: &[],
        foreign_keys: &[ForeignKey { columns: &["tenant_id"], table: Table::Tenants }],
        checks: &[],
        sqlite_only: false,
    };
    WarmProfiles => TableDef {
        name: "warm_profiles",
        columns: &[
            text("tenant_id"),
            text("profile_id"),
            text("source_text"),
            text("body"),
            text_null("last_failure"),
            int("created_at"),
            int("updated_at"),
        ],
        key: &["tenant_id", "profile_id"],
        indexes: &[unique("warm_profiles_source", &["tenant_id", "source_text"])],
        foreign_keys: &[ForeignKey { columns: &["tenant_id"], table: Table::Tenants }],
        checks: &[],
        sqlite_only: false,
    };
    Nodes => TableDef {
        name: "nodes",
        columns: &[
            text("node_id"),
            text("instance_uid"),
            text("node_tag"),
            int("admitted"),
            text_null("withdrawal"),
            // 1 while a retired incarnation may still have an active anchor.
            int("unsettled"),
            int("last_contact_at"),
            int("updated_at"),
            int("stamp"),
            text("body"),
        ],
        key: &["node_id", "instance_uid"],
        indexes: &[
            index("nodes_stamp", &["stamp"]),
            partial("nodes_unsettled", &["node_id"], Partial::Equals("unsettled", 1)),
        ],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    NodeTags => TableDef {
        name: "node_tags",
        columns: &[text("tag"), text("node_id"), int("bound_at")],
        key: &["tag"],
        indexes: &[unique("node_tags_node", &["node_id"])],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    Tenures => TableDef {
        name: "tenures",
        columns: &[
            text("name"),
            text("holder"),
            int("fence"),
            int("lease_until"),
            int("observer_resumed_at"),
        ],
        key: &["name"],
        indexes: &[],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    Operations => TableDef {
        name: "operations",
        columns: &[
            text("operation_id"),
            text("tenant_id"),
            text("kind"),
            text("idempotency_key"),
            text("request_digest"),
            text_null("sandbox_id"),
            int("revision"),
            int("open"),
            int("deadline_at"),
            text_null("lease_holder"),
            int("lease_fence"),
            int("lease_until"),
            int("stamp"),
            int("created_at"),
            int("updated_at"),
            int_null("ended_at"),
            text("body"),
        ],
        key: &["operation_id"],
        indexes: &[
            partial("operations_open", &["stamp"], Partial::Equals("open", 1)),
            partial("operations_open_kind", &["kind", "stamp"], Partial::Equals("open", 1)),
            partial("operations_open_tenant", &["tenant_id", "kind"], Partial::Equals("open", 1)),
            partial(
                "operations_deadline",
                &["deadline_at", "operation_id"],
                Partial::Equals("open", 1),
            ),
            index("operations_ended", &["ended_at"]),
        ],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    Anchors => TableDef {
        name: "anchors",
        columns: &[
            text("sandbox_id"),
            text("tenant_id"),
            text("state"),
            int("tenancy"),
            text_null("owner_node"),
            text_null("owner_instance"),
            int("pending"),
            int("replicated"),
            int_null("written_at"),
            text_null("inline_policy"),
            int("updated_at"),
            text("body"),
        ],
        key: &["sandbox_id"],
        indexes: &[
            partial("anchors_pending", &["sandbox_id"], Partial::Equals("pending", 1)),
            partial(
                "anchors_owner",
                &["owner_node", "owner_instance", "sandbox_id"],
                Partial::NotNull("owner_node"),
            ),
            partial("anchors_tombstones", &["written_at"], Partial::NotNull("written_at")),
            index("anchors_tenant_state", &["tenant_id", "state", "sandbox_id"]),
            partial(
                "anchors_inline_policy",
                &["tenant_id", "inline_policy"],
                Partial::NotNull("inline_policy"),
            ),
        ],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    ArchiveAttempts => TableDef {
        name: "archive_attempts",
        columns: &[
            text("attempt_id"),
            text("sandbox_id"),
            text("artifact_id"),
            int("tenancy"),
            int("commit_not_after"),
            text("node_id"),
            text("outcome"),
        ],
        key: &["attempt_id"],
        indexes: &[index("archive_attempts_deadline", &["commit_not_after"])],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    Handoffs => TableDef {
        name: "handoffs",
        columns: &[text("sandbox_id"), text("operation_id"), int("assigned_at"), text("body")],
        key: &["sandbox_id"],
        indexes: &[index("handoffs_operation", &["operation_id"])],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    Evacuations => TableDef {
        name: "evacuations",
        columns: &[
            text("node_id"),
            text("instance_uid"),
            text("state"),
            int("deadline_at"),
            text("body"),
        ],
        key: &["node_id"],
        indexes: &[index("evacuations_state", &["state", "node_id"])],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    NodeNotices => TableDef {
        name: "node_notices",
        columns: &[
            serial("notice_id"),
            text("kind"),
            text("subject"),
            text("node_id"),
            text_null("instance_uid"),
            text("tenant_id"),
            int("owed_at"),
        ],
        key: &["notice_id"],
        indexes: &[
            unique("node_notices_owed", &["kind", "subject", "node_id"]),
            index("node_notices_node", &["node_id"]),
        ],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    Artifacts => TableDef {
        name: "artifacts",
        columns: &[
            text("artifact_id"),
            text("tenant_id"),
            text("kind"),
            text("state"),
            text_null("manifest_digest"),
            text_null("parent_id"),
            int("refcount"),
            text_null("operation_id"),
            int_null("ready_revision"),
            int_null("deleted_at"),
            text_null("releasing_origin"),
            int_null("purged_at"),
            // Whether it is a sandbox's recovery checkpoint, which no list of snapshots shows.
            int("recovery"),
            int("updated_at"),
            text("body"),
        ],
        key: &["artifact_id"],
        indexes: &[
            index(
                "artifacts_tenant",
                &["tenant_id", "state", "kind", "recovery", "artifact_id"],
            ),
            index("artifacts_parent", &["parent_id"]),
            partial(
                "artifacts_toolkits",
                &["state", "artifact_id"],
                Partial::EqualsText("kind", "toolkit"),
            ),
            partial(
                "artifacts_releasing",
                &["releasing_origin", "deleted_at", "artifact_id"],
                Partial::EqualsText("state", "deleting"),
            ),
            partial(
                "artifacts_purged",
                &["purged_at"],
                Partial::EqualsText("state", "purged"),
            ),
        ],
        foreign_keys: &[ForeignKey { columns: &["parent_id"], table: Table::Artifacts }],
        checks: &[],
        sqlite_only: false,
    };
    ArtifactContents => TableDef {
        name: "artifact_contents",
        columns: &[text("artifact_id"), text_null("manifest"), text("objects")],
        key: &["artifact_id"],
        indexes: &[],
        foreign_keys: &[ForeignKey { columns: &["artifact_id"], table: Table::Artifacts }],
        checks: &[],
        sqlite_only: false,
    };
    ArtifactRefs => TableDef {
        name: "artifact_refs",
        columns: &[text("artifact_id"), text("holder"), text("kind")],
        key: &["artifact_id", "holder"],
        indexes: &[index("artifact_refs_holder", &["holder"])],
        foreign_keys: &[ForeignKey { columns: &["artifact_id"], table: Table::Artifacts }],
        checks: &[],
        sqlite_only: false,
    };
    ArtifactGrants => TableDef {
        name: "artifact_grants",
        columns: &[text("artifact_id"), text("grantee")],
        key: &["artifact_id", "grantee"],
        indexes: &[index("artifact_grants_grantee", &["grantee"])],
        foreign_keys: &[ForeignKey { columns: &["artifact_id"], table: Table::Artifacts }],
        checks: &[],
        sqlite_only: false,
    };
    ArtifactBlobs => TableDef {
        name: "artifact_blobs",
        columns: &[text("digest"), text("artifact_id")],
        key: &["digest", "artifact_id"],
        indexes: &[index("artifact_blobs_artifact", &["artifact_id"])],
        foreign_keys: &[ForeignKey { columns: &["artifact_id"], table: Table::Artifacts }],
        checks: &[],
        sqlite_only: false,
    };
    ArtifactCopies => TableDef {
        name: "artifact_copies",
        columns: &[
            text("origin"),
            text("copy_key"),
            text("object"),
            text_null("artifact_id"),
            text("state"),
            int_null("decided_at"),
            int("created_at"),
        ],
        key: &["origin", "copy_key"],
        indexes: &[
            index("artifact_copies_object", &["object"]),
            partial(
                "artifact_copies_lost",
                &["origin", "object"],
                Partial::EqualsText("state", "lost"),
            ),
            partial(
                "artifact_copies_decided",
                &["decided_at"],
                Partial::EqualsText("state", "deleted"),
            ),
        ],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    Condemnations => TableDef {
        name: "condemnations",
        columns: &[
            text("origin"),
            int("condemnation_id"),
            text("state"),
            text_null("digest"),
            int_null("purged_at"),
            text("body"),
        ],
        key: &["origin", "condemnation_id"],
        indexes: &[
            Index {
                name: "condemnations_unfinished",
                columns: &["origin"],
                unique: true,
                partial: Some(Partial::DiffersText("state", "purged")),
            },
            partial(
                "condemnations_purged",
                &["purged_at"],
                Partial::EqualsText("state", "purged"),
            ),
        ],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    TemplateNames => TableDef {
        name: "template_names",
        columns: &[
            text("owner"),
            text("name"),
            text_null("distribution_level"),
            int("flat_disk"),
            int("flat_memory"),
            // The highest version number the name ever gave out: no number is used twice.
            int("last_version"),
            // The artifact of the latest version, and of the highest version that has a startup
            // checkpoint: a read of either opens one version, however many the name has.
            text("latest"),
            text_null("ready"),
            // The stamp of the last write that changed what a read of the name answers.
            int("stamp"),
        ],
        key: &["owner", "name"],
        indexes: &[
            partial(
                "template_names_distributed",
                &["owner", "name"],
                Partial::NotNull("distribution_level"),
            ),
            index("template_names_stamp", &["stamp"]),
        ],
        foreign_keys: &[],
        // A settled form only at a level that holds what it is made from: a laid-out disk at
        // `disk` and `full`, flat memory at `full`.
        checks: &[
            Check::FlagWhere {
                flag: "flat_disk",
                column: "distribution_level",
                values: &["disk", "full"],
            },
            Check::FlagWhere {
                flag: "flat_memory",
                column: "distribution_level",
                values: &["full"],
            },
        ],
        sqlite_only: false,
    };
    Templates => TableDef {
        name: "templates",
        columns: &[
            text("owner"),
            text("name"),
            int("version"),
            text("artifact_id"),
            text_null("tools_release"),
            text("content_key"),
            // Set once its owner deleted the version: no read answers it from then on.
            int_null("deleted_at"),
            text("body"),
        ],
        key: &["owner", "name", "version"],
        indexes: &[
            unique("templates_artifact", &["artifact_id"]),
            index("templates_content", &["owner", "name", "content_key"]),
        ],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    TemplateStartups => TableDef {
        name: "template_startups",
        columns: &[
            text("owner"),
            text("name"),
            int("version"),
            text("node_class"),
            // The version's artifact, then the checkpoint: a row stands for as long as its
            // version is not deleted and its checkpoint is ready.
            text("template"),
            text("artifact_id"),
            text("made_by"),
            text("body"),
        ],
        key: &["owner", "name", "version", "node_class"],
        indexes: &[
            index("template_startups_template", &["template"]),
            index("template_startups_artifact", &["artifact_id"]),
        ],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    ToolkitHosts => TableDef {
        name: "toolkit_hosts",
        columns: &[text("host")],
        key: &["host"],
        indexes: &[],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    // How often what a feed answers has changed, counted in the order the writes commit: a writer
    // holds its feed's row to its end.
    FeedRevisions => TableDef {
        name: "feed_revisions",
        columns: &[text("feed"), int("revision")],
        key: &["feed"],
        indexes: &[],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    ToolsReleases => TableDef {
        name: "tools_releases",
        columns: &[
            text("release"),
            text("state"),
            int_null("active_since"),
            int("created_at"),
            text("body"),
        ],
        key: &["release"],
        indexes: &[],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    NetworkPolicyContents => TableDef {
        name: "network_policy_contents",
        columns: &[text("tenant_id"), text("digest"), int("used_at"), text("body")],
        key: &["tenant_id", "digest"],
        indexes: &[index("network_policy_contents_used", &["used_at"])],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    NetworkPolicyVersions => TableDef {
        name: "network_policy_versions",
        columns: &[
            text("tenant_id"),
            text("policy_id"),
            text("version"),
            text("digest"),
            text("state"),
            int("revision"),
        ],
        key: &["tenant_id", "policy_id", "version"],
        indexes: &[index("network_policy_versions_revision", &["tenant_id", "revision"])],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    NetworkPolicyChanges => TableDef {
        name: "network_policy_changes",
        columns: &[
            text("tenant_id"),
            int("revision"),
            text("policy_id"),
            text("version"),
        ],
        key: &["tenant_id", "revision"],
        indexes: &[],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    TenantNetworkCatalogs => TableDef {
        name: "tenant_network_catalogs",
        columns: &[text("tenant_id"), text("epoch"), int("revision"), int("floor")],
        key: &["tenant_id"],
        indexes: &[],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    DiskVersionDisks => TableDef {
        // The disks of one sandbox that keeps versions, as its node reported them last.
        name: "disk_version_disks",
        columns: &[
            text("sandbox_id"),
            text("tenant_id"),
            text("node_id"),
            // Of the list of versions that the store was told.
            text("digest"),
            int("size_bytes"),
            int("held_bytes"),
            // The bytes held, in MiB, times the seconds, up to `measured_at`.
            int("held_mib_secs"),
            // The versions that rules dropped.
            int("dropped"),
            int("measured_at"),
            int("open"),
            int_null("ended_at"),
        ],
        key: &["sandbox_id"],
        indexes: &[
            index("disk_version_disks_tenant", &["tenant_id", "sandbox_id"]),
            partial(
                "disk_version_disks_node",
                &["node_id", "sandbox_id"],
                Partial::Equals("open", 1),
            ),
            partial("disk_version_disks_ended", &["ended_at"], Partial::NotNull("ended_at")),
        ],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    DiskVersions => TableDef {
        // The versions of every tenant. The row of a durable one is part of its record; the others
        // are an index that reports fill, and nothing depends on them.
        name: "disk_versions",
        columns: &[
            // It begins with the sandbox's ID: the versions of a sandbox are one range of the key.
            text("version_id"),
            text("tenant_id"),
            int("taken_at_ms"),
            text("durability"),
            int_null("expires_at"),
            // The end time again, only of a durable version that has not ended: what the expiry
            // reads, and nothing else.
            int_null("due_at"),
            int_null("ended_at"),
            // The calls that changed the record, for a repeat of one.
            text("calls"),
            text("body"),
        ],
        key: &["version_id"],
        indexes: &[
            index("disk_versions_tenant", &["tenant_id", "taken_at_ms", "version_id"]),
            partial("disk_versions_due", &["due_at", "version_id"], Partial::NotNull("due_at")),
            partial("disk_versions_ended", &["ended_at"], Partial::NotNull("ended_at")),
        ],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    DiskVersionTenants => TableDef {
        // What the durable versions of a tenant take together. Its lock is what makes two commits
        // of one tenant count one after the other.
        name: "disk_version_tenants",
        columns: &[text("tenant_id"), int("versions"), int("stored_bytes")],
        key: &["tenant_id"],
        indexes: &[],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
    DiskVersionObjects => TableDef {
        // Each object that a durable version of the tenant reaches, with the number of the
        // versions that reach it: it is counted once, and goes with the last of them.
        name: "disk_version_objects",
        columns: &[
            text("tenant_id"),
            text("origin"),
            text("object_name"),
            int("bytes"),
            int("versions"),
        ],
        key: &["tenant_id", "origin", "object_name"],
        indexes: &[],
        foreign_keys: &[],
        checks: &[],
        sqlite_only: false,
    };
}

/// The canonical text of every declaration, hashed by the layout test.
pub fn canonical_text() -> String {
    let mut out = String::new();
    for table in Table::ALL {
        let def = table.def();
        out.push_str(&format!(
            "table {} sqlite_only={}\n",
            def.name, def.sqlite_only
        ));
        for c in def.columns {
            out.push_str(&format!(
                "  column {} {:?} nullable={}\n",
                c.name, c.ty, c.nullable
            ));
        }
        out.push_str(&format!("  key {}\n", def.key.join(",")));
        for i in def.indexes {
            out.push_str(&format!(
                "  index {} {} unique={} partial={:?}\n",
                i.name,
                i.columns.join(","),
                i.unique,
                i.partial
            ));
        }
        for f in def.foreign_keys {
            out.push_str(&format!(
                "  foreign {} -> {}\n",
                f.columns.join(","),
                f.table.def().name
            ));
        }
        for c in def.checks {
            out.push_str(&format!("  check {}\n", c.condition()));
        }
    }
    out
}

#[cfg(test)]
#[path = "schema.test.rs"]
mod tests;
