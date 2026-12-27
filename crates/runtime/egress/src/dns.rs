//! DNS messages as the proxy judges them: the query, the upstream's answer, the aliases it
//! follows (at most 16) and the answers it reads (at most 256), the ECH configurations it
//! withholds, and the `REFUSED` it answers.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::metrics::DnsOutcome;

/// The most aliases a DNS answer is followed through.
pub const MAX_ALIASES: usize = 16;

/// The most answer records read.
pub const MAX_ANSWERS: usize = 256;

/// The largest UDP answer without an EDNS record.
pub const CLASSIC_UDP_BYTES: usize = 512;

/// The bytes of a message's header.
const HEADER: usize = 12;

/// The Internet class.
const CLASS_IN: u16 = 1;

/// A record type.
pub mod rtype {
    /// An IPv4 address.
    pub const A: u16 = 1;
    /// An alias.
    pub const CNAME: u16 = 5;
    /// An IPv6 address.
    pub const AAAA: u16 = 28;
    /// EDNS.
    pub const OPT: u16 = 41;
    /// Service binding.
    pub const SVCB: u16 = 64;
    /// HTTPS service binding.
    pub const HTTPS: u16 = 65;
}

/// A response code.
pub mod rcode {
    /// No error.
    pub const NOERROR: u8 = 0;
    /// The server failed.
    pub const SERVFAIL: u8 = 2;
    /// No such name.
    pub const NXDOMAIN: u8 = 3;
    /// Not implemented.
    pub const NOTIMP: u8 = 4;
    /// Refused.
    pub const REFUSED: u8 = 5;
}

/// The SVCB parameter key of an ECH configuration.
const SVC_PARAM_ECH: u16 = 5;

/// Why a message is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DnsRefusal {
    /// The message does not parse.
    Malformed,
    /// Bytes follow the answer's last record.
    Trailing,
    /// A query of no question or of several.
    Question,
    /// The query name is no valid name.
    Name,
    /// The answer is larger than the query offers.
    Size,
    /// The answer's ID, opcode or question differs from the query's.
    Mismatch,
    /// More than 16 aliases, a cycle, more than 256 answers, or an owner with two aliases or with
    /// an alias and an address.
    Chain,
    /// The query name is not allowed.
    QueryDenied,
    /// An answer address is denied.
    AnswerDenied,
    /// The policy denies an alias that the answer goes through.
    AliasDenied,
    /// None of the network's servers may be asked.
    Servers,
}

impl DnsRefusal {
    /// The refusal's text, as an audit record's reason.
    pub const fn as_str(self) -> &'static str {
        match self {
            DnsRefusal::Malformed => "dns_malformed",
            DnsRefusal::Trailing => "dns_trailing",
            DnsRefusal::Question => "dns_question",
            DnsRefusal::Name => "dns_name",
            DnsRefusal::Size => "dns_size",
            DnsRefusal::Mismatch => "dns_mismatch",
            DnsRefusal::Chain => "dns_chain",
            DnsRefusal::QueryDenied => "dns_query_denied",
            DnsRefusal::AnswerDenied => "dns_answer_denied",
            DnsRefusal::AliasDenied => "dns_alias_denied",
            DnsRefusal::Servers => "dns_servers_denied",
        }
    }

    /// How a query that ends so is counted.
    pub(crate) const fn outcome(self) -> DnsOutcome {
        match self {
            DnsRefusal::QueryDenied | DnsRefusal::Name => DnsOutcome::QueryRefused,
            DnsRefusal::AnswerDenied | DnsRefusal::AliasDenied => DnsOutcome::AnswerRefused,
            DnsRefusal::Servers => DnsOutcome::NoServer,
            DnsRefusal::Malformed
            | DnsRefusal::Trailing
            | DnsRefusal::Question
            | DnsRefusal::Size
            | DnsRefusal::Mismatch
            | DnsRefusal::Chain => DnsOutcome::AnswerInvalid,
        }
    }
}

/// A message's question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// The name, lower-case, without a terminal dot; empty for the root.
    pub name: String,
    /// The type.
    pub qtype: u16,
    /// The class.
    pub qclass: u16,
}

/// A parsed query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    /// The transaction ID.
    pub id: u16,
    /// The opcode.
    pub opcode: u8,
    /// The one question.
    pub question: Question,
    /// The UDP payload its EDNS record offers.
    pub edns_payload: Option<u16>,
    /// The end of the question in the message.
    question_end: usize,
}

/// One resource record of an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The owner name.
    pub name: String,
    /// The type.
    pub rtype: u16,
    /// The time to live, seconds.
    pub ttl: u32,
    /// The data, as it is: names inside it may be compressed.
    pub data: RecordData,
}

/// A record's data, where the proxy reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordData {
    /// An address.
    Address(IpAddr),
    /// An alias's target.
    Alias(String),
    /// A service binding with an ECH configuration, or one that cannot be read.
    ServiceWithEch,
    /// Anything else.
    Other,
}

/// A parsed response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    /// The transaction ID.
    pub id: u16,
    /// The opcode.
    pub opcode: u8,
    /// The response code.
    pub rcode: u8,
    /// Whether the answer was truncated.
    pub truncated: bool,
    /// The question.
    pub question: Option<Question>,
    /// The answer section's records.
    pub answers: Vec<Record>,
    /// Every address of the Internet class in any section, whatever its owner: the guest may use
    /// any of them.
    pub addresses: Vec<IpAddr>,
    /// Whether any section holds a service binding with an ECH configuration, or one that cannot be
    /// read.
    pub ech: bool,
}

struct Cursor<'a> {
    message: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn u8(&mut self) -> Option<u8> {
        let byte = *self.message.get(self.at)?;
        self.at += 1;
        Some(byte)
    }

    fn u16(&mut self) -> Option<u16> {
        let bytes = self.message.get(self.at..self.at + 2)?;
        self.at += 2;
        Some(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Option<u32> {
        let bytes = self.message.get(self.at..self.at + 4)?;
        self.at += 4;
        Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let bytes = self.message.get(self.at..self.at.checked_add(count)?)?;
        self.at += count;
        Some(bytes)
    }

    /// A name at the cursor, following compression pointers backwards only.
    fn name(&mut self) -> Option<String> {
        let (name, end) = read_name(self.message, self.at)?;
        self.at = end;
        Some(name)
    }
}

/// Reads a name at `at`: its text and the offset after it where it lies in the message.
fn read_name(message: &[u8], mut at: usize) -> Option<(String, usize)> {
    let mut name = String::new();
    let mut end = None;
    let mut jumps = 0;
    loop {
        let length = *message.get(at)?;
        match length & 0xc0 {
            0x00 => {
                at += 1;
                if length == 0 {
                    break;
                }
                let label = message.get(at..at + usize::from(length))?;
                at += usize::from(length);
                if !name.is_empty() {
                    name.push('.');
                }
                for byte in label {
                    if !byte.is_ascii_graphic() || *byte == b'.' {
                        return None;
                    }
                    name.push(char::from(byte.to_ascii_lowercase()));
                }
                if name.len() > 255 {
                    return None;
                }
            }
            0xc0 => {
                let low = *message.get(at + 1)?;
                let target = usize::from(length & 0x3f) << 8 | usize::from(low);
                if end.is_none() {
                    end = Some(at + 2);
                }
                // A pointer goes backwards, so a chain of them ends.
                if target >= at || jumps > 64 {
                    return None;
                }
                jumps += 1;
                at = target;
            }
            _ => return None,
        }
    }
    Some((name, end.unwrap_or(at)))
}

fn question(cursor: &mut Cursor<'_>) -> Option<Question> {
    Some(Question {
        name: cursor.name()?,
        qtype: cursor.u16()?,
        qclass: cursor.u16()?,
    })
}

/// Parses a query: one question, and its EDNS payload where an OPT record offers one.
pub fn parse_query(message: &[u8]) -> Result<Query, DnsRefusal> {
    let mut cursor = Cursor { message, at: 0 };
    let id = cursor.u16().ok_or(DnsRefusal::Malformed)?;
    let flags = cursor.u16().ok_or(DnsRefusal::Malformed)?;
    if flags & 0x8000 != 0 {
        return Err(DnsRefusal::Malformed);
    }
    let counts: Vec<u16> = (0..4).filter_map(|_| cursor.u16()).collect();
    let [qdcount, ancount, nscount, arcount] = counts[..] else {
        return Err(DnsRefusal::Malformed);
    };
    if qdcount != 1 {
        return Err(DnsRefusal::Question);
    }
    let question = question(&mut cursor).ok_or(DnsRefusal::Malformed)?;
    let question_end = cursor.at;
    let mut edns_payload = None;
    for index in 0..(u32::from(ancount) + u32::from(nscount) + u32::from(arcount)) {
        let _ = cursor.name().ok_or(DnsRefusal::Malformed)?;
        let rtype = cursor.u16().ok_or(DnsRefusal::Malformed)?;
        let class = cursor.u16().ok_or(DnsRefusal::Malformed)?;
        let _ttl = cursor.u32().ok_or(DnsRefusal::Malformed)?;
        let length = cursor.u16().ok_or(DnsRefusal::Malformed)?;
        cursor
            .take(usize::from(length))
            .ok_or(DnsRefusal::Malformed)?;
        let additional = index >= u32::from(ancount) + u32::from(nscount);
        if additional && rtype == rtype::OPT {
            edns_payload = Some(class.max(CLASSIC_UDP_BYTES as u16));
        }
    }
    Ok(Query {
        id,
        opcode: ((flags >> 11) & 0x0f) as u8,
        question,
        edns_payload,
        question_end,
    })
}

impl Query {
    /// The largest UDP answer the query takes.
    pub fn udp_bound(&self) -> usize {
        self.edns_payload.map_or(CLASSIC_UDP_BYTES, usize::from)
    }

    /// Whether `datagram` is an answer to the query, whose message is `message`: its ID, and its
    /// question where it repeats one. Anybody can send the other datagrams, which end no wait.
    pub fn is_answered_by(&self, message: &[u8], datagram: &[u8]) -> bool {
        let Some((header, rest)) = datagram.split_at_checked(HEADER) else {
            return false;
        };
        let answers = header[..2] == self.id.to_be_bytes() && header[2] & 0x80 != 0;
        let question = &message[HEADER..self.question_end];
        let repeated = rest.get(..question.len());
        answers
            && (header[4..6] == [0, 0]
                || repeated.is_some_and(|repeated| repeated.eq_ignore_ascii_case(question)))
    }
}

/// Whether service data holds an ECH configuration. What cannot be read may hold one.
fn service_has_ech(data: &[u8]) -> bool {
    let mut cursor = Cursor {
        message: data,
        at: 0,
    };
    let Some(_priority) = cursor.u16() else {
        return true;
    };
    // The target name is never compressed.
    loop {
        let Some(length) = cursor.u8() else {
            return true;
        };
        if length == 0 {
            break;
        }
        if length & 0xc0 != 0 || cursor.take(usize::from(length)).is_none() {
            return true;
        }
    }
    while cursor.at < data.len() {
        let (Some(key), Some(length)) = (cursor.u16(), cursor.u16()) else {
            return true;
        };
        if key == SVC_PARAM_ECH {
            return true;
        }
        if cursor.take(usize::from(length)).is_none() {
            return true;
        }
    }
    false
}

/// Parses a response: its header, question and records, and nothing after them. At most
/// [`MAX_ANSWERS`] answers. An address or an alias counts in the Internet class alone.
pub fn parse_response(message: &[u8]) -> Result<Response, DnsRefusal> {
    let mut cursor = Cursor { message, at: 0 };
    let id = cursor.u16().ok_or(DnsRefusal::Malformed)?;
    let flags = cursor.u16().ok_or(DnsRefusal::Malformed)?;
    if flags & 0x8000 == 0 {
        return Err(DnsRefusal::Malformed);
    }
    let counts: Vec<u16> = (0..4).filter_map(|_| cursor.u16()).collect();
    let [qdcount, ancount, nscount, arcount] = counts[..] else {
        return Err(DnsRefusal::Malformed);
    };
    if qdcount > 1 {
        return Err(DnsRefusal::Question);
    }
    if usize::from(ancount) > MAX_ANSWERS {
        return Err(DnsRefusal::Chain);
    }
    let question = if qdcount == 1 {
        Some(question(&mut cursor).ok_or(DnsRefusal::Malformed)?)
    } else {
        None
    };
    let mut answers = Vec::with_capacity(usize::from(ancount));
    let mut addresses = Vec::new();
    let mut ech = false;
    for index in 0..(u32::from(ancount) + u32::from(nscount) + u32::from(arcount)) {
        let name = cursor.name().ok_or(DnsRefusal::Malformed)?;
        let rtype = cursor.u16().ok_or(DnsRefusal::Malformed)?;
        let internet = cursor.u16().ok_or(DnsRefusal::Malformed)? == CLASS_IN;
        let ttl = cursor.u32().ok_or(DnsRefusal::Malformed)?;
        let length = usize::from(cursor.u16().ok_or(DnsRefusal::Malformed)?);
        let start = cursor.at;
        let data = cursor.take(length).ok_or(DnsRefusal::Malformed)?;
        let data = match rtype {
            rtype::A if internet => RecordData::Address(IpAddr::V4(Ipv4Addr::from(
                <[u8; 4]>::try_from(data).map_err(|_| DnsRefusal::Malformed)?,
            ))),
            rtype::AAAA if internet => RecordData::Address(IpAddr::V6(Ipv6Addr::from(
                <[u8; 16]>::try_from(data).map_err(|_| DnsRefusal::Malformed)?,
            ))),
            rtype::CNAME if internet => {
                let (target, end) = read_name(message, start).ok_or(DnsRefusal::Malformed)?;
                if end != start + length {
                    return Err(DnsRefusal::Malformed);
                }
                RecordData::Alias(target)
            }
            rtype::SVCB | rtype::HTTPS if service_has_ech(data) => {
                ech = true;
                RecordData::ServiceWithEch
            }
            _ => RecordData::Other,
        };
        if let RecordData::Address(address) = data {
            addresses.push(address);
        }
        if index < u32::from(ancount) {
            answers.push(Record {
                name,
                rtype,
                ttl,
                data,
            });
        }
    }
    if cursor.at != message.len() {
        return Err(DnsRefusal::Trailing);
    }
    Ok(Response {
        id,
        opcode: ((flags >> 11) & 0x0f) as u8,
        rcode: (flags & 0x0f) as u8,
        truncated: flags & 0x0200 != 0,
        question,
        answers,
        addresses,
        ech,
    })
}

/// Checks that a response answers `query`: the same ID, opcode, question name, type and class.
pub fn check_answers(query: &Query, response: &Response) -> Result<(), DnsRefusal> {
    let same = response.id == query.id
        && response.opcode == query.opcode
        && response.question.as_ref() == Some(&query.question);
    if same {
        Ok(())
    } else {
        Err(DnsRefusal::Mismatch)
    }
}

/// The chain of names from `name` through its aliases, at most [`MAX_ALIASES`]. A cycle is
/// refused, and an owner with two aliases or with an alias and an address: of these the guest may
/// take another than the one that was judged.
pub fn alias_chain(name: &str, answers: &[Record]) -> Result<Vec<String>, DnsRefusal> {
    let mut chain = vec![name.to_owned()];
    loop {
        let current = chain.last().map(String::as_str).unwrap_or_default();
        let mut next: Option<&String> = None;
        let mut has_address = false;
        for record in answers.iter().filter(|record| record.name == current) {
            match &record.data {
                RecordData::Alias(target) if next.is_some_and(|next| next != target) => {
                    return Err(DnsRefusal::Chain);
                }
                RecordData::Alias(target) => next = Some(target),
                RecordData::Address(_) => has_address = true,
                RecordData::ServiceWithEch | RecordData::Other => {}
            }
        }
        let Some(next) = next else { break };
        if has_address || chain.contains(next) || chain.len() > MAX_ALIASES {
            return Err(DnsRefusal::Chain);
        }
        chain.push(next.clone());
    }
    Ok(chain)
}

/// What an answer says of a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chain {
    /// The aliases it goes through, in order.
    pub aliases: Vec<String>,
    /// The addresses at the end of them.
    pub addresses: Vec<IpAddr>,
    /// The smallest TTL of the records that say so; the largest number where none does.
    pub ttl: u32,
}

/// What `answers` say of `name`.
pub fn chain_of(name: &str, answers: &[Record]) -> Result<Chain, DnsRefusal> {
    let mut chain = alias_chain(name, answers)?;
    let mut ttl = u32::MAX;
    let mut addresses = Vec::new();
    for record in answers {
        if !chain.contains(&record.name) {
            continue;
        }
        match record.data {
            RecordData::Address(address) => {
                addresses.push(address);
                ttl = ttl.min(record.ttl);
            }
            RecordData::Alias(_) => ttl = ttl.min(record.ttl),
            RecordData::ServiceWithEch | RecordData::Other => {}
        }
    }
    chain.remove(0);
    Ok(Chain {
        aliases: chain,
        addresses,
        ttl,
    })
}

fn flags_of(message: &[u8]) -> u16 {
    u16::from_be_bytes([message[2], message[3]])
}

/// The answer `query_message` gets when the proxy refuses it: its ID, opcode and question with
/// `REFUSED`.
pub fn refused(query_message: &[u8], query: &Query) -> Vec<u8> {
    header_and_question(query_message, query, rcode::REFUSED)
}

/// A response with the header and question alone: what an inspecting binding answers where the
/// upstream's answer holds an ECH configuration.
pub fn withheld(query_message: &[u8], query: &Query, response: &Response) -> Vec<u8> {
    let mut message = header_and_question(query_message, query, response.rcode);
    // Keep the upstream's flags beside the code: authoritative, recursion available.
    let upstream = (u16::from(response.truncated) << 9) | 0x0080;
    let flags = flags_of(&message) | upstream;
    message[2..4].copy_from_slice(&flags.to_be_bytes());
    message
}

fn header_and_question(query_message: &[u8], query: &Query, code: u8) -> Vec<u8> {
    let mut message = Vec::with_capacity(query.question_end);
    message.extend_from_slice(&query_message[..query.question_end]);
    let request_flags = flags_of(query_message);
    // QR, the query's opcode and RD, the code.
    let flags = 0x8000 | (request_flags & 0x7800) | (request_flags & 0x0100) | u16::from(code);
    message[2..4].copy_from_slice(&flags.to_be_bytes());
    message[4..6].copy_from_slice(&1u16.to_be_bytes());
    message[6..12].fill(0);
    message
}

/// Builds a query of `name` and `qtype` with transaction `id`, for the resolver.
pub fn build_query(id: u16, name: &str, qtype: u16) -> Vec<u8> {
    let mut message = Vec::with_capacity(18 + name.len());
    message.extend_from_slice(&id.to_be_bytes());
    message.extend_from_slice(&0x0100u16.to_be_bytes());
    message.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 0]);
    for label in name.split('.').filter(|label| !label.is_empty()) {
        message.push(label.len() as u8);
        message.extend_from_slice(label.as_bytes());
    }
    message.push(0);
    message.extend_from_slice(&qtype.to_be_bytes());
    message.extend_from_slice(&1u16.to_be_bytes());
    message
}

#[cfg(test)]
#[path = "dns.test.rs"]
mod tests;
