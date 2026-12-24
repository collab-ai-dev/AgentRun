//! The few values of a certificate's bytes that this crate reads itself.

pub(crate) const SEQUENCE: u8 = 0x30;
pub(crate) const INTEGER: u8 = 0x02;
/// The version of a certificate, the first field where it has one.
pub(crate) const VERSION: u8 = 0xa0;

/// The rest of a run of DER values.
pub(crate) struct Der<'a>(pub(crate) &'a [u8]);

impl<'a> Der<'a> {
    /// The tag of the next value.
    pub(crate) fn tag(&self) -> Option<u8> {
        self.0.first().copied()
    }

    /// The content of the next value, which has this tag.
    pub(crate) fn take(&mut self, tag: u8) -> Option<&'a [u8]> {
        let (&found, rest) = self.0.split_first()?;
        let (&first, rest) = rest.split_first()?;
        let (length, rest) = if first < 0x80 {
            (usize::from(first), rest)
        } else {
            // The long form: so many bytes hold the length.
            let bytes = usize::from(first & 0x7f);
            if bytes == 0 || bytes > 4 {
                return None;
            }
            let (digits, rest) = rest.split_at_checked(bytes)?;
            let length = digits.iter().fold(0, |sum, b| sum << 8 | usize::from(*b));
            (length, rest)
        };
        let (content, rest) = rest.split_at_checked(length)?;
        self.0 = rest;
        (found == tag).then_some(content)
    }

    /// The content of the next value where it has this tag; the value stays where it has another.
    pub(crate) fn take_if(&mut self, tag: u8) -> Option<&'a [u8]> {
        (self.tag() == Some(tag)).then(|| self.take(tag))?
    }
}

/// The signed part of `certificate` after its issuer: its times, its subject, its key and what
/// follows them.
pub(crate) fn after_issuer(certificate: &[u8]) -> Option<Der<'_>> {
    let mut whole = Der(certificate);
    let mut certificate = Der(whole.take(SEQUENCE)?);
    let mut signed = Der(certificate.take(SEQUENCE)?);
    if signed.tag() == Some(VERSION) {
        signed.take(VERSION)?;
    }
    signed.take(INTEGER)?; // the serial number
    signed.take(SEQUENCE)?; // the signature's algorithm
    signed.take(SEQUENCE)?; // the issuer
    Some(signed)
}
