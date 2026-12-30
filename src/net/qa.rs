//! Pure-Rust Voice Command Intent Parser, Math Evaluator & DuckDuckGo/Wikipedia Q&A.
//! Moves all intelligence out of `VoiceAssistant.java` (44 KB -> thin SpeechRecognizer/TTS shim).

#![allow(dead_code)]

use crate::net::http_get_json;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceIntent {
    OpenScreen(String),
    LaunchQuery(String),
    SearchMedia(String),
    VolumeUp,
    VolumeDown,
    Mute,
    CleanRam,
    ToggleWifi,
    ToggleBluetooth,
    SleepTv,
    AnswerText(String),
    AskWeb(String),
}

/// Classify recognized speech text into an instant local command, math result, or web Q&A.
pub fn parse_intent(raw: &str) -> VoiceIntent {
    let text = raw.trim();
    let lower = text.to_ascii_lowercase();

    if lower.is_empty() {
        return VoiceIntent::AnswerText("I didn't catch that.".into());
    }
    if lower.contains("control center") || lower.contains("quick settings") {
        return VoiceIntent::OpenScreen("control_center".into());
    }
    if lower.contains("settings") {
        return VoiceIntent::OpenScreen("settings".into());
    }
    if lower.contains("hdmi") || lower.contains("inputs") || lower.contains("sources") {
        return VoiceIntent::OpenScreen("inputs".into());
    }
    if lower.contains("weather") {
        return VoiceIntent::OpenScreen("widgets".into());
    }
    if lower.contains("clean ram") || lower.contains("boost memory") || lower.contains("free memory") {
        return VoiceIntent::CleanRam;
    }
    if lower.contains("mute") || lower.contains("unmute") {
        return VoiceIntent::Mute;
    }
    if lower.contains("volume up") || lower.contains("louder") {
        return VoiceIntent::VolumeUp;
    }
    if lower.contains("volume down") || lower.contains("quieter") {
        return VoiceIntent::VolumeDown;
    }
    if lower.contains("toggle wifi") || lower.contains("wi-fi") {
        return VoiceIntent::ToggleWifi;
    }
    if lower.contains("bluetooth") {
        return VoiceIntent::ToggleBluetooth;
    }
    if lower.contains("sleep") || lower.contains("turn off tv") || lower.contains("power off") {
        return VoiceIntent::SleepTv;
    }

    if let Some(app) = lower.strip_prefix("open ").or_else(|| lower.strip_prefix("launch ")) {
        return VoiceIntent::LaunchQuery(app.trim().to_string());
    }
    if let Some(q) = lower
        .strip_prefix("search for ")
        .or_else(|| lower.strip_prefix("search "))
        .or_else(|| lower.strip_prefix("find "))
        .or_else(|| lower.strip_prefix("watch "))
    {
        return VoiceIntent::SearchMedia(q.trim().to_string());
    }

    // Inline math evaluator ("what is 12 * 8", "15 + 27")
    if let Some(ans) = try_eval_math(&lower) {
        return VoiceIntent::AnswerText(ans);
    }

    VoiceIntent::AskWeb(text.to_string())
}

/// Evaluate simple arithmetic expressions safely without executing arbitrary code.
pub fn try_eval_math(input: &str) -> Option<String> {
    let cleaned = input
        .trim_start_matches("what is ")
        .trim_start_matches("calculate ")
        .trim_end_matches('?')
        .replace("times", "*")
        .replace("multiplied by", "*")
        .replace("plus", "+")
        .replace("minus", "-")
        .replace("divided by", "/")
        .replace('x', "*");

    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    if tokens.len() == 3 {
        let a: f64 = tokens[0].parse().ok()?;
        let b: f64 = tokens[2].parse().ok()?;
        let res = match tokens[1] {
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            "/" if b.abs() > 1e-12 => a / b,
            _ => return None,
        };
        if (res.fract()).abs() < 1e-9 {
            return Some(format!("{}", res as i64));
        }
        return Some(format!("{res:.2}"));
    }
    None
}

/// Query DuckDuckGo Instant Answer API, falling back to Wikipedia REST Summary.
pub fn answer_question(query: &str) -> Option<(String, String)> {
    let q = query.trim();
    if q.is_empty() {
        return None;
    }
    let enc = urlencoding::encode(q);
    let ddg_url = format!("https://api.duckduckgo.com/?q={enc}&format=json&no_html=1&skip_disambig=1");
    if let Ok(v) = http_get_json::<Value>(&ddg_url) {
        let abs = v.get("AbstractText").and_then(Value::as_str).unwrap_or("");
        if !abs.is_empty() {
            let heading = v.get("Heading").and_then(Value::as_str).unwrap_or(q);
            return Some((heading.to_string(), abs.to_string()));
        }
        let ans = v.get("Answer").and_then(Value::as_str).unwrap_or("");
        if !ans.is_empty() {
            return Some((q.to_string(), ans.to_string()));
        }
    }

    let wiki_input = q.replace(' ', "_");
    let wiki_slug = urlencoding::encode(&wiki_input);
    let wiki_url = format!("https://en.wikipedia.org/api/rest_v1/page/summary/{wiki_slug}");
    if let Ok(v) = http_get_json::<Value>(&wiki_url) {
        let extract = v.get("extract").and_then(Value::as_str).unwrap_or("");
        if !extract.is_empty() {
            let title = v.get("title").and_then(Value::as_str).unwrap_or(q);
            let short = if extract.len() > 260 {
                format!("{}...", &extract[..257])
            } else {
                extract.to_string()
            };
            return Some((title.to_string(), short));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_math_and_intents() {
        assert_eq!(parse_intent("open youtube"), VoiceIntent::LaunchQuery("youtube".into()));
        assert_eq!(parse_intent("what is 12 times 8?"), VoiceIntent::AnswerText("96".into()));
        assert_eq!(parse_intent("clean ram"), VoiceIntent::CleanRam);
        assert_eq!(parse_intent("control center"), VoiceIntent::OpenScreen("control_center".into()));
    }
}
