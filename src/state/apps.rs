//! Pure-Rust app categorization, filtering, renaming, hiding, pinning, and HDMI input metadata.

#![allow(dead_code)]

use crate::models::{AppEntryJson, InputJson};
use crate::state::PersistentConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HomeCat {
    #[default]
    Recent,
    Pinned,
    Media,
    AllApps,
}

impl HomeCat {
    pub fn as_str(self) -> &'static str {
        match self {
            HomeCat::Recent => "recent",
            HomeCat::Pinned => "pinned",
            HomeCat::Media => "media",
            HomeCat::AllApps => "all",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "pinned" => HomeCat::Pinned,
            "media" => HomeCat::Media,
            "all" => HomeCat::AllApps,
            _ => HomeCat::Recent,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AppFilter {
    #[default]
    All,
    Streaming,
    Gaming,
    Utilities,
    Hidden,
}

impl AppFilter {
    pub fn as_str(self) -> &'static str {
        match self {
            AppFilter::All => "all",
            AppFilter::Streaming => "streaming",
            AppFilter::Gaming => "gaming",
            AppFilter::Utilities => "utilities",
            AppFilter::Hidden => "hidden",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "streaming" => AppFilter::Streaming,
            "gaming" => AppFilter::Gaming,
            "utilities" => AppFilter::Utilities,
            "hidden" => AppFilter::Hidden,
            _ => AppFilter::All,
        }
    }
}

/// Automatically classify an Android TV package into `"streaming"`, `"gaming"`, or `"utilities"`.
pub fn categorize_app(pkg: &str, label: &str, cfg: &PersistentConfig) -> String {
    if let Some(ov) = cfg.app_categories.get(pkg) {
        return ov.clone();
    }
    let p = pkg.to_ascii_lowercase();
    let l = label.to_ascii_lowercase();
    if p.contains("netflix")
        || p.contains("youtube")
        || p.contains("smarttube")
        || p.contains("hotstar")
        || p.contains("disney")
        || p.contains("amazonvideo")
        || p.contains("appletv")
        || p.contains("stremio")
        || p.contains("nuvio")
        || p.contains("plex")
        || p.contains("kodi")
        || p.contains("spotify")
        || p.contains("twitch")
        || p.contains("wbd")
        || p.contains("hbo")
        || p.contains("jiotv")
        || p.contains("jiocinema")
        || p.contains("vlc")
        || p.contains("tivimate")
        || l.contains("prime video")
        || l.contains("media")
    {
        return "streaming".into();
    }
    if p.contains("retroarch")
        || p.contains("steam")
        || p.contains("moonlight")
        || p.contains("game")
        || p.contains("ppsspp")
        || p.contains("dolphin")
        || p.contains("xbox")
        || p.contains("psplay")
        || l.contains("game")
        || l.contains("retro")
    {
        return "gaming".into();
    }
    "utilities".into()
}

pub fn apply_overrides(apps: &mut [AppEntryJson], cfg: &PersistentConfig) {
    for a in apps.iter_mut() {
        if let Some(name) = cfg.renamed_apps.get(&a.key).or_else(|| cfg.renamed_apps.get(&a.pkg)) {
            if !name.trim().is_empty() {
                a.label = name.trim().to_string();
            }
        }
        a.hidden = cfg.hidden_keys.contains(&a.key) || cfg.hidden_keys.contains(&a.pkg);
        a.pinned = cfg.pinned_keys.contains(&a.key) || cfg.pinned_keys.contains(&a.pkg);
        a.category = categorize_app(&a.pkg, &a.label, cfg);
    }

    // Apply custom dock ordering
    if !cfg.dock_order.is_empty() {
        let pos_map: std::collections::HashMap<&str, usize> = cfg
            .dock_order
            .iter()
            .enumerate()
            .map(|(i, k)| (k.as_str(), i))
            .collect();
        apps.sort_by_key(|a| {
            pos_map
                .get(a.key.as_str())
                .or_else(|| pos_map.get(a.pkg.as_str()))
                .copied()
                .unwrap_or(10_000)
        });
    }
}

pub fn filter_home_rail<'a>(apps: &'a [AppEntryJson], cat: HomeCat, cfg: &PersistentConfig) -> Vec<&'a AppEntryJson> {
    let mut out: Vec<&AppEntryJson> = match cat {
        HomeCat::Recent => {
            let mut ranked: Vec<&AppEntryJson> = apps.iter().filter(|a| !a.hidden && !a.plumbing).collect();
            ranked.sort_by_key(|a| {
                cfg.recent_pkgs
                    .iter()
                    .position(|p| p == &a.pkg)
                    .unwrap_or(if a.pinned { 500 } else { 1000 })
            });
            ranked
        }
        HomeCat::Pinned => apps
            .iter()
            .filter(|a| !a.hidden && a.pinned)
            .collect(),
        HomeCat::Media => apps
            .iter()
            .filter(|a| !a.hidden && !a.plumbing && a.category == "streaming")
            .collect(),
        HomeCat::AllApps => apps.iter().filter(|a| !a.hidden).collect(),
    };
    if cat == HomeCat::Pinned && out.is_empty() {
        // Fallback to top visible apps so Home dock is never blank
        out = apps.iter().filter(|a| !a.hidden && !a.plumbing).take(7).collect();
    }
    out
}

pub fn filter_apps_grid(apps: &[AppEntryJson], filter: AppFilter) -> Vec<&AppEntryJson> {
    apps.iter()
        .filter(|a| match filter {
            AppFilter::All => !a.hidden,
            AppFilter::Streaming => !a.hidden && a.category == "streaming",
            AppFilter::Gaming => !a.hidden && a.category == "gaming",
            AppFilter::Utilities => !a.hidden && a.category == "utilities",
            AppFilter::Hidden => a.hidden,
        })
        .collect()
}

pub fn apply_input_overrides(inputs: &mut [InputJson], cfg: &PersistentConfig) {
    for inp in inputs.iter_mut() {
        if let Some(lbl) = cfg.renamed_inputs.get(&inp.key).or_else(|| cfg.renamed_inputs.get(&inp.id)) {
            if !lbl.trim().is_empty() {
                inp.label = lbl.trim().to_string();
            }
        }
        inp.hidden = cfg.hidden_inputs.contains(&inp.key) || cfg.hidden_inputs.contains(&inp.id);
        inp.cec_enabled = cfg
            .input_cec_enabled
            .get(&inp.key)
            .copied()
            .unwrap_or(inp.connected);
        if inp.signal_spec.is_empty() {
            inp.signal_spec = if inp.connected {
                "ACTIVE · HDMI".into()
            } else {
                "DISCONNECTED".into()
            };
        }
    }
}

pub fn record_recent(cfg: &mut PersistentConfig, pkg: &str) {
    if pkg.is_empty() {
        return;
    }
    cfg.recent_pkgs.retain(|p| p != pkg);
    cfg.recent_pkgs.insert(0, pkg.to_string());
    cfg.recent_pkgs.truncate(20);
}
