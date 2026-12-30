//! Pure-Rust Obsidian & atmospheric scene catalog (replaces `Scenes.java`, 110 KB).

#![allow(dead_code)]

pub struct ScenePreset {
    pub id: &'static str,
    pub label: &'static str,
    pub bg_asset: &'static str,
    pub seed: u8,
}

pub const SCENE_PRESETS: &[ScenePreset] = &[
    ScenePreset { id: "obsidian", label: "Industrial Obsidian", bg_asset: "", seed: 0 },
    ScenePreset { id: "night", label: "Night Silhouette", bg_asset: "backgrounds/scene-night.jpg", seed: 1 },
    ScenePreset { id: "fog", label: "Misty Fog", bg_asset: "backgrounds/scene-fog.jpg", seed: 2 },
    ScenePreset { id: "golden", label: "Golden Hour", bg_asset: "backgrounds/scene-golden.jpg", seed: 3 },
    ScenePreset { id: "water", label: "Waterline", bg_asset: "backgrounds/scene-water.jpg", seed: 0 },
    ScenePreset { id: "dawn", label: "Rainforest Dawn", bg_asset: "backgrounds/scene-dawn.jpg", seed: 1 },
];

pub fn find_scene(id: &str) -> &'static ScenePreset {
    SCENE_PRESETS
        .iter()
        .find(|s| s.id == id)
        .unwrap_or(&SCENE_PRESETS[0])
}
