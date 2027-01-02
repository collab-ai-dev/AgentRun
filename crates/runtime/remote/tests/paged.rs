#![allow(clippy::unwrap_used, clippy::expect_used)]
#![deny(unsafe_code)]

//! A memory backing without a device, against the kernel's `userfaultfd`: this process is the VMM
//! whose mapping is the guest's memory. It is named to the backing, hands its descriptor over, and
//! reads its memory out of the chain; the backing goes on under a second table, as under a new
//! process, and a page that was given back stays zero.
//!
//! Needs Linux (`userfaultfd`); it runs unprivileged, with a descriptor that handles user-mode
//! faults only, and is skipped, saying why, where the kernel refuses one.

#[cfg(target_os = "linux")]
mod linux {
    use std::io::IoSlice;
    use std::mem::MaybeUninit;
    use std::os::fd::{AsFd as _, BorrowedFd};
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use agentrun_artifact_format::{
        ChainObject, Generation, GenerationBitmap, GenerationData, MemoryChainDocument, ObjectName,
        PAGE_SIZE, Region, VmmIdentity,
    };
    use agentrun_identity::{ArtifactId, ObjectDigest, SandboxId};
    use agentrun_remote::backing::{BackingsSettings, ExpectedVmm, LIVENESS_INTERVAL, Opened};
    use agentrun_remote::driver::{PagerTerms, Paging};
    use agentrun_remote::fill::FillSources;
    use agentrun_remote::records::RecordVersion;
    use agentrun_remote::records::backing::{
        ArmedPagerReceipt, MEMORY_ARMED, MEMORY_READS, MemoryBackingSpec, MemoryReadRecord,
        Playback,
    };
    use agentrun_remote::{BackingKind, Backings};
    use agentrun_remote_reads::{Engine, EngineSettings, ReadTerms};
    use agentrun_uffd_sys::Userfaultfd;
    use agentrun_uffd_sys::abi::{
        UFFD_FEATURE_EVENT_REMOVE, UFFD_USER_MODE_ONLY, UFFDIO_REGISTER_MODE_MISSING,
    };
    use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags};

    const SANDBOX: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";
    const PAGES: u64 = 256;
    const BOUND: Duration = Duration::from_secs(20);

    /// The guest's memory: an anonymous private mapping of this process, unmapped when dropped. Its
    /// address is kept as a number: every access goes through the methods below.
    struct Memory {
        addr: usize,
        len: usize,
    }

    impl Memory {
        #[allow(unsafe_code)]
        fn new(len: usize) -> Self {
            // SAFETY: a new anonymous private mapping at an address the kernel picks; nothing else
            // refers to it, and it is unmapped only by `drop`.
            let addr = unsafe {
                rustix::mm::mmap_anonymous(
                    std::ptr::null_mut(),
                    len,
                    rustix::mm::ProtFlags::READ | rustix::mm::ProtFlags::WRITE,
                    rustix::mm::MapFlags::PRIVATE,
                )
            }
            .unwrap();
            Memory {
                addr: addr as usize,
                len,
            }
        }

        /// Copies page `page` out. A missing page blocks the calling thread in the kernel until its
        /// pager installs it.
        #[allow(unsafe_code)]
        fn read_page(&self, page: u64) -> Vec<u8> {
            assert!((page + 1) * PAGE_SIZE <= self.len as u64);
            let mut out = vec![0u8; PAGE_SIZE as usize];
            // SAFETY: the page lies inside the live mapping (checked above), which is readable;
            // `out` is a separate allocation of one page.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (self.addr + (page * PAGE_SIZE) as usize) as *const u8,
                    out.as_mut_ptr(),
                    out.len(),
                );
            }
            out
        }

        /// Gives page `page` back, as a guest's balloon does.
        #[allow(unsafe_code)]
        fn discard(&self, page: u64) {
            assert!((page + 1) * PAGE_SIZE <= self.len as u64);
            // SAFETY: the range is one page inside the live mapping; nothing holds a reference into
            // it, so dropping its contents is sound.
            unsafe {
                rustix::mm::madvise(
                    (self.addr + (page * PAGE_SIZE) as usize) as *mut std::ffi::c_void,
                    PAGE_SIZE as usize,
                    rustix::mm::Advice::LinuxDontNeed,
                )
            }
            .unwrap();
        }
    }

    impl Drop for Memory {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            // SAFETY: the mapping `new` made, unmapped once; no reference into it outlives it.
            let _ = unsafe { rustix::mm::munmap(self.addr as *mut std::ffi::c_void, self.len) };
        }
    }

    /// Runs `read` on a thread of its own and waits for it: a page that nobody installs must fail
    /// the test and not hang it.
    fn bounded<T: Send + 'static>(what: &str, read: impl FnOnce() -> T + Send + 'static) -> T {
        let (done, answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || done.send(read()));
        (answer.recv_timeout(BOUND)).unwrap_or_else(|_| panic!("{what} hangs"))
    }

    fn page(memory: &Arc<Memory>, page: u64) -> Vec<u8> {
        let memory = Arc::clone(memory);
        bounded(&format!("page {page}"), move || memory.read_page(page))
    }

    fn until(what: &str, mut holds: impl FnMut() -> bool) {
        let deadline = Instant::now() + BOUND;
        while !holds() {
            assert!(Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The bytes of data page `page`.
    fn data_of(page: u64) -> Vec<u8> {
        (0..PAGE_SIZE)
            .map(|i| (page as u8).wrapping_mul(31) ^ (i as u8) | 1)
            .collect()
    }

    fn is_zero(page: u64) -> bool {
        page % 4 == 1
    }

    fn expected(page: u64) -> Vec<u8> {
        match is_zero(page) {
            true => vec![0; PAGE_SIZE as usize],
            false => data_of(page),
        }
    }

    /// Writes the objects of a memory chain of one generation into `store`, and answers its text.
    fn chain(store: &Path) -> String {
        std::fs::create_dir_all(store).unwrap();
        let object = |bytes: &[u8]| {
            let name = ObjectName::Content(ObjectDigest::of_bytes(bytes));
            std::fs::write(store.join(name.to_string()), bytes).unwrap();
            ChainObject {
                media_type: "application/octet-stream".to_owned(),
                name,
                size: bytes.len() as u64,
            }
        };
        let (mut owned, mut zero) = (GenerationBitmap::new(PAGES), GenerationBitmap::new(PAGES));
        let mut data = Vec::new();
        for page in 0..PAGES {
            owned.set(page);
            match is_zero(page) {
                true => zero.set(page),
                false => data.extend(data_of(page)),
            };
        }
        let document = MemoryChainDocument {
            minimum_reader_major: 2,
            subject: ArtifactId::parse("art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap(),
            regions: vec![Region {
                guest_base: 0,
                len: PAGES * PAGE_SIZE,
            }],
            vmm: VmmIdentity {
                backend: "firecracker".into(),
                snapshot_format: "v1".into(),
                cpu_template: "none".into(),
            },
            generations: vec![Generation {
                owned: object(&owned.encode()),
                zero: object(&zero.encode()),
                data: GenerationData::Raw {
                    object: object(&data),
                },
                owned_pages: PAGES,
                zero_pages: (0..PAGES).filter(|page| is_zero(*page)).count() as u64,
            }],
            state: object(b"vmm state"),
            max_generation_depth: 8,
            producer: "test".into(),
            prefetch: Vec::new(),
        };
        String::from_utf8(document.freeze().unwrap().bytes().to_vec()).unwrap()
    }

    /// The backings of one remote process over the store and the records of `dir`.
    fn process(dir: &Path) -> Arc<Backings> {
        let sources = FillSources {
            indexes: Default::default(),
            engine: Engine::new(EngineSettings::default()),
            cache: None,
            sources: Vec::new(),
            peers: None,
            complete: Vec::new(),
        };
        let driver = Paging::new(
            PagerTerms { takes_over: true },
            sources,
            &[dir.join("store")],
            ReadTerms::default(),
            tokio::runtime::Handle::current(),
            None,
        );
        Backings::new(
            Arc::new(driver),
            BackingsSettings {
                system_dir: dir.to_path_buf(),
                pid: std::process::id() as i32,
                start_time: 1,
                read_admission: None,
                liveness_interval: LIVENESS_INTERVAL,
            },
        )
    }

    fn spec(dir: &Path, sandbox: SandboxId, manifest: &str) -> MemoryBackingSpec {
        let state_dir = (dir.join("memory-backings")).join(format!("{sandbox}-1"));
        MemoryBackingSpec {
            version: RecordVersion::CURRENT,
            read_admission: None,
            sandbox,
            execution: 1,
            incarnation: "one".into(),
            manifest: manifest.to_owned(),
            source: "origin".into(),
            tenant_id: sandbox.tenant(),
            artifact: None,
            grants: Vec::new(),
            listener_path: state_dir.join("pager.sock"),
            state_dir,
            prefetch_pages: 4,
            fault_deadline_ms: 10_000,
            take_over: None,
            device: None,
            playback: Playback::Off,
            playback_install: None,
            playback_budget_pages: 0,
            first_reads: Vec::new(),
        }
    }

    async fn open(backings: &Arc<Backings>, spec: &MemoryBackingSpec) -> Opened {
        let spec = serde_json::to_vec(spec).unwrap();
        backings.open_memory(&spec).await.unwrap()
    }

    /// This process, as the VMM that the control process names.
    fn me() -> ExpectedVmm {
        let pid = std::process::id() as i32;
        ExpectedVmm {
            pid,
            start_time: agentrun_pager::read_start_time(pid).unwrap(),
            uid: rustix::process::getuid().as_raw(),
        }
    }

    /// Hands `uffd` and the place of `memory` over, as a VMM does; the connection stays open.
    fn hand_over(listener: &Path, memory: &Memory, uffd: BorrowedFd<'_>) -> UnixStream {
        let stream = UnixStream::connect(listener).unwrap();
        let body = format!(
            r#"[{{"base_host_virt_addr":{},"size":{},"offset":0,"page_size_kib":4096}}]"#,
            memory.addr, memory.len
        );
        let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        let descriptors = [uffd];
        assert!(control.push(SendAncillaryMessage::ScmRights(&descriptors)));
        let body = [IoSlice::new(body.as_bytes())];
        rustix::net::sendmsg(&stream, &body, &mut control, SendFlags::empty()).unwrap();
        stream
    }

    /// How many `userfaultfd`s this process holds.
    fn descriptors() -> usize {
        (std::fs::read_dir("/proc/self/fd").unwrap())
            .filter_map(|entry| std::fs::read_link(entry.ok()?.path()).ok())
            .filter(|link| link.as_os_str() == agentrun_uffd_sys::USERFAULTFD_LINK)
            .count()
    }

    /// The one test that holds a `userfaultfd` in this process: a take-over refuses a VMM with two.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_guest_reads_its_chain_through_a_pager_and_goes_on_under_the_next_one() {
        let Ok(uffd) = Userfaultfd::open(UFFD_USER_MODE_ONLY) else {
            eprintln!("skipped: the kernel gives this process no userfaultfd");
            return;
        };
        if rustix::param::page_size() as u64 != PAGE_SIZE {
            eprintln!("skipped: the host's pages are not {PAGE_SIZE} bytes");
            return;
        }
        uffd.api(UFFD_FEATURE_EVENT_REMOVE).unwrap();
        let memory = Arc::new(Memory::new((PAGES * PAGE_SIZE) as usize));
        let (at, len) = (memory.addr as u64, memory.len as u64);
        uffd.register(at, len, UFFDIO_REGISTER_MODE_MISSING)
            .unwrap();

        // Longer than the address of a socket may be.
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("s".repeat(80));
        let manifest = chain(&dir.join("store"));
        let sandbox = SandboxId::parse(SANDBOX).unwrap();
        let spec = spec(&dir, sandbox, &manifest);
        let first = process(&dir);
        let opened = open(&first, &spec).await;
        // No socket is there before the VMM is known.
        assert!(!spec.listener_path.exists());
        first.expect_vmm(&opened.served, me()).unwrap();
        assert!(first.expect_vmm(&opened.served, me()).is_err());
        until("the socket is not bound", || spec.listener_path.exists());

        let short = root.path().join("v.sock");
        std::fs::hard_link(&spec.listener_path, &short).unwrap();
        let _vmm = hand_over(&short, &memory, uffd.as_fd());
        let armed = spec.state_dir.join(MEMORY_ARMED);
        until("the pager is not armed", || armed.exists());
        assert!(!spec.listener_path.exists());
        let receipt: ArmedPagerReceipt =
            serde_json::from_slice(&std::fs::read(&armed).unwrap()).unwrap();
        assert_eq!(receipt.vmm, std::process::id() as i32);
        assert_eq!((receipt.image_bytes, receipt.generations), (len, 1));

        for at in (0..PAGES / 2).rev() {
            assert!(page(&memory, at) == expected(at), "page {at}");
        }
        // A page that the guest gives back reads as zero from then on.
        for at in [8, 9, 10] {
            let giving = Arc::clone(&memory);
            bounded("a discard", move || giving.discard(at));
        }
        assert!(page(&memory, 10).iter().all(|byte| *byte == 0));
        let flushed = first.flush_reads(BackingKind::Memory, sandbox, 1).await;
        assert!(flushed.unwrap());
        let read = || {
            let record = std::fs::read(spec.state_dir.join(MEMORY_READS)).unwrap();
            let record: MemoryReadRecord = serde_json::from_slice(&record).unwrap();
            let pages = (record.runs.iter()).flat_map(|[first, pages]| *first..first + pages);
            pages.collect::<std::collections::BTreeSet<u64>>()
        };
        let data = |pages: std::ops::Range<u64>| pages.filter(|at| !is_zero(*at)).collect();
        // The fault on the last page of the half brought the page behind it along.
        assert_eq!(read(), data(0..PAGES / 2 + 1));

        // The process ends, and the next one goes on. What the guest does meanwhile waits for it.
        assert_eq!(descriptors(), 2);
        first.leave_all().await;
        until("the first pager holds its descriptor", || {
            descriptors() == 1
        });
        let waits = {
            let memory = Arc::clone(&memory);
            std::thread::spawn(move || {
                memory.discard(12);
                (memory.read_page(12), memory.read_page(PAGES - 1))
            })
        };
        std::thread::sleep(Duration::from_millis(50));
        assert!(!waits.is_finished());
        let second = process(&dir);
        let recovered = second.recover().await;
        assert_eq!(recovered.reopened.len(), 1, "{recovered:?}");
        until("the guest's reads hang", || waits.is_finished());
        let (given_back, last) = waits.join().unwrap();
        assert!(given_back.iter().all(|byte| *byte == 0));
        assert!(last == expected(PAGES - 1));
        for at in [8, 9, 10, 12] {
            assert!(page(&memory, at).iter().all(|byte| *byte == 0), "page {at}");
        }
        for at in (0..PAGES).filter(|at| ![8, 9, 10, 12].contains(at)) {
            assert!(page(&memory, at) == expected(at), "page {at}");
        }
        // Its record goes on behind what the first one left.
        let flushed = second.flush_reads(BackingKind::Memory, sandbox, 1).await;
        assert!(flushed.unwrap());
        assert_eq!(read(), data(0..PAGES));

        let key = recovered.reopened[0].clone();
        second.close(&key, None).await.unwrap();
        assert_eq!(descriptors(), 1);
        assert!(!spec.state_dir.exists());
    }

    /// The chain's objects are read by blocking: that needs a runtime with threads to spare.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn another_vmm_than_the_one_named_ends_the_backing() {
        let root = tempfile::tempdir().unwrap();
        let manifest = chain(&root.path().join("store"));
        let sandbox = SandboxId::parse(SANDBOX).unwrap();
        let spec = spec(root.path(), sandbox, &manifest);
        let backings = process(root.path());
        let mut opened = open(&backings, &spec).await;
        let stranger = ExpectedVmm {
            start_time: me().start_time + 1,
            ..me()
        };
        backings.expect_vmm(&opened.served, stranger).unwrap();
        until("the socket is not bound", || {
            let why = opened.ended.borrow().clone();
            assert!(why.is_none(), "the backing ended: {why:?}");
            spec.listener_path.exists()
        });
        let short = root.path().join("v.sock");
        std::fs::hard_link(&spec.listener_path, &short).unwrap();
        let _vmm = UnixStream::connect(&short).unwrap();
        tokio::time::timeout(BOUND, opened.ended.changed())
            .await
            .expect("the backing goes on")
            .unwrap();
        let why = opened.ended.borrow().clone().unwrap_or_default();
        assert!(why.contains("expected pid"), "{why}");
        assert!(!spec.state_dir.join(MEMORY_ARMED).exists());
    }
}
