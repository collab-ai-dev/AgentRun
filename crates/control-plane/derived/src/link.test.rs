use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;
use crate::backend::{DeadlineWrite, DerivedBackend, QuotaAsk};
use crate::config::DerivedConfig;
use crate::redis::RedisBackend;

const DEADLINE: Duration = Duration::from_millis(50);

/// A server that speaks enough of the protocol to be asked the time and for a hash.
#[derive(Debug, Default)]
struct Server {
    connections: AtomicUsize,
    /// Connections up to this one swallow what they get and answer nothing.
    dead_to: AtomicUsize,
    /// Every read of a hash is an error of the server.
    failing: AtomicBool,
    skew_ms: AtomicI64,
    /// Reads of a hash that reached the server.
    reads: AtomicUsize,
}

impl Server {
    async fn start(self: &Arc<Self>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        self.serve_on(listener);
        format!("redis://{address}")
    }

    fn serve_on(self: &Arc<Self>, listener: TcpListener) {
        let this = Arc::clone(self);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let number = this.connections.fetch_add(1, Ordering::SeqCst) + 1;
                tokio::spawn(Arc::clone(&this).serve(stream, number));
            }
        });
    }

    /// Every connection made until now is dead, although no packet says so.
    fn die(&self) {
        let made = self.connections.load(Ordering::SeqCst);
        self.dead_to.store(made, Ordering::SeqCst);
    }

    async fn serve(self: Arc<Self>, mut stream: TcpStream, number: usize) {
        let mut held: VecDeque<u8> = VecDeque::new();
        let mut buffer = [0u8; 4096];
        while let Ok(read @ 1..) = stream.read(&mut buffer).await {
            held.extend(&buffer[..read]);
            while let Some(command) = command(&mut held) {
                if number <= self.dead_to.load(Ordering::SeqCst) {
                    continue;
                }
                let answer = self.answer(&command);
                if stream.write_all(answer.as_bytes()).await.is_err() {
                    return;
                }
            }
        }
    }

    fn answer(&self, command: &[String]) -> String {
        match command[0].as_str() {
            "TIME" => {
                let now = local_now_ms() + self.skew_ms.load(Ordering::SeqCst);
                let (secs, micros) = (now / 1_000, now % 1_000 * 1_000);
                let bulk = |n: i64| format!("${}\r\n{n}\r\n", n.to_string().len());
                format!("*2\r\n{}{}", bulk(secs), bulk(micros))
            }
            "HGETALL" => {
                self.reads.fetch_add(1, Ordering::SeqCst);
                if self.failing.load(Ordering::SeqCst) {
                    "-ERR no\r\n".to_owned()
                } else {
                    "*0\r\n".to_owned()
                }
            }
            _ => "+OK\r\n".to_owned(),
        }
    }
}

/// The next whole command of `held`: an array of bulk strings.
fn command(held: &mut VecDeque<u8>) -> Option<Vec<String>> {
    let bytes = held.make_contiguous();
    let mut at = 0;
    let line = |at: &mut usize| {
        let end = bytes[*at..].windows(2).position(|w| w == b"\r\n")? + *at;
        let text = std::str::from_utf8(&bytes[*at + 1..end]).unwrap();
        *at = end + 2;
        text.parse::<usize>().ok()
    };
    let count = line(&mut at)?;
    let mut words = Vec::new();
    for _ in 0..count {
        let length = line(&mut at)?;
        let word = bytes.get(at..at + length + 2)?;
        words.push(String::from_utf8(word[..length].to_vec()).unwrap());
        at += length + 2;
    }
    held.drain(..at);
    Some(words)
}

fn open(url: &str) -> Arc<RedisBackend> {
    let config = DerivedConfig {
        deadline_ms: DEADLINE.as_millis() as u64,
        ..DerivedConfig::api_server("cp")
    };
    RedisBackend::connect_in_background(url, &config).unwrap()
}

/// Whether `backend` answers a read, and how long it took.
async fn read(backend: &RedisBackend) -> (bool, Duration) {
    let began = Instant::now();
    let answered = backend.read("k", "s").await.is_ok();
    (answered, began.elapsed())
}

async fn answers_within(backend: &RedisBackend, longest: Duration) {
    let began = Instant::now();
    while !read(backend).await.0 {
        assert!(began.elapsed() < longest, "no answer in {longest:?}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn a_connection_that_died_without_a_word_is_replaced() {
    let server = Arc::new(Server::default());
    let backend = open(&server.start().await);
    answers_within(&backend, Duration::from_secs(5)).await;
    server.die();
    assert!(!read(&backend).await.0);
    answers_within(&backend, Duration::from_secs(3)).await;
    assert_eq!(server.connections.load(Ordering::SeqCst), 2);
    assert!(backend.connected());
}

#[tokio::test]
async fn a_silent_server_costs_few_callers_their_deadline() {
    let server = Arc::new(Server::default());
    let backend = open(&server.start().await);
    answers_within(&backend, Duration::from_secs(5)).await;
    // Those to come are dead as well.
    server.dead_to.store(usize::MAX, Ordering::SeqCst);
    let mut waited = 0;
    let began = Instant::now();
    for _ in 0..1_000 {
        let (answered, took) = read(&backend).await;
        assert!(!answered);
        waited += usize::from(took >= DEADLINE / 2);
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    // Five that find the silence, then one in each half second.
    let probes = began.elapsed().as_millis() / PROBE_EVERY.as_millis();
    assert!(
        waited <= SILENT_CALLS as usize + 1 + probes as usize,
        "{waited}"
    );
    assert!(!backend.connected());
    server.dead_to.store(0, Ordering::SeqCst);
    answers_within(&backend, Duration::from_secs(5)).await;
    assert!(backend.connected());
}

/// A replica starts while its Redis is away, and uses it once it is there.
#[tokio::test]
async fn a_server_that_starts_later_is_used_and_nobody_waited_for_it() {
    let place = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = place.local_addr().unwrap();
    drop(place);
    let began = Instant::now();
    let backend = open(&format!("redis://{address}"));
    for _ in 0..20 {
        assert!(!read(&backend).await.0);
    }
    let ask = QuotaAsk {
        ceiling: 10,
        charges: 1,
        returned: 0,
    };
    let write = DeadlineWrite {
        fence: 1,
        over: None,
        set: Vec::new(),
        remove: Vec::new(),
    };
    assert!(backend.quota_acquire("q", ask).await.is_err());
    assert!(backend.write_deadlines("d", &write).await.is_err());
    assert!(backend.read_deadlines("d").await.is_err());
    assert!(!backend.connected());
    assert!(began.elapsed() < DEADLINE * 5, "{:?}", began.elapsed());
    let server = Arc::new(Server::default());
    let listener = TcpListener::bind(address).await.unwrap();
    server.serve_on(listener);
    answers_within(&backend, Duration::from_secs(5)).await;
}

#[test]
fn a_url_that_is_no_server_of_this_kind_is_refused_at_once() {
    let config = DerivedConfig::api_server("cp");
    for url in ["http://127.0.0.1:1/", "127.0.0.1:6379", ""] {
        assert!(
            RedisBackend::connect_in_background(url, &config).is_err(),
            "{url:?}"
        );
    }
}

#[tokio::test]
async fn an_error_of_the_server_is_an_answer() {
    let server = Arc::new(Server::default());
    let backend = open(&server.start().await);
    answers_within(&backend, Duration::from_secs(5)).await;
    server.failing.store(true, Ordering::SeqCst);
    let before = server.reads.load(Ordering::SeqCst);
    for _ in 0..20 {
        assert!(!read(&backend).await.0);
    }
    assert_eq!(server.reads.load(Ordering::SeqCst), before + 20);
    assert!(backend.connected());
}

#[tokio::test]
async fn a_server_whose_clock_is_off_is_not_used() {
    let server = Arc::new(Server::default());
    server.skew_ms.store(3_000, Ordering::SeqCst);
    let backend = open(&server.start().await);
    while server.connections.load(Ordering::SeqCst) < 2 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let (answered, took) = read(&backend).await;
    assert!(!answered && took < DEADLINE, "nobody waits for it");
    assert_eq!(server.reads.load(Ordering::SeqCst), 0);
    server.skew_ms.store(0, Ordering::SeqCst);
    answers_within(&backend, Duration::from_secs(5)).await;
}

#[tokio::test(start_paused = true)]
async fn one_call_in_each_half_second_tries_a_silent_server() {
    let health = Health::new();
    for _ in 1..SILENT_CALLS {
        health.unanswered();
        assert!(health.admits());
    }
    health.unanswered();
    assert!(!health.admits());
    tokio::time::advance(PROBE_EVERY).await;
    assert!(health.admits());
    assert!(!health.admits(), "one is out");
    health.unanswered();
    tokio::time::advance(PROBE_EVERY / 2).await;
    assert!(!health.admits());
    tokio::time::advance(PROBE_EVERY / 2).await;
    assert!(health.admits());
    health.answered();
    assert!(health.admits() && health.admits());
}
