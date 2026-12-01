//! Closed label sets.

use crate::descriptor::str_eq;

/// A closed set of label values. A labelled family holds one series per member of the set, in an
/// array indexed by [`LabelSet::index`]: an update finds its series without a lookup or a lock.
///
/// Derive it with `#[derive(LabelSet)]`: on a fieldless enum it is one label whose values are the
/// variants; on a struct it is one label per field.
pub trait LabelSet: 'static {
    /// The number of members: the series count of a family labelled by this set.
    const CARDINALITY: usize;

    /// The label names, in order.
    const NAMES: &'static [&'static str];

    /// This member's series, below [`LabelSet::CARDINALITY`].
    fn index(&self) -> usize;

    /// The value of label number `label` in series number `series`; empty when either is out of
    /// range.
    fn value(series: usize, label: usize) -> &'static str;
}

/// The empty label set: a family of one series with no labels.
impl LabelSet for () {
    const CARDINALITY: usize = 1;
    const NAMES: &'static [&'static str] = &[];

    #[inline]
    fn index(&self) -> usize {
        0
    }

    fn value(_series: usize, _label: usize) -> &'static str {
        ""
    }
}

/// Fails (at compile time, in a constant context) unless the label names are valid and distinct,
/// and, in a histogram, none is `le`.
pub(crate) const fn check_label_names(names: &[&str], histogram: bool) {
    let mut i = 0;
    while i < names.len() {
        let bytes = names[i].as_bytes();
        assert!(!bytes.is_empty(), "a label name is not empty");
        assert!(
            bytes[0].is_ascii_lowercase() || bytes[0] == b'_',
            "a label name starts with a lowercase letter or _"
        );
        assert!(
            !(bytes.len() >= 2 && bytes[0] == b'_' && bytes[1] == b'_'),
            "a label name does not start with __"
        );
        let mut k = 1;
        while k < bytes.len() {
            let b = bytes[k];
            assert!(
                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_',
                "a label name holds only a-z, 0-9 and _"
            );
            k += 1;
        }
        assert!(
            !(histogram && str_eq(names[i], "le")),
            "a histogram's labels do not include le"
        );
        let mut j = 0;
        while j < i {
            assert!(!str_eq(names[i], names[j]), "a label name appears twice");
            j += 1;
        }
        i += 1;
    }
}

#[cfg(test)]
#[path = "label.test.rs"]
mod tests;
