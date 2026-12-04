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

fn bed() -> (tempfile::TempDir, PathBuf, Arc<FlatCatalog>) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let root = data.join("flat-memory");
    fs::create_dir_all(&root).unwrap();
    write_image(&root, image_id(1), chain("x", 1), 4);
    write_image(&root, image_id(2), chain("y", 1), 4);
    let catalog = FlatCatalog::open(std::slice::from_ref(&data)).unwrap();
    catalog.reconcile();
    (dir, root, catalog)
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
    let (_dir, root, catalog) = bed();
    let meter = Scripted::default();
    // Not measured: nothing happens.
    assert_eq!(
        guard(&catalog, &meter, DiskWatermarks::default()),
        DiskGuardReport::default()
    );
    // At the watermark: judged, kept.
    *meter.0.lock() = Some(DiskReading {
        size: 1_000_000,
        available: 150_000,
    });
    let report = guard(&catalog, &meter, DiskWatermarks::default());
    assert_eq!((report.measured, report.over, report.evicted), (1, 0, 0));
    // Above it: the idle images go, a leased one stays.
    let lease = catalog.lease(image_id(1)).unwrap();
    *meter.0.lock() = Some(DiskReading {
        size: 1_000_000,
        available: 100_000,
    });
    let report = guard(&catalog, &meter, DiskWatermarks::default());
    assert_eq!((report.over, report.evicted), (1, 1));
    assert!(report.evicted_bytes >= 4 * 4096);
    assert!(root.join(image_id(1).to_string()).exists());
    assert!(!root.join(image_id(2).to_string()).exists());
    drop(lease);
    assert_eq!(
        guard(&catalog, &meter, DiskWatermarks::default()).evicted,
        1
    );
    assert!(!catalog.offers_any());
}

#[test]
fn a_node_whose_disks_are_not_measured_evicts_nothing() {
    let (_dir, _root, catalog) = bed();
    let report = guard(&catalog, &Unmeasured, DiskWatermarks::default());
    assert_eq!(report, DiskGuardReport::default());
    assert!(catalog.offers_any());
}
