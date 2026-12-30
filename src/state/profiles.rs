//! Pure-Rust multi-user profiles & salted SHA-256 PIN lock manager (replaces `Profiles.java`).

#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const MAX_PROFILES: usize = 6;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProfileRecord {
    pub id: String,
    pub name: String,
    pub glyph: String, // "crown" | "family" | "kid" | "star"
    pub accent: String,
    pub pin_hash: Option<String>,
    pub kids_mode: bool,
}

impl ProfileRecord {
    pub fn is_locked(&self) -> bool {
        self.pin_hash.is_some()
    }

    pub fn verify_pin(&self, pin: &str) -> bool {
        match &self.pin_hash {
            None => true,
            Some(expected) => hash_pin(&self.id, pin) == *expected,
        }
    }

    pub fn set_pin(&mut self, pin: Option<&str>) {
        self.pin_hash = pin
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| hash_pin(&self.id, p));
    }
}

pub fn default_profiles() -> Vec<ProfileRecord> {
    vec![
        ProfileRecord {
            id: "admin".into(),
            name: "ADMIN".into(),
            glyph: "crown".into(),
            accent: "#D71921".into(),
            pin_hash: None,
            kids_mode: false,
        },
        ProfileRecord {
            id: "family".into(),
            name: "FAMILY".into(),
            glyph: "family".into(),
            accent: "#FFFFFF".into(),
            pin_hash: None,
            kids_mode: false,
        },
        ProfileRecord {
            id: "kids".into(),
            name: "KIDS".into(),
            glyph: "kid".into(),
            accent: "#FFFFFF".into(),
            pin_hash: Some(hash_pin("kids", "0000")),
            kids_mode: true,
        },
    ]
}

pub fn hash_pin(profile_id: &str, pin: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"ferrodeck-v3-pin:");
    hasher.update(profile_id.as_bytes());
    hasher.update(b":");
    hasher.update(pin.trim().as_bytes());
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn add_profile(list: &mut Vec<ProfileRecord>, name: &str) -> Option<ProfileRecord> {
    if list.len() >= MAX_PROFILES {
        return None;
    }
    let clean = name.trim();
    if clean.is_empty() {
        return None;
    }
    let id = format!("p_{}", list.len() + 1);
    let rec = ProfileRecord {
        id,
        name: clean.to_ascii_uppercase(),
        glyph: "star".into(),
        accent: "#FFFFFF".into(),
        pin_hash: None,
        kids_mode: false,
    };
    list.push(rec.clone());
    Some(rec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_hash_and_verify() {
        let mut p = default_profiles().remove(0);
        assert!(!p.is_locked());
        p.set_pin(Some("1234"));
        assert!(p.is_locked());
        assert!(p.verify_pin("1234"));
        assert!(!p.verify_pin("9999"));
        p.set_pin(None);
        assert!(!p.is_locked());
    }
}
