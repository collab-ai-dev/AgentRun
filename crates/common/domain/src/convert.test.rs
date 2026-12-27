use super::*;
use crate::test_support::is_invalid;

fn model_slot(name: &str, guest_path: Option<&str>) -> models::TemplateMountSlot {
    models::TemplateMountSlot {
        name: name.to_owned(),
        guest_path: guest_path.map(str::to_owned),
        provider: "s3-main".to_owned(),
        volume: Some("bucket".to_owned()),
        access: models::SandboxMountAccess::SharedWrite,
        required: None,
    }
}

#[test]
fn a_slot_converts_with_every_check_and_back() {
    let model = model_slot("data", Some("/data"));
    let slot = MountSlot::try_from(&model).unwrap();
    assert_eq!(slot.name().as_str(), "data");
    assert_eq!(slot.access(), MountAccess::SharedWrite);
    assert!(slot.required());
    let back = models::TemplateMountSlot::from(&slot);
    assert_eq!(back.required, Some(true));
    assert_eq!(MountSlot::try_from(&back).unwrap(), slot);

    assert!(is_invalid(MountSlot::try_from(&model_slot("Data", None))));
    assert!(is_invalid(MountSlot::try_from(&model_slot(
        "data",
        Some("data")
    ))));
    let mut no_volume = model_slot("data", None);
    no_volume.volume = Some(String::new());
    assert!(is_invalid(MountSlot::try_from(&no_volume)));
    let mut bad_provider = model_slot("data", None);
    bad_provider.provider = "S3".to_owned();
    assert!(is_invalid(MountSlot::try_from(&bad_provider)));
}

#[test]
fn a_slot_list_converts_as_a_whole() {
    let models = vec![model_slot("a", Some("/a")), model_slot("b", Some("/b"))];
    let slots = MountSlots::try_from(models.as_slice()).unwrap();
    assert_eq!(slots.as_slice().len(), 2);
    assert_eq!(Vec::<models::TemplateMountSlot>::from(&slots).len(), 2);
    let nested = vec![model_slot("a", Some("/a")), model_slot("b", Some("/a/b"))];
    assert!(is_invalid(MountSlots::try_from(nested.as_slice())));
}

#[test]
fn resize_maxima_convert_with_their_bounds() {
    let vcpus = VcpusResize::try_from(&models::VcpusResize { max_vcpus: 32 }).unwrap();
    assert_eq!(models::VcpusResize::from(vcpus).max_vcpus, 32);
    assert!(is_invalid(VcpusResize::try_from(&models::VcpusResize {
        max_vcpus: 33
    })));
    let memory = MemResize::try_from(&models::MemResize {
        mode: models::MemResizeMode::GrowAndShrink,
        max_mib: 4096,
    })
    .unwrap();
    assert_eq!(memory.mode(), MemResizeMode::GrowAndShrink);
    assert_eq!(models::MemResize::from(memory).max_mib, 4096);
    assert!(is_invalid(MemResize::try_from(&models::MemResize {
        mode: models::MemResizeMode::Grow,
        max_mib: 0,
    })));
}

#[test]
fn a_boot_source_gives_its_shape_and_its_template() {
    let default = Size::new(2, 2048).unwrap();
    let mut source = models::BootSource::new(
        models::boot_source::Kind::Boot,
        "t0a1b2c3/python@3".to_owned(),
    );
    let fixed = BootShape::of_boot_source(&source, default).unwrap();
    assert_eq!(fixed.vcpus_max(), 2);
    assert_eq!(fixed.boot_mem_mib(), 2048);
    assert_eq!(TemplatePin::try_from(&source).unwrap().version(), Some(3));

    source.vcpus = Some(1);
    source.mem_mib = Some(1024);
    source.vcpus_resize = Some(models::VcpusResize { max_vcpus: 4 });
    source.mem_resize = Some(models::MemResize {
        mode: models::MemResizeMode::Grow,
        max_mib: 1024 + 256,
    });
    let resizable = BootShape::of_boot_source(&source, default).unwrap();
    assert!(resizable.resizable());
    assert_eq!(resizable.vcpus_max(), 4);
    assert_eq!(resizable.mem_max_mib(), Some(1280));

    source.mem_resize = Some(models::MemResize {
        mode: models::MemResizeMode::Grow,
        max_mib: 1100,
    });
    assert!(is_invalid(BootShape::of_boot_source(&source, default)));
    source.mem_resize = None;
    source.vcpus = Some(0);
    assert!(is_invalid(BootShape::of_boot_source(&source, default)));
    source.template = "python@3".to_owned();
    assert!(is_invalid(TemplatePin::try_from(&source)));
}

#[test]
fn classes_and_limits_convert_both_ways() {
    for class in SandboxClass::ALL {
        assert_eq!(SandboxClass::from(models::SandboxClass::from(class)), class);
    }
    let model = models::SandboxLimits {
        disk: Some(models::TokenRate {
            bytes_per_sec: Some(1),
            operations_per_sec: None,
            burst_secs: 30,
        }),
        egress: None,
        flows: Some(models::FlowLimits {
            new_per_sec: Some(20),
            open: None,
        }),
    };
    let limits = SandboxLimits::try_from(&model).unwrap();
    assert_eq!(models::SandboxLimits::from(limits), model);
    let mut no_flows = model.clone();
    no_flows.flows = Some(models::FlowLimits::default());
    assert!(is_invalid(SandboxLimits::try_from(&no_flows)));
    let mut zero = model.clone();
    zero.disk = Some(models::TokenRate {
        bytes_per_sec: Some(0),
        operations_per_sec: None,
        burst_secs: 30,
    });
    assert!(is_invalid(SandboxLimits::try_from(&zero)));
    let mut long_burst = model;
    long_burst.egress = Some(models::TokenRate {
        bytes_per_sec: None,
        operations_per_sec: None,
        burst_secs: 3_601,
    });
    assert!(is_invalid(SandboxLimits::try_from(&long_burst)));
}

#[test]
fn a_network_input_gives_its_shape_and_its_scope() {
    let network = models::NetworkInput::new(
        models::EgressMode::Native,
        1,
        models::NetworkInspectionProfile::HttpTlsSni,
        models::NetworkPolicySelection::default(),
    );
    let shape = GuestNetworkShape::try_from(&network).unwrap();
    assert_eq!(shape.to_string(), "native.1");
    let mut zero = network.clone();
    zero.adapter_profile_version = 0;
    assert!(is_invalid(GuestNetworkShape::try_from(&zero)));

    let scope = WarmScope::of_network_input(&SandboxLimits::UNLIMITED, &network).unwrap();
    assert!(scope.names_network());
    let mut packet = network.clone();
    packet.inspection = models::NetworkInspectionProfile::Packet;
    assert_ne!(
        WarmScope::of_network_input(&SandboxLimits::UNLIMITED, &packet).unwrap(),
        scope
    );
    assert_eq!(
        WarmScope::of_network_input(&SandboxLimits::UNLIMITED, &network).unwrap(),
        scope
    );
}

#[test]
fn a_template_start_has_one_digest() {
    let start = models::TemplateStart::default();
    let a = StartDigest::of_template_start(&start).unwrap();
    assert_eq!(StartDigest::of_template_start(&start).unwrap(), a);
    let value = serde_json::to_value(&start).unwrap();
    assert_eq!(StartDigest::of_start(&value).unwrap(), a);
}
