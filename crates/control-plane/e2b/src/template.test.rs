use agentrun_domain::TemplatePin;
use agentrun_identity::TenantId;

use super::template_pin;

fn caller() -> TenantId {
    TenantId::parse("tenant01").unwrap()
}

#[test]
fn a_bare_name_is_the_caller_template() {
    assert_eq!(
        template_pin("base", caller()).unwrap().to_string(),
        "tenant01/base"
    );
    assert!(matches!(
        template_pin("base", caller()).unwrap(),
        TemplatePin::Latest(_)
    ));
}

#[test]
fn a_version_is_written_with_a_colon_and_becomes_the_native_at() {
    let pin = template_pin("base:3", caller()).unwrap();
    assert_eq!(pin.to_string(), "tenant01/base@3");
    assert_eq!(pin.version(), Some(3));
    let pin = template_pin("other001/py-3.12:12", caller()).unwrap();
    assert_eq!(pin.to_string(), "other001/py-3.12@12");
    assert_eq!(pin.owner(), Some(TenantId::parse("other001").unwrap()));
}

#[test]
fn an_owner_name_is_another_tenant_template() {
    let pin = template_pin("other001/base", caller()).unwrap();
    assert_eq!(pin.to_string(), "other001/base");
    assert!(matches!(pin, TemplatePin::Latest(_)));
}

#[test]
fn anything_else_is_refused() {
    for bad in [
        "",
        "base:latest",
        "base:0",
        "base:",
        "base:01",
        "base:-1",
        "base:4294967296",
        "Base",
        "a/b/c",
        "owner/base",
        "/base",
        "tenant01/",
        "base@3",
        "tenant01/base@3",
        ":3",
        "base:3:4",
        "-base",
    ] {
        let error = template_pin(bad, caller()).unwrap_err();
        let answer = error.answer();
        assert_eq!(answer.status, 400, "{bad}");
        assert!(
            answer.message.starts_with("templateID"),
            "{bad}: {}",
            answer.message
        );
    }
}
