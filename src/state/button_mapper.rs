//! Pure-Rust Multi-Tap Button Mapper state machine (1x / 2x / 3x + Home/Volume hold fixes).
//! Replaces `ButtonMapper.java` (51 KB).

#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const MULTI_TAP_WINDOW_MS: i64 = 300;
pub const VOL_REPEAT_INITIAL_MS: i64 = 280;
pub const VOL_REPEAT_INTERVAL_MS: i64 = 85;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ButtonMapping {
    pub key_code: i32,
    pub label: String,
    pub tap1: String, // e.g. "control_center", "search", "recents", "app:<pkg>", "keycode:<code>"
    pub tap2: String,
    pub tap3: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TapOutcome {
    PassThrough,
    Capture(i32, String),
    WaitMore,
    Fire(String),
}

/// Deterministic multi-tap state machine (zero threads or Android Handler timers needed).
#[derive(Default)]
pub struct ButtonMapperState {
    pub capturing: bool,
    pub home_fix_enabled: bool,
    pub vol_fix_mode: u8, // 1=Standard, 2=HY320 Projector IR, 3=Onn Fast Release
    pending_key: Option<i32>,
    pending_count: u8,
    pending_deadline_ms: i64,
    by_key: HashMap<i32, ButtonMapping>,
}

impl ButtonMapperState {
    pub fn load(&mut self, mappings: &[ButtonMapping], home_fix: bool, vol_mode: u8) {
        self.home_fix_enabled = home_fix;
        self.vol_fix_mode = vol_mode.clamp(1, 3);
        self.by_key.clear();
        for m in mappings {
            self.by_key.insert(m.key_code, m.clone());
        }
    }

    pub fn set_mapping(&mut self, m: ButtonMapping) {
        self.by_key.insert(m.key_code, m);
    }

    pub fn mappings(&self) -> Vec<ButtonMapping> {
        let mut v: Vec<_> = self.by_key.values().cloned().collect();
        v.sort_by_key(|m| m.key_code);
        v
    }

    pub fn clear(&mut self) {
        self.by_key.clear();
        self.pending_key = None;
        self.pending_count = 0;
    }

    /// Feed a key-down (`action == 0`, `repeat == 0`) event.
    pub fn on_key_down(&mut self, key_code: i32, timestamp_ms: i64) -> TapOutcome {
        if self.capturing {
            self.capturing = false;
            return TapOutcome::Capture(key_code, key_label(key_code).into());
        }
        if key_code == 3 && self.home_fix_enabled {
            return TapOutcome::Fire("home".into());
        }
        let Some(mapping) = self.by_key.get(&key_code) else {
            return TapOutcome::PassThrough;
        };
        let has_multi = !mapping.tap2.is_empty() || !mapping.tap3.is_empty();
        if !has_multi {
            return if mapping.tap1.is_empty() {
                TapOutcome::PassThrough
            } else {
                TapOutcome::Fire(mapping.tap1.clone())
            };
        }

        if self.pending_key == Some(key_code) && timestamp_ms <= self.pending_deadline_ms {
            self.pending_count = (self.pending_count + 1).min(3);
            self.pending_deadline_ms = timestamp_ms + MULTI_TAP_WINDOW_MS;
            if self.pending_count == 3 {
                let target = self.resolve_tap(key_code, 3);
                self.pending_key = None;
                self.pending_count = 0;
                return target.map(TapOutcome::Fire).unwrap_or(TapOutcome::PassThrough);
            }
            TapOutcome::WaitMore
        } else {
            self.pending_key = Some(key_code);
            self.pending_count = 1;
            self.pending_deadline_ms = timestamp_ms + MULTI_TAP_WINDOW_MS;
            TapOutcome::WaitMore
        }
    }

    /// Flush expired multi-tap sequences when timer/next event arrives.
    pub fn poll_expired(&mut self, now_ms: i64) -> Option<String> {
        let key = self.pending_key?;
        if now_ms < self.pending_deadline_ms {
            return None;
        }
        let count = self.pending_count;
        self.pending_key = None;
        self.pending_count = 0;
        self.resolve_tap(key, count)
    }

    fn resolve_tap(&self, key_code: i32, count: u8) -> Option<String> {
        let m = self.by_key.get(&key_code)?;
        let raw = match count {
            3 if !m.tap3.is_empty() => &m.tap3,
            2 if !m.tap2.is_empty() => &m.tap2,
            _ => &m.tap1,
        };
        if raw.is_empty() { None } else { Some(raw.clone()) }
    }
}

pub fn key_label(code: i32) -> &'static str {
    match code {
        3 => "Home",
        4 => "Back",
        24 => "Volume Up",
        25 => "Volume Down",
        82 => "Menu",
        84 => "Search",
        85 => "Play/Pause",
        164 => "Mute",
        166 => "CH+",
        167 => "CH−",
        172 => "Guide",
        176 => "Settings",
        178 => "TV Input",
        183 => "Red Key",
        184 => "Green Key",
        185 => "Yellow Key",
        186 => "Blue Key",
        187 => "Recents",
        231 => "Voice Assist",
        _ => "Remote Key",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_double_and_triple_tap() {
        let mut bm = ButtonMapperState::default();
        bm.set_mapping(ButtonMapping {
            key_code: 183,
            label: "Red Key".into(),
            tap1: "search".into(),
            tap2: "control_center".into(),
            tap3: "inputs".into(),
        });
        assert_eq!(bm.on_key_down(183, 100), TapOutcome::WaitMore);
        assert_eq!(bm.on_key_down(183, 250), TapOutcome::WaitMore);
        assert_eq!(bm.poll_expired(600), Some("control_center".into()));

        assert_eq!(bm.on_key_down(183, 1000), TapOutcome::WaitMore);
        assert_eq!(bm.on_key_down(183, 1100), TapOutcome::WaitMore);
        assert_eq!(bm.on_key_down(183, 1200), TapOutcome::Fire("inputs".into()));
    }
}
