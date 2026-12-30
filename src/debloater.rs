//! Pure-Rust Smart Debloater & AdGuard Private DNS orchestration (replaces `CleanYourTv.java`).
//!
//! Targets telemetry, ad services, and stock OEM launchers on MediaTek/MStar Android TVs
//! and Jio/Xiaomi/Google STBs via our pure-Rust loopback ADB client.

#![allow(dead_code)]

use crate::adb::{self, DEFAULT_ADB_PORT};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DebloatItem {
    pub pkg: String,
    pub label: String,
    pub category: String,
    pub risk: String,
    pub disabled: bool,
}

/// Curated safe-to-disable bloatware packages across Android TV / MStar / MediaTek / Jio / Xiaomi.
pub const SAFE_BLOAT_PACKAGES: &[(&str, &str, &str)] = &[
    ("com.google.android.feedback", "Google Feedback", "telemetry"),
    ("com.google.android.onetimeinitializer", "One-Time Init", "telemetry"),
    ("com.android.printspooler", "Print Spooler", "unused"),
    ("com.android.bips", "Built-in Print Service", "unused"),
    ("com.android.egg", "Android Easter Egg", "unused"),
    ("com.android.dreams.basic", "Basic Daydream", "unused"),
    ("com.google.android.play.games", "Play Games", "bloat"),
    ("com.google.android.videos", "Google TV / Movies", "ads"),
    ("com.google.android.youtube.tvmusic", "YouTube Music TV", "bloat"),
    ("com.xiaomi.mitv.shop", "Xiaomi TV Shop", "ads"),
    ("com.xiaomi.mibox.lockscreen", "MiBox Ad Lockscreen", "ads"),
    ("com.mitv.care", "Mi TV Care Telemetry", "telemetry"),
    ("com.jio.stb.telemetry", "Jio STB Telemetry", "telemetry"),
    ("com.mstar.android.tv.disclaimercustomization", "MStar Disclaimer", "oem"),
    ("com.skyworth.emanual", "Skyworth E-Manual", "oem"),
    ("com.android.htmlviewer", "HTML Viewer", "unused"),
    ("com.android.traceur", "System Tracing", "telemetry"),
];

/// Stock OEM launchers that frequently override the Home key.
pub const STOCK_LAUNCHERS: &[(&str, &str)] = &[
    ("com.google.android.tvlauncher", "Google Android TV Launcher"),
    ("com.google.android.apps.tv.launcherx", "Google TV LauncherX"),
    ("com.google.android.leanbacklauncher", "Leanback Launcher"),
    ("com.mitv.tvhome", "Xiaomi PatchWall Home"),
    ("com.jio.launcher", "Jio STB Home"),
    ("com.jio.media.jiostb.home", "JioOS Launcher"),
    ("com.amazon.tv.launcher", "Fire TV Home"),
    ("com.skyworth.tv.home", "Skyworth Home"),
    ("com.tcl.cyberui", "TCL CyberUI"),
];

pub fn catalog(disabled_pkgs: &[String]) -> Vec<DebloatItem> {
    SAFE_BLOAT_PACKAGES
        .iter()
        .map(|(pkg, label, cat)| DebloatItem {
            pkg: (*pkg).into(),
            label: (*label).into(),
            category: (*cat).into(),
            risk: "safe".into(),
            disabled: disabled_pkgs.iter().any(|d| d == pkg),
        })
        .collect()
}

pub fn launcher_catalog(disabled_pkgs: &[String]) -> Vec<DebloatItem> {
    STOCK_LAUNCHERS
        .iter()
        .map(|(pkg, label)| DebloatItem {
            pkg: (*pkg).into(),
            label: (*label).into(),
            category: "launcher".into(),
            risk: "caution".into(),
            disabled: disabled_pkgs.iter().any(|d| d == pkg),
        })
        .collect()
}

pub fn summary(disabled_count: usize) -> String {
    if disabled_count == 0 {
        format!("Ready ({} safe targets)", SAFE_BLOAT_PACKAGES.len())
    } else {
        format!("{disabled_count} disabled")
    }
}

/// Disable all curated safe bloat packages via Local ADB (never touches core system UI or input).
pub fn run_safe_debloat(files_dir: &Path) -> Result<(Vec<String>, String), String> {
    if !adb::probe_port(DEFAULT_ADB_PORT) {
        return Err("Local ADB (127.0.0.1:5555) is not connected. Enable Wireless/TCP ADB first.".into());
    }
    let mut disabled = Vec::new();
    for (pkg, _label, _cat) in SAFE_BLOAT_PACKAGES {
        if let Ok(out) = adb::disable_package(files_dir, pkg) {
            let low = out.to_ascii_lowercase();
            if low.contains("disabled") || low.contains("new state") {
                disabled.push((*pkg).to_string());
            }
        }
    }
    let msg = if disabled.is_empty() {
        "No matching bloat packages found or already disabled".into()
    } else {
        format!("Disabled {} bloat packages via Local ADB", disabled.len())
    };
    Ok((disabled, msg))
}

pub fn toggle_package(files_dir: &Path, pkg: &str, disable: bool) -> Result<String, String> {
    if disable {
        adb::disable_package(files_dir, pkg)
    } else {
        adb::enable_package(files_dir, pkg)
    }
}

pub fn uninstall_user0(files_dir: &Path, pkg: &str) -> Result<String, String> {
    adb::uninstall_package_user0(files_dir, pkg)
}

/// Enable or disable AdGuard Private DNS (`dns.adguard-dns.com`) over DNS-over-TLS.
pub fn set_adguard_dns(files_dir: &Path, enable: bool) -> Result<String, String> {
    if enable {
        adb::exec_shell(files_dir, DEFAULT_ADB_PORT, "settings put global private_dns_mode hostname")?;
        adb::exec_shell(
            files_dir,
            DEFAULT_ADB_PORT,
            "settings put global private_dns_specifier dns.adguard-dns.com",
        )?;
        Ok("AdGuard Private DNS enabled".into())
    } else {
        adb::exec_shell(files_dir, DEFAULT_ADB_PORT, "settings put global private_dns_mode opportunistic")?;
        adb::exec_shell(files_dir, DEFAULT_ADB_PORT, "settings delete global private_dns_specifier")?;
        Ok("AdGuard Private DNS disabled".into())
    }
}
