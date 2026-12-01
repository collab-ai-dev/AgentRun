use agentrun_desktop_protocol::CharacterKey;

use super::*;

#[test]
fn text_goes_as_one_unicode_stroke_per_character() {
    let strokes = plan("a😀", &[]);
    assert_eq!(strokes.len(), 2);
    assert_eq!(strokes[0].key, StrokeKey::Text(vec![0x61]));
    assert_eq!(strokes[1].key, StrokeKey::Text(vec![0xD83D, 0xDE00]));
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
            key: StrokeKey::Text(vec![0xE9]),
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
