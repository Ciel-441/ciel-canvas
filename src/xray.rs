//! X-ray view (showpiece U4): the live canvas comes apart into its real render passes, shown as cards
//! floating in 3D that you can orbit, with labels and flow lines.
//!
//! This module owns the state: the open and close animation, the orbit camera, hover and keyboard
//! highlight, the DOM labels (a `role="dialog"` container) and the extra render targets the view needs
//! (a grid-only target and a final target). `gfx::xray::XrayRenderer` draws the cards; `App::render_gl`
//! feeds it the pipeline's textures. When the view is closed the pipeline renders exactly as before.

use std::cell::Cell;
use std::rc::Rc;

use glam::{DVec2, Mat4, Vec3, Vec4};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, HtmlElement};

use crate::camera::Viewport;
use crate::gfx::RenderTarget;
use crate::motion::Tween;
use crate::overlay::{apply_transform_if_dirty, CachedTransform};

pub const LAYERS: usize = 7;

/// Pass names and the shaders that write them, bottom to top.
pub const LAYER_INFO: [(&str, &str); LAYERS] = [
    ("Grid", "grid.frag"),
    ("Back layer", "tree.frag · particles.frag · mesh.frag · shadow.frag"),
    ("Depth of field", "blur.frag"),
    ("Focus layer", "mesh.frag · schematic.frag"),
    ("Composite", "blit.frag · line.frag"),
    ("Frost", "blur.frag"),
    ("Final", "glass.frag"),
];

/// Card border colors per layer.
pub const LAYER_TINT: [[f32; 3]; LAYERS] = [
    [0.46, 0.75, 1.00],
    [0.58, 0.52, 0.96],
    [0.40, 0.68, 0.98],
    [0.94, 0.28, 0.66],
    [0.76, 0.30, 0.98],
    [0.62, 0.82, 1.00],
    [0.97, 0.86, 0.62],
];

const FOV_Y_DEG: f32 = 40.0;
const OPEN_MS: f64 = 700.0;
const CLOSE_MS: f64 = 500.0;
const FADE_MS: f64 = 150.0;

/// Extra targets that exist only while the view is open.
pub struct XrayTargets {
    pub grid: RenderTarget,
    pub final_: RenderTarget,
    /// Fraction of the canvas size (0.5 on phones and at quality step 3 and above).
    pub scale: f64,
}

impl XrayTargets {
    pub fn destroy(&self, gl: &glow::Context) {
        self.grid.destroy(gl);
        self.final_.destroy(gl);
    }
}

/// One frame's camera and layer placement.
pub struct Pose {
    pub view_proj: Mat4,
    pub models: [Mat4; LAYERS],
    pub z: [f32; LAYERS],
    pub aspect: f32,
    /// Explode amount, 0 collapsed to 1 apart.
    pub e: f32,
}

pub struct Xray {
    pub open: bool,
    pose_t: Tween,
    /// Reduced motion: opacity of the collapsed frame drawn over the exploded view (crossfade).
    cover: Tween,
    reduced: bool,
    user_yaw: f64,
    user_pitch: f64,
    dolly: f64,
    /// Base yaw and pitch of the current screen shape, so orbit limits stay at plus or minus 70 and 45 degrees.
    base: Cell<(f64, f64)>,
    hovered: Option<usize>,
    tapped: Option<usize>,
    dom_focus: Rc<Cell<Option<usize>>>,
    drag: Option<DVec2>,
    drag_dist: f64,
    pinch: Option<f64>,
    touch_last: DVec2,

    root: HtmlElement,
    close_btn: HtmlElement,
    labels: Vec<HtmlElement>,
    meta_els: Vec<HtmlElement>,
    caches: Vec<CachedTransform>,
    hot_applied: Option<usize>,
    return_focus: Option<HtmlElement>,
    overlay_root: Element,

    pub targets: Option<XrayTargets>,
    last_pose: Option<(Mat4, [f32; LAYERS], f32)>,
}

impl Xray {
    pub fn build(doc: &Document, parent: &Element, reduced: bool, on_close: Rc<dyn Fn()>) -> Result<Self, JsValue> {
        let root = doc.create_element("div")?.dyn_into::<HtmlElement>()?;
        root.set_id("xray-root");
        root.set_class_name("xray");
        root.set_attribute("role", "dialog")?;
        root.set_attribute("aria-label", "Render pipeline X-ray")?;
        root.set_attribute("aria-hidden", "true")?;

        let close_btn = doc.create_element("button")?.dyn_into::<HtmlElement>()?;
        close_btn.set_class_name("xray-close");
        close_btn.set_attribute("type", "button")?;
        close_btn.set_attribute("aria-label", "Close X-ray")?;
        close_btn.set_inner_html("<span>Close</span><kbd>Esc</kbd>");
        {
            let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
                e.stop_propagation();
                on_close();
            });
            close_btn.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
            cb.forget();
        }
        root.append_child(&close_btn)?;

        let hint = doc.create_element("p")?;
        hint.set_class_name("xray-hint");
        hint.set_text_content(Some("Drag to orbit · scroll or pinch to zoom · Tab through the passes"));
        root.append_child(&hint)?;

        let dom_focus = Rc::new(Cell::new(None));
        let mut labels = Vec::with_capacity(LAYERS);
        let mut meta_els = Vec::with_capacity(LAYERS);
        for i in 0..LAYERS {
            let b = doc.create_element("button")?.dyn_into::<HtmlElement>()?;
            b.set_class_name("xray-label");
            b.set_attribute("type", "button")?;
            let num = doc.create_element("span")?;
            num.set_class_name("xray-num");
            num.set_text_content(Some(&format!("{:02}", i + 1)));
            let name = doc.create_element("span")?;
            name.set_class_name("xray-name");
            name.set_text_content(Some(LAYER_INFO[i].0));
            let meta = doc.create_element("span")?.dyn_into::<HtmlElement>()?;
            meta.set_class_name("xray-meta");
            b.append_child(&num)?;
            b.append_child(&name)?;
            b.append_child(&meta)?;
            for (ev, val) in [("focus", Some(i)), ("blur", None)] {
                let f = dom_focus.clone();
                let cb = Closure::<dyn FnMut()>::new(move || f.set(val));
                b.add_event_listener_with_callback(ev, cb.as_ref().unchecked_ref())?;
                cb.forget();
            }
            root.append_child(&b)?;
            labels.push(b);
            meta_els.push(meta);
        }
        parent.append_child(&root)?;

        Ok(Self {
            open: false,
            pose_t: Tween::new(0.0),
            cover: Tween::new(0.0),
            reduced,
            user_yaw: 0.0,
            user_pitch: 0.0,
            dolly: 1.0,
            base: Cell::new((-28.0, 18.0)),
            hovered: None,
            tapped: None,
            dom_focus,
            drag: None,
            drag_dist: 0.0,
            pinch: None,
            touch_last: DVec2::ZERO,
            root,
            close_btn,
            labels,
            meta_els,
            caches: (0..LAYERS).map(|_| CachedTransform::default()).collect(),
            hot_applied: None,
            return_focus: None,
            overlay_root: parent.clone(),
            targets: None,
            last_pose: None,
        })
    }

    /// True while the view is open or still animating closed: the extra passes run and input goes here.
    pub fn active(&self) -> bool {
        self.open || self.pose_t.current > 0.0005 || self.pose_t.active || self.cover.active
    }

    /// Set each label's shader list and resolution, e.g. "blur.frag · 360 × 225 (1/4)".
    pub fn set_layer_meta(&self, metas: &[String; LAYERS]) {
        for (el, m) in self.meta_els.iter().zip(metas.iter()) {
            el.set_text_content(Some(m));
        }
        for (i, b) in self.labels.iter().enumerate() {
            let _ = b.set_attribute("aria-label", &format!("{}: {}", LAYER_INFO[i].0, metas[i]));
        }
    }

    pub fn open_now(&mut self, doc: &Document) {
        if self.open {
            return;
        }
        self.open = true;
        self.user_yaw = 0.0;
        self.user_pitch = 0.0;
        self.dolly = 1.0;
        self.hovered = None;
        self.tapped = None;
        self.return_focus = doc.active_element().and_then(|e| e.dyn_into::<HtmlElement>().ok());
        if self.reduced {
            self.pose_t.snap(1.0);
            self.cover.snap(1.0);
            self.cover.to(0.0, FADE_MS);
        } else {
            self.cover.snap(0.0);
            self.pose_t.to(1.0, OPEN_MS);
        }
        let _ = self.root.class_list().add_1("is-open");
        let _ = self.root.set_attribute("aria-hidden", "false");
        let _ = self.overlay_root.class_list().add_1("is-xray");
        let _ = self.close_btn.focus();
    }

    pub fn close(&mut self) {
        if !self.open {
            return;
        }
        self.open = false;
        self.drag = None;
        self.pinch = None;
        if self.reduced {
            self.cover.to(1.0, FADE_MS);
        } else {
            self.pose_t.to(0.0, CLOSE_MS);
        }
        let _ = self.root.class_list().remove_1("is-open");
        let _ = self.root.set_attribute("aria-hidden", "true");
        let _ = self.overlay_root.class_list().remove_1("is-xray");
        if let Some(el) = self.return_focus.take() {
            let _ = el.focus();
        }
    }

    pub fn toggle(&mut self, doc: &Document) {
        if self.open {
            self.close();
        } else {
            self.open_now(doc);
        }
    }

    /// Advance the animations. Returns true while something moves.
    pub fn step(&mut self, dt_ms: f64) -> bool {
        let mut anim = self.pose_t.step(dt_ms);
        anim |= self.cover.step(dt_ms);
        // Reduced motion close: once the cover is opaque the exploded pose goes away.
        if self.reduced && !self.open && !self.cover.active && self.cover.current > 0.999 {
            self.pose_t.snap(0.0);
            self.cover.snap(0.0);
        }
        anim || self.open
    }

    /// Opacity of the collapsed frame drawn over the cards (reduced-motion crossfade, otherwise 0).
    pub fn cover(&self) -> f32 {
        self.cover.current as f32
    }

    /// The highlighted layer: keyboard focus first, then hover or tap.
    pub fn hot(&self) -> Option<usize> {
        self.dom_focus.get().or(self.hovered).or(self.tapped)
    }

    /// Camera and card placement for this frame (or for `e = 0` with `collapsed`).
    pub fn pose(&self, vp: Viewport, collapsed: bool) -> Pose {
        let aspect = (vp.width / vp.height.max(1.0)) as f32;
        let e = if collapsed { 0.0 } else { self.pose_t.current.clamp(0.0, 1.0) as f32 };
        let d0 = 1.0 / (FOV_Y_DEG.to_radians() * 0.5).tan();
        // Tall phone screens: a shallower turn and a higher view keep the whole stack inside the width.
        let (base_yaw, base_pitch, gap) = if aspect < 1.0 { (-16.0, 24.0, 0.7) } else { (-28.0, 18.0, 0.95) };
        self.base.set((base_yaw as f64, base_pitch as f64));
        let spacing = gap * e;
        let yaw = ((base_yaw + self.user_yaw).clamp(-70.0, 70.0) as f32 * e).to_radians();
        let pitch = ((base_pitch + self.user_pitch).clamp(-45.0, 45.0) as f32 * e).to_radians();
        let pull = if aspect < 1.0 { 1.75 } else { 1.55 };
        let dist = d0 * (1.0 + pull * e) * (self.dolly as f32).powf(e);
        let eye = Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos()) * dist;
        let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
        let proj = Mat4::perspective_rh_gl(FOV_Y_DEG.to_radians(), aspect, 0.05, 100.0);
        let view_proj = proj * view;
        let mut z = [0.0f32; LAYERS];
        let mut models = [Mat4::IDENTITY; LAYERS];
        for i in 0..LAYERS {
            z[i] = (i as f32 - 3.0) * spacing;
            models[i] = Mat4::from_translation(Vec3::new(0.0, 0.0, z[i])) * Mat4::from_scale(Vec3::new(aspect, 1.0, 1.0));
        }
        Pose { view_proj, models, z, aspect, e }
    }

    /// Remember the pose drawn this frame for hit testing and labels.
    pub fn record_pose(&mut self, p: &Pose) {
        self.last_pose = Some((p.view_proj, p.z, p.aspect));
    }

    /// Project a point to CSS px.
    pub fn project(view_proj: Mat4, p: Vec3, vp: Viewport) -> Option<DVec2> {
        let c = view_proj * Vec4::new(p.x, p.y, p.z, 1.0);
        if c.w <= 1e-4 {
            return None;
        }
        let n = c.truncate() / c.w;
        Some(DVec2::new((n.x as f64 + 1.0) * 0.5 * vp.width, (1.0 - n.y as f64) * 0.5 * vp.height))
    }

    /// The front-most card under a CSS-px point.
    fn hit(&self, px: DVec2, vp: Viewport) -> Option<usize> {
        let (vpm, z, aspect) = self.last_pose?;
        let inv = vpm.inverse();
        let nx = (px.x / vp.width * 2.0 - 1.0) as f32;
        let ny = (1.0 - px.y / vp.height * 2.0) as f32;
        let a = inv * Vec4::new(nx, ny, -1.0, 1.0);
        let b = inv * Vec4::new(nx, ny, 1.0, 1.0);
        let o = a.truncate() / a.w;
        let d = b.truncate() / b.w - o;
        let mut best: Option<(f32, usize)> = None;
        for i in 0..LAYERS {
            if d.z.abs() < 1e-6 {
                continue;
            }
            let s = (z[i] - o.z) / d.z;
            if s <= 0.0 {
                continue;
            }
            let q = o + d * s;
            if q.x.abs() <= aspect && q.y.abs() <= 1.0 && best.map(|(bs, _)| s < bs).unwrap_or(true) {
                best = Some((s, i));
            }
        }
        best.map(|(_, i)| i)
    }

    pub fn pointer_down(&mut self, px: DVec2) {
        self.drag = Some(px);
        self.drag_dist = 0.0;
    }

    pub fn pointer_move(&mut self, px: DVec2, vp: Viewport) {
        if let Some(last) = self.drag {
            let d = px - last;
            self.drag_dist += d.length();
            self.orbit(d);
            self.drag = Some(px);
        } else {
            self.hovered = self.hit(px, vp);
        }
    }

    pub fn pointer_up(&mut self, px: DVec2, vp: Viewport) {
        if self.drag.take().is_some() && self.drag_dist < 6.0 {
            self.tapped = self.hit(px, vp);
        }
    }

    pub fn pointer_left(&mut self) {
        self.hovered = None;
    }

    fn orbit(&mut self, d: DVec2) {
        let (by, bp) = self.base.get();
        self.user_yaw = (self.user_yaw - d.x * 0.25).clamp(-70.0 - by, 70.0 - by);
        self.user_pitch = (self.user_pitch + d.y * 0.2).clamp(-45.0 - bp, 45.0 - bp);
    }

    pub fn wheel(&mut self, dy: f64) {
        self.dolly = (self.dolly * (dy * 0.0015).exp()).clamp(0.55, 2.2);
    }

    /// Touch: one finger orbits, two fingers pinch to dolly.
    pub fn touch_start(&mut self, pts: &[DVec2]) {
        match pts {
            [p] => {
                self.drag = Some(*p);
                self.drag_dist = 0.0;
                self.touch_last = *p;
                self.pinch = None;
            }
            [p0, p1, ..] => {
                self.drag = None;
                self.pinch = Some((*p1 - *p0).length().max(1.0));
            }
            _ => {}
        }
    }

    pub fn touch_move(&mut self, pts: &[DVec2]) {
        match pts {
            [p] => {
                if let Some(last) = self.drag {
                    let d = *p - last;
                    self.drag_dist += d.length();
                    self.orbit(d);
                    self.drag = Some(*p);
                    self.touch_last = *p;
                }
            }
            [p0, p1, ..] => {
                let dist = (*p1 - *p0).length().max(1.0);
                if let Some(last) = self.pinch {
                    self.dolly = (self.dolly * (last / dist)).clamp(0.55, 2.2);
                }
                self.pinch = Some(dist);
            }
            _ => {}
        }
    }

    pub fn touch_end(&mut self, vp: Viewport) {
        if self.drag.take().is_some() && self.drag_dist < 8.0 {
            self.tapped = self.hit(self.touch_last, vp);
        }
        self.pinch = None;
    }

    /// Tab and Shift+Tab cycle the close button and the layer labels inside the dialog.
    pub fn cycle_focus(&self, doc: &Document, back: bool) {
        let n = LAYERS + 1;
        let cur = doc.active_element().and_then(|ae| {
            if ae == *self.close_btn.unchecked_ref::<Element>() {
                Some(0)
            } else {
                self.labels.iter().position(|l| ae == *l.unchecked_ref::<Element>()).map(|i| i + 1)
            }
        });
        let next = match cur {
            Some(c) => (c + if back { n - 1 } else { 1 }) % n,
            None => 0,
        };
        let _ = if next == 0 { self.close_btn.focus() } else { self.labels[next - 1].focus() };
    }

    /// Place each label at its card's projected top-left corner (transform writes only when changed).
    pub fn update_labels(&mut self, vp: Viewport, p: &Pose, moving: bool) {
        let hot = self.hot();
        if hot != self.hot_applied {
            if let Some(old) = self.hot_applied {
                let _ = self.labels[old].class_list().remove_1("is-hot");
            }
            if let Some(new) = hot {
                let _ = self.labels[new].class_list().add_1("is-hot");
            }
            self.hot_applied = hot;
        }
        let op = if self.open { (p.e as f64 - 0.35).max(0.0) / 0.65 } else { 0.0 };
        for i in 0..LAYERS {
            let corner = Vec3::new(-p.aspect, 1.0, p.z[i]);
            let pos = Self::project(p.view_proj, corner, vp).unwrap_or(DVec2::new(-500.0, -500.0));
            let o = if hot.is_some() && hot != Some(i) { op * 0.55 } else { op };
            apply_transform_if_dirty(&self.labels[i], &mut self.caches[i], pos.x, pos.y - 4.0, 1.0, o, moving, 5);
        }
    }
}
