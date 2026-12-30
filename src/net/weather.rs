//! Pure-Rust 5-day Weather client (Open-Meteo, MET Norway, wttr.in) + IP geolocation.
//! Replaces `Weather.java` (33 KB) and `WeatherIcons.java` (7 KB).

#![allow(dead_code)]

use crate::models::{WeatherDayJson, WeatherHourJson, WeatherPayload};
use crate::net::{http_get_json, http_get_text_with_headers};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GeoPlace {
    pub name: String,
    pub detail: String,
    pub country_code: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WeatherCache {
    pub place: String,
    pub country_code: String,
    pub lat: f64,
    pub lon: f64,
    pub temp_c: f64,
    pub code: i32,
    pub is_day: bool,
    pub fetched_epoch_sec: u64,
    pub hours: Vec<(String, f64, i32)>,
    pub days: Vec<(String, f64, f64, i32)>,
}

impl WeatherCache {
    pub fn to_payload(&self, fahrenheit: bool) -> WeatherPayload {
        let fmt = |c: f64| -> String {
            let v = if fahrenheit { c * 9.0 / 5.0 + 32.0 } else { c };
            format!("{}°", v.round() as i32)
        };
        let high_low = if let Some(d0) = self.days.first() {
            format!("H:{} · L:{}", fmt(d0.2), fmt(d0.1))
        } else {
            String::new()
        };
        WeatherPayload {
            unit: if fahrenheit { "°F".into() } else { "°C".into() },
            place: self.place.clone(),
            temp: fmt(self.temp_c),
            desc: wmo_description(self.code).into(),
            high_low,
            hours: self
                .hours
                .iter()
                .map(|(t, c, code)| WeatherHourJson {
                    time: t.clone(),
                    temp: fmt(*c),
                    desc: wmo_description(*code).into(),
                })
                .collect(),
            days: self
                .days
                .iter()
                .map(|(day, mn, mx, code)| WeatherDayJson {
                    day: day.clone(),
                    min: fmt(*mn),
                    max: fmt(*mx),
                    desc: wmo_description(*code).into(),
                })
                .collect(),
        }
    }
}

pub fn wmo_description(code: i32) -> &'static str {
    match code {
        0 => "Clear",
        1 | 2 => "Partly Cloudy",
        3 => "Overcast",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 => "Rain",
        71..=77 => "Snow",
        80..=82 => "Showers",
        85 | 86 => "Snow Showers",
        95..=99 => "Thunderstorm",
        _ => "Cloudy",
    }
}

/// Detect location via free no-key IP geolocation APIs (`ipwho.is` -> `geojs.io` -> `ipapi.co`).
pub fn geolocate_ip() -> Result<GeoPlace, String> {
    if let Ok(v) = http_get_json::<Value>("https://ipwho.is/") {
        if v.get("success").and_then(Value::as_bool).unwrap_or(false) {
            let lat = v.get("latitude").and_then(Value::as_f64).unwrap_or(0.0);
            let lon = v.get("longitude").and_then(Value::as_f64).unwrap_or(0.0);
            let city = v.get("city").and_then(Value::as_str).unwrap_or("Local").to_string();
            let cc = v.get("country_code").and_then(Value::as_str).unwrap_or("").to_string();
            if lat != 0.0 || lon != 0.0 {
                return Ok(GeoPlace { name: city.clone(), detail: cc.clone(), country_code: cc, lat, lon });
            }
        }
    }
    if let Ok(v) = http_get_json::<Value>("https://get.geojs.io/v1/ip/geo.json") {
        let lat = v.get("latitude").and_then(Value::as_str).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let lon = v.get("longitude").and_then(Value::as_str).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let city = v.get("city").and_then(Value::as_str).unwrap_or("Local").to_string();
        let cc = v.get("country_code").and_then(Value::as_str).unwrap_or("").to_string();
        if lat != 0.0 || lon != 0.0 {
            return Ok(GeoPlace { name: city, detail: cc.clone(), country_code: cc, lat, lon });
        }
    }
    let v = http_get_json::<Value>("https://ipapi.co/json/")?;
    let lat = v.get("latitude").and_then(Value::as_f64).unwrap_or(19.076);
    let lon = v.get("longitude").and_then(Value::as_f64).unwrap_or(72.8777);
    let city = v.get("city").and_then(Value::as_str).unwrap_or("Mumbai").to_string();
    let cc = v.get("country_code").and_then(Value::as_str).unwrap_or("IN").to_string();
    Ok(GeoPlace { name: city, detail: cc.clone(), country_code: cc, lat, lon })
}

/// Search cities worldwide via Open-Meteo Geocoding API (no key).
pub fn search_city(query: &str) -> Result<Vec<GeoPlace>, String> {
    let q = urlencoding::encode(query.trim());
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?name={q}&count=6&language=en&format=json");
    let v = http_get_json::<Value>(&url)?;
    let mut out = Vec::new();
    if let Some(arr) = v.get("results").and_then(Value::as_array) {
        for r in arr {
            let name = r.get("name").and_then(Value::as_str).unwrap_or("").to_string();
            let admin = r.get("admin1").and_then(Value::as_str).unwrap_or("");
            let country = r.get("country").and_then(Value::as_str).unwrap_or("");
            let cc = r.get("country_code").and_then(Value::as_str).unwrap_or("").to_string();
            let lat = r.get("latitude").and_then(Value::as_f64).unwrap_or(0.0);
            let lon = r.get("longitude").and_then(Value::as_f64).unwrap_or(0.0);
            if !name.is_empty() {
                out.push(GeoPlace {
                    name,
                    detail: format!("{admin}, {country}").trim_matches([',', ' ']).to_string(),
                    country_code: cc,
                    lat,
                    lon,
                });
            }
        }
    }
    Ok(out)
}

/// Fetch weather from Open-Meteo, falling back to MET Norway, then wttr.in.
pub fn fetch_forecast(lat: f64, lon: f64, place: &str, cc: &str) -> Result<WeatherCache, String> {
    fetch_open_meteo(lat, lon, place, cc)
        .or_else(|_| fetch_met_no(lat, lon, place, cc))
        .or_else(|_| fetch_wttr(lat, lon, place, cc))
}

fn fetch_open_meteo(lat: f64, lon: f64, place: &str, cc: &str) -> Result<WeatherCache, String> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,is_day,weather_code&hourly=temperature_2m,weather_code&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=5"
    );
    let v = http_get_json::<Value>(&url)?;
    let cur = v.get("current").ok_or("missing current")?;
    let temp_c = cur.get("temperature_2m").and_then(Value::as_f64).unwrap_or(24.0);
    let code = cur.get("weather_code").and_then(Value::as_i64).unwrap_or(0) as i32;
    let is_day = cur.get("is_day").and_then(Value::as_i64).unwrap_or(1) != 0;

    let mut hours = Vec::new();
    if let (Some(ts), Some(temps), Some(codes)) = (
        v.pointer("/hourly/time").and_then(Value::as_array),
        v.pointer("/hourly/temperature_2m").and_then(Value::as_array),
        v.pointer("/hourly/weather_code").and_then(Value::as_array),
    ) {
        for i in 0..ts.len().min(temps.len()).min(codes.len()).min(8) {
            let lbl = if i == 0 {
                "Now".to_string()
            } else {
                ts[i]
                    .as_str()
                    .and_then(|s| s.split('T').nth(1))
                    .map(|t| t[..t.len().min(5)].to_string())
                    .unwrap_or_default()
            };
            hours.push((
                lbl,
                temps[i].as_f64().unwrap_or(temp_c),
                codes[i].as_i64().unwrap_or(0) as i32,
            ));
        }
    }

    let mut days = Vec::new();
    if let (Some(ds), Some(mx), Some(mn), Some(codes)) = (
        v.pointer("/daily/time").and_then(Value::as_array),
        v.pointer("/daily/temperature_2m_max").and_then(Value::as_array),
        v.pointer("/daily/temperature_2m_min").and_then(Value::as_array),
        v.pointer("/daily/weather_code").and_then(Value::as_array),
    ) {
        for i in 0..ds.len().min(mx.len()).min(mn.len()).min(codes.len()).min(5) {
            let lbl = if i == 0 {
                "Today".to_string()
            } else {
                ds[i].as_str().unwrap_or("").to_string()
            };
            days.push((
                lbl,
                mn[i].as_f64().unwrap_or(temp_c - 3.0),
                mx[i].as_f64().unwrap_or(temp_c + 3.0),
                codes[i].as_i64().unwrap_or(0) as i32,
            ));
        }
    }

    Ok(WeatherCache {
        place: place.to_string(),
        country_code: cc.to_string(),
        lat,
        lon,
        temp_c,
        code,
        is_day,
        fetched_epoch_sec: now_epoch(),
        hours,
        days,
    })
}

fn fetch_met_no(lat: f64, lon: f64, place: &str, cc: &str) -> Result<WeatherCache, String> {
    let url = format!(
        "https://api.met.no/weatherapi/locationforecast/2.0/compact?lat={lat:.4}&lon={lon:.4}"
    );
    let raw = http_get_text_with_headers(&url, &[("User-Agent", "FerroDeck/3.0 github.com/ferro-foundry/ferrodeck")])?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| format!("met.no parse: {e}"))?;
    let ts = v
        .pointer("/properties/timeseries")
        .and_then(Value::as_array)
        .ok_or("met.no missing timeseries")?;
    let first = ts.first().ok_or("met.no empty")?;
    let temp_c = first
        .pointer("/data/instant/details/air_temperature")
        .and_then(Value::as_f64)
        .unwrap_or(20.0);
    Ok(WeatherCache {
        place: place.to_string(),
        country_code: cc.to_string(),
        lat,
        lon,
        temp_c,
        code: 1,
        is_day: true,
        fetched_epoch_sec: now_epoch(),
        hours: vec![("Now".into(), temp_c, 1)],
        days: vec![("Today".into(), temp_c - 2.0, temp_c + 2.0, 1)],
    })
}

fn fetch_wttr(lat: f64, lon: f64, place: &str, cc: &str) -> Result<WeatherCache, String> {
    let url = format!("https://wttr.in/{lat:.4},{lon:.4}?format=j1");
    let v = http_get_json::<Value>(&url)?;
    let temp_c = v
        .pointer("/current_condition/0/temp_C")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(22.0);
    Ok(WeatherCache {
        place: place.to_string(),
        country_code: cc.to_string(),
        lat,
        lon,
        temp_c,
        code: 2,
        is_day: true,
        fetched_epoch_sec: now_epoch(),
        hours: vec![("Now".into(), temp_c, 2)],
        days: vec![("Today".into(), temp_c - 2.0, temp_c + 2.0, 2)],
    })
}

fn now_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
