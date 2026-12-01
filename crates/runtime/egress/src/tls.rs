//! The TLS ClientHello a recognized flow opens with: its server name (the outer one where it
//! offers ECH) and whether it offers ECH. The hello is read up to 18,437 bytes, across records.

/// The most bytes of a ClientHello read.
pub const CLIENT_HELLO_BOUND: usize = 18_437;

/// The size of each read of a ClientHello.
pub const CLIENT_HELLO_READ: usize = 2_048;

const RECORD_HANDSHAKE: u8 = 22;
const HANDSHAKE_CLIENT_HELLO: u8 = 1;
const EXTENSION_SERVER_NAME: u16 = 0;
const EXTENSION_ECH: u16 = 0xfe0d;
const NAME_TYPE_HOST: u8 = 0;

/// What a ClientHello proves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientHello {
    /// The server name: the outer one where the hello offers ECH.
    pub server_name: Option<String>,
    /// Whether the hello offers ECH.
    pub ech: bool,
}

/// How far a prefix goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelloParse {
    /// The whole hello.
    Hello(ClientHello),
    /// The hello continues: read more.
    NeedMore,
    /// Not a ClientHello, or malformed.
    Invalid(&'static str),
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        if self.bytes.len() < count {
            return None;
        }
        let (taken, rest) = self.bytes.split_at(count);
        self.bytes = rest;
        Some(taken)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|bytes| bytes[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2)
            .map(|bytes| u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn vector8(&mut self) -> Option<&'a [u8]> {
        let length = usize::from(self.u8()?);
        self.take(length)
    }

    fn vector16(&mut self) -> Option<&'a [u8]> {
        let length = usize::from(self.u16()?);
        self.take(length)
    }
}

/// Parses the ClientHello at the start of `prefix`, the records as the client sent them.
pub fn parse_client_hello(prefix: &[u8]) -> HelloParse {
    let mut handshake = Vec::new();
    let mut records = prefix;
    let mut wanted: Option<usize> = None;
    loop {
        if let Some(wanted) = wanted
            && handshake.len() >= wanted
        {
            break;
        }
        if records.len() < 5 {
            return more_or_bound(prefix);
        }
        if records[0] != RECORD_HANDSHAKE || records[1] != 3 {
            return HelloParse::Invalid("not a handshake record");
        }
        let length = usize::from(u16::from_be_bytes([records[3], records[4]]));
        if length == 0 {
            return HelloParse::Invalid("an empty handshake record");
        }
        if records.len() < 5 + length {
            // Take what there is of a partial record to learn the hello's length early.
            handshake.extend_from_slice(&records[5..]);
            if handshake.len() >= 4 {
                if handshake[0] != HANDSHAKE_CLIENT_HELLO {
                    return HelloParse::Invalid("not a ClientHello");
                }
                let total = 4
                    + (usize::from(handshake[1]) << 16
                        | usize::from(handshake[2]) << 8
                        | usize::from(handshake[3]));
                if total > CLIENT_HELLO_BOUND {
                    return HelloParse::Invalid("the ClientHello is past its bound");
                }
            }
            return more_or_bound(prefix);
        }
        handshake.extend_from_slice(&records[5..5 + length]);
        records = &records[5 + length..];
        if wanted.is_none() && handshake.len() >= 4 {
            if handshake[0] != HANDSHAKE_CLIENT_HELLO {
                return HelloParse::Invalid("not a ClientHello");
            }
            let total = 4
                + (usize::from(handshake[1]) << 16
                    | usize::from(handshake[2]) << 8
                    | usize::from(handshake[3]));
            if total > CLIENT_HELLO_BOUND {
                return HelloParse::Invalid("the ClientHello is past its bound");
            }
            wanted = Some(total);
        }
    }
    let total = wanted.unwrap_or(handshake.len());
    match hello_body(&handshake[4..total]) {
        Some(hello) => HelloParse::Hello(hello),
        None => HelloParse::Invalid("a malformed ClientHello"),
    }
}

fn more_or_bound(prefix: &[u8]) -> HelloParse {
    if prefix.len() >= CLIENT_HELLO_BOUND {
        HelloParse::Invalid("the ClientHello is past its bound")
    } else {
        HelloParse::NeedMore
    }
}

fn hello_body(body: &[u8]) -> Option<ClientHello> {
    let mut reader = Reader { bytes: body };
    reader.take(2)?; // legacy version
    reader.take(32)?; // random
    reader.vector8()?; // session ID
    let suites = reader.vector16()?;
    if suites.is_empty() || suites.len() % 2 != 0 {
        return None;
    }
    reader.vector8()?; // compression methods
    let mut hello = ClientHello {
        server_name: None,
        ech: false,
    };
    if reader.bytes.is_empty() {
        return Some(hello);
    }
    let mut extensions = Reader {
        bytes: reader.vector16()?,
    };
    if !reader.bytes.is_empty() {
        return None;
    }
    let mut seen = Vec::new();
    while !extensions.bytes.is_empty() {
        let kind = extensions.u16()?;
        let data = extensions.vector16()?;
        if seen.contains(&kind) {
            return None;
        }
        seen.push(kind);
        match kind {
            EXTENSION_SERVER_NAME => hello.server_name = Some(server_name(data)?),
            EXTENSION_ECH => hello.ech = true,
            _ => {}
        }
    }
    Some(hello)
}

fn server_name(data: &[u8]) -> Option<String> {
    let mut reader = Reader { bytes: data };
    let mut list = Reader {
        bytes: reader.vector16()?,
    };
    if !reader.bytes.is_empty() {
        return None;
    }
    let mut host = None;
    while !list.bytes.is_empty() {
        let kind = list.u8()?;
        let name = list.vector16()?;
        if kind == NAME_TYPE_HOST {
            if host.is_some() || name.is_empty() {
                return None;
            }
            host = Some(std::str::from_utf8(name).ok()?.to_owned());
        }
    }
    host
}

#[cfg(test)]
#[path = "tls.test.rs"]
pub(crate) mod tests;
