//! Spatial depth: one smoothed parallax vector `P` that turns the 3D objects toward the viewer.
//!
//! `P` is in CSS px. Desktop drives it from the pointer position relative to the viewport centre.
//! Touch devices drive it from `deviceorientation` (relative to the pose at the first event, which
//! recentres slowly so any holding angle works), or from a slow Lissajous drift when no sensor
//! event arrives within 2 s of the first touch. Reduced motion keeps `P` at zero. While the user
//! drags, pinches or the camera flies, `P` eases back to zero so navigation stays stable.
//!
//! Meshes turn toward the viewer by `norm() * TILT_DEG`. The layers themselves never move: the
//! background stays still under the pointer.

use glam::DVec2;
use wasm_bindgen::JsCast;

use crate::motion::FollowSpring;

/// Largest mesh turn (degrees) per axis.
pub const TILT_DEG: f32 = 9.0;

const MAX_DESKTOP_PX: f64 = 12.0;
const MAX_PHONE_PX: f64 = 10.0;
/// Device tilt (degrees) that maps to the full parallax range.
const GYRO_RANGE_DEG: f64 = 20.0;
/// Time constant (s) of the gyro pose recentring.
const GYRO_RECENTRE_S: f64 = 4.0;
/// Wait (ms) after the first touch before falling back to the drift.
const GYRO_WAIT_MS: f64 = 2000.0;
const DRIFT_PX: f64 = 4.0;

pub struct Parallax {
    x: FollowSpring,
    y: FollowSpring,
    is_touch: bool,
    /// Pointer left the window (desktop): `P` returns to zero.
    pointer_out: bool,
    /// Latest `(beta, gamma)` in degrees and the recentring base.
    gyro_raw: Option<(f64, f64)>,
    gyro_base: Option<(f64, f64)>,
    /// Screen rotation in quarter turns (0 = portrait), from `screen.orientation.angle`.
    screen_quarter: i32,
    first_touch_ms: Option<f64>,
    asked_permission: bool,
    /// `?parallax-debug`: force `P` to this vector (screenshot gate).
    debug: Option<DVec2>,
    max_px: f64,
}

impl Parallax {
    pub fn new(is_touch: bool, debug: bool) -> Self {
        Self {
            x: FollowSpring::new(0.0),
            y: FollowSpring::new(0.0),
            is_touch,
            pointer_out: false,
            gyro_raw: None,
            gyro_base: None,
            screen_quarter: 0,
            first_touch_ms: None,
            asked_permission: false,
            debug: debug.then_some(DVec2::new(12.0, 8.0)),
            max_px: MAX_DESKTOP_PX,
        }
    }

    /// `P` scaled to -1..1 per axis, used for the mesh turn.
    pub fn norm(&self) -> (f32, f32) {
        ((self.x.value / self.max_px) as f32, (self.y.value / self.max_px) as f32)
    }

    pub fn pointer_left(&mut self) {
        self.pointer_out = true;
    }

    pub fn on_orientation(&mut self, beta: f64, gamma: f64, screen_angle_deg: f64) {
        self.gyro_raw = Some((beta, gamma));
        // A rotation of the screen changes which sensor axis is "up": start again from the new pose.
        let angle = (screen_angle_deg.rem_euclid(360.0) / 90.0).round() as i32 % 4;
        if angle != self.screen_quarter {
            self.screen_quarter = angle;
            self.gyro_base = None;
        }
        if self.gyro_base.is_none() {
            self.gyro_base = Some((beta, gamma));
        }
    }

    pub fn on_touch_start(&mut self, now_ms: f64) {
        self.first_touch_ms.get_or_insert(now_ms);
    }

    /// iOS asks for sensor access inside a user gesture; call from `touchend`, once.
    pub fn on_touch_end(&mut self) {
        if self.asked_permission || !self.is_touch {
            return;
        }
        self.asked_permission = true;
        let Some(win) = web_sys::window() else { return };
        let Ok(ctor) = js_sys::Reflect::get(&win, &"DeviceOrientationEvent".into()) else { return };
        let Ok(f) = js_sys::Reflect::get(&ctor, &"requestPermission".into()) else { return };
        let Some(f) = f.dyn_ref::<js_sys::Function>() else { return };
        if let Ok(p) = f.call0(&ctor) {
            if let Some(p) = p.dyn_ref::<js_sys::Promise>() {
                // A rejection (denied or unsupported) is ignored; the drift takes over.
                let _ = p.catch(&wasm_bindgen::closure::Closure::once(|_: wasm_bindgen::JsValue| {}));
            }
        }
    }

    /// Advance one frame. `pointer` is the pointer in CSS px when it is over the page, `calm` is
    /// true while the user navigates, `viewport` is the CSS size, `now_ms` a monotonic clock.
    /// Returns true while `P` is still moving.
    pub fn step(&mut self, dt_sec: f64, now_ms: f64, viewport: DVec2, phone: bool, pointer: Option<DVec2>, calm: bool, reduced: bool) -> bool {
        self.max_px = if phone { MAX_PHONE_PX } else { MAX_DESKTOP_PX };
        let mut target = DVec2::ZERO;
        if let Some(d) = self.debug {
            target = d;
        } else if !reduced && !calm {
            if self.is_touch {
                target = self.touch_target(dt_sec, now_ms);
            } else if let (Some(p), false) = (pointer, self.pointer_out) {
                let n = ((p - viewport * 0.5) / (viewport * 0.5)).clamp(DVec2::splat(-1.0), DVec2::splat(1.0));
                target = if n.length() > 1.0 { n / n.length() } else { n } * self.max_px;
            }
        }
        self.x.set_target(target.x);
        self.y.set_target(target.y);
        let a = self.x.step(dt_sec);
        let b = self.y.step(dt_sec);
        a | b
    }

    pub fn pointer_moved(&mut self) {
        self.pointer_out = false;
    }

    fn touch_target(&mut self, dt_sec: f64, now_ms: f64) -> DVec2 {
        if let (Some((rb, rg)), Some((bb, bg))) = (self.gyro_raw, self.gyro_base) {
            let k = 1.0 - (-dt_sec / GYRO_RECENTRE_S).exp();
            let base = (bb + (rb - bb) * k, bg + (rg - bg) * k);
            self.gyro_base = Some(base);
            let d = DVec2::new(rg - base.1, rb - base.0) / GYRO_RANGE_DEG;
            // Device axes to screen axes for the current screen rotation (portrait, 90, 180, 270 degrees).
            let d = match self.screen_quarter {
                1 => DVec2::new(d.y, -d.x),
                2 => DVec2::new(-d.x, -d.y),
                3 => DVec2::new(-d.y, d.x),
                _ => d,
            };
            let n = d
                .clamp(DVec2::splat(-1.0), DVec2::splat(1.0));
            return n * self.max_px;
        }
        match self.first_touch_ms {
            Some(t0) if now_ms - t0 > GYRO_WAIT_MS => {
                let t = now_ms * 0.001;
                DVec2::new((t * 0.55).sin(), (t * 0.37 + 1.0).sin()) * DRIFT_PX
            }
            _ => DVec2::ZERO,
        }
    }
}
