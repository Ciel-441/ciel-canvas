//! State of the liquid glass hero name: the signed distance field metadata, the pour-in animation,
//! the pointer ripples and the per-frame values the glass shader needs.
//!
//! The SDF texture itself lives in `GlassRenderer` (`hero_tex`); `tools/build_hero_sdf.py` documents the
//! asset. The glass quad follows the DOM `.hero-name`: `Overlay::update_hero_pos` measures it, and
//! `HeroGlass::step` turns that rectangle plus the pointer into uniforms.

use crate::motion::ease;
use glam::DVec2;
use serde::Deserialize;

#[derive(Deserialize, Clone, Copy)]
struct LineBox {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Deserialize, Clone, Copy)]
struct InkBox {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

/// Contents of `assets/hero/name_sdf.json` (lengths in texture px).
#[derive(Deserialize, Clone, Copy)]
pub struct HeroMeta {
    tex_w: f32,
    tex_h: f32,
    spread_em: f32,
    line: LineBox,
    ink: InkBox,
}

/// Screen rectangle of the DOM name's line box in CSS px (scale already applied) and its block alpha.
#[derive(Clone, Copy, Default)]
pub struct HeroGeom {
    pub rect: [f64; 4],
    pub alpha: f64,
    pub valid: bool,
}

const RIPPLES: usize = 4;
const RIPPLE_GAP_MS: f64 = 120.0;
const POUR_MS: f64 = 900.0;
const FADE_MS: f64 = 150.0;

pub struct HeroGlass {
    meta: Option<HeroMeta>,
    tex_loaded: bool,
    /// The glass has started to appear (and the DOM name fades out).
    pub shown: bool,
    pour_elapsed: f64,
    pour_dur: f64,
    /// Reduced motion: no meniscus, the glass fades in instead.
    fade_only: bool,
    last_ptr: DVec2,
    last_spawn_ms: f64,
    next_ripple: usize,
    /// Press or tap position (CSS px) waiting to become a ripple.
    pub tap: Option<DVec2>,

    // Uniform values for the frame (alpha 0 skips the hero branch in the shader).
    pub alpha: f32,
    pub rect: [f32; 4],
    pub map: [f32; 4],
    pub ink: [f32; 4],
    pub pour: f32,
    pub time: f32,
    pub motion: f32,
    pub em: f32,
    pub spread_em: f32,
    pub pointer: [f32; 2],
    pub ripples: [[f32; 3]; RIPPLES],
}

impl HeroGlass {
    pub fn new() -> Self {
        Self {
            meta: None,
            tex_loaded: false,
            shown: false,
            pour_elapsed: 0.0,
            pour_dur: POUR_MS,
            fade_only: false,
            last_ptr: DVec2::new(-1e4, -1e4),
            last_spawn_ms: -1e6,
            next_ripple: 0,
            tap: None,
            alpha: 0.0,
            rect: [0.0; 4],
            map: [0.0; 4],
            ink: [0.0; 4],
            pour: 0.0,
            time: 0.0,
            motion: 1.0,
            em: 72.0,
            spread_em: 0.12,
            pointer: [-1e4, -1e4],
            ripples: [[0.0, 0.0, -1e3]; RIPPLES],
        }
    }

    pub fn set_meta(&mut self, meta: HeroMeta) {
        self.meta = Some(meta);
    }

    pub fn set_texture_loaded(&mut self, ok: bool) {
        self.tex_loaded = ok;
    }

    /// Both the SDF texture and its metadata arrived.
    pub fn ready(&self) -> bool {
        self.tex_loaded && self.meta.is_some()
    }

    /// Start the glass: poured in over 900 ms, at once for a skipped opening, a short fade for reduced motion.
    pub fn show(&mut self, instant: bool, reduced: bool) {
        self.shown = true;
        self.fade_only = reduced;
        self.pour_dur = if instant {
            0.0
        } else if reduced {
            FADE_MS
        } else {
            POUR_MS
        };
        self.pour_elapsed = 0.0;
    }

    /// Advance the animation and fill the uniforms.
    pub fn step(
        &mut self,
        dt_ms: f64,
        now_ms: f64,
        t_sec: f64,
        geom: &HeroGeom,
        vp: (f64, f64),
        pointer: Option<DVec2>,
        reduced: bool,
    ) {
        self.alpha = 0.0;
        let Some(meta) = self.meta.filter(|_| self.shown && geom.valid) else {
            return;
        };
        self.pour_elapsed += dt_ms;
        let t = if self.pour_dur <= 0.0 { 1.0 } else { (self.pour_elapsed / self.pour_dur).clamp(0.0, 1.0) };
        let e = ease(t);

        // Off screen or invisible: the shader skips the hero entirely.
        let [x, y, w, h] = geom.rect;
        if geom.alpha <= 0.004 || x + w < 0.0 || y + h < 0.0 || x > vp.0 || y > vp.1 {
            return;
        }

        self.rect = [x as f32, y as f32, w as f32, h as f32];
        let l = meta.line;
        self.map = [l.x / meta.tex_w, l.y / meta.tex_h, l.w / meta.tex_w, l.h / meta.tex_h];
        let k = meta.ink;
        self.ink = [(k.x0 - l.x) / l.w, (k.y0 - l.y) / l.h, (k.x1 - l.x) / l.w, (k.y1 - l.y) / l.h];
        self.em = (h / 1.04) as f32;
        self.spread_em = meta.spread_em;
        self.time = t_sec as f32;
        self.motion = if reduced { 0.0 } else { 1.0 };
        self.pour = if self.fade_only { 1.0 } else { e as f32 };
        self.alpha = (geom.alpha * if self.fade_only { e } else { 1.0 }) as f32;

        let pad = 0.2 * self.em as f64;
        let near = |p: DVec2| p.x >= x - pad && p.x <= x + w + pad && p.y >= y - pad && p.y <= y + h + pad;
        let can_ripple = !reduced && t >= 1.0;
        let mut spawn = None;
        match pointer {
            Some(p) => {
                self.pointer = [p.x as f32, p.y as f32];
                if near(p) && (p - self.last_ptr).length() > 2.0 && now_ms - self.last_spawn_ms >= RIPPLE_GAP_MS {
                    spawn = Some(p);
                }
                self.last_ptr = p;
            }
            None => {
                self.pointer = [-1e4, -1e4];
                self.last_ptr = DVec2::new(-1e4, -1e4);
            }
        }
        if let Some(p) = self.tap.take().filter(|&p| near(p)) {
            spawn = Some(p);
        }
        if let Some(p) = spawn.filter(|_| can_ripple) {
            self.ripples[self.next_ripple] = [p.x as f32, p.y as f32, t_sec as f32];
            self.next_ripple = (self.next_ripple + 1) % RIPPLES;
            self.last_spawn_ms = now_ms;
        }
    }
}
