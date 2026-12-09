use std::fs;

use agentrun_chains::writer::{Writer, WriterOptions, seal};
use agentrun_cow::delta::ParentKind;
use agentrun_vmm_ir::test_support::{linux_spec, resizable_spec};

use super::*;

fn writer(dir: &Path, size: u64) -> PathBuf {
    fs::write(dir.join("memory.base"), b"").unwrap();
    Writer::create(
        dir,
        MEMORY_WRITER,
        ParentKind::RawFile,
        "memory.base",
        size,
        WriterOptions {
            allocate_ahead: 0,
            ..WriterOptions::default()
        },
    )
    .unwrap();
    dir.join(MEMORY_WRITER)
}

#[test]
fn a_diff_is_refused_but_as_the_rest_of_rounds() {
    // Asked of a capture that holds no rounds, a diff has nothing beneath it.
    for written in [
        None,
        Some(WrittenPages::DirtyLog),
        Some(WrittenPages::Pagemap),
    ] {
        for cold in [true, false] {
            assert!(plan(MemoryForm::Diff, cold, false, written, false).is_err());
        }
    }
    // A held capture while rounds are held is their rest, whatever form was asked, over the
    // dirty log the rounds started.
    for asked in [MemoryForm::Image, MemoryForm::Layered, MemoryForm::Diff] {
        for cold in [true, false] {
            assert_eq!(
                plan(asked, cold, false, Some(WrittenPages::DirtyLog), true),
                Ok(MemoryPlan::RestOfRounds)
            );
        }
        // Shared memory, or a guest whose log does not run, has no rounds to stand on.
        assert!(plan(asked, true, true, Some(WrittenPages::DirtyLog), true).is_err());
        assert!(plan(asked, true, false, Some(WrittenPages::Pagemap), true).is_err());
        assert!(plan(asked, true, false, None, true).is_err());
    }
}

#[test]
fn an_image_of_a_booted_private_guest_is_a_layer_over_zero() {
    assert_eq!(
        plan(MemoryForm::Image, true, false, None, false),
        Ok(MemoryPlan::ZeroImage)
    );
    assert_eq!(
        plan(
            MemoryForm::Image,
            true,
            false,
            Some(WrittenPages::DirtyLog),
            false
        ),
        Ok(MemoryPlan::ZeroImage)
    );
    // Shared memory, or a restored guest's: upstream's whole file.
    assert_eq!(
        plan(MemoryForm::Image, true, true, None, false),
        Ok(MemoryPlan::Whole)
    );
    assert_eq!(
        plan(
            MemoryForm::Image,
            false,
            false,
            Some(WrittenPages::Pagemap),
            false
        ),
        Ok(MemoryPlan::Whole)
    );
}

#[test]
fn a_layer_takes_the_baseline_the_guest_has() {
    for written in [WrittenPages::DirtyLog, WrittenPages::Pagemap] {
        for cold in [true, false] {
            assert_eq!(
                plan(MemoryForm::Layered, cold, false, Some(written), false),
                Ok(MemoryPlan::Layer { zero_base: false })
            );
        }
    }
    // A booted guest whose dirty log does not run: every present page, over zero.
    assert_eq!(
        plan(MemoryForm::Layered, true, false, None, false),
        Ok(MemoryPlan::Layer { zero_base: true })
    );
    // No baseline, or shared memory: the whole image.
    assert_eq!(
        plan(MemoryForm::Layered, false, false, None, false),
        Ok(MemoryPlan::Whole)
    );
    assert_eq!(
        plan(
            MemoryForm::Layered,
            true,
            true,
            Some(WrittenPages::DirtyLog),
            false
        ),
        Ok(MemoryPlan::Whole)
    );
}

#[test]
fn a_plans_form_and_baseline() {
    assert_eq!(MemoryPlan::Whole.form(), MemoryForm::Image);
    assert_eq!(MemoryPlan::ZeroImage.form(), MemoryForm::Image);
    assert_eq!(
        MemoryPlan::Layer { zero_base: false }.form(),
        MemoryForm::Layered
    );
    assert!(MemoryPlan::ZeroImage.zero_base());
    assert!(MemoryPlan::Layer { zero_base: true }.zero_base());
    // The rest of the rounds is a diff over them: no zero baseline.
    assert_eq!(MemoryPlan::RestOfRounds.form(), MemoryForm::Diff);
    assert!(!MemoryPlan::RestOfRounds.zero_base());
    assert!(!MemoryPlan::Layer { zero_base: false }.zero_base());
    assert!(!MemoryPlan::Whole.zero_base());
    // Only a new image leaves its zero pages holes: in a layer a hole is the page beneath.
    assert!(MemoryPlan::ZeroImage.skip_zero());
    assert!(!MemoryPlan::Layer { zero_base: true }.skip_zero());
    assert!(!MemoryPlan::Layer { zero_base: false }.skip_zero());
    assert!(!MemoryPlan::Whole.skip_zero());
    assert!(!MemoryPlan::RestOfRounds.skip_zero());
}

#[test]
fn the_saved_bytes_count_the_whole_virtio_mem_region() {
    let fixed = VmDescription::new(linux_spec("/x").unwrap()).unwrap();
    assert_eq!(saved_memory_bytes(&fixed), 2048 << 20);
    let resizable = VmDescription::new(resizable_spec("/x").unwrap()).unwrap();
    let boot = resizable.spec().boot;
    assert_eq!(
        saved_memory_bytes(&resizable),
        boot.mem_max_mib().unwrap() << 20
    );
    assert!(saved_memory_bytes(&resizable) > resizable.memory_bytes());
    assert!(!shared_memory(&fixed));
}

#[test]
fn a_zero_image_is_made_empty_at_the_guests_size() {
    let dir = tempfile::tempdir().unwrap();
    let target = open_target(MemoryPlan::ZeroImage, dir.path(), None, 1 << 20)
        .unwrap()
        .unwrap();
    assert_eq!(target.offset, 0);
    assert!(target.own);
    assert_eq!(target.path, dir.path().join(MEMORY_FILE));
    assert_eq!(fs::metadata(&target.path).unwrap().len(), 1 << 20);
    // A file left there is never written over.
    assert!(open_target(MemoryPlan::ZeroImage, dir.path(), None, 1 << 20).is_err());
    assert!(
        open_target(MemoryPlan::Whole, dir.path(), None, 1 << 20)
            .unwrap()
            .is_none()
    );
    let body = snapshot_body(dir.path(), MemoryPlan::ZeroImage, Some(&target));
    assert_eq!(body.memory_layer_offset, Some(0));
    assert!(body.memory_zero_base);
    assert!(
        body.memory_skip_zero,
        "a new image leaves its zero pages holes"
    );
    let whole = snapshot_body(dir.path(), MemoryPlan::Whole, None);
    assert_eq!(whole.memory_layer_offset, None);
    assert!(!whole.memory_zero_base);
    assert!(!whole.memory_skip_zero);
    // Never asked without a layer lent.
    let unlent = snapshot_body(dir.path(), MemoryPlan::ZeroImage, None);
    assert!(!unlent.memory_zero_base);
    assert!(!unlent.memory_skip_zero);
}

#[test]
fn the_rest_of_rounds_is_a_new_diff_at_offset_0_over_no_baseline() {
    let dir = tempfile::tempdir().unwrap();
    let target = open_target(MemoryPlan::RestOfRounds, dir.path(), None, 2 << 20)
        .unwrap()
        .unwrap();
    assert_eq!(target.offset, 0);
    assert!(target.own, "a failed capture removes it");
    assert_eq!(target.path, dir.path().join(MEMORY_FILE));
    let meta = fs::metadata(&target.path).unwrap();
    assert_eq!(meta.len(), 2 << 20);
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o777,
        0o600
    );
    // A file left there is never written over.
    assert!(open_target(MemoryPlan::RestOfRounds, dir.path(), None, 2 << 20).is_err());
    // Lent at offset 0 with no baseline and no zero pages skipped: a hole in a diff is the page
    // beneath, and the VMM adds only what its log took after the last set.
    let body = snapshot_body(dir.path(), MemoryPlan::RestOfRounds, Some(&target));
    assert_eq!(body.memory_layer_offset, Some(0));
    assert!(!body.memory_zero_base);
    assert!(!body.memory_skip_zero);
    assert_eq!(
        serde_json::to_value(&body).unwrap(),
        serde_json::json!({
            "destination_url": format!("file://{}", dir.path().display()),
            "memory_layer_offset": 0,
        })
    );
    // The VMM makes its own files beside it, never the diff.
    assert_eq!(made_files(true), vec!["config.json", "state.json"]);
}

#[test]
fn a_layer_is_the_unsealed_writer_at_its_payload_offset() {
    let dir = tempfile::tempdir().unwrap();
    let checkpoint = dir.path().join("ckpt");
    fs::create_dir(&checkpoint).unwrap();
    let chain = dir.path().join("chain");
    fs::create_dir(&chain).unwrap();
    let plan = MemoryPlan::Layer { zero_base: false };
    // No writer stands.
    assert!(open_target(plan, &checkpoint, Some(&chain), 1 << 20).is_err());
    assert!(open_target(plan, &checkpoint, None, 1 << 20).is_err());
    let path = writer(&chain, 2 << 20);
    let target = open_target(plan, &checkpoint, Some(&chain), 2 << 20)
        .unwrap()
        .unwrap();
    assert_eq!(target.path, path);
    assert!(!target.own);
    assert_eq!(target.offset, agentrun_cow::delta::payload_offset(2 << 20));
    let body = snapshot_body(&checkpoint, plan, Some(&target));
    assert_eq!(body.memory_layer_offset, Some(target.offset));
    assert!(!body.memory_zero_base);
    assert!(!body.memory_skip_zero);
    let over_zero = snapshot_body(
        &checkpoint,
        MemoryPlan::Layer { zero_base: true },
        Some(&target),
    );
    assert!(over_zero.memory_zero_base);
    // A layer's hole is the page beneath: its zero pages are written.
    assert!(!over_zero.memory_skip_zero);
    // Smaller than the guest, or sealed: refused.
    assert!(open_target(plan, &checkpoint, Some(&chain), 4 << 20).is_err());
    seal(&path).unwrap();
    assert!(open_target(plan, &checkpoint, Some(&chain), 1 << 20).is_err());
    assert_eq!(fs::read_dir(&checkpoint).unwrap().count(), 0);
}

#[test]
fn the_vmm_makes_its_memory_file_only_where_no_layer_is_lent() {
    assert_eq!(
        made_files(false),
        vec!["config.json", "state.json", "memory-ranges"]
    );
    assert_eq!(made_files(true), vec!["config.json", "state.json"]);
    // The VMM makes them in its staging directory, which the body names; a layer the node made
    // stays where the node made it and reaches the VMM as a descriptor alone.
    let dir = tempfile::tempdir().unwrap();
    let checkpoint = dir.path().join("ckpt");
    let staging = dir.path().join("chain").join("capture");
    fs::create_dir_all(&checkpoint).unwrap();
    fs::create_dir_all(&staging).unwrap();
    let target = open_target(MemoryPlan::ZeroImage, &checkpoint, None, 1 << 20).unwrap();
    let body = snapshot_body(&staging, MemoryPlan::ZeroImage, target.as_ref());
    assert_eq!(
        body.destination_url,
        format!("file://{}", staging.display())
    );
    assert_eq!(
        target.as_ref().map(|target| target.path.clone()),
        Some(checkpoint.join(MEMORY_FILE))
    );
    assert!(!made_files(target.is_some()).contains(&MEMORY_FILE));
    assert_eq!(fs::read_dir(&staging).unwrap().count(), 0);
    let whole = snapshot_body(&staging, MemoryPlan::Whole, None);
    assert_eq!(
        whole.destination_url,
        format!("file://{}", staging.display())
    );
    assert!(made_files(false).contains(&MEMORY_FILE));
}
