#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::*;

/// A node whose pulls answer as a test scripts them: a pull with no script holds the template.
#[derive(Debug, Default)]
struct Scripted {
    held: Mutex<BTreeSet<String>>,
    ends: Mutex<BTreeMap<String, VecDeque<PullEnd>>>,
    pulls: Mutex<Vec<String>>,
    became_held: AtomicUsize,
    stopped: AtomicBool,
    /// The templates each push kept the head records of.
    kept_heads: Mutex<Vec<Vec<String>>>,
}

impl Puller for Scripted {
    fn alive(&self) -> bool {
        !self.stopped.load(Ordering::SeqCst)
    }

    fn holds(&self, template: &internal::RegisteredTemplateRef) -> bool {
        self.held.lock().contains(&template.artifact_id)
    }

    fn pull(&self, template: &internal::RegisteredTemplateRef) -> PullEnd {
        let artifact = template.artifact_id.clone();
        self.pulls.lock().push(artifact.clone());
        let end = self
            .ends
            .lock()
            .get_mut(&artifact)
            .and_then(VecDeque::pop_front)
            .unwrap_or(PullEnd::Held);
        if end == PullEnd::Held {
            self.held.lock().insert(artifact);
        }
        end
    }

    fn became_held(&self) {
        self.became_held.fetch_add(1, Ordering::SeqCst);
    }

    fn let_go_heads(&self, templates: &[internal::RegisteredTemplateRef]) {
        self.kept_heads.lock().push(
            templates
                .iter()
                .map(|template| template.artifact_id.clone())
                .collect(),
        );
    }
}

fn target(n: u8, level: internal::DistributionLevel) -> internal::RegisteredTemplateRef {
    internal::RegisteredTemplateRef {
        artifact_id: format!("template-{n}"),
        manifest_digest: format!("sha256:{}", format!("{n:02x}").repeat(32)),
        origin: "origin-a".to_owned(),
        level,
        ..Default::default()
    }
}

fn head(n: u8) -> internal::RegisteredTemplateRef {
    target(n, internal::DistributionLevel::Head)
}

fn phase(owner: &PushedTemplates, n: u8) -> TargetPhase {
    owner
        .phases()
        .into_iter()
        .find(|(artifact, _)| *artifact == format!("template-{n}"))
        .map(|(_, phase)| phase)
        .unwrap()
}

#[test]
fn a_wanted_target_is_pulled_and_one_the_node_holds_is_held_at_once() {
    let owner = PushedTemplates::new();
    let node = Scripted::default();
    node.held.lock().insert("template-2".to_owned());
    assert!(
        owner.apply(&[head(1), head(2)]),
        "the first push starts the owner"
    );
    let now = Instant::now();
    let step = owner.step(&node, now);
    assert!(step.became_held);
    assert_eq!(step.starts.len(), 1);
    assert_eq!(step.starts[0].artifact_id, "template-1");
    assert_eq!(phase(&owner, 1), TargetPhase::Pulling);
    assert_eq!(phase(&owner, 2), TargetPhase::Held);
    assert!(owner.ended("template-1", &PullEnd::Held, now));
    assert_eq!(phase(&owner, 1), TargetPhase::Held);
    // A second push starts no second thread.
    assert!(!owner.apply(&[head(1), head(2)]));
}

#[test]
fn at_most_eight_pull_at_once_in_push_order() {
    let owner = PushedTemplates::new();
    let node = Scripted::default();
    let targets: Vec<_> = (1..=10).map(head).collect();
    let _ = owner.apply(&targets);
    let now = Instant::now();
    let step = owner.step(&node, now);
    let started: Vec<_> = step.starts.iter().map(|t| t.artifact_id.clone()).collect();
    assert_eq!(
        started,
        (1..=8).map(|n| format!("template-{n}")).collect::<Vec<_>>()
    );
    assert_eq!(phase(&owner, 9), TargetPhase::Wanted);
    assert!(
        owner.step(&node, now).starts.is_empty(),
        "every place is taken"
    );
    node.held.lock().insert("template-3".to_owned());
    let _ = owner.ended("template-3", &PullEnd::Held, now);
    let step = owner.step(&node, now);
    assert_eq!(step.starts.len(), 1);
    assert_eq!(step.starts[0].artifact_id, "template-9");
}

#[test]
fn a_failed_pull_is_retried_after_five_seconds_doubling_to_five_minutes() {
    assert_eq!(backoff(1), Duration::from_secs(5));
    assert_eq!(backoff(2), Duration::from_secs(10));
    assert_eq!(backoff(4), Duration::from_secs(40));
    assert_eq!(backoff(7), Duration::from_secs(300));
    assert_eq!(backoff(40), Duration::from_secs(300));

    let owner = PushedTemplates::new();
    let node = Scripted::default();
    let _ = owner.apply(&[head(1)]);
    let now = Instant::now();
    let _ = owner.step(&node, now);
    assert!(owner.ended("template-1", &PullEnd::Failed("no origin".into()), now));
    assert!(
        matches!(phase(&owner, 1), TargetPhase::Failed { retry, .. } if retry == now + backoff(1))
    );
    // Not due: nothing starts, and the step names the retry.
    let step = owner.step(&node, now + Duration::from_secs(4));
    assert!(step.starts.is_empty());
    assert_eq!(step.next_retry, Some(now + Duration::from_secs(5)));
    // Due: pulled again; a second failure waits twice as long.
    let later = now + Duration::from_secs(5);
    assert_eq!(owner.step(&node, later).starts.len(), 1);
    let _ = owner.ended("template-1", &PullEnd::Failed("no origin".into()), later);
    assert!(
        matches!(phase(&owner, 1), TargetPhase::Failed { retry, .. } if retry == later + backoff(2))
    );
}

#[test]
fn a_busy_pull_is_wanted_again_with_no_wake_of_its_own() {
    let owner = PushedTemplates::new();
    let node = Scripted::default();
    let _ = owner.apply(&[head(1)]);
    let now = Instant::now();
    let _ = owner.step(&node, now);
    assert!(!owner.ended("template-1", &PullEnd::Busy, now));
    assert_eq!(phase(&owner, 1), TargetPhase::Wanted);
}

#[test]
fn a_target_named_again_with_its_content_keeps_its_state_and_another_starts_over() {
    let owner = PushedTemplates::new();
    let node = Scripted::default();
    let _ = owner.apply(&[head(1), head(2), head(3)]);
    let now = Instant::now();
    let _ = owner.step(&node, now);
    let _ = owner.ended("template-1", &PullEnd::Failed("down".into()), now);
    // A level change keeps the failure and its count; a new manifest starts over; a target
    // that leaves the push is forgotten.
    let mut moved = head(2);
    moved.manifest_digest = format!("sha256:{}", "ff".repeat(32));
    let _ = owner.apply(&[target(1, internal::DistributionLevel::Full), moved]);
    assert!(matches!(phase(&owner, 1), TargetPhase::Failed { .. }));
    assert_eq!(owner.state.lock().entries[0].failures, 1);
    assert_eq!(phase(&owner, 2), TargetPhase::Wanted);
    assert_eq!(owner.phases().len(), 2);
}

/// The bases of a target's scratch disks are asked for once each time it becomes held: the disk
/// guard may take one away, and the next push does not build it again.
#[test]
fn a_target_that_became_held_has_its_scratch_disks_prepared_once() {
    let owner = PushedTemplates::new();
    let node = Scripted::default();
    let disk = internal::TemplateScratchDisk {
        size_bytes: 1 << 30,
        fs: internal::NodeMountEphemeralFs::Ext4,
    };
    let declares = internal::RegisteredTemplateRef {
        scratch_disks: Some(vec![disk.clone()]),
        ..head(1)
    };
    let pushed = [declares, head(2)];
    let _ = owner.apply(&pushed);
    let now = Instant::now();
    assert!(owner.step(&node, now).scratch.is_empty(), "not held yet");
    for n in [1, 2] {
        node.held.lock().insert(format!("template-{n}"));
        let _ = owner.ended(&format!("template-{n}"), &PullEnd::Held, now);
    }
    let prepared = owner.step(&node, now).scratch;
    assert_eq!(prepared, std::slice::from_ref(&disk));
    let _ = owner.apply(&pushed);
    assert!(owner.step(&node, now).scratch.is_empty(), "pushed again");
    node.held.lock().clear();
    assert!(owner.step(&node, now).scratch.is_empty());
    node.held.lock().insert("template-1".to_owned());
    let _ = owner.ended("template-1", &PullEnd::Held, now);
    assert_eq!(owner.step(&node, now).scratch, [disk], "held anew");
}

#[test]
fn a_held_target_given_back_is_wanted_again() {
    let owner = PushedTemplates::new();
    let node = Scripted::default();
    node.held.lock().insert("template-1".to_owned());
    let _ = owner.apply(&[head(1)]);
    let now = Instant::now();
    assert!(owner.step(&node, now).starts.is_empty());
    assert_eq!(phase(&owner, 1), TargetPhase::Held);
    node.held.lock().clear();
    let step = owner.step(&node, now);
    assert_eq!(step.starts.len(), 1, "pulled again");
    assert!(!step.became_held);
}

#[test]
fn the_owner_s_thread_pulls_each_pushed_target_until_it_is_held() {
    let owner = PushedTemplates::new();
    let node = Arc::new(Scripted::default());
    node.ends
        .lock()
        .insert("template-2".to_owned(), VecDeque::from([PullEnd::Busy]));
    owner.push(Arc::clone(&node) as Arc<dyn Puller>, &[head(1), head(2)]);
    let deadline = Instant::now() + Duration::from_secs(10);
    // The busy pull is looked at again a second later.
    while owner
        .phases()
        .iter()
        .any(|(_, phase)| *phase != TargetPhase::Held)
    {
        assert!(Instant::now() < deadline, "{:?}", owner.phases());
        std::thread::sleep(Duration::from_millis(5));
    }
    let pulls = node.pulls.lock().clone();
    assert_eq!(pulls.iter().filter(|p| *p == "template-1").count(), 1);
    assert_eq!(pulls.iter().filter(|p| *p == "template-2").count(), 2);
    node.stopped.store(true, Ordering::SeqCst);
}

/// A target is held at its head where it is pushed at `head` or `hot`, with a startup checkpoint
/// or none (its boots pull it whole); at `disk` or `full` it is pulled whole.
#[test]
fn a_head_or_hot_target_is_held_at_its_head_and_a_disk_or_full_one_whole() {
    use internal::DistributionLevel::{Disk, Full, Head, Hot};
    for (level, head) in [(Head, true), (Hot, true), (Disk, false), (Full, false)] {
        assert_eq!(at_head(&target(1, level)), head, "{level:?}");
    }
}

/// Each push lets go of what the node holds at its head of the templates it no longer names.
#[test]
fn a_push_lets_go_of_the_heads_of_templates_it_no_longer_names() {
    let owner = PushedTemplates::new();
    let node = Arc::new(Scripted::default());
    node.stopped.store(true, Ordering::SeqCst);
    owner.push(Arc::clone(&node) as Arc<dyn Puller>, &[head(1), head(2)]);
    owner.push(Arc::clone(&node) as Arc<dyn Puller>, &[head(2)]);
    assert_eq!(
        *node.kept_heads.lock(),
        vec![
            vec!["template-1".to_owned(), "template-2".to_owned()],
            vec!["template-2".to_owned()]
        ]
    );
}

#[test]
fn a_remote_process_that_serves_again_makes_every_failed_target_due() {
    let owner = PushedTemplates::new();
    let node = Scripted::default();
    let _ = owner.apply(&[head(1), head(2)]);
    let mut now = Instant::now();
    // Down for a while: the fifth wait is long.
    for _ in 0..5 {
        let _ = owner.step(&node, now);
        let _ = owner.ended("template-1", &PullEnd::Failed("it is down".into()), now);
        let _ = owner.ended("template-2", &PullEnd::Held, now);
        node.held.lock().insert("template-2".to_owned());
        now += LAST_RETRY;
    }
    let now = now - LAST_RETRY;
    assert!(owner.step(&node, now).starts.is_empty());
    owner.retry_now();
    assert_eq!(phase(&owner, 2), TargetPhase::Held);
    assert_eq!(owner.step(&node, now).starts.len(), 1);
    // One that fails again waits no shorter than before.
    let _ = owner.ended("template-1", &PullEnd::Failed("no origin".into()), now);
    assert!(
        matches!(phase(&owner, 1), TargetPhase::Failed { retry, .. } if retry == now + backoff(6))
    );
}
