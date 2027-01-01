#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_identity::TenantId;
use agentrun_node::RootImage;
use agentrun_node::subsystems::TemplateRecord;
use agentrun_vmm_ir::test_support::linux_spec;

use super::*;

fn record(reference: &str, identity: Option<serde_json::Value>) -> Vec<u8> {
    serde_json::to_vec(&template(reference, identity)).unwrap()
}

fn template(reference: &str, identity: Option<serde_json::Value>) -> TemplateRecord {
    TemplateRecord {
        reference: reference.to_owned(),
        identity,
        spec: linux_spec("/tmp/holdings").unwrap(),
        disk_mib: 1_024,
        disk_base: None,
        kernel: None,
        boot_args: String::new(),
        before_checkpoint: false,
        after_restore: false,
        agent_wire: 1,
        network_adapter_profile_version: 1,
        chains: None,
    }
}

/// A node whose roots all have the shape and holding named, and whose laid-out checkpoints hold
/// what `startups` says.
#[derive(Default)]
struct Source {
    shape: Option<RootShape>,
    root: RootHolding,
    startups: Vec<(ArtifactId, StartupHolding)>,
    shape_reads: AtomicUsize,
}

impl HoldingSource for Source {
    fn root_shape(&self, _record: &TemplateRecord) -> Option<RootShape> {
        self.shape_reads.fetch_add(1, Ordering::Relaxed);
        self.shape.clone()
    }

    fn root_holding(&self, _shape: &RootShape) -> RootHolding {
        self.root
    }

    fn startup_holdings(&self) -> Vec<(ArtifactId, StartupHolding)> {
        self.startups.clone()
    }
}

/// A root of one image, its chain told where `complete` says so.
fn shape(complete: bool) -> RootShape {
    RootShape {
        images: vec![RootImage {
            assembly: [7; 32],
            layers: complete.then(Vec::new),
            inline_bootstrap: false,
        }],
    }
}

/// The checkpoints of the tests, each made once: an artifact's identifier is random.
fn artifacts() -> [ArtifactId; 2] {
    [1, 2].map(|n| ArtifactId::new_v7(true, TenantId::from_value(n).unwrap()))
}

fn nothing_pushed() -> BTreeMap<String, TemplateStartups> {
    BTreeMap::new()
}

/// The readiness one fresh read finds of the one template `base@1`.
fn readiness_of(source: &Source, pushed: BTreeMap<String, TemplateStartups>) -> u8 {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("base.json"),
        record("base@1", Some(serde_json::json!({"root": "sha256:aa"}))),
    )
    .unwrap();
    let holdings = TemplateHoldings::new(dir.path()).read(source, &|| pushed.clone());
    holdings.templates["base@1"].readiness
}

fn pushed(
    level: DistributionLevel,
    held: Vec<ArtifactId>,
    unheld: usize,
) -> BTreeMap<String, TemplateStartups> {
    BTreeMap::from([(
        "base@1".to_owned(),
        TemplateStartups {
            level,
            held,
            unheld,
        },
    )])
}

#[test]
fn each_template_whose_identity_resolves_is_held_and_the_revision_rises_with_the_set() {
    let source = Source::default();
    let dir = tempfile::tempdir().unwrap();
    let holdings = TemplateHoldings::new(dir.path());
    let empty = holdings.read(&source, &nothing_pushed);
    assert!(empty.templates.is_empty());
    assert_eq!(empty.revision, 0);
    std::fs::write(
        dir.path().join("base.json"),
        record(
            "t0a1b2c3/base@1",
            Some(serde_json::json!({"root": "sha256:aa"})),
        ),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("bare.json"),
        record("t0a1b2c3/bare@1", None),
    )
    .unwrap();
    std::fs::write(dir.path().join("junk.json"), b"{").unwrap();
    std::fs::write(dir.path().join(".staged.json.tmp"), b"{").unwrap();
    // A directory whose time stands within its granularity is read again after a while; a test
    // reads a fresh source.
    let holdings = TemplateHoldings::new(dir.path());
    let held = holdings.read(&source, &nothing_pushed);
    assert_eq!(held.templates.len(), 1, "{held:?}");
    let holding = &held.templates["t0a1b2c3/base@1"];
    assert!(holding.identity_digest.starts_with("sha256:"));
    assert_eq!(
        holding.readiness, 0,
        "a local root is neither encoded nor realized"
    );
    assert_eq!(held.revision, 0, "the first read is revision 0");
    assert!(
        Arc::ptr_eq(&held, &holdings.read(&source, &nothing_pushed)),
        "an unchanged directory is not read"
    );
    std::fs::remove_file(dir.path().join("base.json")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    let gone = loop {
        let now = holdings.read(&source, &nothing_pushed);
        if now.templates.is_empty() {
            break now;
        }
        // The directory's time moves at its filesystem's granularity.
        std::thread::sleep(std::time::Duration::from_millis(200));
        std::fs::write(dir.path().join("touch.txt"), b"x").unwrap();
    };
    assert_eq!(gone.revision, 1);
}

#[test]
fn past_the_limit_the_templates_with_no_bytes_here_are_left_out_first() {
    let held = |readiness| Holding {
        identity_digest: String::new(),
        readiness,
    };
    let all: BTreeMap<String, Holding> = [("a", 0), ("b", HEAD), ("c", 0), ("d", ENCODED)]
        .map(|(name, readiness)| (name.to_owned(), held(readiness)))
        .into();
    for (limit, left) in [
        (5, "abcd"),
        (4, "abcd"),
        (3, "bcd"),
        (2, "bd"),
        (1, "d"),
        (0, ""),
    ] {
        let mut kept = all.clone();
        let cut = keep_within(&mut kept, limit);
        assert_eq!(cut, kept.len() < all.len());
        assert_eq!(kept.keys().cloned().collect::<String>(), left, "{limit}");
    }
}

#[test]
fn a_root_s_flags_are_what_the_node_holds_of_it_and_a_local_root_has_none() {
    let [one, _] = artifacts();
    let mut source = Source {
        shape: Some(shape(true)),
        root: RootHolding {
            head: true,
            encoded: false,
            realized: true,
        },
        ..Source::default()
    };
    assert_eq!(readiness_of(&source, nothing_pushed()), HEAD | REALIZED);
    source.root.encoded = true;
    assert_eq!(
        readiness_of(&source, nothing_pushed()),
        HEAD | ENCODED | REALIZED
    );
    // A root outside the decoded store: every flag false, the startup ones too.
    source.shape = None;
    source.startups = vec![(
        one,
        StartupHolding {
            warmed: true,
            flat_disk: true,
            flat_memory: true,
        },
    )];
    assert_eq!(
        readiness_of(&source, pushed(DistributionLevel::Hot, vec![one], 0)),
        0
    );
}

#[test]
fn hot_asks_the_head_and_every_checkpoint_warmed_at_a_level_that_warms() {
    let [one, two] = artifacts();
    let warmed = StartupHolding {
        warmed: true,
        flat_disk: false,
        flat_memory: false,
    };
    let mut source = Source {
        shape: Some(shape(true)),
        root: RootHolding {
            head: true,
            encoded: false,
            realized: false,
        },
        startups: vec![(one, warmed), (two, warmed)],
        ..Source::default()
    };
    let both = vec![one, two];
    for level in [DistributionLevel::Hot, DistributionLevel::Full] {
        assert_eq!(
            readiness_of(&source, pushed(level, both.clone(), 0)),
            HEAD | HOT
        );
    }
    // Not at a level that warms nothing, nor where the push does not name it, nor with a
    // checkpoint not laid out here.
    for level in [DistributionLevel::Head, DistributionLevel::Disk] {
        assert_eq!(readiness_of(&source, pushed(level, both.clone(), 0)), HEAD);
    }
    assert_eq!(readiness_of(&source, nothing_pushed()), HEAD);
    assert_eq!(
        readiness_of(&source, pushed(DistributionLevel::Hot, both.clone(), 1)),
        HEAD
    );
    // One not warmed, or a root whose head is not held.
    source.startups[1].1.warmed = false;
    assert_eq!(
        readiness_of(&source, pushed(DistributionLevel::Hot, both.clone(), 0)),
        HEAD
    );
    source.startups[1].1.warmed = true;
    source.root.head = false;
    assert_eq!(
        readiness_of(&source, pushed(DistributionLevel::Hot, both, 0)),
        0
    );
}

#[test]
fn a_template_with_no_checkpoint_of_the_node_s_class_is_hot_only_whole_at_full() {
    let none = |level| pushed(level, Vec::new(), 0);
    let mut source = Source {
        shape: Some(shape(true)),
        root: RootHolding {
            head: true,
            encoded: false,
            realized: false,
        },
        ..Source::default()
    };
    // Its head alone holds no hot data at any level: a node holding only the head does not
    // rank with one that holds what a start reads first.
    for level in [
        DistributionLevel::Head,
        DistributionLevel::Hot,
        DistributionLevel::Disk,
        DistributionLevel::Full,
    ] {
        assert_eq!(readiness_of(&source, none(level)), HEAD);
    }
    // At `full` nothing is left to fill once its root is whole, decoded or encoded.
    source.root.realized = true;
    assert_eq!(
        readiness_of(&source, none(DistributionLevel::Full)),
        HEAD | REALIZED | HOT
    );
    source.root = RootHolding {
        head: true,
        encoded: true,
        realized: false,
    };
    assert_eq!(
        readiness_of(&source, none(DistributionLevel::Full)),
        HEAD | ENCODED | HOT
    );
    // A whole root is not hot at another level, nor where the push does not name the template,
    // nor while a checkpoint of the class is not laid out here.
    for level in [
        DistributionLevel::Head,
        DistributionLevel::Hot,
        DistributionLevel::Disk,
    ] {
        assert_eq!(readiness_of(&source, none(level)), HEAD | ENCODED);
    }
    assert_eq!(readiness_of(&source, nothing_pushed()), HEAD | ENCODED);
    assert_eq!(
        readiness_of(&source, pushed(DistributionLevel::Full, Vec::new(), 1)),
        HEAD | ENCODED
    );
}

#[test]
fn a_flat_form_is_held_where_every_checkpoint_of_the_node_s_class_settled_it() {
    let [one, two] = artifacts();
    let source = Source {
        shape: Some(shape(true)),
        startups: vec![
            (
                one,
                StartupHolding {
                    warmed: false,
                    flat_disk: true,
                    flat_memory: true,
                },
            ),
            (
                two,
                StartupHolding {
                    warmed: false,
                    flat_disk: true,
                    flat_memory: false,
                },
            ),
        ],
        ..Source::default()
    };
    assert_eq!(
        readiness_of(&source, pushed(DistributionLevel::Full, vec![one], 0)),
        FLAT_DISK | FLAT_MEMORY
    );
    assert_eq!(
        readiness_of(&source, pushed(DistributionLevel::Full, vec![one, two], 0)),
        FLAT_DISK
    );
    // A checkpoint not laid out here settles nothing; with none, the class has no form to hold.
    assert_eq!(
        readiness_of(&source, pushed(DistributionLevel::Full, vec![one], 1)),
        0
    );
    assert_eq!(readiness_of(&source, nothing_pushed()), 0);
}

#[test]
fn a_root_s_shape_is_read_until_every_chain_is_told_and_then_kept() {
    let mut source = Source {
        shape: Some(shape(false)),
        ..Source::default()
    };
    let mut known = Known {
        identity_digest: "sha256:aa".to_owned(),
        record: template("base@1", None),
        shape: Shape::Unread,
    };
    let none = ahash::AHashMap::new();
    readiness(&source, &mut known, None, &none);
    readiness(&source, &mut known, None, &none);
    assert_eq!(source.shape_reads.load(Ordering::Relaxed), 2);
    assert_eq!(known.shape, Shape::Unread);
    source.shape = Some(shape(true));
    readiness(&source, &mut known, None, &none);
    readiness(&source, &mut known, None, &none);
    assert_eq!(source.shape_reads.load(Ordering::Relaxed), 3);
    assert_eq!(known.shape, Shape::Complete(shape(true)));
    // A local root is read once.
    source.shape = None;
    known.shape = Shape::Unread;
    readiness(&source, &mut known, None, &none);
    readiness(&source, &mut known, None, &none);
    assert_eq!(source.shape_reads.load(Ordering::Relaxed), 4);
}

/// A template held at its head is stated from its head record; one the node holds whole states
/// its own record, whatever its head record says.
#[test]
fn a_template_held_at_its_head_is_stated_and_one_held_whole_states_its_own_record() {
    let source = Source::default();
    let dir = tempfile::tempdir().unwrap();
    let templates = dir.path().join("templates");
    let heads = agentrun_node::subsystems::template_heads_dir(&templates);
    std::fs::create_dir_all(&templates).unwrap();
    std::fs::create_dir_all(&heads).unwrap();
    let head_record = |reference: &str, root: &str| {
        serde_json::to_vec(&agentrun_node::subsystems::TemplateHeadRecord {
            template: template(reference, Some(serde_json::json!({ "root": root }))),
            head: agentrun_node::subsystems::TemplateHead {
                source: "sha256:manifest".to_owned(),
                disk: agentrun_node::subsystems::HeadDisk::Holes,
                images: Vec::new(),
                copies: BTreeMap::new(),
                here: false,
            },
        })
        .unwrap()
    };
    std::fs::write(
        heads.join("head.json"),
        head_record("t0a1b2c3/head@1", "sha256:bb"),
    )
    .unwrap();
    std::fs::write(
        heads.join("both.json"),
        head_record("t0a1b2c3/both@1", "sha256:cc"),
    )
    .unwrap();
    std::fs::write(
        templates.join("both.json"),
        record(
            "t0a1b2c3/both@1",
            Some(serde_json::json!({ "root": "sha256:dd" })),
        ),
    )
    .unwrap();
    let held = TemplateHoldings::new(&templates).read(&source, &nothing_pushed);
    assert_eq!(held.templates.len(), 2, "{held:?}");
    let digest = |root: &str| {
        digest_of("a template identity", &serde_json::json!({ "root": root }))
            .unwrap()
            .to_string()
    };
    assert_eq!(
        held.templates["t0a1b2c3/head@1"].identity_digest,
        digest("sha256:bb")
    );
    assert_eq!(
        held.templates["t0a1b2c3/both@1"].identity_digest,
        digest("sha256:dd")
    );
}
