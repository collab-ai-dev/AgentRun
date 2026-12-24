//! The parse of a received payload into claims, and the shape checks in their order.
//!
//! The payload is read as received and never re-encoded. The parser reads any JSON text (RFC
//! 8259) without allocating: the value of every claim it knows lands in a fixed slot, and any
//! other member is skipped and remembered as an unknown claim. Only a payload that is not JSON
//! at all fails the parse; every other defect is judged afterwards, in order, so that a payload
//! of another claims version is refused as that version whatever else is wrong with it.

use std::num::NonZeroU16;

use agentrun_identity::SandboxId;
use snafu::{OptionExt, ensure};

use crate::error::{Malformation, MalformedSnafu, TicketError, UnsupportedVersionSnafu};
use crate::key::{KID_MAX_LEN, KeyId};
use crate::ticket::{CLAIMS_VERSION, Ticket, TicketKind};

/// The deepest nesting of arrays and objects inside an unknown claim's value.
const MAX_DEPTH: usize = 32;

/// The longest claim name, `sandbox_id`.
const NAME_CAP: usize = 10;

/// Room for the longest string claim, the key ID.
const VALUE_CAP: usize = KID_MAX_LEN;

/// Parses a payload and checks its shape: claims version, no unknown claim, the key ID's
/// characters, the tenant against the sandbox ID, a port exactly on an `ingress` and a `port`
/// ticket, and integer `iat` and `exp`.
pub(crate) fn parse(payload: &[u8]) -> Result<Ticket, TicketError> {
    let raw = Raw::parse(payload).context(MalformedSnafu {
        reason: Malformation::Json,
    })?;
    raw.check()
}

/// A JSON string's text if it is ASCII and fits `N` bytes.
#[derive(Clone, Copy)]
struct Ascii<const N: usize> {
    buf: [u8; N],
    len: usize,
    fits: bool,
}

impl<const N: usize> Ascii<N> {
    const fn new() -> Self {
        Ascii {
            buf: [0u8; N],
            len: 0,
            fits: true,
        }
    }

    /// Appends one decoded character, or one byte of a non-ASCII character.
    fn push(&mut self, c: u32) {
        match u8::try_from(c) {
            Ok(b) if b.is_ascii() && self.len < N => {
                self.buf[self.len] = b;
                self.len += 1;
            }
            _ => self.fits = false,
        }
    }

    fn get(&self) -> Option<&[u8]> {
        self.fits.then(|| &self.buf[..self.len])
    }
}

/// The value of a known claim, as far as the checks need it.
#[derive(Clone, Copy)]
enum Value {
    /// A string of at most [`VALUE_CAP`] ASCII characters.
    Text(Ascii<VALUE_CAP>),
    /// An integer of 64 bits.
    Int(i64),
    /// Anything else: a longer or non-ASCII string, a fraction, an exponent, an integer beyond
    /// 64 bits, `true`, `false`, `null`, an array or an object.
    Other,
}

impl Value {
    fn text(&self) -> Option<&[u8]> {
        match self {
            Value::Text(s) => s.get(),
            Value::Int(_) | Value::Other => None,
        }
    }

    fn int(&self) -> Option<i64> {
        match self {
            Value::Int(n) => Some(*n),
            Value::Text(_) | Value::Other => None,
        }
    }
}

#[derive(Clone, Copy)]
enum Name {
    Ver,
    Kid,
    Profile,
    Tenant,
    SandboxId,
    Port,
    Iat,
    Exp,
}

impl Name {
    fn of(text: &[u8]) -> Option<Name> {
        Some(match text {
            b"ver" => Name::Ver,
            b"kid" => Name::Kid,
            b"profile" => Name::Profile,
            b"tenant" => Name::Tenant,
            b"sandbox_id" => Name::SandboxId,
            b"port" => Name::Port,
            b"iat" => Name::Iat,
            b"exp" => Name::Exp,
            _ => return None,
        })
    }
}

/// The claims as received: each known claim's value if present, and whether any other was.
#[derive(Default)]
struct Raw {
    ver: Option<Value>,
    kid: Option<Value>,
    profile: Option<Value>,
    tenant: Option<Value>,
    sandbox_id: Option<Value>,
    port: Option<Value>,
    iat: Option<Value>,
    exp: Option<Value>,
    unknown: bool,
}

impl Raw {
    fn slot(&mut self, name: Name) -> &mut Option<Value> {
        match name {
            Name::Ver => &mut self.ver,
            Name::Kid => &mut self.kid,
            Name::Profile => &mut self.profile,
            Name::Tenant => &mut self.tenant,
            Name::SandboxId => &mut self.sandbox_id,
            Name::Port => &mut self.port,
            Name::Iat => &mut self.iat,
            Name::Exp => &mut self.exp,
        }
    }

    /// Reads one JSON object. `None` when the payload is not UTF-8, not JSON, not an object, or
    /// names a known claim twice.
    fn parse(payload: &[u8]) -> Option<Raw> {
        std::str::from_utf8(payload).ok()?;
        let mut p = Parser { b: payload, i: 0 };
        let mut raw = Raw::default();
        p.ws();
        p.eat(b'{')?;
        p.ws();
        if p.peek() == Some(b'}') {
            p.i += 1;
        } else {
            loop {
                p.ws();
                p.eat(b'"')?;
                let mut name = Ascii::<NAME_CAP>::new();
                p.string(&mut name)?;
                p.ws();
                p.eat(b':')?;
                p.ws();
                match name.get().and_then(Name::of) {
                    Some(name) => {
                        let value = p.value()?;
                        let slot = raw.slot(name);
                        if slot.is_some() {
                            return None;
                        }
                        *slot = Some(value);
                    }
                    None => {
                        raw.unknown = true;
                        p.skip(0)?;
                    }
                }
                p.ws();
                match p.next()? {
                    b',' => {}
                    b'}' => break,
                    _ => return None,
                }
            }
        }
        p.ws();
        (p.i == payload.len()).then_some(raw)
    }

    /// The shape checks, in order.
    fn check(self) -> Result<Ticket, TicketError> {
        ensure!(
            matches!(self.ver, Some(Value::Int(v)) if u64::try_from(v) == Ok(CLAIMS_VERSION)),
            UnsupportedVersionSnafu
        );
        ensure!(!self.unknown, malformed(Malformation::UnknownClaim));
        let kid = self
            .kid
            .as_ref()
            .and_then(Value::text)
            .and_then(KeyId::from_bytes)
            .context(malformed(Malformation::KeyId))?;
        let sandbox_id = self
            .sandbox_id
            .as_ref()
            .and_then(Value::text)
            .and_then(|text| std::str::from_utf8(text).ok())
            .and_then(|text| SandboxId::parse(text).ok())
            .context(malformed(Malformation::SandboxId))?;
        ensure!(
            self.tenant.as_ref().and_then(Value::text)
                == Some(sandbox_id.tenant().as_ascii().as_slice()),
            malformed(Malformation::Tenant)
        );
        let port = || {
            (self.port.as_ref().and_then(Value::int))
                .and_then(|port| u16::try_from(port).ok())
                .and_then(NonZeroU16::new)
                .context(malformed(Malformation::Port))
        };
        let kind = match self.profile.as_ref().and_then(Value::text) {
            Some(b"connect") => {
                ensure!(self.port.is_none(), malformed(Malformation::Port));
                TicketKind::Connect
            }
            Some(b"ingress") => TicketKind::Ingress { port: port()? },
            Some(b"port") => TicketKind::Port { port: port()? },
            _ => return malformed(Malformation::Profile).fail(),
        };
        let iat = self.iat.as_ref().and_then(Value::int);
        let exp = self.exp.as_ref().and_then(Value::int);
        let (Some(iat), Some(exp)) = (iat, exp) else {
            return malformed(Malformation::Time).fail();
        };
        Ok(Ticket::new(kid, kind, sandbox_id, iat, exp))
    }
}

const fn malformed(reason: Malformation) -> MalformedSnafu<Malformation> {
    MalformedSnafu { reason }
}

/// A cursor over JSON text. Each method answers `None` for text that is not JSON.
struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.i += 1;
        Some(c)
    }

    fn eat(&mut self, wanted: u8) -> Option<()> {
        (self.next()? == wanted).then_some(())
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn literal(&mut self, word: &[u8]) -> Option<()> {
        let rest = self.b.get(self.i..)?;
        rest.starts_with(word).then(|| self.i += word.len())
    }

    fn digits(&mut self) -> usize {
        let start = self.i;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.i += 1;
        }
        self.i - start
    }

    /// The rest of a string after its opening quote, decoded into `out` as far as it fits.
    fn string<const N: usize>(&mut self, out: &mut Ascii<N>) -> Option<()> {
        loop {
            match self.next()? {
                b'"' => return Some(()),
                b'\\' => {
                    let c = match self.next()? {
                        b'"' => 0x22,
                        b'\\' => 0x5c,
                        b'/' => 0x2f,
                        b'b' => 0x08,
                        b'f' => 0x0c,
                        b'n' => 0x0a,
                        b'r' => 0x0d,
                        b't' => 0x09,
                        b'u' => self.hex4()?,
                        _ => return None,
                    };
                    out.push(c);
                }
                0x00..=0x1f => return None,
                c => out.push(u32::from(c)),
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..4 {
            let digit = char::from(self.next()?).to_digit(16)?;
            value = value * 16 + digit;
        }
        Some(value)
    }

    /// A number: an integer of 64 bits as itself, any other number as [`Value::Other`].
    fn number(&mut self) -> Option<Value> {
        let negative = self.peek() == Some(b'-');
        if negative {
            self.i += 1;
        }
        let start = self.i;
        match self.next()? {
            b'0' => {}
            b'1'..=b'9' => {
                self.digits();
            }
            _ => return None,
        }
        let integral = &self.b[start..self.i];
        let mut whole = true;
        if self.peek() == Some(b'.') {
            self.i += 1;
            (self.digits() > 0).then_some(())?;
            whole = false;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            (self.digits() > 0).then_some(())?;
            whole = false;
        }
        if !whole {
            return Some(Value::Other);
        }
        // Accumulated negative, so that the most negative integer fits.
        let negated = integral.iter().try_fold(0i64, |acc, &d| {
            acc.checked_mul(10)?.checked_sub(i64::from(d - b'0'))
        });
        let value = if negative {
            negated
        } else {
            negated.and_then(i64::checked_neg)
        };
        Some(value.map_or(Value::Other, Value::Int))
    }

    /// The value of a known claim.
    fn value(&mut self) -> Option<Value> {
        match self.peek()? {
            b'"' => {
                self.i += 1;
                let mut text = Ascii::<VALUE_CAP>::new();
                self.string(&mut text)?;
                Some(Value::Text(text))
            }
            b'-' | b'0'..=b'9' => self.number(),
            _ => {
                self.skip(0)?;
                Some(Value::Other)
            }
        }
    }

    /// Reads over any value inside `depth` open arrays and objects of a claim's value.
    fn skip(&mut self, depth: usize) -> Option<()> {
        match self.peek()? {
            b'"' => {
                self.i += 1;
                self.string(&mut Ascii::<0>::new())
            }
            b'-' | b'0'..=b'9' => self.number().map(|_| ()),
            b't' => self.literal(b"true"),
            b'f' => self.literal(b"false"),
            b'n' => self.literal(b"null"),
            b'[' => {
                (depth < MAX_DEPTH).then_some(())?;
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Some(());
                }
                loop {
                    self.ws();
                    self.skip(depth + 1)?;
                    self.ws();
                    match self.next()? {
                        b',' => {}
                        b']' => return Some(()),
                        _ => return None,
                    }
                }
            }
            b'{' => {
                (depth < MAX_DEPTH).then_some(())?;
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Some(());
                }
                loop {
                    self.ws();
                    self.eat(b'"')?;
                    self.string(&mut Ascii::<0>::new())?;
                    self.ws();
                    self.eat(b':')?;
                    self.ws();
                    self.skip(depth + 1)?;
                    self.ws();
                    match self.next()? {
                        b',' => {}
                        b'}' => return Some(()),
                        _ => return None,
                    }
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "claims.test.rs"]
mod tests;
