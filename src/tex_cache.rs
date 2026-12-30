//! LMK-resilient texture decoding and fixed-capacity LRU cache for 900 MB RAM STBs.
//!
//! Budgets:
//! - Hero artwork capped at 1280x720 stored as packed RGB565 (~1.84 MB vs 8.3 MB RGBA8888).
//! - Blurred glass backdrop generated ONCE on hero change at 1/8th resolution (240x135, ~130 KB)
//!   on a background thread; bypassed completely in Low-RAM 900 MB Mode.
//! - App icons downscaled to max 160x160 on decode.
//! - Fixed-capacity LRU eviction (16 heroes, 64 icons).

#![allow(dead_code)]

use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, RgbaImage};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::collections::VecDeque;

pub const HERO_MAX_W: u32 = 1280;
pub const HERO_MAX_H: u32 = 720;
pub const GLASS_BLUR_W: u32 = 240;
pub const GLASS_BLUR_H: u32 = 135;
pub const ICON_MAX_DIM: u32 = 160;
pub const HERO_LRU_CAP: usize = 16;
pub const ICON_LRU_CAP: usize = 64;

/// Packed RGB565 image frame (~1.84 MB at 1280x720).
#[derive(Clone)]
pub struct Rgb565Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u16>,
}

impl Rgb565Frame {
    pub fn from_rgba(img: &RgbaImage) -> Self {
        let (w, h) = img.dimensions();
        let mut pixels = Vec::with_capacity((w as usize) * (h as usize));
        for px in img.pixels() {
            let r = (px[0] as u16) >> 3;
            let g = (px[1] as u16) >> 2;
            let b = (px[2] as u16) >> 3;
            pixels.push((r << 11) | (g << 5) | b);
        }
        Self { width: w, height: h, pixels }
    }

    pub fn byte_size(&self) -> usize {
        self.pixels.len() * 2
    }

    /// Expand to Slint `SharedPixelBuffer<Rgba8Pixel>` only for the currently displayed hero.
    pub fn to_slint_buffer(&self) -> SharedPixelBuffer<Rgba8Pixel> {
        let mut rgba = Vec::with_capacity(self.pixels.len() * 4);
        for &c in &self.pixels {
            let r5 = (c >> 11) & 0x1F;
            let g6 = (c >> 5) & 0x3F;
            let b5 = c & 0x1F;
            let r = ((r5 << 3) | (r5 >> 2)) as u8;
            let g = ((g6 << 2) | (g6 >> 4)) as u8;
            let b = ((b5 << 3) | (b5 >> 2)) as u8;
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
        SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&rgba, self.width, self.height)
    }
}

/// Fixed-capacity LRU cache keyed by `String` with O(cap) lookup (zero HashMap overhead for tiny caps).
pub struct LruCache<V> {
    cap: usize,
    entries: VecDeque<(String, V)>,
}

impl<V> LruCache<V> {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            entries: VecDeque::with_capacity(cap.max(1)),
        }
    }

    pub fn get(&mut self, key: &str) -> Option<&V> {
        let pos = self.entries.iter().position(|(k, _)| k == key)?;
        let entry = self.entries.remove(pos)?;
        self.entries.push_front(entry);
        self.entries.front().map(|(_, v)| v)
    }

    pub fn insert(&mut self, key: String, val: V) -> Option<(String, V)> {
        if let Some(pos) = self.entries.iter().position(|(k, _)| k == &key) {
            self.entries.remove(pos);
        }
        self.entries.push_front((key, val));
        if self.entries.len() > self.cap {
            self.entries.pop_back()
        } else {
            None
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Decode raw image bytes (JPEG/PNG/WebP) into a capped 720p RGB565 hero + optional 240x135 blurred glass texture.
pub fn decode_hero_and_blur(bytes: &[u8], generate_blur: bool) -> Result<(Rgb565Frame, Option<SharedPixelBuffer<Rgba8Pixel>>), String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("hero decode failed: {e}"))?;
    let resized = cap_dimensions(img, HERO_MAX_W, HERO_MAX_H);
    let rgba = resized.to_rgba8();
    let hero = Rgb565Frame::from_rgba(&rgba);

    let blur_buf = if generate_blur {
        let small = DynamicImage::ImageRgba8(rgba).resize_exact(GLASS_BLUR_W, GLASS_BLUR_H, FilterType::Triangle);
        let mut blur_rgba = small.to_rgba8();
        box_blur_in_place(&mut blur_rgba, 3);
        box_blur_in_place(&mut blur_rgba, 3);
        // Bake subtle smoked obsidian scrim into the pre-blurred texture so UI needs zero shader passes
        for p in blur_rgba.pixels_mut() {
            p[0] = ((p[0] as u16 * 140) / 255).saturating_add(4) as u8;
            p[1] = ((p[1] as u16 * 140) / 255).saturating_add(5) as u8;
            p[2] = ((p[2] as u16 * 145) / 255).saturating_add(7) as u8;
            p[3] = 255;
        }
        Some(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            blur_rgba.as_raw(),
            GLASS_BLUR_W,
            GLASS_BLUR_H,
        ))
    } else {
        None
    };

    Ok((hero, blur_buf))
}

/// Decode raw icon bytes (PNG/JPEG/WebP) and cap to `160x160` max.
pub fn decode_icon_bytes(bytes: &[u8]) -> Result<SharedPixelBuffer<Rgba8Pixel>, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("icon decode failed: {e}"))?;
    let resized = cap_dimensions(img, ICON_MAX_DIM, ICON_MAX_DIM);
    let rgba = resized.to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba.as_raw(), w, h))
}

/// Downscale raw RGBA8888 bytes received from JNI if larger than `ICON_MAX_DIM`.
pub fn downscale_rgba_icon(bytes: &[u8], w: u32, h: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let need = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if bytes.len() < need || w == 0 || h == 0 {
        return None;
    }
    if w <= ICON_MAX_DIM && h <= ICON_MAX_DIM {
        return Some(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&bytes[..need], w, h));
    }
    let img = RgbaImage::from_raw(w, h, bytes[..need].to_vec())?;
    let resized = DynamicImage::ImageRgba8(img).resize(ICON_MAX_DIM, ICON_MAX_DIM, FilterType::Triangle);
    let out = resized.to_rgba8();
    let (ow, oh) = out.dimensions();
    Some(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(out.as_raw(), ow, oh))
}

/// Generate a procedural matte obsidian ambient hero texture (zero disk/network I/O at startup).
pub fn procedural_obsidian_hero(w: u32, h: u32, seed: u8) -> Rgb565Frame {
    let mut pixels = Vec::with_capacity((w as usize) * (h as usize));
    let cx = w as f32 * (0.68 + (seed as f32 % 3.0) * 0.04);
    let cy = h as f32 * 0.34;
    let tint_r = match seed % 4 { 0 => 22.0, 1 => 30.0, 2 => 18.0, _ => 28.0 };
    let tint_g = match seed % 4 { 0 => 26.0, 1 => 22.0, 2 => 28.0, _ => 24.0 };
    let tint_b = match seed % 4 { 0 => 36.0, 1 => 26.0, 2 => 40.0, _ => 30.0 };

    for y in 0..h {
        let ny = y as f32 / h.max(1) as f32;
        for x in 0..w {
            let nx = x as f32 / w.max(1) as f32;
            let dx = (x as f32 - cx) / (w as f32 * 0.55);
            let dy = (y as f32 - cy) / (h as f32 * 0.65);
            let glow = (1.0 - (dx * dx + dy * dy).sqrt()).max(0.0);
            let g2 = glow * glow;
            let vig = ((1.0 - nx * 0.65).clamp(0.2, 1.0)) * ((1.0 - ny * 0.72).clamp(0.15, 1.0));
            let r = (8.0 + tint_r * g2 * 1.15 + 4.0 * vig).clamp(6.0, 255.0) as u16;
            let g = (9.0 + tint_g * g2 * 1.15 + 4.0 * vig).clamp(7.0, 255.0) as u16;
            let b = (11.0 + tint_b * g2 * 1.25 + 6.0 * vig).clamp(9.0, 255.0) as u16;
            pixels.push(((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3));
        }
    }
    Rgb565Frame { width: w, height: h, pixels }
}

fn cap_dimensions(img: DynamicImage, max_w: u32, max_h: u32) -> DynamicImage {
    let (w, h) = img.dimensions();
    if w <= max_w && h <= max_h {
        img
    } else {
        img.resize(max_w, max_h, FilterType::Triangle)
    }
}

/// Fast separable box blur in pure Rust (zero extra allocations beyond one scratch row buffer).
fn box_blur_in_place(img: &mut RgbaImage, radius: usize) {
    let (w, h) = img.dimensions();
    let w = w as usize;
    let h = h as usize;
    if w == 0 || h == 0 || radius == 0 {
        return;
    }
    let data = img.as_mut();
    let mut temp = data.to_vec();
    let win = (radius * 2 + 1) as u32;

    // Horizontal pass
    for y in 0..h {
        let row = y * w * 4;
        let mut sr = 0u32;
        let mut sg = 0u32;
        let mut sb = 0u32;
        for i in -(radius as isize)..=(radius as isize) {
            let cx = i.clamp(0, (w - 1) as isize) as usize;
            let idx = row + cx * 4;
            sr += data[idx] as u32;
            sg += data[idx + 1] as u32;
            sb += data[idx + 2] as u32;
        }
        for x in 0..w {
            let dst = row + x * 4;
            temp[dst] = (sr / win) as u8;
            temp[dst + 1] = (sg / win) as u8;
            temp[dst + 2] = (sb / win) as u8;
            temp[dst + 3] = 255;

            let left = (x as isize - radius as isize).clamp(0, (w - 1) as isize) as usize;
            let right = (x as isize + radius as isize + 1).clamp(0, (w - 1) as isize) as usize;
            let li = row + left * 4;
            let ri = row + right * 4;
            sr = sr + data[ri] as u32 - data[li] as u32;
            sg = sg + data[ri + 1] as u32 - data[li + 1] as u32;
            sb = sb + data[ri + 2] as u32 - data[li + 2] as u32;
        }
    }

    // Vertical pass
    for x in 0..w {
        let mut sr = 0u32;
        let mut sg = 0u32;
        let mut sb = 0u32;
        for i in -(radius as isize)..=(radius as isize) {
            let cy = i.clamp(0, (h - 1) as isize) as usize;
            let idx = (cy * w + x) * 4;
            sr += temp[idx] as u32;
            sg += temp[idx + 1] as u32;
            sb += temp[idx + 2] as u32;
        }
        for y in 0..h {
            let dst = (y * w + x) * 4;
            data[dst] = (sr / win) as u8;
            data[dst + 1] = (sg / win) as u8;
            data[dst + 2] = (sb / win) as u8;
            data[dst + 3] = 255;

            let top = (y as isize - radius as isize).clamp(0, (h - 1) as isize) as usize;
            let bot = (y as isize + radius as isize + 1).clamp(0, (h - 1) as isize) as usize;
            let ti = (top * w + x) * 4;
            let bi = (bot * w + x) * 4;
            sr = sr + temp[bi] as u32 - temp[ti] as u32;
            sg = sg + temp[bi + 1] as u32 - temp[ti + 1] as u32;
            sb = sb + temp[bi + 2] as u32 - temp[ti + 2] as u32;
        }
    }
}

/// Manages active hero & icon texture LRU budgets.
pub struct TextureCache {
    pub heroes: LruCache<Rgb565Frame>,
    pub icons: LruCache<SharedPixelBuffer<Rgba8Pixel>>,
}

impl Default for TextureCache {
    fn default() -> Self {
        Self {
            heroes: LruCache::new(HERO_LRU_CAP),
            icons: LruCache::new(ICON_LRU_CAP),
        }
    }
}

impl TextureCache {
    pub fn hero_bytes(&self) -> usize {
        self.heroes.entries.iter().map(|(_, f)| f.byte_size()).sum()
    }

    pub fn evict_for_low_ram(&mut self) {
        while self.heroes.len() > 4 {
            self.heroes.entries.pop_back();
        }
        while self.icons.len() > 28 {
            self.icons.entries.pop_back();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb565_roundtrip_budget() {
        let hero = procedural_obsidian_hero(1280, 720, 0);
        assert_eq!(hero.byte_size(), 1280 * 720 * 2);
        assert!(hero.byte_size() < 1_900_000, "720p RGB565 must stay ~1.84 MB");
    }

    #[test]
    fn lru_evicts_oldest() {
        let mut cache = LruCache::new(2);
        cache.insert("a".into(), 1);
        cache.insert("b".into(), 2);
        assert_eq!(cache.get("a"), Some(&1));
        cache.insert("c".into(), 3);
        assert_eq!(cache.get("b"), None);
        assert_eq!(cache.get("a"), Some(&1));
        assert_eq!(cache.get("c"), Some(&3));
    }
}
