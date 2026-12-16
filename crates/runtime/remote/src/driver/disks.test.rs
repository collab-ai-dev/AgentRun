use agentrun_ublk::DeviceShape;
use serde_json::json;

use super::disk_key;

#[test]
fn one_chain_read_under_one_admission_in_one_shape_is_one_key() {
    let shape = DeviceShape::DEFAULT;
    let key = disk_key("{\"chain\":1}", None, shape);
    assert_eq!(key.len(), 32);
    assert!(
        key.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    assert_eq!(key, disk_key("{\"chain\":1}", None, shape));
}

#[test]
fn another_chain_admission_or_shape_is_another_key() {
    let shape = DeviceShape::DEFAULT;
    let key = disk_key("{\"chain\":1}", None, shape);
    assert_ne!(key, disk_key("{\"chain\":2}", None, shape));
    let admission = json!({"tenant_reads": 4});
    assert_ne!(key, disk_key("{\"chain\":1}", Some(&admission), shape));
    let deeper = DeviceShape {
        queue_depth: shape.queue_depth * 2,
        ..shape
    };
    assert_ne!(key, disk_key("{\"chain\":1}", None, deeper));
}

#[test]
fn a_disk_base_and_an_image_of_one_chain_are_two_keys() {
    let manifest = "{\"chain\":1}";
    assert_ne!(
        disk_key(manifest, None, DeviceShape::DEFAULT),
        super::super::images::image_key(manifest, None)
    );
}
