//! Reading a real application's tree needs this process to hold the Accessibility grant, which a
//! developer's machine may not give: those tests run only where
//! `AGENTRUN_MACOS_DESKTOP_TESTS=1`, and then read without acting.

use agentrun_desktop_protocol::{AccessibilityAnswer, AccessibilityRequest};

use super::*;
use crate::serve::serve;

fn granted_tests() -> bool {
    std::env::var("AGENTRUN_MACOS_DESKTOP_TESTS").as_deref() == Ok("1")
}

#[test]
fn the_api_is_made_without_a_grant() {
    let ax = MacAccessibility::new().unwrap();
    // Asks no one; the answer depends on this machine's privacy settings.
    let _ = ax.trusted();
    let app = ax.application(std::process::id() as i32).unwrap();
    assert!(ax.same(&app, &app.clone()));
}

#[test]
fn the_frontmost_application_reads_as_a_bounded_tree() {
    if !granted_tests() {
        return;
    }
    let ax = MacAccessibility::new().unwrap();
    assert!(
        ax.trusted(),
        "the test process holds no Accessibility grant"
    );
    let keyboard = super::super::MacKeyboard::new();
    let request = AccessibilityRequest::Tree {
        application: None,
        depth: 3,
        elements: 64,
    };
    let answer = serve(&request, &ax, &keyboard).unwrap();
    request.check_answer(&answer).unwrap();
    let AccessibilityAnswer::Tree { elements, .. } = answer else {
        panic!("not a tree");
    };
    assert_eq!(elements[0].path.role, "AXApplication");
    assert!(elements[0].path.indexes.is_empty());
}

#[test]
fn the_windows_on_the_screen_are_read_without_a_grant() {
    let ax = MacAccessibility::new().unwrap();
    // A machine with no session has no window server to ask.
    let Ok(windows) = ax.windows() else {
        return;
    };
    assert!(windows.iter().all(|window| window.pid > 0));
}
