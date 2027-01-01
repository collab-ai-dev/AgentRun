use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};

use agentrun_artifact_format::{GenerationBitmap, MemoryChainDocument, ObjectName};
use agentrun_remote_reads::ObjectRef;

use super::*;
use crate::chains::{OpenedMemory, open_memory_with};
use crate::testkit::{BuiltChain, memory_chain};

/// Where the chains' objects lie, and how many of them were read.
struct Store {
    objects: HashMap<ObjectName, Vec<u8>>,
    read: AtomicUsize,
}

impl Store {
    fn of(chain: &BuiltChain) -> Self {
        Store {
            objects: chain.objects.iter().cloned().collect(),
            read: AtomicUsize::new(0),
        }
    }

    fn answer(&self, objects: &[ObjectRef]) -> Result<Vec<Vec<u8>>> {
        self.read.fetch_add(objects.len(), Ordering::SeqCst);
        let bytes = objects
            .iter()
            .map(|object| self.objects.get(&object.name).cloned());
        bytes
            .collect::<Option<_>>()
            .ok_or_else(|| RemoteError::refused("no such object", true))
    }

    fn open(&self, text: &str, shared: &Generations) -> Result<OpenedMemory<Vec<u8>>> {
        open_memory_with(
            text,
            Some(shared),
            |objects| self.answer(objects),
            |object| object,
            |object| self.objects.get(&object.name).cloned().unwrap_or_default(),
        )
    }
}

#[test]
fn opens_of_one_chain_decode_it_once_and_hold_one_copy() {
    const OPENS: usize = 12;
    let chain = memory_chain(32);
    let store = Store::of(&chain);
    let shared = Generations::default();
    let together = Barrier::new(OPENS);
    let opened: Vec<_> = std::thread::scope(|scope| {
        let opens: Vec<_> = (0..OPENS)
            .map(|_| {
                scope.spawn(|| {
                    together.wait();
                    store.open(&chain.text, &shared).unwrap()
                })
            })
            .collect();
        opens.into_iter().map(|open| open.join().unwrap()).collect()
    });
    assert_eq!(
        store.read.load(Ordering::SeqCst),
        4,
        "two bitmaps of each generation, once"
    );
    let first = &opened[0];
    for other in &opened {
        for generation in 0..2 {
            let of =
                |opened: &OpenedMemory<_>| Arc::clone(opened.chain.generation(generation).unwrap());
            assert!(Arc::ptr_eq(&of(first), &of(other)));
        }
    }
    assert_eq!(shared.len(), 2);
    drop(opened);
    shared.sweep();
    assert!(shared.is_empty());
}

#[test]
fn chains_share_the_generations_they_have_in_common() {
    let chain = memory_chain(32);
    let mut store = Store::of(&chain);
    let shared = Generations::default();
    // A checkpoint above the first: one generation more, which owns page 9 as zero.
    let frozen = MemoryChainDocument::decode(chain.text.as_bytes()).unwrap();
    let mut document = frozen.document().clone();
    let mut page = GenerationBitmap::new(32);
    page.set(9);
    let bitmap = page.encode();
    let object = crate::testkit::chain_object(&bitmap);
    store.objects.insert(object.name, bitmap);
    document.generations.push(Generation {
        owned: object.clone(),
        zero: object,
        data: agentrun_artifact_format::GenerationData::Empty,
        owned_pages: 1,
        zero_pages: 1,
    });
    let above = document.freeze().unwrap();
    let above = String::from_utf8(above.bytes().to_vec()).unwrap();

    let below = store.open(&chain.text, &shared).unwrap();
    assert_eq!(store.read.load(Ordering::SeqCst), 4);
    let opened = store.open(&above, &shared).unwrap();
    assert_eq!(
        store.read.load(Ordering::SeqCst),
        6,
        "its own generation alone"
    );
    assert!(Arc::ptr_eq(
        below.chain.generation(0).unwrap(),
        opened.chain.generation(0).unwrap()
    ));
    // The table keeps none of them: what the older chain has goes with it, unless another has it.
    drop(below);
    shared.sweep();
    assert_eq!(shared.len(), 3);
    drop(opened);
    let part = store
        .open(&above, &shared)
        .unwrap()
        .chain
        .window(2, 2)
        .unwrap();
    shared.sweep();
    assert_eq!(shared.len(), 1, "a part has its own generations alone");
    drop(part);
    shared.sweep();
    assert!(shared.is_empty());
}

#[test]
fn an_open_that_fails_leaves_its_generations_to_those_that_wait() {
    let chain = memory_chain(32);
    let store = Store::of(&chain);
    let shared = Generations::default();
    let frozen = MemoryChainDocument::decode(chain.text.as_bytes()).unwrap();
    let document = frozen.document();
    let asks = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let (asked, is_asked) = std::sync::mpsc::channel::<()>();
        let (fail, fails) = std::sync::mpsc::channel::<()>();
        let shared = &shared;
        let first = scope.spawn(move || {
            shared.of(document, |_| {
                asked.send(()).unwrap();
                fails.recv().unwrap();
                Err(RemoteError::refused("its origin is gone", true))
            })
        });
        is_asked.recv().unwrap();
        let waits = scope.spawn(|| {
            open_memory_with(
                &chain.text,
                Some(shared),
                |objects| {
                    asks.fetch_add(1, Ordering::SeqCst);
                    store.answer(objects)
                },
                |object| object,
                |_| Vec::<u8>::new(),
            )
        });
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(asks.load(Ordering::SeqCst), 0, "it waits for the first");
        fail.send(()).unwrap();
        assert!(first.join().unwrap().is_err());
        let opened = waits.join().unwrap().unwrap();
        assert_eq!(opened.readers.len(), 2);
        assert_eq!(asks.load(Ordering::SeqCst), 1);
        // What it made is there for the next.
        store.open(&chain.text, shared).unwrap();
        assert_eq!(store.read.load(Ordering::SeqCst), 4);
    });
}

/// A decode that panics ends its turns: nobody waits for it for ever.
#[test]
fn a_decode_that_panics_is_waited_for_by_nobody() {
    let chain = memory_chain(32);
    let store = Store::of(&chain);
    let shared = Generations::default();
    let frozen = MemoryChainDocument::decode(chain.text.as_bytes()).unwrap();
    let panics = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        shared.of(frozen.document(), |_| panic!("a decoder's defect"))
    }));
    assert!(panics.is_err());
    assert!(shared.is_empty());
    store.open(&chain.text, &shared).unwrap();
}
