//! Pure-Rust Universal Search & Continue Watching client.
//! Supports JustWatch GraphQL, Stremio Cinemeta, Stremio Cloud, and Nuvio Cloud watch queues.
//! Replaces `Search.java`, `Suggestions.java`, `WatchCloud.java`, `StremioCloud.java`, `NuvioCloud.java`.

#![allow(dead_code)]

use crate::models::{CwJson, SearchOfferJson, SearchTitleJson};
use crate::net::{http_get_text, http_post_json_text, http_post_json_with_headers};
use serde_json::Value;

pub const JW_IMG_BASE: &str = "https://images.justwatch.com";
pub const NUVIO_BASE: &str = "https://api.nuvio.tv";
pub const NUVIO_PUBLIC_KEY: &str = "sb_publishable_1Clq8rlTVACkdcZuqr6_AD__xUUC_EN";

const JW_SEARCH_QUERY: &str = "query S($q: String!, $first: Int!, $country: Country!, $lang: Language!) { popularTitles(country: $country, first: $first, filter: {searchQuery: $q}) { edges { node { objectType content(country: $country, language: $lang) { title originalReleaseYear shortDescription posterUrl(profile: S332, format: JPG) scoring { imdbScore } externalIds { imdbId } } offers(country: $country, platform: WEB) { monetizationType standardWebURL deeplinkURL(platform: ANDROID_TV) package { clearName } } } } } }";

/// Search movies & shows via JustWatch GraphQL, merging Stremio Cinemeta results if empty or supplemental.
pub fn search_titles(query: &str, country: &str, lang: &str) -> Vec<SearchTitleJson> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let cc = if country.len() == 2 { country.to_ascii_uppercase() } else { "IN".into() };
    let l2 = lang.split('-').next().unwrap_or("en");
    let mut results = search_justwatch(q, &cc, l2);
    if results.len() < 4 {
        let mut cm = search_cinemeta(q);
        for item in cm.drain(..) {
            if !results.iter().any(|r| r.title.eq_ignore_ascii_case(&item.title)) {
                results.push(item);
            }
        }
    }
    results.truncate(16);
    results
}

fn search_justwatch(query: &str, country: &str, lang: &str) -> Vec<SearchTitleJson> {
    let body = serde_json::json!({
        "query": JW_SEARCH_QUERY,
        "variables": {
            "q": query,
            "first": 12,
            "country": country,
            "lang": lang,
        }
    })
    .to_string();

    let Ok(raw) = http_post_json_text("https://apis.justwatch.com/graphql", &body) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else { return Vec::new(); };
    let Some(edges) = v.pointer("/data/popularTitles/edges").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for edge in edges {
        let Some(node) = edge.get("node") else { continue; };
        let Some(ct) = node.get("content") else { continue; };
        let title = ct.get("title").and_then(Value::as_str).unwrap_or("").to_string();
        if title.is_empty() {
            continue;
        }
        let kind = if node.get("objectType").and_then(Value::as_str) == Some("SHOW") {
            "SERIES"
        } else {
            "MOVIE"
        };
        let year = ct
            .get("originalReleaseYear")
            .and_then(Value::as_i64)
            .map(|y| y.to_string())
            .unwrap_or_default();
        let overview = ct.get("shortDescription").and_then(Value::as_str).unwrap_or("").to_string();
        let rating = ct
            .pointer("/scoring/imdbScore")
            .and_then(Value::as_f64)
            .map(|r| format!("{r:.1}"))
            .unwrap_or_default();

        let mut offers = Vec::new();
        if let Some(arr) = node.get("offers").and_then(Value::as_array) {
            for off in arr.iter().take(4) {
                let svc = off
                    .pointer("/package/clearName")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .replace(" Free with Ads", "")
                    .replace(" Amazon Channel", "");
                if svc.is_empty() {
                    continue;
                }
                let mon = off.get("monetizationType").and_then(Value::as_str).unwrap_or("");
                let dl = off.get("deeplinkURL").and_then(Value::as_str).unwrap_or("").to_string();
                let web = off.get("standardWebURL").and_then(Value::as_str).unwrap_or("").to_string();
                let pkg = guess_package_for_service(&svc).to_string();
                offers.push(SearchOfferJson {
                    service: svc,
                    pkg,
                    get_pkg: String::new(),
                    deeplink: dl,
                    web,
                    label: mon.to_string(),
                    installed: false,
                });
            }
        }
        if let Some(imdb) = ct.pointer("/externalIds/imdbId").and_then(Value::as_str) {
            if imdb.starts_with("tt") {
                offers.push(SearchOfferJson {
                    service: "Stremio".into(),
                    pkg: "com.stremio.one".into(),
                    get_pkg: String::new(),
                    deeplink: format!("stremio:///detail/{}/{imdb}", if kind == "SERIES" { "series" } else { "movie" }),
                    web: format!("https://www.imdb.com/title/{imdb}/"),
                    label: "Addons".into(),
                    installed: false,
                });
            }
        }

        out.push(SearchTitleJson {
            title,
            kind: kind.into(),
            year,
            overview,
            rating,
            offers,
        });
    }
    out
}

fn search_cinemeta(query: &str) -> Vec<SearchTitleJson> {
    let enc = urlencoding::encode(query);
    let mut out = Vec::new();
    for kind in ["movie", "series"] {
        let url = format!("https://v3-cinemeta.strem.io/catalog/{kind}/top/search={enc}.json");
        let Ok(raw) = http_get_text(&url) else { continue; };
        let Ok(v) = serde_json::from_str::<Value>(&raw) else { continue; };
        let Some(metas) = v.get("metas").and_then(Value::as_array) else { continue; };
        for m in metas.iter().take(6) {
            let id = m.get("id").and_then(Value::as_str).unwrap_or("");
            let title = m.get("name").and_then(Value::as_str).unwrap_or("");
            if !id.starts_with("tt") || title.is_empty() {
                continue;
            }
            let year = m
                .get("releaseInfo")
                .or_else(|| m.get("year"))
                .and_then(Value::as_str)
                .map(|s| s[..s.len().min(4)].to_string())
                .unwrap_or_default();
            out.push(SearchTitleJson {
                title: title.to_string(),
                kind: if kind == "series" { "SERIES".into() } else { "MOVIE".into() },
                year,
                overview: m.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
                rating: m.get("imdbRating").and_then(Value::as_str).unwrap_or("").to_string(),
                offers: vec![SearchOfferJson {
                    service: "Stremio".into(),
                    pkg: "com.stremio.one".into(),
                    get_pkg: String::new(),
                    deeplink: format!("stremio:///detail/{kind}/{id}"),
                    web: format!("https://www.imdb.com/title/{id}/"),
                    label: "STREMIO".into(),
                    installed: false,
                }],
            });
        }
    }
    out
}

/// Start a Stremio device-link QR session (`link.stremio.com/api/v2/create`).
pub fn stremio_create_link() -> Result<(String, String), String> {
    let raw = http_get_text("https://link.stremio.com/api/v2/create?type=Create")?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let code = v.pointer("/result/code").and_then(Value::as_str).ok_or("missing code")?.to_string();
    let link = v
        .pointer("/result/link")
        .and_then(Value::as_str)
        .map(String::from)
        .unwrap_or_else(|| format!("https://link.stremio.com/{code}"));
    Ok((code, link))
}

/// Fetch Stremio Continue Watching items using an existing `auth_key`.
pub fn stremio_continue_watching(auth_key: &str, max_items: usize) -> Vec<CwJson> {
    if auth_key.is_empty() {
        return Vec::new();
    }
    let body = serde_json::json!({
        "authKey": auth_key,
        "collection": "libraryItem",
        "ids": [],
        "all": true,
    })
    .to_string();
    let Ok(raw) = http_post_json_text("https://api.strem.io/api/datastoreGet", &body) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else { return Vec::new(); };
    let Some(items) = v.get("result").and_then(Value::as_array) else { return Vec::new(); };
    let mut out = Vec::new();
    for o in items {
        let removed = o.get("removed").and_then(Value::as_bool).unwrap_or(false);
        let temp = o.get("temp").and_then(Value::as_bool).unwrap_or(false);
        let offset = o.pointer("/state/timeOffset").and_then(Value::as_i64).unwrap_or(0);
        if (removed && !temp) || offset <= 0 {
            continue;
        }
        let id = o.get("_id").and_then(Value::as_str).unwrap_or("");
        let kind = o.get("type").and_then(Value::as_str).unwrap_or("movie");
        if id.is_empty() || kind == "other" || kind == "tv" {
            continue;
        }
        let name = o.get("name").and_then(Value::as_str).unwrap_or("");
        let dur = o.pointer("/state/duration").and_then(Value::as_i64).unwrap_or(0);
        let rem_min = if dur > offset { (dur - offset) / 60_000 } else { 0 };
        out.push(CwJson {
            key: format!("stremio:///detail/{kind}/{id}"),
            title: name.to_string(),
            sub: kind.to_ascii_uppercase(),
            badge: if rem_min > 0 { format!("{rem_min}m left") } else { "STREMIO".into() },
        });
        if out.len() >= max_items {
            break;
        }
    }
    out
}

/// Fetch Nuvio Cloud watch progress using an access token.
pub fn nuvio_continue_watching(access_token: &str, profile_idx: i32, max_items: usize) -> Vec<CwJson> {
    if access_token.is_empty() {
        return Vec::new();
    }
    let url = format!("{NUVIO_BASE}/rest/v1/rpc/sync_pull_watch_progress");
    let bearer = format!("Bearer {access_token}");
    let body = serde_json::json!({ "p_profile_id": profile_idx }).to_string();
    let Ok(raw) = http_post_json_with_headers(
        &url,
        &body,
        &[("apikey", NUVIO_PUBLIC_KEY), ("Authorization", &bearer)],
    ) else {
        return Vec::new();
    };
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&raw) else { return Vec::new(); };
    let mut out = Vec::new();
    for item in arr {
        let cid = item.get("content_id").and_then(Value::as_str).unwrap_or("");
        let ctype = item.get("content_type").and_then(Value::as_str).unwrap_or("movie");
        if cid.is_empty() {
            continue;
        }
        let pos = item.get("position").and_then(Value::as_f64).unwrap_or(0.0);
        let dur = item.get("duration").and_then(Value::as_f64).unwrap_or(1.0).max(1.0);
        if pos / dur >= 0.90 {
            continue;
        }
        out.push(CwJson {
            key: format!("nuvio://detail/{ctype}/{cid}"),
            title: item.get("title").and_then(Value::as_str).unwrap_or(cid).to_string(),
            sub: ctype.to_ascii_uppercase(),
            badge: "NUVIO".into(),
        });
        if out.len() >= max_items {
            break;
        }
    }
    out
}

pub fn guess_package_for_service(service_name: &str) -> &'static str {
    let s = service_name.to_ascii_lowercase();
    if s.contains("netflix") {
        "com.netflix.ninja"
    } else if s.contains("prime") || s.contains("amazon") {
        "com.amazon.amazonvideo.livingroom"
    } else if s.contains("disney") || s.contains("hotstar") {
        "in.startv.hotstar"
    } else if s.contains("apple") {
        "com.apple.atve.androidtv.appletv"
    } else if s.contains("youtube") {
        "com.google.android.youtube.tv"
    } else if s.contains("plex") {
        "com.plexapp.android"
    } else if s.contains("stremio") {
        "com.stremio.one"
    } else if s.contains("max") || s.contains("hbo") {
        "com.wbd.stream"
    } else if s.contains("jiocinema") {
        "com.jio.media.ondemand"
    } else {
        ""
    }
}
