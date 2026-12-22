use std::os::unix::fs::PermissionsExt as _;

use agentrun_vmm_driver::cpu_template::{CatalogFile, MSR_ARCH_CAPABILITIES, qualify};

use super::*;

fn host() -> HostCpu {
    HostCpu {
        cpuid: vec![
            CpuidEntry {
                function: 1,
                index: 0,
                eax: 0x806f8,
                ebx: 0,
                ecx: 0xffff_ffff,
                edx: 0,
            },
            CpuidEntry {
                function: 7,
                index: 0,
                eax: 2,
                // RDSEED, and neither inverted bit.
                ebx: 1 << 18,
                ecx: 0,
                edx: 0,
            },
        ],
        msr_index: vec![0xc000_0080, 0x10],
        feature_msrs: vec![(0x10a, 0xff)],
    }
}

/// A host whose `cpuid(0x7,0,ebx)` is `ebx`.
fn host_with_ebx(ebx: u32) -> HostCpu {
    let mut host = host();
    host.cpuid[1].ebx = ebx;
    host
}

/// A bitmap of 32 bits with `value` at `bit` and every other bit unspecified.
fn one_bit(bit: u32, value: char) -> String {
    (0..32u32)
        .rev()
        .map(|b| if b == bit { value } else { 'x' })
        .collect()
}

/// A file of the helper's format whose template states each `(leaf, register, bitmap)`.
fn file(name: &str, registers: &[(&str, &str, String)]) -> CatalogFile {
    let modifiers: Vec<String> = registers
        .iter()
        .map(|(leaf, register, bitmap)| {
            format!(
                r#"{{"leaf": "{leaf}", "subleaf": "0x0", "flags": 1,
                    "modifiers": [{{"register": "{register}", "bitmap": "0b{bitmap}"}}]}}"#
            )
        })
        .collect();
    CatalogFile {
        name: name.to_string(),
        bytes: format!(r#"{{"cpuid_modifiers": [{}]}}"#, modifiers.join(", ")).into_bytes(),
    }
}

/// A catalog of one template that hides RDSEED (`cpuid(0x7,0,ebx)` bit 18).
fn hiding_rdseed() -> CpuTemplateCatalog {
    CpuTemplateCatalog::read(&[file(
        "hide-rdseed.json",
        &[("0x7", "ebx", one_bit(18, '0'))],
    )])
    .unwrap()
}

fn adjustment_of(profile: &Value, leaf: &str, register: &str) -> Value {
    profile["cpuid"]["adjustments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|pair| pair[0]["leaf"] == leaf && pair[0]["register"] == register)
        .unwrap()[1]
        .clone()
}

fn number(value: &Value) -> u64 {
    u64::from_str_radix(value.as_str().unwrap().trim_start_matches("0x"), 16).unwrap()
}

/// What the guest reads of a host register under an adjustment: `(host & mask) | replacements`.
fn guest_reads(host: u32, adjustment: &Value) -> u64 {
    (u64::from(host) & number(&adjustment["mask"])) | number(&adjustment["replacements"])
}

#[test]
fn the_host_presents_a_template_that_hides_what_it_has() {
    let host = host();
    let template = host.template();
    // Every register of every supported entry, and every feature MSR, wholly specified.
    assert_eq!(template.cpuid().len(), 8);
    assert!(template.cpuid().values().all(|bits| bits.is_full()));
    assert_eq!(
        template.cpuid()[&CpuidKey::new(7, 0, Register::Ebx)].value(),
        1 << 18
    );
    assert_eq!(
        template.cpuid()[&CpuidKey::new(1, 0, Register::Eax)].value(),
        0x806f8
    );
    let arch = template.msrs()[&MSR_ARCH_CAPABILITIES];
    assert!(arch.is_full());
    assert_eq!(arch.value(), 0xff);
    assert_eq!(template.msrs().len(), 1);

    let catalog = hiding_rdseed();
    let set = qualify(&catalog, Some(&template)).unwrap();
    assert_eq!(set.pinned, catalog.entries()[0].digest());
    assert!(!set.derived);

    // A template that needs ADX (bit 19), which the host lacks, is not presented.
    let adx =
        CpuTemplateCatalog::read(&[file("needs-adx.json", &[("0x7", "ebx", one_bit(19, '1'))])])
            .unwrap();
    let error = qualify(&adx, Some(&template)).unwrap_err().to_string();
    assert!(
        error.contains("needs-adx.json") && error.contains("bits 0x80000 of cpuid(0x7,0,ebx)"),
        "{error}"
    );
}

#[test]
fn a_profile_hides_what_the_template_hides_and_keeps_the_rest_of_the_register() {
    let catalog = hiding_rdseed();
    let profile = host().render(&catalog.entries()[0]);
    // The template's register comes first; its forced inverted bits, which this host lacks,
    // read as 0.
    assert_eq!(
        profile["cpuid"]["adjustments"][0],
        json!([
            {"leaf": "0x7", "sub_leaf": {"start": "0x0", "end": "0x0"}, "register": "EBX"},
            {"replacements": "0x0", "mask": "0xfffbdfbf"}
        ])
    );
    let ebx = adjustment_of(&profile, "0x7", "EBX");
    assert_eq!(guest_reads(1 << 18, &ebx), 0);

    // The host's other bits of the register stay the host's.
    let others = (1 << 18) | (1 << 3) | 1;
    let profile = host_with_ebx(others).render(&catalog.entries()[0]);
    let ebx = adjustment_of(&profile, "0x7", "EBX");
    assert_eq!(guest_reads(others, &ebx), (1 << 3) | 1);
}

#[test]
fn an_inverted_bit_the_host_has_is_stated() {
    // The bare-metal reading: RDSEED and both inverted bits (6 and 13).
    let ebx = 0xf1bf_27eb;
    let profile = host_with_ebx(ebx).render(&hiding_rdseed().entries()[0]);
    let adjustment = adjustment_of(&profile, "0x7", "EBX");
    assert_eq!(
        adjustment,
        json!({"replacements": "0x2040", "mask": "0xfffbdfbf"})
    );
    assert_eq!(guest_reads(ebx, &adjustment), 0xf1bb_27eb);

    // One inverted bit the host has is stated; the other, which it lacks, reads as 0.
    let ebx = (1 << 18) | (1 << 6);
    let adjustment = adjustment_of(
        &host_with_ebx(ebx).render(&hiding_rdseed().entries()[0]),
        "0x7",
        "EBX",
    );
    assert_eq!(
        adjustment,
        json!({"replacements": "0x40", "mask": "0xfffbdfbf"})
    );
    assert_eq!(guest_reads(ebx, &adjustment), 1 << 6);
}

#[test]
fn every_register_the_template_does_not_name_is_kept() {
    let host = host();
    let profile = host.render(&hiding_rdseed().entries()[0]);
    let adjustments = profile["cpuid"]["adjustments"].as_array().unwrap();
    // Every register of the supported CPUID is named, once.
    assert_eq!(adjustments.len(), host.cpuid.len() * 4);
    let named: BTreeSet<(String, String)> = adjustments
        .iter()
        .map(|pair| {
            (
                pair[0]["leaf"].as_str().unwrap().to_string(),
                pair[0]["register"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(named.len(), adjustments.len());
    let kept = json!({"replacements": "0x0", "mask": "0xffffffff"});
    for (leaf, register) in [
        ("0x1", "EAX"),
        ("0x1", "EBX"),
        ("0x1", "ECX"),
        ("0x1", "EDX"),
        ("0x7", "EAX"),
        ("0x7", "ECX"),
        ("0x7", "EDX"),
    ] {
        assert_eq!(
            adjustment_of(&profile, leaf, register),
            kept,
            "{leaf} {register}"
        );
    }
    assert_eq!(
        adjustments[1][0],
        json!({"leaf": "0x1", "sub_leaf": {"start": "0x0", "end": "0x0"}, "register": "EAX"})
    );

    // A template that constrains nothing keeps every register whole.
    let profile = host.render(&CpuTemplate::new());
    let adjustments = profile["cpuid"]["adjustments"].as_array().unwrap();
    assert_eq!(adjustments.len(), 8);
    assert!(adjustments.iter().all(|pair| pair[1] == kept));
}

#[test]
fn every_msr_the_host_saves_is_required_and_only_a_stated_one_is_adjusted() {
    let catalog = hiding_rdseed();
    let profile = host().render(&catalog.entries()[0]);
    assert_eq!(
        profile["msr"]["required_msrs"],
        json!(["0x10", "0x10a", "0xc0000080"])
    );
    assert_eq!(profile["msr"]["adjustments"], json!([]));

    let stated = CpuTemplateCatalog::read(&[CatalogFile {
        name: "arch.json".into(),
        bytes: format!(
            r#"{{"msr_modifiers":[{{"addr":"0x10a","bitmap":"0b{}"}}]}}"#,
            "0".repeat(63) + "1"
        )
        .into_bytes(),
    }])
    .unwrap();
    // RSBA and RRSBA (bits 2 and 19) are forced as the template enters; this host has RSBA
    // (0xff) and not RRSBA, so the guest reads RSBA alone.
    let profile = host().render(&stated.entries()[0]);
    assert_eq!(
        profile["msr"]["adjustments"],
        json!([["0x10a", {"replacements": "0x5", "mask": "0x0"}]])
    );
}

#[test]
fn the_profile_files_are_each_qualified_template_and_nothing_else() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join(PROFILE_DIR);
    fs::create_dir_all(&dir).unwrap();
    // What an earlier start left: a template no longer qualified, and a staged write.
    fs::write(dir.join("0123.json"), b"{}").unwrap();
    fs::write(dir.join("4567.json.staged"), b"{").unwrap();

    let host = host();
    let baseline = file("baseline.json", &[("0x1", "ecx", one_bit(0, '1'))]);
    let hide = file(
        "hide-rdseed.json",
        &[
            ("0x1", "ecx", one_bit(0, '1')),
            ("0x7", "ebx", one_bit(18, '0')),
        ],
    );
    let catalog = CpuTemplateCatalog::read(&[baseline.clone(), hide]).unwrap();
    let set = qualify(&catalog, Some(&host.template())).unwrap();
    assert_eq!(set.qualified.len(), 2);
    assert_eq!(set.pinned, catalog.entries()[1].digest());

    let written = write_profiles(&dir, &host, &catalog, &set).unwrap();
    let expected: Vec<PathBuf> = set
        .qualified
        .iter()
        .map(|digest| profile_file(&dir, digest))
        .collect();
    assert_eq!(written, expected);
    let mut present: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    present.sort();
    let mut sorted = expected.clone();
    sorted.sort();
    assert_eq!(present, sorted, "only the qualified templates' files stay");

    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir), PROFILE_DIR_MODE);
    for (digest, path) in set.qualified.iter().zip(&written) {
        let hex = digest.to_string();
        let name = format!("{}.json", hex.strip_prefix("sha256:").unwrap());
        assert_eq!(path.file_name().unwrap().to_str().unwrap(), name);
        assert_eq!(mode(path), PROFILE_FILE_MODE);
        let profile: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(profile, host.render(catalog.template(digest).unwrap()));
    }

    // A later start that qualifies the baseline alone removes the other's file, and writes over
    // its own read-only one.
    let alone = CpuTemplateCatalog::read(&[baseline]).unwrap();
    let set = qualify(&alone, Some(&host.template())).unwrap();
    let written = write_profiles(&dir, &host, &alone, &set).unwrap();
    assert_eq!(written, [profile_file(&dir, &set.pinned)]);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

    // A qualified template the catalog does not hold writes nothing.
    let foreign = CpuTemplateSet {
        pinned: ObjectDigest::from_bytes([1; 32]),
        qualified: vec![ObjectDigest::from_bytes([1; 32])],
        derived: false,
    };
    assert!(write_profiles(&dir, &host, &alone, &foreign).is_err());
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
#[test]
fn a_host_without_kvm_on_x86_64_refuses_to_be_read() {
    let error = HostCpu::read().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    assert!(
        error
            .to_string()
            .contains("a CPU profile needs KVM on x86_64"),
        "{error}"
    );
}

/// Reads this host's KVM: needs x86_64 Linux with a `/dev/kvm` this account may open, which it
/// skips without (a build account outside the `kvm` group has the device and no access to it).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn this_hosts_kvm_answers_a_profile_of_every_register() {
    if !Path::new("/dev/kvm").exists() {
        eprintln!("skipped: this host has no /dev/kvm");
        return;
    }
    if let Err(error) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/kvm")
        && error.kind() == std::io::ErrorKind::PermissionDenied
    {
        eprintln!("skipped: this account may not open /dev/kvm");
        return;
    }
    let host = HostCpu::read().unwrap();
    assert!(!host.cpuid.is_empty());
    assert!(!host.msr_index.is_empty());
    // Leaf 0 and leaf 7 are supported on every x86_64 KVM.
    assert!(host.cpuid.iter().any(|entry| entry.function == 0));
    assert!(
        host.cpuid
            .iter()
            .any(|entry| entry.function == 7 && entry.index == 0)
    );
    // The host's template states every register it read, wholly.
    let template = host.template();
    assert!(template.cpuid().values().all(|bits| bits.is_full()));
    assert_eq!(template.msrs().len(), host.feature_msrs.len());

    // A profile names every register once, hides what the template hides, and requires every
    // MSR KVM saves and every feature MSR.
    let profile = host.render(&hiding_rdseed().entries()[0]);
    let adjustments = profile["cpuid"]["adjustments"].as_array().unwrap();
    assert_eq!(adjustments.len(), host.cpuid.len() * 4);
    let ebx = adjustment_of(&profile, "0x7", "EBX");
    assert_eq!(number(&ebx["mask"]) & (1 << 18), 0);
    assert_eq!(number(&ebx["replacements"]) & (1 << 18), 0);
    let required: BTreeSet<u64> = profile["msr"]["required_msrs"]
        .as_array()
        .unwrap()
        .iter()
        .map(number)
        .collect();
    let saved: BTreeSet<u64> = host
        .msr_index
        .iter()
        .map(|address| u64::from(*address))
        .chain(
            host.feature_msrs
                .iter()
                .map(|(address, _)| u64::from(*address)),
        )
        .collect();
    assert_eq!(required, saved);
}
