//! Pure-Rust Dashboard fetcher for all 11 Nothing OS bento widgets.
//! Replaces `HomeDashboard.java` (53 KB), `News.java` (14 KB), and `NowInCinemas.java` (31 KB).

#![allow(dead_code)]

use crate::models::{DetailPayload, DetailRowJson, WidgetJson};
use crate::net::http_get_text;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const ALL_WIDGET_IDS: &[(&str, &str)] = &[
    ("weather", "Weather"),
    ("prayer", "Prayer Times"),
    ("football", "Live Football"),
    ("cricket", "Live Cricket"),
    ("cleanup", "System & RAM Health"),
    ("calendar", "Calendar"),
    ("notes", "Shared Notes"),
    ("news", "Live News RSS"),
    ("releases", "Latest Releases"),
    ("top_media", "Top Media"),
    ("cinemas", "Now in Cinemas"),
];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PrayerTimes {
    pub city: String,
    pub fajr: String,
    pub sunrise: String,
    pub dhuhr: String,
    pub asr: String,
    pub maghrib: String,
    pub isha: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SportsMatch {
    pub league: String,
    pub home: String,
    pub away: String,
    pub score_home: String,
    pub score_away: String,
    pub status: String,
    pub live: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct NewsHeadline {
    pub title: String,
    pub source: String,
    pub link: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MediaEntry {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub year: String,
    pub rating: String,
}

#[derive(Clone, Debug, Default)]
pub struct DashboardSnapshot {
    pub prayer: PrayerTimes,
    pub football: Vec<SportsMatch>,
    pub cricket: Vec<SportsMatch>,
    pub news: Vec<NewsHeadline>,
    pub top_media: Vec<MediaEntry>,
    pub releases: Vec<MediaEntry>,
    pub cinemas: Vec<MediaEntry>,
}

/// Fetch Aladhan prayer times for coordinates & calculation method (2=ISNA, 3=MWL, 4=Umm Al-Qura, etc.).
pub fn fetch_prayer_times(lat: f64, lon: f64, method: u32, city: &str) -> Result<PrayerTimes, String> {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let url = format!(
        "https://api.aladhan.com/v1/timings/{ts}?latitude={lat:.4}&longitude={lon:.4}&method={method}"
    );
    let raw = http_get_text(&url)?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| format!("aladhan json: {e}"))?;
    let t = v.pointer("/data/timings").ok_or("missing timings")?;
    let trim = |k: &str| -> String {
        t.get(k)
            .and_then(Value::as_str)
            .unwrap_or("00:00")
            .split_whitespace()
            .next()
            .unwrap_or("00:00")
            .to_string()
    };
    Ok(PrayerTimes {
        city: city.to_string(),
        fajr: trim("Fajr"),
        sunrise: trim("Sunrise"),
        dhuhr: trim("Dhuhr"),
        asr: trim("Asr"),
        maghrib: trim("Maghrib"),
        isha: trim("Isha"),
    })
}

/// Fetch live & upcoming Football scores from ESPN public scoreboard API.
pub fn fetch_football(league: &str) -> Vec<SportsMatch> {
    let codes: &[&str] = match league {
        "" | "all" => &["uefa.champions", "eng.1", "esp.1", "ger.1", "ita.1"],
        other => &[other],
    };
    let mut out = Vec::new();
    for code in codes {
        let url = format!("https://site.api.espn.com/apis/site/v2/sports/soccer/{code}/scoreboard");
        if let Ok(raw) = http_get_text(&url) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                parse_espn_events(&v, code, &mut out, 16);
            }
        }
    }
    out.sort_by_key(|m| if m.live { 0 } else { 1 });
    out
}

/// Fetch live Cricket scores from ESPN public scoreboard API.
pub fn fetch_cricket() -> Vec<SportsMatch> {
    let urls = [
        "https://site.api.espn.com/apis/site/v2/sports/cricket/8676/scoreboard",
        "https://site.api.espn.com/apis/site/v2/sports/cricket/8048/scoreboard",
        "https://site.api.espn.com/apis/site/v2/sports/cricket/all/scoreboard",
    ];
    let mut out = Vec::new();
    for url in urls {
        if let Ok(raw) = http_get_text(url) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                parse_espn_events(&v, "ICC", &mut out, 12);
                if !out.is_empty() {
                    break;
                }
            }
        }
    }
    out.sort_by_key(|m| if m.live { 0 } else { 1 });
    out
}

fn parse_espn_events(root: &Value, default_lg: &str, out: &mut Vec<SportsMatch>, limit: usize) {
    let lg_name = root
        .pointer("/leagues/0/abbreviation")
        .and_then(Value::as_str)
        .unwrap_or(default_lg);
    let Some(events) = root.get("events").and_then(Value::as_array) else { return; };
    for ev in events {
        if out.len() >= limit {
            break;
        }
        let Some(comp) = ev.pointer("/competitions/0") else { continue; };
        let Some(cs) = comp.get("competitors").and_then(Value::as_array) else { continue; };
        if cs.len() < 2 {
            continue;
        }
        let team_abbr = |idx: usize, fallback: &str| -> String {
            cs[idx]
                .pointer("/team/abbreviation")
                .or_else(|| cs[idx].pointer("/team/shortDisplayName"))
                .and_then(Value::as_str)
                .unwrap_or(fallback)
                .to_string()
        };
        let state = comp
            .pointer("/status/type/state")
            .and_then(Value::as_str)
            .unwrap_or("");
        let status = comp
            .pointer("/status/type/shortDetail")
            .or_else(|| comp.pointer("/status/type/description"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        out.push(SportsMatch {
            league: lg_name.to_string(),
            home: team_abbr(0, "HME"),
            away: team_abbr(1, "AWY"),
            score_home: cs[0].get("score").and_then(Value::as_str).unwrap_or("").to_string(),
            score_away: cs[1].get("score").and_then(Value::as_str).unwrap_or("").to_string(),
            status,
            live: state.eq_ignore_ascii_case("in"),
        });
    }
}

/// Fetch Live News headlines from Google News RSS + Indian RSS fallbacks (pure-Rust XML tag scanner).
pub fn fetch_news_rss(country: &str) -> Vec<NewsHeadline> {
    let cc = if country.len() == 2 { country.to_ascii_uppercase() } else { "IN".into() };
    let urls = [
        format!("https://news.google.com/rss?hl=en-{cc}&gl={cc}&ceid={cc}:en"),
        "https://timesofindia.indiatimes.com/rssfeeds/-2128936835.cms".to_string(),
        "https://www.thehindu.com/news/national/feeder/default.rss".to_string(),
    ];
    let mut out = Vec::new();
    for url in &urls {
        if let Ok(xml) = http_get_text(url) {
            parse_rss_items(&xml, &mut out, 14);
            if !out.is_empty() {
                break;
            }
        }
    }
    out
}

fn parse_rss_items(xml: &str, out: &mut Vec<NewsHeadline>, limit: usize) {
    let mut pos = 0;
    while out.len() < limit {
        let Some(rel_s) = xml[pos..].find("<item>") else { break; };
        let s = pos + rel_s;
        let Some(rel_e) = xml[s..].find("</item>") else { break; };
        let blk = &xml[s..s + rel_e];
        pos = s + rel_e + 7;

        let mut title = extract_xml_tag(blk, "title");
        let mut source = extract_xml_tag(blk, "source");
        let link = extract_xml_tag(blk, "link");
        if let Some(d) = title.rfind(" - ") {
            if d > 8 {
                if source.is_empty() {
                    source = title[d + 3..].trim().to_string();
                }
                title.truncate(d);
            }
        }
        let clean_title = decode_xml_entities(title.trim());
        if !clean_title.is_empty() {
            out.push(NewsHeadline {
                title: clean_title,
                source: if source.is_empty() {
                    "LIVE".into()
                } else {
                    decode_xml_entities(source.trim())
                },
                link,
            });
        }
    }
}

fn extract_xml_tag(xml: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let Some(s) = xml.find(&open) else { return String::new(); };
    let after = &xml[s..];
    let Some(gt) = after.find('>') else { return String::new(); };
    let content_start = &after[gt + 1..];
    let Some(e) = content_start.find(&close) else { return String::new(); };
    let raw = content_start[..e].trim();
    raw.strip_prefix("<![CDATA[")
        .and_then(|x| x.strip_suffix("]]>"))
        .unwrap_or(raw)
        .trim()
        .to_string()
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
}

/// Fetch Top Media from Stremio Cinemeta (movies + series).
pub fn fetch_top_media() -> Vec<MediaEntry> {
    let mut out = Vec::new();
    for (url, kind) in [
        ("https://v3-cinemeta.strem.io/catalog/movie/top.json", "movie"),
        ("https://v3-cinemeta.strem.io/catalog/series/top.json", "series"),
    ] {
        if let Ok(raw) = http_get_text(url) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                if let Some(metas) = v.get("metas").and_then(Value::as_array) {
                    for m in metas.iter().take(8) {
                        let title = m.get("name").and_then(Value::as_str).unwrap_or("");
                        if title.is_empty() {
                            continue;
                        }
                        out.push(MediaEntry {
                            id: m.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                            title: title.to_string(),
                            kind: kind.to_string(),
                            year: m.get("releaseInfo").and_then(Value::as_str).unwrap_or("").to_string(),
                            rating: m.get("imdbRating").and_then(Value::as_str).unwrap_or("").to_string(),
                        });
                    }
                }
            }
        }
    }
    out
}

/// Compute next prayer name + countdown minutes from local hour/minute.
pub fn next_prayer(p: &PrayerTimes, local_hour: u32, local_min: u32) -> (&'static str, u32) {
    let cur = local_hour * 60 + local_min;
    let parse_hhmm = |s: &str| -> u32 {
        let mut sp = s.split(':');
        let h: u32 = sp.next().and_then(|x| x.trim().parse().ok()).unwrap_or(0);
        let m: u32 = sp.next().and_then(|x| x.trim().parse().ok()).unwrap_or(0);
        h * 60 + m
    };
    let schedule = [
        ("Fajr", parse_hhmm(&p.fajr)),
        ("Dhuhr", parse_hhmm(&p.dhuhr)),
        ("Asr", parse_hhmm(&p.asr)),
        ("Maghrib", parse_hhmm(&p.maghrib)),
        ("Isha", parse_hhmm(&p.isha)),
    ];
    for (name, mins) in schedule {
        if mins > cur {
            return (name, mins - cur);
        }
    }
    ("Fajr", (1440u32.saturating_sub(cur)) + schedule[0].1)
}

/// Build the 11 WidgetCard models strictly from live Rust state (zero hardcoded clutter).
#[allow(clippy::too_many_arguments)]
pub fn build_widget_cards(
    snap: &DashboardSnapshot,
    weather_temp: &str,
    weather_place: &str,
    weather_desc: &str,
    ram_used_mb: u64,
    ram_total_mb: u64,
    cpu_pct: i32,
    temp_c: i32,
    fps: i32,
    notes_count: usize,
    next_event_title: &str,
    local_hour: u32,
    local_min: u32,
    enabled_ids: &[String],
) -> Vec<WidgetJson> {
    let mut out = Vec::new();
    let is_on = |id: &str| enabled_ids.is_empty() || enabled_ids.iter().any(|x| x == id);

    if is_on("weather") {
        out.push(WidgetJson {
            id: "weather".into(),
            header: "WEATHER".into(),
            badge: weather_place.to_string(),
            title: if weather_temp.is_empty() { "--°".into() } else { weather_temp.to_string() },
            line1: weather_desc.to_string(),
            line2: "Tap for 5-day forecast".into(),
            accent: "#D71921".into(),
        });
    }
    if is_on("prayer") {
        let (pname, mins) = next_prayer(&snap.prayer, local_hour, local_min);
        out.push(WidgetJson {
            id: "prayer".into(),
            header: "PRAYER TIMES".into(),
            badge: format!("{}h {}m", mins / 60, mins % 60),
            title: format!("Next: {pname}"),
            line1: format!("Fajr {} · Maghrib {}", snap.prayer.fajr, snap.prayer.maghrib),
            line2: format!("Dhuhr {} · Isha {}", snap.prayer.dhuhr, snap.prayer.isha),
            accent: "#FFFFFF".into(),
        });
    }
    if is_on("football") {
        let top = snap.football.first();
        let (badge, title, l1) = match top {
            Some(m) => (
                if m.live { "LIVE".into() } else { m.league.clone() },
                format!("{} {} – {} {}", m.home, m.score_home, m.score_away, m.away),
                m.status.clone(),
            ),
            None => ("SOCCER".into(), "No live matches".into(), "Pulling ESPN scoreboard".into()),
        };
        out.push(WidgetJson {
            id: "football".into(),
            header: "FOOTBALL".into(),
            badge,
            title,
            line1: l1,
            line2: format!("{} fixtures cached", snap.football.len()),
            accent: "#D71921".into(),
        });
    }
    if is_on("cricket") {
        let top = snap.cricket.first();
        let (badge, title, l1) = match top {
            Some(m) => (
                if m.live { "LIVE".into() } else { m.league.clone() },
                format!("{} vs {}", m.home, m.away),
                format!("{} · {}", m.score_home, m.status),
            ),
            None => ("CRICKET".into(), "No live matches".into(), "Pulling ESPN scoreboard".into()),
        };
        out.push(WidgetJson {
            id: "cricket".into(),
            header: "CRICKET".into(),
            badge,
            title,
            line1: l1,
            line2: format!("{} matches tracked", snap.cricket.len()),
            accent: "#D71921".into(),
        });
    }
    if is_on("cleanup") {
        out.push(WidgetJson {
            id: "cleanup".into(),
            header: "SYSTEM & RAM HEALTH".into(),
            badge: format!("{fps} FPS"),
            title: format!("{ram_used_mb} MB / {ram_total_mb} MB"),
            line1: format!("CPU {cpu_pct}% · Temp {temp_c}°C"),
            line2: "Tap CLEAN RAM to free memory".into(),
            accent: "#D71921".into(),
        });
    }
    if is_on("calendar") {
        out.push(WidgetJson {
            id: "calendar".into(),
            header: "CALENDAR".into(),
            badge: "ICS".into(),
            title: if next_event_title.is_empty() {
                "No upcoming events".into()
            } else {
                next_event_title.to_string()
            },
            line1: "Supports local & .ics feeds".into(),
            line2: "Tap to view or add event".into(),
            accent: "#FFFFFF".into(),
        });
    }
    if is_on("notes") {
        out.push(WidgetJson {
            id: "notes".into(),
            header: "SHARED NOTES".into(),
            badge: format!("{notes_count} items"),
            title: "Household Checklist".into(),
            line1: "Tap to toggle or add items".into(),
            line2: "Stored offline on device".into(),
            accent: "#FFFFFF".into(),
        });
    }
    if is_on("news") {
        let top = snap.news.first();
        out.push(WidgetJson {
            id: "news".into(),
            header: "LIVE NEWS RSS".into(),
            badge: top.map(|n| n.source.clone()).unwrap_or_else(|| "RSS".into()),
            title: top.map(|n| n.title.clone()).unwrap_or_else(|| "Loading headlines...".into()),
            line1: format!("{} stories available", snap.news.len()),
            line2: "Tap to browse headlines".into(),
            accent: "#D71921".into(),
        });
    }
    if is_on("releases") {
        let top = snap.releases.first().or_else(|| snap.top_media.first());
        out.push(WidgetJson {
            id: "releases".into(),
            header: "LATEST RELEASES".into(),
            badge: "NEW".into(),
            title: top.map(|m| m.title.clone()).unwrap_or_else(|| "Refreshing catalog".into()),
            line1: top.map(|m| format!("{} · {}", m.kind.to_uppercase(), m.year)).unwrap_or_default(),
            line2: "JustWatch & Cinemeta".into(),
            accent: "#FFFFFF".into(),
        });
    }
    if is_on("top_media") {
        let top = snap.top_media.first();
        out.push(WidgetJson {
            id: "top_media".into(),
            header: "TOP MEDIA".into(),
            badge: top.map(|m| m.rating.clone()).unwrap_or_default(),
            title: top.map(|m| m.title.clone()).unwrap_or_else(|| "Trending Movies & TV".into()),
            line1: format!("{} titles ranked", snap.top_media.len()),
            line2: "Tap to inspect".into(),
            accent: "#FFFFFF".into(),
        });
    }
    if is_on("cinemas") {
        let top = snap.cinemas.first();
        out.push(WidgetJson {
            id: "cinemas".into(),
            header: "NOW IN CINEMAS".into(),
            badge: "THEATRES".into(),
            title: top.map(|m| m.title.clone()).unwrap_or_else(|| "Local releases".into()),
            line1: format!("{} films listed", snap.cinemas.len()),
            line2: "Tap for trailers & details".into(),
            accent: "#FFFFFF".into(),
        });
    }

    out
}

pub fn build_detail_payload(id: &str, snap: &DashboardSnapshot, notes: &[(String, bool)], events: &[(String, String)]) -> DetailPayload {
    let (title, rows) = match id {
        "prayer" => (
            "Prayer Times",
            vec![
                DetailRowJson { title: "Fajr".into(), sub: snap.prayer.city.clone(), tag: snap.prayer.fajr.clone(), action: String::new() },
                DetailRowJson { title: "Sunrise".into(), sub: String::new(), tag: snap.prayer.sunrise.clone(), action: String::new() },
                DetailRowJson { title: "Dhuhr".into(), sub: String::new(), tag: snap.prayer.dhuhr.clone(), action: String::new() },
                DetailRowJson { title: "Asr".into(), sub: String::new(), tag: snap.prayer.asr.clone(), action: String::new() },
                DetailRowJson { title: "Maghrib".into(), sub: String::new(), tag: snap.prayer.maghrib.clone(), action: String::new() },
                DetailRowJson { title: "Isha".into(), sub: String::new(), tag: snap.prayer.isha.clone(), action: String::new() },
            ],
        ),
        "football" => (
            "Live Football",
            snap.football
                .iter()
                .map(|m| DetailRowJson {
                    title: format!("{} {} – {} {}", m.home, m.score_home, m.score_away, m.away),
                    sub: format!("{} · {}", m.league, m.status),
                    tag: if m.live { "LIVE".into() } else { String::new() },
                    action: String::new(),
                })
                .collect(),
        ),
        "cricket" => (
            "Live Cricket",
            snap.cricket
                .iter()
                .map(|m| DetailRowJson {
                    title: format!("{} vs {}", m.home, m.away),
                    sub: format!("{} / {} · {}", m.score_home, m.score_away, m.status),
                    tag: if m.live { "LIVE".into() } else { m.league.clone() },
                    action: String::new(),
                })
                .collect(),
        ),
        "news" => (
            "Live News Headlines",
            snap.news
                .iter()
                .map(|n| DetailRowJson {
                    title: n.title.clone(),
                    sub: n.source.clone(),
                    tag: "RSS".into(),
                    action: String::new(),
                })
                .collect(),
        ),
        "notes" => (
            "Shared Notes",
            notes
                .iter()
                .enumerate()
                .map(|(i, (t, done))| DetailRowJson {
                    title: t.clone(),
                    sub: if *done { "Done".into() } else { "Pending".into() },
                    tag: if *done { "✓".into() } else { "○".into() },
                    action: format!("note_toggle:{i}"),
                })
                .collect(),
        ),
        "calendar" => (
            "Calendar Events",
            events
                .iter()
                .map(|(t, sub)| DetailRowJson {
                    title: t.clone(),
                    sub: sub.clone(),
                    tag: "EVENT".into(),
                    action: String::new(),
                })
                .collect(),
        ),
        "top_media" | "releases" | "cinemas" => {
            let src = match id {
                "releases" if !snap.releases.is_empty() => &snap.releases,
                "cinemas" if !snap.cinemas.is_empty() => &snap.cinemas,
                _ => &snap.top_media,
            };
            (
                "Media & Releases",
                src.iter()
                    .map(|m| DetailRowJson {
                        title: m.title.clone(),
                        sub: format!("{} · {}", m.kind.to_uppercase(), m.year),
                        tag: m.rating.clone(),
                        action: format!("search:{}", m.title),
                    })
                    .collect(),
            )
        }
        _ => ("Details", Vec::new()),
    };
    DetailPayload {
        id: id.into(),
        title: title.into(),
        rows,
    }
}
