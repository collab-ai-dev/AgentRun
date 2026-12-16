//! A bare HTTP/1.1 client over connections the burst opens before it starts: each connection is
//! kept alive and carries one exchange at a time.

use std::net::SocketAddr;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

/// The largest answer read.
const MAX_ANSWER: usize = 64 << 20;

/// One kept-alive connection.
#[derive(Debug)]
pub struct Conn {
    stream: TcpStream,
    address: SocketAddr,
    /// Bytes read past the last answer.
    left: Vec<u8>,
}

/// An answer: its status and body.
#[derive(Clone, Debug)]
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Answer {
    /// The body as JSON, or null.
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// The body as text.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// Whether the status is 2xx.
    pub const fn ok(&self) -> bool {
        self.status >= 200 && self.status < 300
    }
}

impl Conn {
    /// Opens a connection to `address`, with no delay on small writes.
    pub async fn open(address: SocketAddr) -> std::io::Result<Conn> {
        let stream = TcpStream::connect(address).await?;
        stream.set_nodelay(true)?;
        Ok(Conn {
            stream,
            address,
            left: Vec::new(),
        })
    }

    /// One exchange: `method path` under `token` with `body` as JSON.
    pub async fn exchange(
        &mut self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<&[u8]>,
    ) -> Result<Answer, String> {
        let mut head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: keep-alive\r\n",
            self.address
        );
        if let Some(token) = token {
            head.push_str(&format!("Authorization: Bearer {token}\r\n"));
        }
        if let Some(body) = body {
            head.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                body.len()
            ));
        } else if method != "GET" {
            head.push_str("Content-Length: 0\r\n");
        }
        head.push_str("\r\n");
        let mut request = head.into_bytes();
        if let Some(body) = body {
            request.extend_from_slice(body);
        }
        self.stream
            .write_all(&request)
            .await
            .map_err(|error| format!("send: {error}"))?;
        self.read_answer().await
    }

    async fn fill(&mut self) -> Result<(), String> {
        let mut chunk = [0u8; 16 << 10];
        let read = self
            .stream
            .read(&mut chunk)
            .await
            .map_err(|error| format!("read: {error}"))?;
        if read == 0 {
            return Err("the connection closed before the answer ended".to_owned());
        }
        if self.left.len() + read > MAX_ANSWER {
            return Err("the answer is larger than the bench reads".to_owned());
        }
        self.left.extend_from_slice(&chunk[..read]);
        Ok(())
    }

    async fn read_answer(&mut self) -> Result<Answer, String> {
        let end = loop {
            if let Some(end) = self
                .left
                .windows(4)
                .position(|window| window == b"\r\n\r\n")
            {
                break end;
            }
            self.fill().await?;
        };
        let head = std::str::from_utf8(&self.left[..end])
            .map_err(|_| "the headers are not text".to_owned())?
            .to_owned();
        self.left.drain(..end + 4);
        let mut lines = head.split("\r\n");
        let status = lines
            .next()
            .and_then(|line| line.split(' ').nth(1))
            .and_then(|code| code.parse::<u16>().ok())
            .ok_or("the answer has no status")?;
        let mut length = None;
        let mut chunked = false;
        for line in lines {
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            if name.eq_ignore_ascii_case("content-length") {
                length = value.parse::<usize>().ok();
            } else if name.eq_ignore_ascii_case("transfer-encoding")
                && value.eq_ignore_ascii_case("chunked")
            {
                chunked = true;
            }
        }
        let body = if chunked {
            self.read_chunked().await?
        } else {
            let length = length.unwrap_or(0);
            while self.left.len() < length {
                self.fill().await?;
            }
            self.left.drain(..length).collect()
        };
        Ok(Answer { status, body })
    }

    async fn read_chunked(&mut self) -> Result<Vec<u8>, String> {
        let mut body = Vec::new();
        loop {
            let line_end = loop {
                if let Some(end) = self.left.windows(2).position(|window| window == b"\r\n") {
                    break end;
                }
                self.fill().await?;
            };
            let size_text = std::str::from_utf8(&self.left[..line_end])
                .map_err(|_| "a chunk size is not text".to_owned())?;
            let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
                .map_err(|_| format!("a chunk size `{size_text}` is not hex"))?;
            self.left.drain(..line_end + 2);
            while self.left.len() < size + 2 {
                self.fill().await?;
            }
            body.extend(self.left.drain(..size));
            self.left.drain(..2);
            if size == 0 {
                return Ok(body);
            }
        }
    }
}

/// One exchange on a connection of its own, bounded by `within`.
pub async fn once(
    address: SocketAddr,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&Value>,
    within: Duration,
) -> Result<Answer, String> {
    let bytes = body
        .map(serde_json::to_vec)
        .transpose()
        .map_err(|error| error.to_string())?;
    let exchange = async {
        let mut conn = Conn::open(address)
            .await
            .map_err(|error| format!("connect to {address}: {error}"))?;
        conn.exchange(method, path, token, bytes.as_deref()).await
    };
    tokio::time::timeout(within, exchange).await.map_err(|_| {
        format!(
            "{method} {path} at {address} took more than {} s",
            within.as_secs()
        )
    })?
}

#[cfg(test)]
#[path = "http.test.rs"]
mod tests;
