//! The little XML an S3-compatible store answers: elements found by name, their text unescaped.
//!
//! The answers this crate reads are flat records (`<Part>`, `<Contents>`, `<Error>`) whose
//! fields never nest an element of their own name, so a scan by name reads them; no general
//! XML is parsed.

use std::borrow::Cow;

/// The inner text of every `<tag>` element of `xml`, in order; `<tag/>` is empty.
pub fn elements<'a>(xml: &'a str, tag: &'a str) -> Elements<'a> {
    Elements { xml, tag, at: 0 }
}

/// The iterator of [`elements`].
#[derive(Debug)]
pub struct Elements<'a> {
    xml: &'a str,
    tag: &'a str,
    at: usize,
}

impl<'a> Iterator for Elements<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        loop {
            let rest = self.xml.get(self.at..)?;
            let found = rest.find('<')?;
            let open = self.at + found;
            let after_name = open + 1 + self.tag.len();
            let name = self.xml.get(open + 1..after_name);
            let next = self.xml.as_bytes().get(after_name).copied();
            if name != Some(self.tag)
                || !matches!(next, Some(b'>' | b'/' | b' ' | b'\t' | b'\n' | b'\r'))
            {
                self.at = open + 1;
                continue;
            }
            let close_of_open = after_name + self.xml.get(after_name..)?.find('>')?;
            if self.xml.as_bytes().get(close_of_open.wrapping_sub(1)) == Some(&b'/') {
                self.at = close_of_open + 1;
                return Some("");
            }
            let body_start = close_of_open + 1;
            let closing = format!("</{}>", self.tag);
            let body_len = self.xml.get(body_start..)?.find(&closing)?;
            self.at = body_start + body_len + closing.len();
            return self.xml.get(body_start..body_start + body_len);
        }
    }
}

/// The unescaped text of the first `<tag>` element of `xml`.
pub fn text<'a>(xml: &'a str, tag: &'a str) -> Option<Cow<'a, str>> {
    elements(xml, tag).next().map(unescape)
}

/// Unescapes the five named entities and numeric character references; an unknown entity is
/// kept as written.
pub fn unescape(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let Some(semi) = tail.find(';').filter(|&s| s <= 12) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let entity = &tail[1..semi];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity.strip_prefix('#').and_then(|n| {
                let code = match n.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => n.parse::<u32>().ok(),
                };
                code.and_then(char::from_u32)
            }),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &tail[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Escapes text for an element's body.
pub fn escape(text: &str) -> Cow<'_, str> {
    if !text.contains(['&', '<', '>', '"', '\'']) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 16);
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
#[path = "xml.test.rs"]
mod tests;
