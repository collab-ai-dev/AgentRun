#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_artifact_format::ObjectName;
use agentrun_identity::ObjectDigest;

use super::*;
use crate::chain::{ChainReader, OpenLayer};
use crate::lsmt::LayerEncoder;
use crate::zfile::{ReadScratch, ZFileEncoder};

/// Counts the blocks decoded: each is inserted once.
struct Counted {
    blocks: Arc<dyn DecodedBlocks>,
    decoded: AtomicU64,
}

impl DecodedBlocks for Counted {
    fn get(&self, key: &BlockKey) -> Option<Arc<Decoded>> {
        self.blocks.get(key)
    }

    fn insert(&self, key: &BlockKey, block: &Arc<Decoded>) {
        self.decoded.fetch_add(1, Ordering::Relaxed);
        self.blocks.insert(key, block);
    }
}

#[test]
fn a_pass_over_a_chain_decodes_each_block_once_however_many_runs_lie_in_it() {
    const RUNS: u64 = 1024;
    const PAGE: u64 = 4096;
    // Runs of a page, each with a page between them that no layer holds.
    let disk = RUNS * 2 * PAGE;
    let mut encoder = LayerEncoder::new(Vec::new(), disk).unwrap();
    for run in 0..RUNS {
        let fill = (run % 251) as u8 + 1;
        encoder
            .data(run * 2 * PAGE, &[fill; PAGE as usize])
            .unwrap();
    }
    let raw = encoder.finish().unwrap().0;
    let block = 16 << 10;
    let mut encoder = ZFileEncoder::new(Vec::new(), block).unwrap();
    encoder.push(&raw).unwrap();
    let file = encoder.finish().unwrap().0;
    let name = ObjectName::Content(ObjectDigest::of_bytes(&file));
    let counted = Arc::new(Counted {
        blocks: PassBlocks::for_a_pass(),
        decoded: AtomicU64::new(0),
    });
    let kept = Arc::clone(&counted) as Arc<dyn DecodedBlocks>;
    let layer = OpenLayer::open(file).unwrap().with_blocks(kept, name);
    let reader = ChainReader::from_layers(disk, vec![layer]).unwrap();
    let mut scratch = ReadScratch::new();
    let mut page = [0u8; PAGE as usize];
    for mapping in reader.view() {
        let at = mapping.offset() * 512;
        reader.read(at, &mut page, &mut scratch).unwrap();
        let fill = (at / (2 * PAGE) % 251) as u8 + 1;
        assert!(page.iter().all(|byte| *byte == fill));
    }
    // The pages lie packed after the layer's header, so the last of them is in a block of its own.
    let decoded = counted.decoded.load(Ordering::Relaxed);
    let least = RUNS * PAGE / u64::from(block);
    assert!((least..=least + 1).contains(&decoded), "{decoded} decodes");
}
