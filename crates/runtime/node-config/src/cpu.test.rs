use super::*;

fn keys(settings: &CpuTemplateSettings) -> Vec<String> {
    let mut check = Check::default();
    settings.check(&mut check);
    check.keys()
}

#[test]
fn no_catalog_is_the_default() {
    let settings = CpuTemplateSettings::default();
    assert!(settings.templates.is_empty());
    assert!(!settings.has_catalog());
    assert!(keys(&settings).is_empty());
    let parsed: CpuTemplateSettings = toml::from_str("").unwrap();
    assert_eq!(parsed, settings);
    assert!(toml::from_str::<CpuTemplateSettings>("profiles = []").is_err());
}

#[test]
fn a_catalog_names_distinct_absolute_files() {
    let settings: CpuTemplateSettings = toml::from_str(
        r#"templates = ["/etc/agentrun/cpu/baseline.json", "/etc/agentrun/cpu/avx512.json"]"#,
    )
    .unwrap();
    assert!(settings.has_catalog());
    assert!(keys(&settings).is_empty());

    let relative = CpuTemplateSettings {
        templates: vec!["cpu/baseline.json".into()],
    };
    assert_eq!(keys(&relative), ["cpu.templates"]);

    let twice = CpuTemplateSettings {
        templates: vec![
            "/etc/agentrun/cpu/baseline.json".into(),
            "/etc/agentrun/cpu/avx512.json".into(),
            "/etc/agentrun/cpu/baseline.json".into(),
        ],
    };
    assert_eq!(keys(&twice), ["cpu.templates"]);

    let most = CpuTemplateSettings {
        templates: (0..CPU_TEMPLATES_MAX)
            .map(|n| PathBuf::from(format!("/etc/agentrun/cpu/{n}.json")))
            .collect(),
    };
    assert!(keys(&most).is_empty());
    let too_many = CpuTemplateSettings {
        templates: (0..=CPU_TEMPLATES_MAX)
            .map(|n| PathBuf::from(format!("/etc/agentrun/cpu/{n}.json")))
            .collect(),
    };
    assert_eq!(keys(&too_many), ["cpu.templates"]);
}
