//! Typed input as key strokes: the text first, one Unicode key event per character, then each
//! chord as a virtual key with its modifiers held. The helper posts one stroke (its key down and
//! key up) per interval.
//!
//! A typed character carries its own key's code beside its text: a terminal, a game or a dialog
//! that waits for Return reads the code and not the text.
//!
//! A chord's character maps to its key on the ANSI layout where it has one, so a shortcut such as
//! Command-C reaches the application as that key; any other character goes as a Unicode event
//! with the chord's modifiers.
//!
//! **An event says every flag it has, also when it has none.** The system makes a new event with
//! the flags of the last one that any program posted: after an arrow without its flags said, a
//! Command-A would be another shortcut, and a text after a Command-A a row of shortcuts. So a key
//! goes down with the chord's modifiers and the marks of its own, and up with none.

use agentrun_desktop_protocol::{Chord, Key, Modifier, NamedKey};

/// The modifiers held through a stroke.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub command: bool,
    pub shift: bool,
    pub option: bool,
    pub control: bool,
}

impl Modifiers {
    fn of(modifiers: &[Modifier]) -> Modifiers {
        let mut held = Modifiers::default();
        for modifier in modifiers {
            match modifier {
                Modifier::Command => held.command = true,
                Modifier::Shift => held.shift = true,
                Modifier::Option => held.option = true,
                Modifier::Control => held.control = true,
            }
        }
        held
    }
}

/// What a stroke presses.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum StrokeKey {
    /// A virtual key code.
    Code(u16),
    /// One character's UTF-16 units, posted as a Unicode key event on the key of `code`. The
    /// units say what is typed, so an uppercase letter holds no Shift.
    Text { code: u16, units: Vec<u16> },
}

/// The marks that a key's own events carry, beside the modifiers held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Marks {
    /// The key belongs to the keypad's group, as the arrows do.
    pub keypad: bool,
    /// The key is a function key.
    pub function: bool,
}

/// One key down and up.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Stroke {
    pub key: StrokeKey,
    pub modifiers: Modifiers,
}

impl Stroke {
    /// The flags of the stroke's event `down` or up.
    pub fn flags(&self, down: bool) -> (Modifiers, Marks) {
        if !down {
            return (Modifiers::default(), Marks::default());
        }
        let marks = match self.key {
            StrokeKey::Code(code) => marks(code),
            StrokeKey::Text { .. } => Marks::default(),
        };
        (self.modifiers, marks)
    }
}

/// The marks of the key of `code`.
fn marks(code: u16) -> Marks {
    let is = |keys: &[NamedKey]| keys.iter().any(|key| named_code(*key) == code);
    let keypad = is(&[
        NamedKey::Left,
        NamedKey::Right,
        NamedKey::Down,
        NamedKey::Up,
    ]);
    let function = keypad
        || is(&[
            NamedKey::Home,
            NamedKey::End,
            NamedKey::PageUp,
            NamedKey::PageDown,
            NamedKey::ForwardDelete,
        ]);
    Marks { keypad, function }
}

/// The strokes of a `keys` request, in order: each character of `text`, then each chord.
pub fn plan(text: &str, chords: &[Chord]) -> Vec<Stroke> {
    let mut strokes: Vec<Stroke> = text
        .chars()
        .map(|character| Stroke {
            key: text_key(character),
            modifiers: Modifiers::default(),
        })
        .collect();
    strokes.extend(chords.iter().map(chord));
    strokes
}

fn text_key(character: char) -> StrokeKey {
    StrokeKey::Text {
        code: typed_code(character),
        units: character.encode_utf16(&mut [0u16; 2]).to_vec(),
    }
}

/// The code of the key that types `character` on the ANSI layout; 0 where no single key does.
fn typed_code(character: char) -> u16 {
    match character {
        '\n' | '\r' => named_code(NamedKey::Return),
        '\t' => named_code(NamedKey::Tab),
        ' ' => named_code(NamedKey::Space),
        _ => character_code(character).map_or(0, |(code, _)| code),
    }
}

fn chord(chord: &Chord) -> Stroke {
    let mut modifiers = Modifiers::of(&chord.modifiers);
    let key = match chord.key {
        Key::Named(named) => StrokeKey::Code(named_code(named)),
        Key::Character(key) => match character_code(key.character) {
            Some((code, shifted)) => {
                modifiers.shift |= shifted;
                StrokeKey::Code(code)
            }
            None => text_key(key.character),
        },
    };
    Stroke { key, modifiers }
}

/// A named key's virtual key code.
pub fn named_code(key: NamedKey) -> u16 {
    match key {
        NamedKey::Return => 0x24,
        NamedKey::Tab => 0x30,
        NamedKey::Space => 0x31,
        NamedKey::Delete => 0x33,
        NamedKey::Escape => 0x35,
        NamedKey::Home => 0x73,
        NamedKey::PageUp => 0x74,
        NamedKey::ForwardDelete => 0x75,
        NamedKey::End => 0x77,
        NamedKey::PageDown => 0x79,
        NamedKey::Left => 0x7B,
        NamedKey::Right => 0x7C,
        NamedKey::Down => 0x7D,
        NamedKey::Up => 0x7E,
    }
}

/// The ANSI layout's keys: each character with the virtual key code that types it unshifted.
const ANSI: [(char, u16); 47] = [
    ('a', 0x00),
    ('s', 0x01),
    ('d', 0x02),
    ('f', 0x03),
    ('h', 0x04),
    ('g', 0x05),
    ('z', 0x06),
    ('x', 0x07),
    ('c', 0x08),
    ('v', 0x09),
    ('b', 0x0B),
    ('q', 0x0C),
    ('w', 0x0D),
    ('e', 0x0E),
    ('r', 0x0F),
    ('y', 0x10),
    ('t', 0x11),
    ('1', 0x12),
    ('2', 0x13),
    ('3', 0x14),
    ('4', 0x15),
    ('6', 0x16),
    ('5', 0x17),
    ('=', 0x18),
    ('9', 0x19),
    ('7', 0x1A),
    ('-', 0x1B),
    ('8', 0x1C),
    ('0', 0x1D),
    (']', 0x1E),
    ('o', 0x1F),
    ('u', 0x20),
    ('[', 0x21),
    ('i', 0x22),
    ('p', 0x23),
    ('l', 0x25),
    ('j', 0x26),
    ('\'', 0x27),
    ('k', 0x28),
    (';', 0x29),
    ('\\', 0x2A),
    (',', 0x2B),
    ('/', 0x2C),
    ('n', 0x2D),
    ('m', 0x2E),
    ('.', 0x2F),
    ('`', 0x32),
];

/// A character's key on the ANSI layout and whether it is typed with Shift (an uppercase
/// letter); `None` for a character the layout has no unshifted key for.
pub fn character_code(character: char) -> Option<(u16, bool)> {
    let shifted = character.is_ascii_uppercase();
    let lower = character.to_ascii_lowercase();
    ANSI.iter()
        .find(|(key, _)| *key == lower)
        .map(|(_, code)| (*code, shifted))
}

#[cfg(test)]
#[path = "keys.test.rs"]
mod tests;
