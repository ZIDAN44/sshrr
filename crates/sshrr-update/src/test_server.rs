//! A tiny HTTP server on 127.0.0.1 serving files from memory, for the updater's tests (and the
//! app's): GET with `Range: bytes=<n>-` and `If-None-Match`, nothing else. Not for real use.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// What a path answers.
#[derive(Clone, Debug)]
pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
    pub etag: Option<String>,
    /// Send only this many bytes of the body, then drop the connection (a cut-off download).
    pub cut_at: Option<usize>,
}

impl Reply {
    pub fn ok(body: impl Into<Vec<u8>>) -> Reply {
        Reply { status: 200, body: body.into(), etag: None, cut_at: None }
    }
}

/// A running server; it stops when dropped (its thread ends with the test process).
pub struct Server {
    pub base: String,
    files: Arc<Mutex<HashMap<String, Reply>>>,
    requests: Arc<AtomicUsize>,
    /// The `Range` headers received, in order.
    ranges: Arc<Mutex<Vec<String>>>,
}

impl Server {
    pub fn start() -> std::io::Result<Server> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let base = format!("http://{}/", listener.local_addr()?);
        let files: Arc<Mutex<HashMap<String, Reply>>> = Arc::default();
        let requests = Arc::new(AtomicUsize::new(0));
        let ranges: Arc<Mutex<Vec<String>>> = Arc::default();
        let (f, n, r) = (Arc::clone(&files), Arc::clone(&requests), Arc::clone(&ranges));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                n.fetch_add(1, Ordering::SeqCst);
                let (f, r) = (Arc::clone(&f), Arc::clone(&r));
                std::thread::spawn(move || {
                    let _ = serve(stream, &f, &r);
                });
            }
        });
        Ok(Server { base, files, requests, ranges })
    }

    /// Serve `reply` at `path` (no leading slash).
    pub fn put(&self, path: &str, reply: Reply) {
        self.files.lock().unwrap_or_else(PoisonError::into_inner).insert(format!("/{path}"), reply);
    }

    pub fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }

    pub fn ranges(&self) -> Vec<String> {
        self.ranges.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

fn serve(stream: TcpStream, files: &Mutex<HashMap<String, Reply>>, ranges: &Mutex<Vec<String>>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let path = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let (mut range, mut if_none) = (None, None);
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "range" => range = Some(v.trim().to_owned()),
                "if-none-match" => if_none = Some(v.trim().to_owned()),
                _ => {}
            }
        }
    }
    if let Some(r) = &range {
        ranges.lock().unwrap_or_else(PoisonError::into_inner).push(r.clone());
    }
    let reply = files.lock().unwrap_or_else(PoisonError::into_inner).get(&path).cloned();
    let mut out = stream;
    let Some(reply) = reply else {
        return out.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    };
    if reply.etag.is_some() && reply.etag == if_none {
        return out.write_all(b"HTTP/1.1 304 Not Modified\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    }
    let from = range.as_deref().and_then(|r| r.strip_prefix("bytes=")).and_then(|r| r.trim_end_matches('-').parse::<usize>().ok());
    let total = reply.body.len();
    let (status, body, extra) = match from {
        Some(f) if reply.status == 200 && f < total => (206, &reply.body[f..], format!("Content-Range: bytes {f}-{}/{total}\r\n", total - 1)),
        Some(f) if reply.status == 200 && f >= total => (416, &reply.body[..0], format!("Content-Range: bytes */{total}\r\n")),
        _ => (reply.status, &reply.body[..], String::new()),
    };
    let etag = reply.etag.as_deref().map(|e| format!("ETag: {e}\r\n")).unwrap_or_default();
    write!(out, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n{extra}{etag}Connection: close\r\n\r\n", body.len())?;
    match reply.cut_at {
        Some(n) if n < body.len() => out.write_all(&body[..n]),
        _ => out.write_all(body),
    }
}
