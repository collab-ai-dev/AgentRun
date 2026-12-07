use agentrun_artifact_format::MemoryChainDocument;
use agentrun_ublk::DeviceShape;

use super::device_key;
use crate::records::backing::DevicePart;
use crate::testkit::memory_chain;

fn shape() -> DeviceShape {
    DeviceShape {
        queues: 4,
        queue_depth: 64,
        max_io_bytes: 256 << 10,
    }
}

#[test]
fn a_device_key_covers_the_generations_it_presents_and_the_shape() {
    let chain = memory_chain(32);
    let document = MemoryChainDocument::decode(chain.text.as_bytes()).unwrap();
    let whole = device_key(&document, None, shape());
    assert_eq!(whole.len(), 32);
    assert!(
        whole
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    assert_eq!(
        whole,
        device_key(&document, None, shape()),
        "the key is a function"
    );
    let part = DevicePart {
        chain: "c".into(),
        first: 1,
        last: 1,
    };
    let top = device_key(&document, Some(&part), shape());
    assert_ne!(whole, top);
    let base = DevicePart {
        chain: "another chain names the same generation".into(),
        first: 0,
        last: 0,
    };
    // A part names its generations, not the chain that holds them.
    let mut renamed = base.clone();
    renamed.chain = "c".into();
    assert_eq!(
        device_key(&document, Some(&base), shape()),
        device_key(&document, Some(&renamed), shape())
    );
    let mut deeper = shape();
    deeper.queue_depth = 128;
    assert_ne!(whole, device_key(&document, None, deeper));
}

#[test]
fn the_device_below_a_part_is_the_whole_device_of_those_generations() {
    let chain = memory_chain(32);
    let document = MemoryChainDocument::decode(chain.text.as_bytes()).unwrap();
    let mut template = document.document().clone();
    template.generations.truncate(1);
    assert_eq!(
        super::below_key(&document, 1, shape()),
        device_key(&template, None, shape()),
        "a template's own device is the base of every part above it"
    );
    assert_ne!(
        super::below_key(&document, 1, shape()),
        device_key(&document, None, shape())
    );
}
