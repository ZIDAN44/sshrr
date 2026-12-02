//! HTTPS requests for the updater: ureq with rustls (ring) and the Mozilla roots. Answers are
//! untrusted: bodies are read up to a cap, and GitHub's feed is only ever reached over HTTPS
//! (redirects included).

use std::io::Read;
use std::time::Duration;

use crate::{Error, Feed, Result};

/// What sshrr calls itself to GitHub, which refuses requests without a User-Agent.
const USER_AGENT: &str = concat!("sshrr/", env!("CARGO_PKG_VERSION"), " (+https://github.com/ZIDAN44/sshrr)");

pub(crate) struct Http {
    agent: ureq::Agent,
}

/// A whole answer read into memory.
pub(crate) struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
    headers: ureq::http::HeaderMap,
}

impl Answer {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
}

/// An answer whose body is read as it comes.
pub(crate) struct Stream {
    pub status: u16,
    headers: ureq::http::HeaderMap,
    pub body: Box<dyn Read + Send>,
}

impl Stream {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
}

impl Http {
    /// A client for `feed`: HTTPS only, unless it's a local copy for testing.
    pub fn for_feed(feed: &Feed) -> Http {
        let config = ureq::Agent::config_builder()
            .https_only(!feed.is_local())
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            .max_redirects(5)
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            // A stalled download ends rather than hangs; the next try carries on from there.
            .timeout_recv_body(Some(Duration::from_secs(30 * 60)))
            .build();
        Http { agent: ureq::Agent::new_with_config(config) }
    }

    /// GET `url` with `headers`, reading at most `max` bytes of body.
    pub fn get(&self, url: &str, headers: &[(&str, &str)], max: u64) -> Result<Answer> {
        let mut req = self.agent.get(url);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let resp = req.call().map_err(network)?;
        let status = resp.status().as_u16();
        let (parts, body) = resp.into_parts();
        let mut out = Vec::new();
        body.into_with_config()
            .limit(max)
            .reader()
            .read_to_end(&mut out)
            .map_err(|e| Error::Network(format!("Reading {} failed: {e}", host(url))))?;
        Ok(Answer { status, body: out, headers: parts.headers })
    }

    /// GET `url`, from byte `from` on when it's above zero, for reading as it comes (at most `max`).
    pub fn stream(&self, url: &str, from: u64, max: u64) -> Result<Stream> {
        let mut req = self.agent.get(url);
        if from > 0 {
            req = req.header("Range", format!("bytes={from}-"));
        }
        let resp = req.call().map_err(network)?;
        let status = resp.status().as_u16();
        let (parts, body) = resp.into_parts();
        Ok(Stream { status, headers: parts.headers, body: Box::new(body.into_with_config().limit(max).reader()) })
    }
}

fn network(e: ureq::Error) -> Error {
    Error::Network(match e {
        ureq::Error::Timeout(_) => "The update server took too long to answer.".into(),
        ureq::Error::RequireHttpsOnly(_) => "The update server tried to switch to an unencrypted address; the update is refused.".into(),
        other => format!("Could not reach the update server: {other}"),
    })
}

/// The host part of `url`, for messages.
pub(crate) fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?']).next().unwrap_or(rest)
}
