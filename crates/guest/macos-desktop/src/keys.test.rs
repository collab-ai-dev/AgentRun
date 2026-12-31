use agentrun_desktop_protocol::CharacterKey;

use super::*;

#[test]
fn text_goes_as_one_unicode_stroke_per_character() {
    let strokes = plan("a😀", &[]);
    assert_eq!(strokes.len(), 2);
    let typed = |code, units| StrokeKey::Text { code, units };
    assert_eq!(strokes[0].key, typed(0x00, vec![0x61]));
    assert_eq!(strokes[1].key, typed(0, vec![0xD83D, 0xDE00]));
    assert!(
        strokes
            .iter()
            .all(|stroke| stroke.modifiers == Modifiers::default())
    );
}

#[test]
fn a_chord_presses_its_key_with_its_modifiers() {
    let chords = [
        Chord {
            key: Key::Character(CharacterKey { character: 'V' }),
            modifiers: vec![Modifier::Command],
        },
        Chord {
            key: Key::Character(CharacterKey { character: 'é' }),
            modifiers: vec![Modifier::Option, Modifier::Control],
        },
        Chord {
            key: Key::Named(NamedKey::Tab),
            modifiers: vec![Modifier::Shift],
        },
    ];
    let strokes = plan("", &chords);
    assert_eq!(
        strokes[0],
        Stroke {
            key: StrokeKey::Code(0x09),
            modifiers: Modifiers {
                command: true,
                shift: true,
                ..Modifiers::default()
            },
        }
    );
    assert_eq!(
        strokes[1],
        Stroke {
            key: StrokeKey::Text {
                code: 0,
                units: vec![0xE9],
            },
            modifiers: Modifiers {
                option: true,
                control: true,
                ..Modifiers::default()
            },
        }
    );
    assert_eq!(strokes[2].key, StrokeKey::Code(0x30));
    assert!(strokes[2].modifiers.shift);
}

/// The system begins a new event with the flags of the last one that any program posted.
#[test]
fn each_event_says_its_own_flags_and_the_last_of_a_chord_says_none() {
    let press = |key: NamedKey, modifiers: Vec<Modifier>| {
        let chord = Chord {
            key: Key::Named(key),
            modifiers,
        };
        plan("", &[chord]).remove(0)
    };
    let marks = |keypad, function| Marks { keypad, function };
    let none = Modifiers::default();
    for (key, own) in [
        (NamedKey::Right, marks(true, true)),
        (NamedKey::Up, marks(true, true)),
        (NamedKey::Home, marks(false, true)),
        (NamedKey::PageDown, marks(false, true)),
        (NamedKey::ForwardDelete, marks(false, true)),
        (NamedKey::Return, Marks::default()),
        (NamedKey::Delete, Marks::default()),
    ] {
        let stroke = press(key, vec![]);
        assert_eq!(stroke.flags(true), (none, own), "{key:?}");
        assert_eq!(stroke.flags(false), (none, Marks::default()), "{key:?}");
    }
    let held = press(NamedKey::Left, vec![Modifier::Shift]);
    assert!(held.flags(true).0.shift && held.flags(true).1.keypad);
    assert_eq!(held.flags(false), (none, Marks::default()));
    let typed = plan("a", &[]).remove(0);
    assert_eq!(typed.flags(true), (none, Marks::default()));
}

#[test]
fn every_named_key_and_ansi_character_has_its_own_code() {
    let named = [
        NamedKey::Return,
        NamedKey::Tab,
        NamedKey::Space,
        NamedKey::Delete,
        NamedKey::ForwardDelete,
        NamedKey::Escape,
        NamedKey::Left,
        NamedKey::Right,
        NamedKey::Up,
        NamedKey::Down,
        NamedKey::Home,
        NamedKey::End,
        NamedKey::PageUp,
        NamedKey::PageDown,
    ];
    let mut codes: Vec<u16> = named.iter().map(|key| named_code(*key)).collect();
    codes.extend(ANSI.iter().map(|(_, code)| *code));
    let count = codes.len();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), count, "a key code repeats");
    assert_eq!(character_code('a'), Some((0x00, false)));
    assert_eq!(character_code('Z'), Some((0x06, true)));
    assert_eq!(character_code('!'), None);
}

/// A terminal, a game or a dialog's Return reads the key's code, and sees "a" in a code of 0.
#[test]
fn a_typed_character_goes_out_on_its_own_key_where_it_has_one() {
    let text = "aQC7\n\r\t é";
    let codes: Vec<u16> = plan(text, &[])
        .iter()
        .map(|stroke| {
            // The units carry the case: a held Shift would be a second say in it.
            assert_eq!(stroke.modifiers, Modifiers::default());
            match &stroke.key {
                StrokeKey::Text { code, .. } => *code,
                StrokeKey::Code(code) => panic!("{code} types no text"),
            }
        })
        .collect();
    assert_eq!(codes, [0x00, 0x0C, 0x08, 0x1A, 0x24, 0x24, 0x30, 0x31, 0]);
}
