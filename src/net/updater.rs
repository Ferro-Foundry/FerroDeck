//! Pure-Rust GitHub Releases AppUpdater (replaces `AppUpdater.java`, 74 KB).

#![allow(dead_code)]

use crate::models::UpdateResultJson;
use crate::net::{http_get_bytes, http_get_text_with_headers};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub const GITHUB_API_LATEST: &str =
    "https://api.github.com/repos/ferro-foundry/ferrodeck/releases/latest";
pub const GITHUB_FALLBACK_APK: &str =
    "https://github.com/ferro-foundry/ferrodeck/releases/latest/download/ferrodeck.apk";

pub fn clean_version(v: &str) -> String {
    v.trim().trim_start_matches(['v', 'V']).trim().to_string()
}

pub fn is_newer_version(current: &str, remote: &str) -> bool {
    let parse = |s: &str| -> Vec<u32> {
        clean_version(s)
            .split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse::<u32>().ok())
            .collect()
    };
    let c = parse(current);
    let r = parse(remote);
    if r.is_empty() {
        return false;
    }
    for i in 0..c.len().max(r.len()) {
        let cv = c.get(i).copied().unwrap_or(0);
        let rv = r.get(i).copied().unwrap_or(0);
        if rv > cv {
            return true;
        }
        if rv < cv {
            return false;
        }
    }
    false
}

pub fn check_latest(current_version: &str) -> UpdateResultJson {
    let raw = match http_get_text_with_headers(
        GITHUB_API_LATEST,
        &[
            ("Accept", "application/vnd.github+json"),
            ("User-Agent", "FerroDeck-Updater/3.0"),
        ],
    ) {
        Ok(s) => s,
        Err(e) => {
            return UpdateResultJson {
                success: false,
                current: current_version.into(),
                latest: String::new(),
                available: false,
                changelog: String::new(),
                download_url: String::new(),
                error: e,
            };
        }
    };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else {
        return UpdateResultJson {
            success: false,
            current: current_version.into(),
            error: "Invalid release metadata".into(),
            ..Default::default()
        };
    };
    let tag = v
        .get("tag_name")
        .or_else(|| v.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let latest = clean_version(tag);
    let changelog = v.get("body").and_then(Value::as_str).unwrap_or("").to_string();
    let mut apk_url = GITHUB_FALLBACK_APK.to_string();
    if let Some(assets) = v.get("assets").and_then(Value::as_array) {
        for a in assets {
            let name = a.get("name").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
            let dl = a.get("browser_download_url").and_then(Value::as_str).unwrap_or("");
            if name.ends_with(".apk") && !dl.is_empty() {
                apk_url = dl.to_string();
                break;
            }
        }
    }
    UpdateResultJson {
        success: true,
        current: clean_version(current_version),
        available: is_newer_version(current_version, &latest),
        latest,
        changelog,
        download_url: apk_url,
        error: String::new(),
    }
}

pub fn download_apk(url: &str, dest_dir: &Path, version: &str) -> Result<PathBuf, String> {
    let bytes = http_get_bytes(url, 80 * 1024 * 1024)?;
    if bytes.len() < 4 || &bytes[0..2] != b"PK" {
        return Err("Downloaded file is not a valid APK".into());
    }
    let _ = fs::create_dir_all(dest_dir);
    let safe_ver = clean_version(version)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
        .collect::<String>();
    let name = format!(
        "FerroDeck-{}.apk",
        if safe_ver.is_empty() { "latest" } else { &safe_ver }
    );
    let path = dest_dir.join(name);
    fs::write(&path, &bytes).map_err(|e| format!("write apk: {e}"))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_compare() {
        assert!(is_newer_version("2.3.0", "v3.0.0"));
        assert!(!is_newer_version("3.0.0", "3.0.0"));
        assert!(!is_newer_version("3.1.0", "3.0.9"));
    }
}
