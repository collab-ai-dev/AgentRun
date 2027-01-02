#![allow(clippy::unwrap_used, clippy::expect_used)]
#![deny(unsafe_code)]

//! The pager against the kernel's `userfaultfd`: a memory chain of two generations served into a
//! mapping of this process while several threads fault on it, then a discard and a read of the
//! discarded page.
//!
//! Needs Linux (`userfaultfd`); it runs unprivileged, with a descriptor that handles user-mode
//! faults only, and is skipped, saying why, where the kernel refuses one.

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::future::pending;
    use std::sync::Arc;

    use agentrun_artifact_format::{GenerationBitmap, ObjectName, PAGE_SIZE};
    use agentrun_error::BoxError;
    use agentrun_pager::{
        DataReader, GenerationChain, GenerationPages, METRICS, PageFetch, PageSource, Pager,
        PagerParts, PagerSettings, PlaybackInstall, Regions,
    };
    use agentrun_remote_reads::{BoxFuture, ObjectRef, ReadKind};
    use agentrun_uffd_sys::Userfaultfd;
    use agentrun_uffd_sys::abi::{
        UFFD_FEATURE_EVENT_REMOVE, UFFD_USER_MODE_ONLY, UFFDIO_REGISTER_MODE_MISSING,
    };

    const PAGES: u64 = 256;
    const READERS: u64 = 4;

    /// An anonymous private mapping of this process, unmapped when dropped. Its address is
    /// kept as a number: every access goes through the methods below.
    struct Mapping {
        addr: usize,
        len: usize,
    }

    impl Mapping {
        #[allow(unsafe_code)]
        fn new(len: usize) -> Self {
            // SAFETY: a new anonymous private mapping at an address the kernel picks; nothing
            // else refers to it, and it is unmapped only by `drop`.
            let addr = unsafe {
                rustix::mm::mmap_anonymous(
                    std::ptr::null_mut(),
                    len,
                    rustix::mm::ProtFlags::READ | rustix::mm::ProtFlags::WRITE,
                    rustix::mm::MapFlags::PRIVATE,
                )
            }
            .unwrap();
            Mapping {
                addr: addr as usize,
                len,
            }
        }

        /// Copies page `page` out. A missing page blocks the calling thread in the kernel
        /// until the pager installs it.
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

        /// Discards page `page`, as a guest's balloon or free page reporting does.
        #[allow(unsafe_code)]
        fn discard(&self, page: u64) {
            // SAFETY: the range is one page inside the live mapping; nothing holds a reference
            // into it, so dropping its contents is sound.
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

    impl Drop for Mapping {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            // SAFETY: the mapping `new` made, unmapped once; no reference into it outlives it.
            let _ = unsafe { rustix::mm::munmap(self.addr as *mut std::ffi::c_void, self.len) };
        }
    }

    /// Objects in memory, read as the range broker would.
    struct Objects(HashMap<ObjectName, Vec<u8>>);

    impl DataReader for Objects {
        fn read<'a>(
            &'a self,
            object: &'a ObjectRef,
            offset: u64,
            buf: &'a mut [u8],
            _kind: ReadKind,
        ) -> BoxFuture<'a, Result<(), BoxError>> {
            Box::pin(async move {
                let data = &self.0[&object.name];
                let at = offset as usize;
                buf.copy_from_slice(&data[at..at + buf.len()]);
                Ok(())
            })
        }
    }

    fn name(seed: u8) -> ObjectName {
        ObjectName::parse(&format!("sha256:{}", format!("{seed:02x}").repeat(32))).unwrap()
    }

    /// A generation owning `owned` pages, `zero` of them as zero, and its packed data: each data
    /// page's bytes name the generation and the page.
    fn generation(
        seed: u8,
        owned: impl Fn(u64) -> bool,
        zero: impl Fn(u64) -> bool,
    ) -> (GenerationPages, Vec<u8>) {
        let mut owned_map = GenerationBitmap::new(PAGES);
        let mut zero_map = GenerationBitmap::new(PAGES);
        let mut data = Vec::new();
        for page in 0..PAGES {
            if !owned(page) {
                continue;
            }
            owned_map.set(page);
            if zero(page) {
                zero_map.set(page);
            } else {
                data.extend(
                    (0..PAGE_SIZE).map(|i| seed ^ (page as u8).wrapping_mul(31) ^ (i as u8)),
                );
            }
        }
        (
            GenerationPages {
                owned: owned_map,
                zero: zero_map,
            },
            data,
        )
    }

    /// What `page` must read.
    fn expected(chain: &GenerationChain, data: &[Vec<u8>], page: u64) -> Vec<u8> {
        match chain.resolve(page) {
            PageSource::Data {
                generation,
                data_page,
            } => {
                let at = (data_page * PAGE_SIZE) as usize;
                data[generation][at..at + PAGE_SIZE as usize].to_vec()
            }
            PageSource::Zero { .. } | PageSource::Unowned => vec![0; PAGE_SIZE as usize],
        }
    }

    #[test]
    fn faults_from_several_threads_read_the_chain_and_a_discarded_page_reads_zero() {
        let Ok(uffd) = Userfaultfd::open(UFFD_USER_MODE_ONLY) else {
            eprintln!("skipped: the kernel gives this process no userfaultfd");
            return;
        };
        let page_size = rustix::param::page_size() as u64;
        if page_size != PAGE_SIZE {
            eprintln!("skipped: the host's pages are {page_size} bytes, not {PAGE_SIZE}");
            return;
        }
        let api = uffd.api(UFFD_FEATURE_EVENT_REMOVE).unwrap();
        assert_ne!(api.features & UFFD_FEATURE_EVENT_REMOVE, 0);

        // The base owns every page, one in three as zero; a newer generation owns pages 40 to
        // 120, one in five of them as zero.
        let (base, base_data) = generation(0x11, |_| true, |p| p % 3 == 1);
        let (top, top_data) = generation(0x77, |p| (40..120).contains(&p), |p| p % 5 == 0);
        let data = vec![base_data, top_data];
        let chain = GenerationChain::from_bitmaps(PAGES, vec![base, top]).unwrap();
        let objects = Objects(HashMap::from([
            (name(1), data[0].clone()),
            (name(2), data[1].clone()),
        ]));
        let fetches = vec![
            PageFetch::Raw {
                object: ObjectRef::new(name(1), data[0].len() as u64),
            },
            PageFetch::Raw {
                object: ObjectRef::new(name(2), data[1].len() as u64),
            },
        ];

        let mapping = Arc::new(Mapping::new((PAGES * PAGE_SIZE) as usize));
        uffd.register(
            mapping.addr as u64,
            mapping.len as u64,
            UFFDIO_REGISTER_MODE_MISSING,
        )
        .unwrap();
        uffd.set_nonblocking().unwrap();
        let body = format!(
            r#"[{{"base_host_virt_addr":{},"size":{},"offset":0,"page_size_kib":4096}}]"#,
            mapping.addr, mapping.len
        );
        let regions = Regions::parse(body.as_bytes(), PAGES * PAGE_SIZE).unwrap();
        let pager = Pager::new(PagerParts {
            chain: chain.clone(),
            fetches,
            data: Arc::new(objects),
            regions,
            uffd,
            journal: None,
            mark: None,
            playback: PlaybackInstall::default(),
            settings: PagerSettings {
                span_pages: 8,
                ..PagerSettings::default()
            },
            metrics: &METRICS,
        })
        .unwrap();

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let serving = {
            let pager = Arc::clone(&pager);
            runtime.spawn(async move { pager.serve(None, false, pending()).await })
        };

        // Several threads fault on interleaved pages, each page more than once.
        let readers: Vec<_> = (0..READERS)
            .map(|reader| {
                let mapping = Arc::clone(&mapping);
                let chain = chain.clone();
                let data = data.clone();
                std::thread::spawn(move || {
                    for round in 0..2 {
                        for page in (0..PAGES).filter(|p| (p + round) % READERS == reader) {
                            assert!(
                                mapping.read_page(page) == expected(&chain, &data, page),
                                "page {page} read by thread {reader}"
                            );
                        }
                    }
                })
            })
            .collect();
        for reader in readers {
            reader.join().unwrap();
        }
        assert_eq!(pager.served().count(), PAGES);
        let read: Vec<_> = (pager.read_record().runs().iter())
            .map(|run| run.first_page..run.first_page + run.pages)
            .collect();
        for page in 0..PAGES {
            let data_page = matches!(chain.resolve(page), PageSource::Data { .. });
            let read = read.iter().any(|run| run.contains(&page));
            assert_eq!(read, data_page, "page {page}");
        }

        // A discarded data page: the removal event reaches the pager before the discard
        // returns, and the next read faults it in as zero, never as its old data.
        let discarded = 41;
        assert!(matches!(chain.resolve(discarded), PageSource::Data { .. }));
        mapping.discard(discarded);
        assert!(mapping.read_page(discarded).iter().all(|b| *b == 0));
        assert!(pager.removed().contains(discarded));
        assert!(mapping.read_page(discarded + 1) == expected(&chain, &data, discarded + 1));

        assert!(!serving.is_finished(), "{:?}", runtime.block_on(serving));
        serving.abort();
        runtime.shutdown_background();
    }
}
