use agentrun_desktop_protocol::bounds::{MAX_ELEMENT_TEXT_CHARS, MAX_HELPER_ANSWER_BYTES};
use agentrun_desktop_protocol::{
    AccessibilityRequest, Application, Element, ElementPath, HelperRequest,
};

use super::*;

fn element(index: u32, text: &str) -> Element {
    Element {
        path: ElementPath {
            application: 7,
            indexes: vec![index],
            role: "AXStaticText".to_string(),
        },
        identifier: Some(text.to_string()),
        subrole: Some(text.to_string()),
        title: Some(text.to_string()),
        description: Some(text.to_string()),
        value: Some(text.to_string()),
        frame: None,
        enabled: true,
        focused: false,
        actions: Vec::new(),
        children: 0,
    }
}

fn tree(elements: Vec<Element>) -> AccessibilityAnswer {
    AccessibilityAnswer::Tree {
        application: Application {
            pid: 7,
            name: Some("Notes".to_string()),
        },
        elements,
        truncated: false,
    }
}

#[test]
fn an_answer_within_its_bound_is_encoded_whole() {
    let answer = tree(vec![element(0, "hello")]);
    let bytes = encode(answer.clone()).unwrap();
    let request = HelperRequest::MacOs(AccessibilityRequest::Tree {
        application: Some(7),
        depth: 1,
        elements: 10,
    });
    assert_eq!(
        request.decode_answer(&bytes).unwrap(),
        agentrun_desktop_protocol::HelperAnswer::Accessibility(answer)
    );
    assert_eq!(
        encode(AccessibilityAnswer::Done {}).unwrap(),
        br#"{"answer":"done"}"#
    );
}

#[test]
fn a_tree_too_large_for_its_bound_is_cut_and_says_so() {
    // Each text escapes to six bytes per character: about 12 KiB an element.
    let text: String = std::iter::repeat_n('\u{1}', MAX_ELEMENT_TEXT_CHARS).collect();
    let elements: Vec<Element> = (0..4096).map(|index| element(index, &text)).collect();
    let bytes = encode(tree(elements)).unwrap();
    assert!(bytes.len() <= MAX_HELPER_ANSWER_BYTES);
    let request = HelperRequest::MacOs(AccessibilityRequest::Tree {
        application: Some(7),
        depth: 1,
        elements: 4096,
    });
    match request.decode_answer(&bytes).unwrap() {
        agentrun_desktop_protocol::HelperAnswer::Accessibility(AccessibilityAnswer::Tree {
            elements,
            truncated,
            ..
        }) => {
            assert!(truncated);
            assert!(elements.len() > 400 && elements.len() < 4096);
            for (index, element) in elements.iter().enumerate() {
                assert_eq!(
                    element.path.indexes,
                    vec![index as u32],
                    "the first ones stay"
                );
            }
        }
        other => panic!("not a tree: {other:?}"),
    }
}
