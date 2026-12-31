#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;

use super::*;
use crate::flat::fixture::{chain, image_id, write_image};

/// A meter that reads what a test set.
#[derive(Default)]
struct Scripted(Mutex<Option<DiskReading>>);

impl DiskMeter for Scripted {
    fn measure(&self, _dir: &Path) -> Option<DiskReading> {
        *self.0.lock()
    }
}

fn bed() -> (tempfile::TempDir, PathBuf, Arc<FlatCatalog>, Arc<PartStore>) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let root = data.join("flat-memory");
    fs::create_dir_all(&root).unwrap();
    write_image(&root, image_id(1), chain("x", 1), 4);
    write_image(&root, image_id(2), chain("y", 1), 4);
    let catalog = FlatCatalog::open(std::slice::from_ref(&data)).unwrap();
    catalog.reconcile();
    let parts = PartStore::open(std::slice::from_ref(&data)).unwrap();
    (dir, root, catalog, parts)
}

#[test]
fn a_reading_s_share_in_use_is_counted_in_millionths() {
    let reading = DiskReading {
        size: 1_000,
        available: 150,
    };
    assert_eq!(reading.used(), 850);
    assert_eq!(reading.used_ppm(), 850_000);
    assert_eq!(
        DiskReading {
            size: 0,
            available: 0
        }
        .used_ppm(),
        0
    );
}

#[test]
fn the_guard_evicts_idle_images_only_above_evict_above() {
    let (_dir, root, catalog, parts) = bed();
    let meter = Scripted::default();
    // Not measured: nothing happens.
    assert_eq!(
        guard(&catalog, &parts, &meter, DiskWatermarks::default()),
        DiskGuardReport::default()
    );
    // At the watermark: judged, kept.
    *meter.0.lock() = Some(DiskReading {
        size: 1_000_000,
        available: 150_000,
    });
    let report = guard(&catalog, &parts, &meter, DiskWatermarks::default());
    assert_eq!((report.measured, report.over, report.evicted), (1, 0, 0));
    // Above it: the idle images go, a leased one stays.
    let lease = catalog.lease(image_id(1)).unwrap();
    *meter.0.lock() = Some(DiskReading {
        size: 1_000_000,
        available: 100_000,
    });
    let report = guard(&catalog, &parts, &meter, DiskWatermarks::default());
    assert_eq!((report.over, report.evicted), (1, 1));
    assert!(report.evicted_bytes >= 4 * 4096);
    assert!(root.join(image_id(1).to_string()).exists());
    assert!(!root.join(image_id(2).to_string()).exists());
    drop(lease);
    assert_eq!(
        guard(&catalog, &parts, &meter, DiskWatermarks::default()).evicted,
        1
    );
    assert!(!catalog.offers_any());
}

#[test]
fn a_node_whose_disks_are_not_measured_evicts_nothing() {
    let (_dir, _root, catalog, parts) = bed();
    let report = guard(&catalog, &parts, &Unmeasured, DiskWatermarks::default());
    assert_eq!(report, DiskGuardReport::default());
    assert!(catalog.offers_any());
}

#[test]
fn idle_filled_parts_go_once_the_idle_images_were_not_enough() {
    let (_dir, _root, catalog, parts) = bed();
    let staged = PartStore::stage_in(&parts.roots()[0]);
    fs::write(&staged, vec![1u8; 64 << 10]).unwrap();
    let part = parts
        .install(&staged, crate::flat::fixture::chain_id("p"), 1, 1)
        .unwrap();
    let meter = Scripted::default();
    // Far above `evict_to`: both images and then the part go.
    *meter.0.lock() = Some(DiskReading {
        size: 1_000_000,
        available: 10_000,
    });
    let report = guard(&catalog, &parts, &meter, DiskWatermarks::default());
    assert_eq!((report.evicted, report.parts_evicted), (2, 1));
    assert!(!part.path.exists());
}

#[test]
fn a_filesystem_has_room_up_to_the_mark_and_none_where_it_cannot_be_measured() {
    let meter = Arc::new(Scripted(Mutex::new(None)));
    let room = DiskRoom::new(Arc::clone(&meter) as Arc<dyn DiskMeter>, 950_000);
    let dir = std::path::Path::new("/d0");
    for (used, has_room, refused) in [
        (Some(94), true, false),
        (Some(95), true, false),
        (Some(96), false, true),
        // What is tied to it may still go there, and fails there with the disk's own error.
        (None, false, false),
    ] {
        *meter.0.lock() = used.map(|used| DiskReading {
            size: 100,
            available: 100 - used,
        });
        assert_eq!(room.has_room(dir), has_room, "{used:?}");
        assert_eq!(room.refusal("a start", dir).is_some(), refused, "{used:?}");
    }
}

/// What is placed asks the last reading: a filesystem that does not answer holds up only the
/// thread that measures.
#[test]
fn a_directory_is_judged_by_its_last_reading() {
    let meter = Arc::new(Scripted(Mutex::new(None)));
    let set = |used: u64| {
        *meter.0.lock() = Some(DiskReading {
            size: 100,
            available: 100 - used,
        });
    };
    set(50);
    let dirs = [std::path::PathBuf::from("/d0"), "/d1".into()];
    let readings = Arc::new(DiskReadings::new(
        Arc::clone(&meter) as Arc<dyn DiskMeter>,
        &dirs,
    ));
    let room = DiskRoom::new(Arc::clone(&readings) as Arc<dyn DiskMeter>, 950_000);
    set(99);
    // The filesystem is held as it would be by a call that waits: no question reaches it.
    let waits = meter.0.lock();
    assert!(dirs.iter().all(|dir| room.has_room(dir)));
    drop(waits);
    // No directory of the node is measured as it is asked for.
    assert!(!room.has_room(std::path::Path::new("/elsewhere")));
    readings.refresh();
    assert!(dirs.iter().all(|dir| !room.has_room(dir)));
}
