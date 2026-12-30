//! Zero-heap-allocation animation engine for FerroDeck v3.0.
//!
//! Combines:
//! - Compile-time 256-sample cubic Bezier lookup tables (`EMPHASIZED_DECEL`, `EASE_OUT_EXPO`)
//!   stored in `.rodata` (1 KB each, L1-cache resident, zero runtime root-finding).
//! - Clamped, auto-sleeping semi-implicit Euler `Spring` physics with momentum preservation.
//! - Branchless single-driver `remap_clamped` property interpolation.
//! - Demand-driven fixed-layout `AnimEngine` whose 60 Hz Slint `Timer` stops completely at rest.

#![allow(dead_code)]

/// 1 KB L1-resident lookup table for a cubic Bezier easing curve.
pub struct BezierLut {
    pub table: [f32; 256],
}

impl BezierLut {
    #[inline(always)]
    pub fn sample(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        let scaled = t * 255.0;
        let idx = scaled as usize;
        if idx >= 255 {
            return self.table[255];
        }
        let frac = scaled - (idx as f32);
        let a = self.table[idx];
        let b = self.table[idx + 1];
        a + (b - a) * frac // Single FMA instruction
    }
}

include!(concat!(env!("OUT_DIR"), "/bezier_luts.rs"));

/// Clamped auto-sleeping semi-implicit Euler spring.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub pos: f32,
    pub vel: f32,
    pub target: f32,
    pub stiffness: f32, // e.g. 280.0 (scalable via Settings slider)
    pub damping: f32,   // e.g. 28.0 (near-critically damped, zero annoying wobble)
    pub active: bool,
}

impl Spring {
    pub const fn new(initial: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            pos: initial,
            vel: 0.0,
            target: initial,
            stiffness,
            damping,
            active: false,
        }
    }

    #[inline]
    pub fn set_tuning(&mut self, stiffness: f32) {
        let k = stiffness.clamp(120.0, 480.0);
        self.stiffness = k;
        // Keep damping near-critical (~0.84 * 2 * sqrt(k)) so motion feels snappy without wobble.
        self.damping = 1.68 * k.sqrt();
    }

    #[inline]
    pub fn set_target(&mut self, target: f32) {
        if (self.target - target).abs() > f32::EPSILON {
            self.target = target;
            self.active = true;
        }
    }

    #[inline]
    pub fn snap(&mut self, value: f32) {
        self.pos = value;
        self.vel = 0.0;
        self.target = value;
        self.active = false;
    }

    /// Impulse helper: kicks velocity cleanly for rapid DPAD mashing momentum.
    #[inline]
    pub fn impulse(&mut self, dv: f32) {
        self.vel += dv;
        self.active = true;
    }

    #[inline]
    pub fn step(&mut self, dt: f32) -> bool {
        if !self.active {
            return false;
        }
        let dt = dt.min(0.033); // Clamp dt so GC/IO hiccups never diverge
        let force = (self.target - self.pos) * self.stiffness;
        let damping = self.vel * self.damping;
        self.vel += (force - damping) * dt;
        self.pos += self.vel * dt;

        if (self.target - self.pos).abs() < 0.001 && self.vel.abs() < 0.005 {
            self.pos = self.target;
            self.vel = 0.0;
            self.active = false;
        }
        self.active
    }
}

/// Fixed-duration LUT tween (zero heap allocation).
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    pub progress: f32,
    pub target: f32,
    pub duration: f32,
    pub active: bool,
}

impl Tween {
    pub const fn new(initial: f32, duration: f32) -> Self {
        Self {
            progress: initial,
            target: initial,
            duration,
            active: false,
        }
    }

    #[inline]
    pub fn set_target(&mut self, target: f32) {
        let tgt = target.clamp(0.0, 1.0);
        if (self.target - tgt).abs() > f32::EPSILON {
            self.target = tgt;
            self.active = true;
        }
    }

    #[inline]
    pub fn snap(&mut self, value: f32) {
        let v = value.clamp(0.0, 1.0);
        self.progress = v;
        self.target = v;
        self.active = false;
    }

    #[inline]
    pub fn step(&mut self, dt: f32) -> bool {
        if !self.active {
            return false;
        }
        let dt = dt.min(0.033);
        let inv_dur = if self.duration > 0.001 { 1.0 / self.duration } else { 100.0 };
        let delta = dt * inv_dur;
        if self.progress < self.target {
            self.progress = (self.progress + delta).min(self.target);
        } else {
            self.progress = (self.progress - delta).max(self.target);
        }
        if (self.target - self.progress).abs() < 0.0005 {
            self.progress = self.target;
            self.active = false;
        }
        self.active
    }

    #[inline(always)]
    pub fn eased(&self, lut: &BezierLut) -> f32 {
        lut.sample(self.progress)
    }
}

/// Branchless clamped linear remapping from `[in_min, in_max]` to `[out_min, out_max]`.
#[inline(always)]
pub fn remap_clamped(t: f32, in_min: f32, in_max: f32, out_min: f32, out_max: f32) -> f32 {
    let denom = in_max - in_min;
    if denom.abs() < f32::EPSILON {
        return out_max;
    }
    let n = ((t - in_min) / denom).clamp(0.0, 1.0);
    out_min + n * (out_max - out_min)
}

/// Derived card visual properties from a single scalar focus driver `t in [0, 1]`.
#[derive(Clone, Copy, Debug)]
pub struct CardAnim {
    pub t: f32,
    pub scale: f32,
    pub y_lift: f32,
    pub rim_alpha: f32,
    pub red_dot_alpha: f32,
}

impl CardAnim {
    #[inline(always)]
    pub fn from_driver(t: f32) -> Self {
        let tc = t.clamp(0.0, 1.0);
        Self {
            t: tc,
            scale: remap_clamped(tc, 0.0, 1.0, 1.00, 1.06),
            y_lift: remap_clamped(tc, 0.0, 1.0, 0.0, -6.0),
            rim_alpha: remap_clamped(tc, 0.15, 0.85, 0.0, 1.0),
            red_dot_alpha: remap_clamped(tc, 0.40, 1.0, 0.0, 1.0),
        }
    }
}

/// Derived drawer visual properties from a single `EMPHASIZED_DECEL` driver `t in [0, 1]`.
#[derive(Clone, Copy, Debug)]
pub struct DrawerAnim {
    pub t: f32,
    pub slide_x: f32,
    pub backdrop_dim: f32,
    pub inner_fade: f32,
}

impl DrawerAnim {
    #[inline(always)]
    pub fn from_driver(t: f32) -> Self {
        let tc = t.clamp(0.0, 1.0);
        Self {
            t: tc,
            slide_x: remap_clamped(tc, 0.0, 1.0, 420.0, 0.0),
            backdrop_dim: remap_clamped(tc, 0.0, 1.0, 0.0, 0.55),
            inner_fade: remap_clamped(tc, 0.25, 1.0, 0.0, 1.0),
        }
    }
}

/// Snapshot pushed into Slint properties each active tick (zero heap allocation).
#[derive(Clone, Copy, Debug)]
pub struct AnimSnapshot {
    pub card: CardAnim,
    pub drawer: DrawerAnim,
    pub nav_pill_x: f32,
    pub shelf_scroll_x: f32,
    pub search_t: f32,
    pub modal_t: f32,
    pub volume_osd_t: f32,
    pub hero_fade_t: f32,
    pub voice_phase: f32,
    pub still_active: bool,
}

/// Fixed-layout zero-allocation animation engine driving all transitions.
#[derive(Clone, Copy, Debug)]
pub struct AnimEngine {
    pub spring_stiffness: f32,
    pub card_focus_t: Spring,
    pub nav_pill_x: Spring,
    pub shelf_scroll_x: Spring,
    pub drawer_tween: Tween,
    pub search_tween: Tween,
    pub modal_tween: Tween,
    pub volume_osd_tween: Tween,
    pub volume_osd_hold_secs: f32,
    pub hero_fade_tween: Tween,
    pub voice_listening: bool,
    pub voice_phase: f32,
    pub hero_debounce_secs: f32,
    pub hero_debounce_pending: bool,
}

impl Default for AnimEngine {
    fn default() -> Self {
        Self::new(280.0)
    }
}

impl AnimEngine {
    pub const fn new(stiffness: f32) -> Self {
        Self {
            spring_stiffness: stiffness,
            card_focus_t: Spring::new(1.0, stiffness, 28.0),
            nav_pill_x: Spring::new(0.0, stiffness, 28.0),
            shelf_scroll_x: Spring::new(0.0, stiffness * 0.85, 26.0),
            drawer_tween: Tween::new(0.0, 0.26),
            search_tween: Tween::new(0.0, 0.22),
            modal_tween: Tween::new(0.0, 0.20),
            volume_osd_tween: Tween::new(0.0, 0.18),
            volume_osd_hold_secs: 0.0,
            hero_fade_tween: Tween::new(1.0, 0.34),
            voice_listening: false,
            voice_phase: 0.0,
            hero_debounce_secs: 0.0,
            hero_debounce_pending: false,
        }
    }

    pub fn set_spring_speed(&mut self, stiffness: f32) {
        let k = stiffness.clamp(120.0, 480.0);
        self.spring_stiffness = k;
        self.card_focus_t.set_tuning(k);
        self.nav_pill_x.set_tuning(k);
        self.shelf_scroll_x.set_tuning(k * 0.85);
    }

    /// Retrigger card focus pop when focus moves to a new tile.
    pub fn pulse_card_focus(&mut self) {
        self.card_focus_t.pos = 0.0;
        self.card_focus_t.vel = 1.6;
        self.card_focus_t.target = 1.0;
        self.card_focus_t.active = true;
    }

    pub fn set_nav_tab(&mut self, tab_idx: i32) {
        self.nav_pill_x.set_target(tab_idx.clamp(0, 4) as f32);
    }

    pub fn set_shelf_scroll(&mut self, x: f32) {
        self.shelf_scroll_x.set_target(x.max(0.0));
    }

    pub fn set_drawer_open(&mut self, open: bool) {
        self.drawer_tween.set_target(if open { 1.0 } else { 0.0 });
    }

    pub fn set_search_open(&mut self, open: bool) {
        self.search_tween.set_target(if open { 1.0 } else { 0.0 });
    }

    pub fn set_modal_open(&mut self, open: bool) {
        self.modal_tween.set_target(if open { 1.0 } else { 0.0 });
    }

    /// Show the floating top-right Volume OSD for 2.0 seconds.
    pub fn trigger_volume_osd(&mut self) {
        self.volume_osd_tween.set_target(1.0);
        self.volume_osd_hold_secs = 2.0;
    }

    /// Schedule a 120 ms debounced hero backdrop decode/swap.
    pub fn schedule_hero_swap(&mut self) {
        self.hero_debounce_secs = 0.120;
        self.hero_debounce_pending = true;
    }

    /// Start the hero backdrop crossfade once the new image finishes decoding.
    pub fn begin_hero_crossfade(&mut self) {
        self.hero_fade_tween.snap(0.0);
        self.hero_fade_tween.set_target(1.0);
    }

    pub fn set_voice_listening(&mut self, listening: bool) {
        self.voice_listening = listening;
        if !listening {
            self.voice_phase = 0.0;
        }
    }

    /// Returns `true` iff any spring, tween, OSD timer, debounce, or waveform needs ticking.
    /// When `false`, the 60 Hz Slint timer stops completely for 0.0% idle CPU.
    #[inline]
    pub fn is_active(&self) -> bool {
        self.card_focus_t.active
            || self.nav_pill_x.active
            || self.shelf_scroll_x.active
            || self.drawer_tween.active
            || self.search_tween.active
            || self.modal_tween.active
            || self.volume_osd_tween.active
            || self.volume_osd_hold_secs > 0.0
            || self.hero_fade_tween.active
            || self.voice_listening
            || self.hero_debounce_pending
    }

    /// Advance every channel by `dt` seconds (internally clamped to `0.033`).
    /// Returns `(snapshot, hero_debounce_fired)`.
    pub fn step(&mut self, dt: f32) -> (AnimSnapshot, bool) {
        let dt_c = dt.clamp(0.001, 0.033);

        self.card_focus_t.step(dt_c);
        self.nav_pill_x.step(dt_c);
        self.shelf_scroll_x.step(dt_c);
        self.drawer_tween.step(dt_c);
        self.search_tween.step(dt_c);
        self.modal_tween.step(dt_c);
        self.hero_fade_tween.step(dt_c);

        if self.volume_osd_hold_secs > 0.0 {
            self.volume_osd_hold_secs = (self.volume_osd_hold_secs - dt_c).max(0.0);
            if self.volume_osd_hold_secs == 0.0 {
                self.volume_osd_tween.set_target(0.0);
            }
        }
        self.volume_osd_tween.step(dt_c);

        if self.voice_listening {
            self.voice_phase = (self.voice_phase + dt_c * 6.2) % std::f32::consts::TAU;
        }

        let mut debounce_fired = false;
        if self.hero_debounce_pending {
            self.hero_debounce_secs -= dt_c;
            if self.hero_debounce_secs <= 0.0 {
                self.hero_debounce_secs = 0.0;
                self.hero_debounce_pending = false;
                debounce_fired = true;
            }
        }

        let drawer_eased = self.drawer_tween.eased(&EMPHASIZED_DECEL);
        let snap = AnimSnapshot {
            card: CardAnim::from_driver(self.card_focus_t.pos),
            drawer: DrawerAnim::from_driver(drawer_eased),
            nav_pill_x: self.nav_pill_x.pos,
            shelf_scroll_x: self.shelf_scroll_x.pos,
            search_t: self.search_tween.eased(&EMPHASIZED_DECEL),
            modal_t: self.modal_tween.eased(&EMPHASIZED_DECEL),
            volume_osd_t: self.volume_osd_tween.eased(&EMPHASIZED_DECEL),
            hero_fade_t: self.hero_fade_tween.eased(&EASE_OUT_EXPO),
            voice_phase: self.voice_phase,
            still_active: self.is_active(),
        };
        (snap, debounce_fired)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lut_endpoints_and_monotonicity() {
        assert_eq!(EMPHASIZED_DECEL.sample(0.0), 0.0);
        assert_eq!(EMPHASIZED_DECEL.sample(1.0), 1.0);
        assert_eq!(EASE_OUT_EXPO.sample(0.0), 0.0);
        assert_eq!(EASE_OUT_EXPO.sample(1.0), 1.0);
        let mut prev = -0.001f32;
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            let v = EMPHASIZED_DECEL.sample(t);
            assert!(v >= prev - 1e-5, "EMPHASIZED_DECEL not monotonic at {t}");
            prev = v;
        }
        // Fast start check for emphasized deceleration
        assert!(EMPHASIZED_DECEL.sample(0.2) > 0.5);
        assert!(EASE_OUT_EXPO.sample(0.25) > 0.55);
    }

    #[test]
    fn spring_converges_and_sleeps() {
        let mut s = Spring::new(0.0, 280.0, 28.0);
        assert!(!s.active);
        s.set_target(1.0);
        assert!(s.active);
        for _ in 0..240 {
            s.step(1.0 / 60.0);
        }
        assert!(!s.active, "spring should auto-sleep at rest");
        assert!((s.pos - 1.0).abs() < 0.002);
        assert_eq!(s.vel, 0.0);
    }

    #[test]
    fn remap_and_card_ranges() {
        assert!((remap_clamped(0.0, 0.15, 0.85, 0.0, 1.0) - 0.0).abs() < 1e-6);
        assert!((remap_clamped(1.0, 0.15, 0.85, 0.0, 1.0) - 1.0).abs() < 1e-6);
        assert!((remap_clamped(0.5, 0.0, 1.0, 1.0, 1.06) - 1.03).abs() < 1e-6);
        let c = CardAnim::from_driver(1.0);
        assert!((c.scale - 1.06).abs() < 1e-5);
        assert!((c.y_lift - (-6.0)).abs() < 1e-5);
        assert!((c.rim_alpha - 1.0).abs() < 1e-5);
        assert!((c.red_dot_alpha - 1.0).abs() < 1e-5);
    }

    #[test]
    fn idle_engine_reports_inactive() {
        let mut eng = AnimEngine::default();
        assert!(!eng.is_active());
        eng.trigger_volume_osd();
        assert!(eng.is_active());
        for _ in 0..200 {
            eng.step(0.016);
        }
        assert!(!eng.is_active(), "Volume OSD must fade out after 2s and stop ticking");
    }
}
