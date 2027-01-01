//! A memory chain read through the pager: threads touch pages that are not there, as a restored
//! guest's CPUs do, and the pager fetches and installs them.
//!
//! - `fault`: the first touch of a span, whose pages come with it.
//! - `present`: a page that is there.
//!
//! Every page is compared with the chain's bytes at the end.

#[derive(Clone, Debug, clap::Args)]
pub struct Args {
    /// The memory, in MiB.
    #[arg(long, default_value_t = 256)]
    pub memory_mib: u64,
    /// The generations of the chain: the first has every page, each other one in eight.
    #[arg(long, default_value_t = 4)]
    pub generations: u8,
    /// The pages that one fault brings.
    #[arg(long, default_value_t = agentrun_pager::DEFAULT_SPAN_PAGES)]
    pub span_pages: u64,
    /// How long a fetch of pages takes until its first byte, in microseconds.
    #[arg(long, default_value_t = 0)]
    pub delay_us: u64,
    /// The threads that touch pages at once.
    #[arg(long, value_delimiter = ',', default_values_t = [1usize, 8])]
    pub threads: Vec<usize>,
}

#[cfg(not(target_os = "linux"))]
pub fn run(_args: &Args) -> agentrun_bench::levels::error::Result<Vec<crate::cell::Cell>> {
    crate::cell::fail("the pager", "this system has no userfaultfd")
}

#[cfg(target_os = "linux")]
pub use linux::run;

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::future::pending;
    use std::sync::Arc;
    use std::time::Duration;

    use agentrun_artifact_format::{GenerationBitmap, ObjectName, PAGE_SIZE};
    use agentrun_bench::levels::error::{Result, UsageSnafu};
    use agentrun_error::BoxError;
    use agentrun_identity::ObjectDigest;
    use agentrun_pager::{
        DataReader, GenerationChain, GenerationPages, METRICS, PageFetch, PageSource, Pager,
        PagerParts, PagerSettings, PlaybackInstall, Regions,
    };
    use agentrun_remote_reads::{BoxFuture, ObjectRef, ReadKind, SplitMix64};
    use agentrun_uffd_sys::Userfaultfd;
    use agentrun_uffd_sys::abi::{
        UFFD_FEATURE_EVENT_REMOVE, UFFD_USER_MODE_ONLY, UFFDIO_REGISTER_MODE_MISSING,
    };
    use snafu::ensure;

    use super::Args;
    use crate::cell::{Cell, Named, fail, together};

    /// An anonymous mapping, kept as a number: every access goes through the methods below.
    struct Mapping {
        addr: usize,
        len: usize,
    }

    impl Mapping {
        #[allow(unsafe_code)]
        fn new(len: usize) -> Result<Self> {
            // SAFETY: a new anonymous private mapping at an address the kernel picks; nothing
            // else refers to it, and only `drop` unmaps it.
            let addr = unsafe {
                rustix::mm::mmap_anonymous(
                    std::ptr::null_mut(),
                    len,
                    rustix::mm::ProtFlags::READ | rustix::mm::ProtFlags::WRITE,
                    rustix::mm::MapFlags::PRIVATE,
                )
            }
            .named("the memory")?;
            Ok(Mapping {
                addr: addr as usize,
                len,
            })
        }

        /// Copies page `page` into `out`. A missing page holds the thread in the kernel until the
        /// pager installs it.
        #[allow(unsafe_code)]
        fn read_page(&self, page: u64, out: &mut [u8; PAGE_SIZE as usize]) -> Result<()> {
            let at = (page * PAGE_SIZE) as usize;
            if at + out.len() > self.len {
                return fail("a page", format!("{page} is past the memory"));
            }
            // SAFETY: the page lies inside the live mapping (checked above), which is readable,
            // and `out` is another allocation of one page.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (self.addr + at) as *const u8,
                    out.as_mut_ptr(),
                    out.len(),
                );
            }
            Ok(())
        }
    }

    impl Drop for Mapping {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            // SAFETY: the mapping that `new` made, unmapped once; nothing holds a reference into
            // it.
            let _ = unsafe { rustix::mm::munmap(self.addr as *mut std::ffi::c_void, self.len) };
        }
    }

    /// The data of each generation, in memory, each fetch of which takes its time.
    struct Objects {
        by_name: HashMap<ObjectName, Arc<Vec<u8>>>,
        delay: Duration,
    }

    impl DataReader for Objects {
        fn read<'a>(
            &'a self,
            object: &'a ObjectRef,
            offset: u64,
            buf: &'a mut [u8],
            _kind: ReadKind,
        ) -> BoxFuture<'a, std::result::Result<(), BoxError>> {
            Box::pin(async move {
                if !self.delay.is_zero() {
                    tokio::time::sleep(self.delay).await;
                }
                if let Some(data) = self.by_name.get(&object.name) {
                    let at = offset as usize;
                    buf.copy_from_slice(&data[at..at + buf.len()]);
                }
                Ok(())
            })
        }
    }

    /// A chain with the bytes of each generation's data pages.
    struct Memory {
        chain: GenerationChain,
        data: Vec<Arc<Vec<u8>>>,
    }

    impl Memory {
        fn of(pages: u64, generations: u8) -> Result<Memory> {
            let mut rng = SplitMix64::new(3);
            let (mut maps, mut data) = (Vec::new(), Vec::new());
            for generation in 0..generations {
                let mut owned = GenerationBitmap::new(pages);
                let mut zero = GenerationBitmap::new(pages);
                let mut bytes = Vec::new();
                for page in 0..pages {
                    if generation > 0 && rng.below(8) != 0 {
                        continue;
                    }
                    owned.set(page);
                    if page % 5 == 1 {
                        zero.set(page);
                        continue;
                    }
                    let seed = rng.next_u64();
                    for word in 0..PAGE_SIZE / 8 {
                        bytes.extend_from_slice(&seed.wrapping_add(word).to_le_bytes());
                    }
                }
                maps.push(GenerationPages { owned, zero });
                data.push(Arc::new(bytes));
            }
            let chain = GenerationChain::from_bitmaps(pages, maps).named("the chain")?;
            Ok(Memory { chain, data })
        }

        /// Whether `read` is what `page` holds.
        fn is(&self, page: u64, read: &[u8]) -> bool {
            match self.chain.resolve(page) {
                PageSource::Data {
                    generation,
                    data_page,
                } => {
                    let at = (data_page * PAGE_SIZE) as usize;
                    self.data[generation][at..at + PAGE_SIZE as usize] == *read
                }
                PageSource::Zero { .. } | PageSource::Unowned => read.iter().all(|b| *b == 0),
            }
        }

        fn check(&self, mapping: &Mapping, page: u64) -> Result<()> {
            let mut read = [0u8; PAGE_SIZE as usize];
            mapping.read_page(page, &mut read)?;
            if self.is(page, &read) {
                return Ok(());
            }
            fail("a page", format!("{page} reads other bytes than the chain"))
        }
    }

    pub fn run(args: &Args) -> Result<Vec<Cell>> {
        ensure!(
            args.memory_mib > 0 && args.generations > 0 && args.span_pages > 0,
            UsageSnafu {
                message: "the memory, its generations and a span are at least 1"
            }
        );
        if rustix::param::page_size() as u64 != PAGE_SIZE {
            return fail("the pager", "the host's pages are not of 4096 bytes");
        }
        let pages = (args.memory_mib << 20) / PAGE_SIZE;
        let memory = Memory::of(pages, args.generations)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .named("the runtime")?;
        let mut cells = Vec::new();
        for &threads in &args.threads {
            let mapping = Mapping::new((pages * PAGE_SIZE) as usize)?;
            let pager = serve(args, &memory, &mapping, pages)?;
            let serving = runtime.spawn(async move { pager.serve(None, false, pending()).await });
            let spans = pages.div_ceil(args.span_pages) as usize;
            let touched = together(threads, spans, |span| {
                memory.check(&mapping, span as u64 * args.span_pages)
            });
            let present = together(threads, pages as usize, |page| {
                memory.check(&mapping, page as u64)
            });
            let failed = serving.is_finished();
            serving.abort();
            if failed {
                return fail("the pager", "it ended before its readers");
            }
            let (each, all) = touched?;
            cells.push(Cell::of("fault", threads, &each, all).moving(args.span_pages * PAGE_SIZE));
            let (each, all) = present?;
            cells.push(Cell::of("present", threads, &each, all).moving(PAGE_SIZE));
        }
        Ok(cells)
    }

    /// The pager of a mapping that holds no page yet.
    fn serve(
        args: &Args,
        memory: &Memory,
        mapping: &Mapping,
        pages: u64,
    ) -> Result<Arc<Pager<Userfaultfd>>> {
        let uffd = Userfaultfd::open(UFFD_USER_MODE_ONLY).named("userfaultfd")?;
        uffd.api(UFFD_FEATURE_EVENT_REMOVE).named("userfaultfd")?;
        uffd.register(
            mapping.addr as u64,
            mapping.len as u64,
            UFFDIO_REGISTER_MODE_MISSING,
        )
        .named("the memory's registration")?;
        uffd.set_nonblocking().named("userfaultfd")?;
        let mut by_name = HashMap::new();
        let mut fetches = Vec::new();
        for (generation, data) in memory.data.iter().enumerate() {
            let name = ObjectName::Content(ObjectDigest::of_bytes(&generation.to_le_bytes()));
            by_name.insert(name, Arc::clone(data));
            fetches.push(PageFetch::Raw {
                object: ObjectRef::new(name, data.len() as u64),
            });
        }
        let region = serde_json::json!([{
            "base_host_virt_addr": mapping.addr,
            "size": mapping.len,
            "offset": 0,
            "page_size_kib": 4096,
        }]);
        Pager::new(PagerParts {
            chain: memory.chain.clone(),
            fetches,
            data: Arc::new(Objects {
                by_name,
                delay: Duration::from_micros(args.delay_us),
            }),
            regions: Regions::parse(region.to_string().as_bytes(), pages * PAGE_SIZE)
                .named("the region")?,
            uffd,
            journal: None,
            mark: None,
            playback: PlaybackInstall::default(),
            settings: PagerSettings {
                span_pages: args.span_pages,
                ..PagerSettings::default()
            },
            metrics: &METRICS,
        })
        .named("the pager")
    }
}
