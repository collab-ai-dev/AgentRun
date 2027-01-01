//! Events are made here, never posted: posting would type into this machine's session.

use super::*;

#[test]
fn modifiers_become_their_event_flags() {
    let flags = |modifiers| super::flags((modifiers, Marks::default()));
    assert_eq!(flags(Modifiers::default()), 0);
    let all = Modifiers {
        command: true,
        shift: true,
        option: true,
        control: true,
    };
    assert_eq!(flags(all), 0x001E_0000);
    let command = Modifiers {
        command: true,
        ..Modifiers::default()
    };
    assert_eq!(flags(command), kCGEventFlagMaskCommand);
    let arrow = Marks {
        keypad: true,
        function: true,
    };
    assert_eq!(super::flags((Modifiers::default(), arrow)), 0x00A0_0000);
}

#[test]
fn a_turn_of_the_wheel_makes_its_event_without_posting_it() {
    let keyboard = MacKeyboard::new();
    for (up, right) in [(50, 0), (-1_000, 1_000)] {
        assert_ne!(keyboard.turn(up, right).unwrap().type_id(), 0);
    }
}

#[test]
fn a_stroke_makes_its_key_events_without_posting_them() {
    let keyboard = MacKeyboard::new();
    for stroke in [
        Stroke {
            key: StrokeKey::Text {
                code: 0,
                units: vec![0xD83D, 0xDE00],
            },
            modifiers: Modifiers::default(),
        },
        Stroke {
            key: StrokeKey::Code(0x24),
            modifiers: Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        },
    ] {
        for down in [true, false] {
            let event = keyboard.event(&stroke, down).unwrap();
            assert_ne!(event.type_id(), 0);
        }
    }
}
