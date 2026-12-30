//! Pure-Rust networking layer using blocking `ureq` + `rustls` on a bounded 3-thread worker pool.
//! Zero Tokio runtime bloat — tuned for 900 MB RAM Android TV STBs.

#![allow(dead_code)]

pub mod dashboard;
pub mod qa;
pub mod search;
pub mod updater;
pub mod wallpapers;
pub mod weather;

use once_cell::sync::Lazy;
use serde::de::DeserializeOwned;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub const USER_AGENT: &str = "FerroDeck/3.0 (Android TV Launcher; Rust/Slint)";

static AGENT: Lazy<ureq::Agent> = Lazy::new(|| {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(7))
        .timeout_read(Duration::from_secs(10))
        .timeout_write(Duration::from_secs(7))
        .user_agent(USER_AGENT)
        .build()
});

type Job = Box<dyn FnOnce() + Send + 'static>;

/// Fixed 3-thread bounded worker pool so background HTTP never explodes thread stacks on STBs.
pub struct NetPool {
    tx: Sender<Job>,
}

impl NetPool {
    fn new(workers: usize) -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        for i in 0..workers {
            let rx_c = Arc::clone(&rx);
            let _ = thread::Builder::new()
                .name(format!("fd-net-{i}"))
                .spawn(move || loop {
                    let job = match rx_c.lock() {
                        Ok(g) => g.recv().ok(),
                        Err(_) => None,
                    };
                    match job {
                        Some(f) => f(),
                        None => break,
                    }
                });
        }
        Self { tx }
    }

    pub fn spawn<F: FnOnce() + Send + 'static>(&self, f: F) {
        let _ = self.tx.send(Box::new(f));
    }
}

pub static NET_POOL: Lazy<NetPool> = Lazy::new(|| NetPool::new(3));

pub fn http_get_text(url: &str) -> Result<String, String> {
    let resp = AGENT
        .get(url)
        .set("Accept", "application/json, text/xml, application/xml, text/plain, */*")
        .call()
        .map_err(|e| format!("GET {url}: {e}"))?;
    resp.into_string().map_err(|e| format!("read {url}: {e}"))
}

pub fn http_get_json<T: DeserializeOwned>(url: &str) -> Result<T, String> {
    let text = http_get_text(url)?;
    serde_json::from_str(&text).map_err(|e| format!("json {url}: {e}"))
}

pub fn http_post_json_text(url: &str, body_json: &str) -> Result<String, String> {
    let resp = AGENT
        .post(url)
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .send_string(body_json)
        .map_err(|e| format!("POST {url}: {e}"))?;
    resp.into_string().map_err(|e| format!("read {url}: {e}"))
}

pub fn http_get_bytes(url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let resp = AGENT
        .get(url)
        .call()
        .map_err(|e| format!("GET bytes {url}: {e}"))?;
    let mut reader = resp.into_reader().take(max_bytes as u64);
    let mut buf = Vec::new();
    reader
        .read_to_end(&mut buf)
        .map_err(|e| format!("read bytes {url}: {e}"))?;
    Ok(buf)
}

pub fn http_get_text_with_headers(url: &str, headers: &[(&str, &str)]) -> Result<String, String> {
    let mut req = AGENT.get(url);
    for (k, v) in headers {
        req = req.set(k, v);
    }
    let resp = req.call().map_err(|e| format!("GET {url}: {e}"))?;
    resp.into_string().map_err(|e| format!("read {url}: {e}"))
}

pub fn http_post_json_with_headers(
    url: &str,
    body_json: &str,
    headers: &[(&str, &str)],
) -> Result<String, String> {
    let mut req = AGENT.post(url).set("Content-Type", "application/json");
    for (k, v) in headers {
        req = req.set(k, v);
    }
    let resp = req
        .send_string(body_json)
        .map_err(|e| format!("POST {url}: {e}"))?;
    resp.into_string().map_err(|e| format!("read {url}: {e}"))
}
