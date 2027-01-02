//! r2.ways-to-a-port: one list of exchanges with a guest's port over each way to it, answered the
//! same over all: the node's own ingress alone, the public ingress before it in cleartext, and the
//! public ingress before it over TLS, which is HTTP/2. The guest's port is a service of this
//! process, which says what it was sent and answers as a guest's own would.

use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use agentrun_dp_ingress::CAPABILITY_HEADER;
use agentrun_sdk::models::PauseRequest;
use agentrun_sdk::{Client, SandboxId};
use agentrun_ticket::{
    FORWARDED_AT_HEADER, FORWARDED_FOR_HEADER, FORWARDED_PROTO_HEADER, FORWARDED_SIGNATURE_HEADER,
    ForwardedMetadata, ForwardedScheme, ForwardingKey, now_secs,
};
use serde_json::json;
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader,
};
use tokio::net::{TcpListener, TcpStream};

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::node::FORWARDING_KEY;
use crate::public::Ingress;
use crate::runner::Outcome;
use crate::steps::{Ctx, boot_request, id_of, model, state};

/// A body above each window between a client and a guest together.
const BODY: usize = 6 << 20;
/// How long an end lets a body wait, so that what is between the ends fills.
const WAIT: Duration = Duration::from_millis(300);
/// The longest one exchange takes.
const BOUND: Duration = Duration::from_secs(60);
const HOST: &str = "ingress.localhost";
/// What a client claims of itself or says to its own connection only: no guest hears it.
const NOT_FOR_THE_GUEST: [(&str, &str); 6] = [
    ("authorization", "Bearer the-clients"),
    ("cookie", "session=the-clients"),
    ("x-real-ip", "203.0.113.9"),
    ("x-forwarded-for", "203.0.113.9"),
    ("connection", "close, x-this-hop"),
    ("x-this-hop", "1"),
];
/// A name of the platform's own, which the public ingress takes away: who stands in its place
/// writes none.
const CLAIMED: (&str, &str) = ("x-agentrun-tenant", "another");
/// The cookie in which the public ingress gives a browser its ticket.
const OWN_COOKIE: &str = "__Secure-agentrun-cap=";
/// The field by which the public ingress tells both ends the request's ID: the owner alone has none
/// to tell.
const OWN_FIELD: &str = "x-agentrun-request-id";
/// What a guest says that is not for its client.
const NOT_FOR_THE_CLIENT: [(&str, &str); 4] = [
    ("set-cookie", "session=the-guests"),
    ("x-agentrun-owner-not-here", "1"),
    ("connection", "x-this-hop"),
    ("x-this-hop", "1"),
];

/// The exchanges and what each comes to.
const EXCHANGES: [(&str, &str); 6] = [
    ("heads", "200 /heads kept, kept"),
    ("a long upload", "200 whole"),
    ("a long download", "200 whole"),
    ("a refusal before the body", "413 too long"),
    ("a half-close", "101 4 bytes, then the end"),
    ("a paused sandbox", "200 running"),
];

/// The bytes of a long body.
fn long_body() -> Vec<u8> {
    (0..BODY).map(|at| (at % 251) as u8).collect()
}

/// The head of a message, as it came.
struct Head {
    first: String,
    fields: Vec<(String, String)>,
}

impl Head {
    async fn read(stream: &mut (impl AsyncBufRead + Unpin)) -> io::Result<Head> {
        let mut first = None;
        let mut fields = Vec::new();
        loop {
            let mut line = String::new();
            if stream.read_line(&mut line).await? == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let line = line.trim_end();
            if first.is_none() {
                first = Some(line.to_owned());
            } else if let Some((name, value)) = line.split_once(':') {
                fields.push((name.to_ascii_lowercase(), value.trim().to_owned()));
            } else {
                break;
            }
        }
        Ok(Head {
            first: first.unwrap_or_default(),
            fields,
        })
    }

    fn get(&self, name: &str) -> Option<&str> {
        let (_, value) = self.fields.iter().find(|(field, _)| field == name)?;
        Some(value)
    }

    /// The word of the first line that says what is asked for, or how it is answered.
    fn word(&self) -> &str {
        self.first.split(' ').nth(1).unwrap_or_default()
    }

    /// The names of the fields, in order, without what is the public ingress's own.
    fn names(&self) -> String {
        let told = self.fields.iter();
        let mut names: Vec<&str> = told
            .filter(|(name, value)| match name.as_str() {
                "set-cookie" => !value.starts_with(OWN_COOKIE),
                name => name != OWN_FIELD,
            })
            .map(|(name, _)| name.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        names.join(" ")
    }

    /// Reads the body that follows.
    async fn body(&self, stream: &mut (impl AsyncBufRead + Unpin)) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        if let Some(length) = self.get("content-length") {
            let length: u64 = length.parse().map_err(io::Error::other)?;
            let mut limited = (&mut *stream).take(length);
            limited.read_to_end(&mut bytes).await?;
            if bytes.len() as u64 != length {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        } else if self.get("transfer-encoding").is_some() {
            loop {
                let mut size = String::new();
                stream.read_line(&mut size).await?;
                let size = u64::from_str_radix(size.trim(), 16).map_err(io::Error::other)?;
                let mut limited = (&mut *stream).take(size);
                limited.read_to_end(&mut bytes).await?;
                stream.read_line(&mut String::new()).await?;
                if size == 0 {
                    break;
                }
            }
        }
        Ok(bytes)
    }
}

/// Writes an answer of the guest's service with `fields` and `body`.
async fn answer(
    stream: &mut BufReader<TcpStream>,
    status: &str,
    fields: &[(&str, &str)],
    body: &[u8],
) -> io::Result<()> {
    let mut head = format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\n", body.len());
    for (name, value) in fields {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

/// One connection of the guest's service.
async fn serve(stream: TcpStream) -> io::Result<()> {
    let mut stream = BufReader::new(stream);
    loop {
        let head = Head::read(&mut stream).await?;
        match head.word() {
            "/heads" => {
                let kept = head.get("x-kept").unwrap_or("lost");
                let heard = format!("{} {kept}\n{}", head.word(), head.names());
                let mut fields = NOT_FOR_THE_CLIENT.to_vec();
                fields.push(("x-kept", "kept"));
                answer(&mut stream, "200 OK", &fields, heard.as_bytes()).await?;
            }
            "/upload" => {
                tokio::time::sleep(WAIT).await;
                let is_whole = head.body(&mut stream).await? == long_body();
                let said: &[u8] = if is_whole { b"whole" } else { b"broken" };
                answer(&mut stream, "200 OK", &[], said).await?;
            }
            "/download" => answer(&mut stream, "200 OK", &[], &long_body()).await?,
            // Said with the head read and the body not, and nothing is read after it.
            "/refuse" => {
                let status = "413 Content Too Large";
                answer(&mut stream, status, &[("connection", "close")], b"too long").await?;
                tokio::time::sleep(4 * WAIT).await;
                return Ok(());
            }
            "/talk" => {
                // Nothing between the ends judges the value, only that there is one.
                let head = "HTTP/1.1 101 Switching Protocols\r\nconnection: upgrade\r\nupgrade: websocket\r\nsec-websocket-accept: said\r\n\r\n";
                stream.write_all(head.as_bytes()).await?;
                // To the client's end, then an answer to it.
                let mut heard = Vec::new();
                stream.read_to_end(&mut heard).await?;
                tokio::time::sleep(WAIT).await;
                let said = format!("{} bytes", heard.len());
                stream.write_all(said.as_bytes()).await?;
                return stream.shutdown().await;
            }
            _ => answer(&mut stream, "404 Not Found", &[], b"").await?,
        }
    }
}

/// A way to the port of a guest.
struct Way<'a> {
    name: &'static str,
    client: &'a Client,
    sandbox: SandboxId,
    port: u16,
    address: SocketAddr,
    /// What the public ingress seals its requests with, where the client is in its place.
    sealed: Option<ForwardingKey>,
}

impl Way<'_> {
    /// The head of a request for `path`, as the one who stands at this end of the way writes it.
    async fn head(
        &self,
        method: &str,
        path: &str,
        fields: &[(&str, &str)],
    ) -> Result<String, String> {
        let (id, port) = (self.sandbox.to_string(), self.port);
        let request = model(json!({"port": port, "ttl_secs": 600}))?;
        let issued = self.client.issue_ingress_ticket(&self.sandbox, &request);
        let ticket = issued.await.ctx("an ingress ticket")?.ticket;
        let mut head = match &self.sealed {
            None => {
                format!(
                    "{method} /sandbox/{id}/{port}{path}?cap={ticket} HTTP/1.1\r\nhost: {HOST}\r\n"
                )
            }
            Some(key) => {
                let (at, client) = (now_secs(), "127.0.0.1");
                let signature = ForwardedMetadata {
                    at,
                    client,
                    scheme: ForwardedScheme::Http,
                    sandbox_id: &id,
                    port,
                    method,
                    path,
                    host: HOST,
                    ticket: &ticket,
                }
                .sign(key);
                format!(
                    "{method} /internal/v1/ingress/{id}/{port}{path} HTTP/1.1\r\nhost: {HOST}\r\n\
                     {CAPABILITY_HEADER}: {ticket}\r\n{FORWARDED_FOR_HEADER}: {client}\r\n\
                     {FORWARDED_PROTO_HEADER}: http\r\n{FORWARDED_AT_HEADER}: {at}\r\n\
                     {FORWARDED_SIGNATURE_HEADER}: {signature}\r\n"
                )
            }
        };
        for (name, value) in fields {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        Ok(head)
    }

    /// Sends a request with `body`, and answers its answer: the head and the body, which is not
    /// read for a while. A body that the other side stopped taking is no failure.
    async fn ask(
        &self,
        method: &str,
        path: &str,
        fields: &[(&str, &str)],
        body: &[u8],
    ) -> Result<(Head, Vec<u8>), String> {
        let length = body.len().to_string();
        let mut fields = fields.to_vec();
        if !body.is_empty() {
            fields.push(("content-length", &length));
        }
        let head = self.head(method, path, &fields).await?;
        let stream = TcpStream::connect(self.address).await.ctx("dial")?;
        let (reader, mut writer) = stream.into_split();
        let send = async {
            let _ = writer.write_all(head.as_bytes()).await;
            let _ = writer.write_all(body).await;
            // The connection stays whole until its answer is read.
            std::future::pending::<()>().await;
        };
        let read = async {
            let mut reader = BufReader::new(reader);
            let head = Head::read(&mut reader).await.ctx("the answer's head")?;
            tokio::time::sleep(WAIT).await;
            let body = head.body(&mut reader).await.ctx("the answer's body")?;
            Ok::<_, String>((head, body))
        };
        tokio::select! {
            answered = read => answered,
            () = send => Err("the request ended".to_owned()),
        }
    }

    /// Runs one exchange of the list: what it came to, and what the guest and the client heard,
    /// which each way has to have alike.
    async fn exchange(&self, name: &str) -> Result<(String, String), String> {
        let text = |body: &[u8]| String::from_utf8_lossy(body).into_owned();
        let mut heard = String::new();
        let came_to = match name {
            "heads" => {
                let mut fields = NOT_FOR_THE_GUEST.to_vec();
                fields.push(("x-kept", "kept"));
                if self.sealed.is_none() {
                    fields.push(CLAIMED);
                }
                let (head, body) = self.ask("GET", "/heads", &fields, b"").await?;
                let body = text(&body);
                let (line, guests) = body.split_once('\n').unwrap_or((&body, ""));
                heard = format!("the guest: {guests}; the client: {}", head.names());
                let told = |names: &str, one: &(&str, &str)| names.split(' ').any(|n| n == one.0);
                for field in NOT_FOR_THE_GUEST.iter().chain([&CLAIMED]) {
                    // These two the owner writes itself, from what the public ingress sealed.
                    let is_written =
                        matches!(field.0, "x-forwarded-for" | "x-real-ip" | "connection");
                    ensure!(
                        is_written || !told(guests, field),
                        "the guest was told {}: {guests}",
                        field.0
                    );
                }
                for field in &NOT_FOR_THE_CLIENT {
                    ensure!(
                        field.0 == "connection" || !told(&head.names(), field),
                        "the client was told {}: {}",
                        field.0,
                        head.names()
                    );
                }
                let kept = head.get("x-kept").unwrap_or("lost");
                format!("{} {line}, {kept}", head.word())
            }
            "a long upload" => {
                let (head, body) = self.ask("POST", "/upload", &[], &long_body()).await?;
                format!("{} {}", head.word(), text(&body))
            }
            "a long download" => {
                let (head, body) = self.ask("GET", "/download", &[], b"").await?;
                let is_whole = body == long_body();
                format!(
                    "{} {}",
                    head.word(),
                    if is_whole { "whole" } else { "broken" }
                )
            }
            "a refusal before the body" => {
                let (head, body) = self.ask("POST", "/refuse", &[], &long_body()).await?;
                format!("{} {}", head.word(), text(&body))
            }
            "a half-close" => {
                let fields = [
                    ("connection", "upgrade"),
                    ("upgrade", "websocket"),
                    ("sec-websocket-version", "13"),
                    ("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ=="),
                ];
                let head = self.head("GET", "/talk", &fields).await?;
                let stream = TcpStream::connect(self.address).await.ctx("dial")?;
                let mut stream = BufReader::new(stream);
                stream.write_all(head.as_bytes()).await.ctx("a handshake")?;
                let head = Head::read(&mut stream).await.ctx("a handshake's answer")?;
                stream.write_all(b"said").await.ctx("the client's words")?;
                stream.shutdown().await.ctx("the client's end")?;
                let mut said = Vec::new();
                let read = stream.read_to_end(&mut said).await;
                read.ctx("what the guest says after the client's end")?;
                format!("{} {}, then the end", head.word(), text(&said))
            }
            "a paused sandbox" => {
                let pause = model::<PauseRequest>(json!({}))?;
                let paused = self.client.pause_sandbox(&self.sandbox, &pause).await;
                paused.ctx("pause")?;
                let (head, _) = self.ask("GET", "/heads", &[], b"").await?;
                let read = self.client.get_sandbox(&self.sandbox).await.ctx("get")?;
                format!("{} {}", head.word(), state(&read))
            }
            other => return Err(format!("no such exchange: {other}")),
        };
        Ok((came_to, heard))
    }
}

pub fn ways_to_a_port() -> Outcome {
    crate::real::needs_sim("the guest's port is a service of this process")?;
    let mut faults = Vec::new();
    let mut heard_first: Option<(&str, Vec<String>)> = None;
    for owner_tls in [false, true] {
        let cell = Cell::new(&CellSetup {
            owner_tls,
            ..CellSetup::default()
        })?;
        let ingress = Ingress::start(&cell, "sdk.localhost")?;
        let client = cell.client(0)?;
        cell.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.ctx("a service")?;
            let port = listener.local_addr().ctx("the service's address")?.port();
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(serve(stream));
                }
            });
            let created = client
                .create_sandbox(&boot_request()?)
                .await
                .ctx("a boot")?;
            let way = |name, address, sealed| -> Result<Way<'_>, String> {
                Ok(Way {
                    name,
                    client: &client,
                    sandbox: id_of(&created)?,
                    port,
                    address,
                    sealed,
                })
            };
            let ways = if owner_tls {
                vec![way("both over TLS", ingress.address, None)?]
            } else {
                let key = ForwardingKey::from_key_text(FORWARDING_KEY).ctx("the sealing key")?;
                vec![
                    way("the owner alone", cell.nodes[0].data, Some(key))?,
                    way("both in cleartext", ingress.address, None)?,
                ]
            };
            for way in ways {
                let mut heard = Vec::new();
                for (name, expected) in EXCHANGES {
                    let ended = tokio::time::timeout(BOUND, way.exchange(name)).await;
                    match ended.unwrap_or_else(|_| Err(format!("not within {BOUND:?}"))) {
                        Ok((came_to, told)) => {
                            heard.push(told);
                            if came_to != expected {
                                faults.push(format!("{}, {name}: {came_to}", way.name));
                            }
                        }
                        Err(error) => faults.push(format!("{}, {name}: {error}", way.name)),
                    }
                }
                match &heard_first {
                    None => heard_first = Some((way.name, heard)),
                    Some((first, alike)) if *alike != heard => faults.push(format!(
                        "{first} and {} are not told alike: {alike:?} and {heard:?}",
                        way.name
                    )),
                    Some(_) => {}
                }
            }
            Ok::<_, String>(())
        })?;
    }
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
