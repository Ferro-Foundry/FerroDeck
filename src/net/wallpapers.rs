//! Pure-Rust Reddit wallpaper fetcher (replaces network half of `CustomMedia.java`).

#![allow(dead_code)]

use crate::net::http_get_text_with_headers;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WallpaperEntry {
    pub title: String,
    pub url: String,
    pub width: u32,
    pub height: u32,
}

pub fn fetch_reddit_wallpapers(subreddit: &str, limit: usize) -> Vec<WallpaperEntry> {
    let sub = subreddit.trim().trim_start_matches("r/");
    if sub.is_empty() {
        return Vec::new();
    }
    let url = format!("https://www.reddit.com/r/{sub}/hot.json?limit={}", (limit * 2).min(40));
    let Ok(raw) = http_get_text_with_headers(&url, &[("User-Agent", "FerroDeck/3.0 (Android TV)")]) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else { return Vec::new(); };
    let Some(children) = v.pointer("/data/children").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for c in children {
        let Some(d) = c.get("data") else { continue; };
        if d.get("over_18").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let u = d.get("url").and_then(Value::as_str).unwrap_or("");
        if !(u.ends_with(".jpg") || u.ends_with(".jpeg") || u.ends_with(".png")) {
            continue;
        }
        let w = d.pointer("/preview/images/0/source/width").and_then(Value::as_u64).unwrap_or(0) as u32;
        let h = d.pointer("/preview/images/0/source/height").and_then(Value::as_u64).unwrap_or(0) as u32;
        if w > 0 && h > 0 && w < h {
            continue; // Landscape only for 16:9 TVs
        }
        out.push(WallpaperEntry {
            title: d.get("title").and_then(Value::as_str).unwrap_or("Wallpaper").to_string(),
            url: u.to_string(),
            width: w,
            height: h,
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}
