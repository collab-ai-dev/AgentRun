#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use agentrun_identity::ObjectDigest;
use agentrun_internal_api::models as internal;
use agentrun_node::PoolPin;

use super::{
    EVICT_EVERY, FIRST_RETRY, GuestArchitecture, LAST_RETRY, Next, PushedFile, PushedFiles,
    PushedSet, PushedTools, backoff,
};

const COPY: &str = "0190d0b1-0000-7000-8000-000000000001";
/// The copy a toolkit's build stored its image under.
const TOOLKIT_COPY: &str = "0190d0b1000070008000000000000002";

fn digest(n: u8) -> String {
    format!("sha256:{}", format!("{n:02x}").repeat(32))
}

const HARDWARE: Option<internal::Virt> = Some(internal::Virt::Hardware);

fn image(n: u8, architecture: internal::tools_image::Architecture) -> internal::ToolsImage {
    internal::ToolsImage {
        architecture,
        digest: digest(n),
        size_bytes: u64::from(n) * 10,
        agent_wire: "1.0".to_owned(),
        copy: Some(COPY.to_owned()),
        ..Default::default()
    }
}

fn kernel(
    n: u8,
    architecture: internal::tools_kernel::Architecture,
    backend: internal::tools_kernel::Backend,
) -> internal::ToolsKernel {
    internal::ToolsKernel {
        architecture,
        backend,
        digest: digest(n),
        size_bytes: u64::from(n) * 10,
        release: "release".to_owned(),
        copy: Some(COPY.to_owned()),
        ..Default::default()
    }
}

/// A kernel that only PVM nodes boot.
fn pvm(n: u8) -> internal::ToolsKernel {
    use internal::tools_kernel::{Architecture, Backend};
    internal::ToolsKernel {
        virt: internal::Virt::Pvm,
        ..kernel(n, Architecture::X8664, Backend::Firecracker)
    }
}

fn pool(n: u8) -> PushedFile {
    PushedFile::Pool(PoolPin {
        digest: ObjectDigest::parse(&digest(n)).unwrap(),
        size: u64::from(n) * 10,
        copy: Some(COPY.to_owned()),
    })
}

fn toolkit(n: u8) -> PushedFile {
    PushedFile::Toolkit(agentrun_node::ToolkitImageRef {
        digest: digest(n),
        size_bytes: u64::from(n),
        copy: Some(TOOLKIT_COPY.to_owned()),
    })
}

fn push(
    tools: Option<Vec<internal::ToolsImage>>,
    kernels: Option<Vec<internal::ToolsKernel>>,
    toolkits: Option<Vec<internal::PushedToolkit>>,
) -> internal::TemplateTargetPush {
    internal::TemplateTargetPush {
        fence: 1,
        revision: 1,
        templates: Vec::new(),
        toolkits,
        tools,
        kernels,
    }
}

#[test]
fn a_node_holds_the_tools_its_guests_boot_and_keeps_every_pushed_one() {
    use internal::tools_image::Architecture as Image;
    use internal::tools_kernel::{Architecture as Kernel, Backend};
    let mut uncopied = image(5, Image::X8664);
    uncopied.copy = None;
    let files = PushedFiles::of(&push(
        Some(vec![
            image(1, Image::X8664),
            image(2, Image::Aarch64),
            uncopied,
        ]),
        Some(vec![
            kernel(3, Kernel::X8664, Backend::Firecracker),
            kernel(4, Kernel::X8664, Backend::CloudHv),
            kernel(6, Kernel::Aarch64, Backend::Firecracker),
        ]),
        // The image is named with the copy its build stored: the node fetches it there. A
        // second toolkit of the same image is one file.
        Some(vec![
            internal::PushedToolkit {
                digest: digest(7),
                size_bytes: 7,
                copy: Some(TOOLKIT_COPY.to_owned()),
            },
            internal::PushedToolkit {
                digest: digest(7),
                size_bytes: 7,
                copy: None,
            },
        ]),
    ));
    let mut pinned = internal::RegisteredTemplateRef {
        artifact_id: "template-1".to_owned(),
        tools: Some(image(8, Image::X8664)),
        kernels: Some(vec![kernel(3, Kernel::X8664, Backend::Firecracker), pvm(9)]),
        ..Default::default()
    };
    let set = files.set(
        std::slice::from_ref(&pinned),
        Some(GuestArchitecture::X86_64),
        internal::NodeBackend::Firecracker,
        HARDWARE,
    );
    assert_eq!(set.hold, vec![pool(1), pool(8), pool(3), toolkit(7)]);
    let keep: Vec<ObjectDigest> = [1, 2, 5, 3, 4, 6, 8, 9]
        .into_iter()
        .map(|n| ObjectDigest::parse(&digest(n)).unwrap())
        .collect();
    assert_eq!(set.pool_keep, Some(keep));
    assert_eq!(set.toolkits_keep, Some(vec![digest(7)]));

    // A PVM node boots none of the hardware nodes' kernels, and holds its own.
    let set = files.set(
        std::slice::from_ref(&pinned),
        Some(GuestArchitecture::X86_64),
        internal::NodeBackend::Firecracker,
        Some(internal::Virt::Pvm),
    );
    assert_eq!(set.hold, vec![pool(1), pool(8), pool(9), toolkit(7)]);

    // A node of the other architecture and backend holds its own files only.
    pinned.tools = None;
    let set = files.set(
        std::slice::from_ref(&pinned),
        Some(GuestArchitecture::Aarch64),
        internal::NodeBackend::CloudHv,
        HARDWARE,
    );
    assert_eq!(set.hold, vec![pool(2), toolkit(7)]);

    // An image with an SDK daemon is fetched only where the node was tested with that daemon.
    let (version, commit) = agentrun_node::QUALIFIED_DAEMONS[0];
    let holding = |n: u8, version: &str| internal::ToolsImage {
        envd_version: Some(version.to_owned()),
        envd_commit: Some(commit.to_owned()),
        ..image(n, Image::X8664)
    };
    let set = PushedFiles::of(&push(
        Some(vec![holding(1, version), holding(2, "0.5.99")]),
        None,
        None,
    ))
    .set(
        &[],
        Some(GuestArchitecture::X86_64),
        internal::NodeBackend::Firecracker,
        HARDWARE,
    );
    assert_eq!(set.hold, vec![pool(1)]);

    // A node of no architecture the releases build for holds no tools.
    let set = files.set(&[], None, internal::NodeBackend::Simulated, None);
    assert_eq!(set.hold, vec![toolkit(7)]);
}

#[test]
fn a_push_without_a_list_lets_nothing_of_that_store_go() {
    let set = PushedFiles::of(&push(None, None, None)).set(
        &[],
        Some(GuestArchitecture::X86_64),
        internal::NodeBackend::Firecracker,
        HARDWARE,
    );
    assert_eq!(set, PushedSet::default());
    let set = PushedFiles::of(&push(Some(Vec::new()), None, Some(Vec::new()))).set(
        &[],
        Some(GuestArchitecture::X86_64),
        internal::NodeBackend::Firecracker,
        HARDWARE,
    );
    assert_eq!(set.pool_keep, Some(Vec::new()));
    assert_eq!(set.toolkits_keep, Some(Vec::new()));
}

fn set_of(files: Vec<PushedFile>) -> PushedSet {
    PushedSet {
        hold: files,
        pool_keep: Some(Vec::new()),
        toolkits_keep: Some(Vec::new()),
    }
}

#[test]
fn files_are_held_one_at_a_time_then_the_push_evicts() {
    let owner = PushedTools::new();
    assert!(owner.apply(set_of(vec![pool(1), toolkit(2)])));
    let now = Instant::now();
    assert_eq!(owner.next(now), Next::Hold(pool(1)));
    owner.ended(&pool(1), &Ok(()), now);
    assert_eq!(owner.next(now), Next::Hold(toolkit(2)));
    owner.ended(&toolkit(2), &Ok(()), now);
    assert!(matches!(owner.next(now), Next::Evict(_)));
    assert!(matches!(owner.next(now), Next::Wait(_)));
    // Every 10 minutes after, again.
    assert!(matches!(owner.next(now + EVICT_EVERY), Next::Evict(_)));
}

#[test]
fn a_failed_hold_waits_and_does_not_hold_back_the_eviction() {
    let owner = PushedTools::new();
    owner.apply(set_of(vec![pool(1)]));
    let now = Instant::now();
    assert_eq!(owner.next(now), Next::Hold(pool(1)));
    owner.ended(&pool(1), &Err("the origin refused".to_owned()), now);
    assert!(matches!(owner.next(now), Next::Evict(_)));
    match owner.next(now) {
        Next::Wait(wait) => assert!(wait <= FIRST_RETRY),
        next => panic!("{next:?}"),
    }
    assert_eq!(owner.next(now + FIRST_RETRY), Next::Hold(pool(1)));
}

#[test]
fn a_file_named_again_keeps_where_it_stood_and_a_new_push_owes_an_eviction() {
    let owner = PushedTools::new();
    assert!(owner.apply(set_of(vec![pool(1)])));
    let now = Instant::now();
    owner.next(now);
    owner.ended(&pool(1), &Ok(()), now);
    assert!(matches!(owner.next(now), Next::Evict(_)));
    assert!(
        !owner.apply(set_of(vec![pool(1), pool(2)])),
        "the owner runs already"
    );
    assert_eq!(owner.next(now), Next::Hold(pool(2)));
    owner.ended(&pool(2), &Ok(()), now);
    assert!(matches!(owner.next(now), Next::Evict(_)));
}

#[test]
fn nothing_is_evicted_before_a_push() {
    let owner = PushedTools::new();
    assert!(matches!(owner.next(Instant::now()), Next::Wait(_)));
}

#[test]
fn the_retries_double_from_five_seconds_to_five_minutes() {
    assert_eq!(backoff(1), FIRST_RETRY);
    assert_eq!(backoff(2), Duration::from_secs(10));
    assert_eq!(backoff(7), LAST_RETRY);
    assert_eq!(backoff(u32::MAX), LAST_RETRY);
}
