use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use glam::{DVec2, Mat3};
use glow::HasContext;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{
    Document, FocusEvent, HtmlCanvasElement, HtmlElement, KeyboardEvent,
    PointerEvent, TouchEvent, WebGl2RenderingContext, WheelEvent, Window,
};

mod a11y;
mod camera;
mod content;
mod palette;
mod parallax;
mod gfx;
mod hud;
mod input;
mod motion;
mod overlay;
mod perf;
mod route;
mod world;
mod xray;

use a11y::A11yOutline;
use camera::{Camera, Viewport};
use gfx::blur::BlurRenderer;
use gfx::frame::FrameRenderer;
use gfx::glass::{GlassPhase, GlassRenderer, LiquidGlass};
use gfx::grid::GridRenderer;
use gfx::hero::{HeroGlass, HeroMeta};
use gfx::mesh::{
    fetch_bytes, load_image_checked, load_image_to_texture, parse_cmsh, rotation_from_euler, GpuMesh, LineRenderer,
    MeshDrawParams, MeshRenderer,
};
use gfx::particles::{Anchor, Particles};
use gfx::schematic::SchematicRenderer;
use gfx::shadow::ShadowRenderer;
use gfx::tree::{branch_index_for_kind, color_for_kind, TreeDrawParams, TreeRenderer};
use gfx::xray::{LayerDraw, XrayRenderer};
use gfx::{PipelineTargets, RenderTarget};
use hud::Hud;
use input::{find_magnetic_target, hit_test_nodes, GestureMode, InputState};
use motion::{ease, FollowSpring, Tween};
use overlay::Overlay;
use parallax::Parallax;
use perf::PerfMonitor;
use world::{NodeId, ObjectKind, World};
use xray::{Xray, XrayTargets, LAYERS, LAYER_INFO, LAYER_TINT};

const LEVEL0_MESHES: &[&str] = &[
    "frame.cmsh",
    "csotic_solid.cmsh",
    "uip_solid.cmsh",
    "kiln_solid.cmsh",
    "ingrassia_solid.cmsh",
];

/// Coin-face textures by object kind (see `kind_to_int`).
const FACE_TEXTURES: &[(usize, &str)] = &[
    (0, "/assets/avatar.webp"),
    (2, "/assets/logos/kiln.webp"),
    (4, "/assets/logos/csotic.webp"),
    (5, "/assets/logos/ingrassia.webp"),
    (6, "/assets/logos/uip.webp"),
    (9, "/assets/logos/part1.webp"),
    (10, "/assets/logos/part2.webp"),
    (11, "/assets/logos/part3.webp"),
    (12, "/assets/logos/part4.webp"),
    (13, "/assets/logos/part5.webp"),
    (14, "/assets/logos/part6.webp"),
];

const PART_MESHES: &[&str] = &[];

#[derive(Clone)]
struct NodeVisual {
    opacity: Tween,
    hover: Tween,
    press: Tween,
    flash: Tween,
    tilt_yaw: FollowSpring,
    tilt_pitch: FollowSpring,
    hero_yaw: Tween,
    hero_pitch: Tween,
    rise_px: Tween,
    bloom: Tween,
    sig_active: bool,
    sig_elapsed_ms: f64,
    sig_duration_ms: f64,
    sig_mix: Tween,
    uip_spin_deg: f64,
}

impl NodeVisual {
    fn new(start_op: f64) -> Self {
        Self {
            opacity: Tween::new(start_op),
            hover: Tween::new(0.0),
            press: Tween::new(0.0),
            flash: Tween::new(0.0),
            tilt_yaw: FollowSpring::new(0.0),
            tilt_pitch: FollowSpring::new(0.0),
            hero_yaw: Tween::new(0.0),
            hero_pitch: Tween::new(0.0),
            rise_px: Tween::new(0.0),
            bloom: Tween::new(1.0),
            sig_active: false,
            sig_elapsed_ms: 0.0,
            sig_duration_ms: 1000.0,
            sig_mix: Tween::new(0.0),
            uip_spin_deg: 0.0,
        }
    }

    fn trigger_signature(&mut self, kind: ObjectKind, reduced: bool) {
        if reduced {
            return;
        }
        let dur = match kind {
            ObjectKind::About => 900.0,
            ObjectKind::Salivo => 600.0,
            ObjectKind::Kiln => 600.0,
            ObjectKind::Skills => 780.0,
            ObjectKind::Csotic => 500.0,
            ObjectKind::Ingrassia => 1200.0,
            ObjectKind::Uip => 650.0,
            _ => 0.0,
        };
        if dur > 0.0 {
            self.sig_active = true;
            self.sig_elapsed_ms = 0.0;
            self.sig_duration_ms = dur;
            self.sig_mix.to(1.0, 160.0);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpeningMode {
    Playing,
    FastForward,
    SkippedFade,
    Done,
}

struct OpeningState {
    mode: OpeningMode,
    elapsed_ms: f64,
    ff_elapsed_ms: f64,
    grid_alpha: f64,
    hud_alpha: f64,
    hairline_alpha: f64,
    name_chars: usize,
    tag_chars: usize,
    name_times: Vec<f64>,
    objects_started: [bool; 8],
    camera_started: bool,
    hint_shown: bool,
}

impl OpeningState {
    fn new(world: &World, skip_to_fade: bool) -> Self {
        let mut name_times = Vec::new();
        let mut acc = 520.0;
        for (i, _) in world.name.chars().enumerate() {
            name_times.push(acc);
            let jit = (((i * 37 + 11) % 41) as f64) - 20.0; // +-20 ms jitter
            acc += (95.0 + jit).max(60.0);
        }
        Self {
            mode: if skip_to_fade { OpeningMode::SkippedFade } else { OpeningMode::Playing },
            elapsed_ms: 0.0,
            ff_elapsed_ms: 0.0,
            grid_alpha: if skip_to_fade { 0.0 } else { 0.0 },
            hud_alpha: 0.0,
            hairline_alpha: 0.0,
            name_chars: if skip_to_fade { world.name.chars().count() } else { 0 },
            tag_chars: if skip_to_fade { world.tagline.chars().count() } else { 0 },
            name_times,
            objects_started: [false; 8],
            camera_started: false,
            hint_shown: false,
        }
    }
}

#[derive(Debug, Clone)]
enum FocusPhase {
    None,
    Focusing {
        node_id: NodeId,
        flight_ms: f64,
        elapsed_ms: f64,
        hero_turned: bool,
        glass_started: bool,
        text_started: bool,
        parts_started: bool,
    },
    Focused {
        node_id: NodeId,
        parts_started: bool,
    },
    Leaving {
        old_node: NodeId,
        target_parent: Option<NodeId>,
        elapsed_ms: f64,
        glass_retracted: bool,
        camera_started: bool,
    },
}

struct App {
    gl: Rc<glow::Context>,
    canvas: HtmlCanvasElement,
    doc: Document,
    world: World,
    cam: Camera,
    vp: Viewport,
    dpr: f64,
    reduced_motion: bool,
    /// Spatial-depth vector shared by the grid, back layer, mesh tilt (and U3 particles).
    parallax: Parallax,
    list_view: bool,
    palette: palette::Palette,

    // Renderers & targets
    targets: PipelineTargets,
    grid: GridRenderer,
    tree: TreeRenderer,
    schematic: SchematicRenderer,
    meshes: MeshRenderer,
    shadows: ShadowRenderer,
    lines: LineRenderer,
    blur: BlurRenderer,
    glass_gfx: GlassRenderer,
    frame_gfx: FrameRenderer,
    glass: LiquidGlass,
    hero: HeroGlass,
    /// GPU particle field: nebula at the root, a shell around the focused project (U3).
    particles: Particles,
    /// Last frame's step in seconds, for the particle simulation.
    frame_dt_sec: f64,
    /// `?perf-log`: log the PerfMonitor average once, this many ms after start.
    perf_log_at: Option<f64>,
    /// X-ray exploded view of the render passes (U4) and its card renderer.
    xray: Xray,
    xray_gfx: XrayRenderer,

    // UI layers
    overlay: Overlay,
    hud: Hud,
    a11y: A11yOutline,
    perf: PerfMonitor,

    // State
    input: InputState,
    visuals: Vec<NodeVisual>,
    opening: OpeningState,
    focus_phase: FocusPhase,
    focused_node: Option<NodeId>,
    dof_radius: Tween,
    dawn_blend: Tween,
    kiln_ember_sleep: Tween,
    tree_grow: f64,
    tree_alpha: Tween,
    tree_ripple_world: DVec2,
    tree_ripple_t: f64,
    tree_hover_branch: i32,
    tree_hover_pulse_t: f64,
    pointer_world_prev: DVec2,
    pointer_world_vel: DVec2,
    schematic_grow: Tween,
    parts_visible_for: Option<NodeId>,
    preloaded_shots: HashSet<String>,

    // Debug 12-level zoom test (Section 5.2)
    debug_zoom_active: bool,
    debug_zoom_elapsed_ms: f64,

    // Timing & sleep
    start_ms: f64,
    last_frame_ms: f64,
    last_input_ms: f64,
    raf_id: Option<i32>,
    hidden: bool,
    assets_loaded: bool,
    load_bar_el: Option<HtmlElement>,
}

fn performance_now() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map(|p| p.now())
        .unwrap_or(0.0)
}

fn query_reduced_motion(win: &Window) -> bool {
    win.match_media("(prefers-reduced-motion: reduce)")
        .ok()
        .flatten()
        .map(|m| m.matches())
        .unwrap_or(false)
}

fn query_is_touch(win: &Window) -> bool {
    win.match_media("(pointer: coarse)")
        .ok()
        .flatten()
        .map(|m| m.matches())
        .unwrap_or(false)
}

impl App {
    fn compute_viewport_and_dpr(win: &Window, perf: &PerfMonitor) -> (Viewport, f64) {
        let w = win.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1024.0).max(1.0);
        let h = win.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(768.0).max(1.0);
        let raw_dpr = win.device_pixel_ratio();
        let cap = if perf.force_dpr_1() {
            1.0
        } else if w < 768.0 {
            1.5
        } else {
            2.0
        };
        (Viewport { width: w, height: h }, raw_dpr.clamp(1.0, cap))
    }

    fn resize(&mut self) {
        let Some(win) = web_sys::window() else { return };
        let was_phone = self.vp.is_phone();
        let (vp, dpr) = Self::compute_viewport_and_dpr(&win, &self.perf);
        self.vp = vp;
        self.dpr = dpr;
        if vp.is_phone() != was_phone {
            self.world.relayout_for_viewport(vp.is_phone());
            self.tree.ensure_layout(&self.gl, &self.world, vp.is_phone());
            if self.focused_node.is_none() && self.cam.anchor == 0 {
                let (p, s) = Camera::start_view_pose(&self.world, vp);
                self.cam.offset = p;
                self.cam.scale = s;
                self.cam.target_scale = s;
            }
        }
        let pw = (vp.width * dpr).round() as i32;
        let ph = (vp.height * dpr).round() as i32;
        let size_changed = self.canvas.width() as i32 != pw || self.canvas.height() as i32 != ph;
        if size_changed {
            self.canvas.set_width(pw.max(1) as u32);
            self.canvas.set_height(ph.max(1) as u32);
        }
        // Rebuild the targets when the canvas size or the quality step's frost divisor changes;
        // otherwise a quality step that only changes the divisor would never take effect.
        let fdiv = self.perf.frost_divisor();
        if size_changed || fdiv != self.targets.frost_div {
            if let Ok(new_t) = PipelineTargets::new(&self.gl, pw, ph, fdiv) {
                self.targets.destroy(&self.gl);
                self.targets = new_t;
            }
        }
        // FrameRenderer::resize is a no-op when the size is unchanged, so the half-res quality step applies here too.
        let fw = if self.perf.frame_half_res() { (pw / 2).max(1) } else { pw.max(1) };
        let fh = if self.perf.frame_half_res() { (ph / 2).max(1) } else { ph.max(1) };
        self.frame_gfx.resize(&self.gl, fw, fh);
        self.glass.resize_open_panel(vp, None);
        self.overlay.mark_hero_dirty();
        // X-ray targets follow the canvas size; they are recreated on the next frame while open.
        if let Some(xt) = self.xray.targets.take() {
            xt.destroy(&self.gl);
        }
    }

    /// Create the X-ray's grid-only and final targets (half resolution on phones and at quality step 3+),
    /// and write each layer's label: shaders and resolution.
    fn ensure_xray_targets(&mut self, pw: i32, ph: i32) {
        let scale = if self.vp.is_phone() || self.perf.quality_step >= 3 { 0.5 } else { 1.0 };
        let (w, h) = (((pw as f64) * scale).round() as i32, ((ph as f64) * scale).round() as i32);
        if let Some(xt) = &self.xray.targets {
            if xt.grid.width == w.max(1) && xt.grid.height == h.max(1) {
                return;
            }
        }
        if let Some(xt) = self.xray.targets.take() {
            xt.destroy(&self.gl);
        }
        let (Ok(grid), Ok(final_)) = (RenderTarget::new(&self.gl, w, h, false), RenderTarget::new(&self.gl, w, h, false)) else {
            return;
        };
        let t = &self.targets;
        let half = if scale < 1.0 { " (1/2)" } else { "" };
        let frac = |n: i32| format!(" (1/{n})");
        let sizes: [(i32, i32, String); LAYERS] = [
            (grid.width, grid.height, half.to_string()),
            (t.back.width, t.back.height, String::new()),
            (t.back_blur_a.width, t.back_blur_a.height, frac(2)),
            (t.focus.width, t.focus.height, String::new()),
            (t.scene.width, t.scene.height, String::new()),
            (t.frost_a.width, t.frost_a.height, frac(t.frost_div)),
            (final_.width, final_.height, half.to_string()),
        ];
        let metas: [String; LAYERS] = std::array::from_fn(|i| {
            let (w, h, f) = &sizes[i];
            format!("{} · {w} × {h}{f}", LAYER_INFO[i].1)
        });
        self.xray.set_layer_meta(&metas);
        self.xray.targets = Some(XrayTargets { grid, final_, scale });
    }

    /// Present the X-ray: the seven pass textures as cards in 3D, back to front, with flow lines between them.
    fn present_xray(&mut self, pw: i32, ph: i32, res_px: (f32, f32)) -> u32 {
        let gl = self.gl.clone();
        let Some(xt) = &self.xray.targets else { return 0 };
        let t = &self.targets;
        let texes = [xt.grid.color, t.back.color, t.back_blur_a.color, t.focus.color, t.scene.color, t.frost_a.color, xt.final_.color];
        let opaque = [true, false, false, false, true, true, true];
        let final_tex = xt.final_.color;
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(0, 0, pw, ph);
            gl.clear_color(0.027, 0.031, 0.047, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        let pose = self.xray.pose(self.vp, false);
        self.xray.record_pose(&pose);
        // Back to front by distance from the camera (clip w); stable, so equal depths keep pass order.
        let mut order: [usize; LAYERS] = std::array::from_fn(|i| i);
        let dist = |i: usize| (pose.view_proj * pose.models[i] * glam::Vec4::new(0.0, 0.0, 0.0, 1.0)).w;
        order.sort_by(|&a, &b| dist(b).partial_cmp(&dist(a)).unwrap_or(std::cmp::Ordering::Equal));
        let hot = self.xray.hot();
        let e = pose.e;
        let mut draws = 0;
        for &i in &order {
            let dim = if hot.is_some() && hot != Some(i) { 0.5 } else { 1.0 };
            self.xray_gfx.draw(
                &gl,
                &LayerDraw {
                    tex: texes[i],
                    mvp: pose.view_proj * pose.models[i],
                    alpha: 1.0 - (1.0 - dim) * e,
                    card: if opaque[i] { 0.0 } else { e },
                    border: e * if hot == Some(i) { 1.8 } else { 0.8 },
                    opaque: opaque[i],
                    tint: LAYER_TINT[i],
                },
            );
            draws += 1;
        }
        // Flow lines: from each card's center to the next, arching upward
        if e > 0.01 {
            for i in 0..LAYERS - 1 {
                let c0 = glam::Vec3::new(0.0, 0.0, pose.z[i]);
                let c1 = glam::Vec3::new(0.0, 0.0, pose.z[i + 1]);
                let mid = (c0 + c1) * 0.5 + glam::Vec3::new(0.0, 0.42, 0.0);
                let pts = [c0, mid, c1].map(|p| Xray::project(pose.view_proj, p, self.vp));
                if let [Some(a), Some(b), Some(c)] = pts {
                    // The hairline shader draws paper at 8% per unit of opacity: 9 makes a bright flow line.
                    self.lines.draw_quadratic(&gl, a * self.dpr, b * self.dpr, c * self.dpr, res_px, self.dpr, 9.0 * e);
                    draws += 1;
                }
            }
        }
        // Reduced motion: the normal frame fades over the exploded view
        let cover = self.xray.cover();
        if cover > 0.001 {
            let flat = self.xray.pose(self.vp, true);
            self.xray_gfx.draw(
                &gl,
                &LayerDraw {
                    tex: final_tex,
                    mvp: flat.view_proj * flat.models[LAYERS - 1],
                    alpha: cover,
                    card: 0.0,
                    border: 0.0,
                    opaque: true,
                    tint: [0.0; 3],
                },
            );
            draws += 1;
        }
        self.xray.update_labels(self.vp, &pose, true);
        draws
    }

    fn mark_activity(&mut self, now_ms: f64) {
        self.last_input_ms = now_ms;
        self.kiln_ember_sleep.to(1.0, 160.0);
    }

    fn node_screen_edge_point(&self, node_id: NodeId) -> DVec2 {
        let node = self.world.node(node_id);
        let parent = node.parent.unwrap_or(0);
        let sp = self.cam.world_to_screen(&self.world, parent, node.local_pos, self.vp);
        let r_css = node.local_radius * self.cam.scale;
        if self.vp.is_phone() {
            // Section 16: condensing comes out of object's bottom edge on phones
            DVec2::new(sp.x, sp.y + r_css * 0.85)
        } else {
            DVec2::new(sp.x + r_css * 0.85, sp.y)
        }
    }

    fn focus_node(&mut self, target_id: NodeId, push_history: bool, now_ms: f64) {
        if target_id == 0 {
            self.leave_to_root(push_history, now_ms);
            return;
        }
        self.mark_activity(now_ms);
        self.hud.dismiss_hint();
        self.fast_forward_opening();

        if push_history {
            route::push_route(&self.world, target_id);
        }
        self.a11y.announce_focus(&self.world, Some(target_id));
        self.a11y.sync_focus(Some(target_id));

        self.cam.focus_hint = Some(target_id);
        let prev = self.focused_node;
        let is_sibling_switch = matches!(
            prev,
            Some(old) if old != target_id && matches!(self.glass.phase, GlassPhase::Open | GlassPhase::Condensing | GlassPhase::SiblingMorph)
        );

        // Update dawn tint target: min(depth / 6, 1) over 800 ms
        let depth = self.world.node(target_id).depth as f64;
        self.dawn_blend.to((depth / 6.0).min(1.0), 800.0);

        if self.world.node(target_id).depth >= 1 {
            self.schematic_grow.snap(0.0);
            self.schematic_grow.to(1.0, if self.reduced_motion { 120.0 } else { 720.0 });
        } else {
            self.schematic_grow.to(0.0, 220.0);
        }
        self.tree_alpha.to(0.45, 420.0);

        // Release press animation
        self.visuals[target_id].press.to(0.0, 120.0);
        self.visuals[target_id].trigger_signature(self.world.node(target_id).kind, self.reduced_motion);

        // Fly camera
        self.cam.fly_to(&self.world, target_id, self.vp, self.reduced_motion);
        let flight_ms = self.cam.flight.as_ref().map(|f| f.duration_ms).unwrap_or(0.0);

        // Breadcrumb update
        self.hud.set_focused(&self.doc, &self.world, Some(target_id), self.vp.is_phone(), self.reduced_motion);

        if is_sibling_switch {
            let old = prev.unwrap();
            self.focused_node = Some(target_id);
            self.overlay.set_panel_content(&self.doc, &self.world, target_id, self.reduced_motion);
            self.glass.start_sibling_morph(self.vp, None, self.reduced_motion);

            // Fade old out/blur, bring new into sharp focus (Section 10.3)
            self.visuals[old].hero_yaw.to(0.0, 420.0);
            self.visuals[old].hero_pitch.to(0.0, 420.0);
            self.visuals[target_id].hero_yaw.to(-18.0, 600.0);
            self.visuals[target_id].hero_pitch.to(8.0, 600.0);

            // Hide parts that aren't children of target_id and aren't target_id itself
            if self.world.node(target_id).depth <= 1 {
                for i in 1..self.world.nodes.len() {
                    let n = self.world.node(i);
                    if n.depth >= 2 && n.parent != Some(target_id) {
                        self.visuals[i].opacity.to(0.0, 240.0);
                        self.visuals[i].rise_px.to(8.0, 240.0);
                    }
                }
                if self.parts_visible_for != Some(target_id) {
                    self.parts_visible_for = None;
                }
            }

            // Keep target_id and its ancestors sharp at 1.0, fade unrelated depth-1 objects to 28%
            for i in 1..self.world.nodes.len() {
                let n = self.world.node(i);
                if i == target_id || self.world.is_ancestor(i, target_id) {
                    self.visuals[i].opacity.to(1.0, 420.0);
                } else if n.depth == 1 {
                    self.visuals[i].opacity.to(0.28, 420.0);
                }
            }
            self.dof_radius.to(6.0, 420.0);
            self.focus_phase = FocusPhase::Focused {
                node_id: target_id,
                parts_started: self.parts_visible_for == Some(target_id),
            };
        } else {
            self.focused_node = Some(target_id);
            // Unfocused objects fade to 28% and blur to 6 px (420 ms)
            for i in 1..self.world.nodes.len() {
                let n = self.world.node(i);
                if i == target_id || self.world.is_ancestor(i, target_id) {
                    self.visuals[i].opacity.to(1.0, 420.0);
                } else if n.depth == 1 {
                    self.visuals[i].opacity.to(0.28, 420.0);
                }
            }
            self.dof_radius.to(if self.reduced_motion { 0.0 } else { 6.0 }, 420.0);

            if self.reduced_motion {
                self.overlay.set_panel_content(&self.doc, &self.world, target_id, true);
                let edge = self.node_screen_edge_point(target_id);
                self.glass.start_condense(edge, self.vp, None, true);
                self.show_parts_for(target_id);
                self.focus_phase = FocusPhase::Focused {
                    node_id: target_id,
                    parts_started: true,
                };
            } else {
                self.focus_phase = FocusPhase::Focusing {
                    node_id: target_id,
                    flight_ms,
                    elapsed_ms: 0.0,
                    hero_turned: false,
                    glass_started: false,
                    text_started: false,
                    parts_started: false,
                };
            }
        }
    }

    fn leave_focus_one_level(&mut self, push_history: bool, now_ms: f64) {
        let Some(cur) = self.focused_node else { return };
        let parent = self.world.node(cur).parent.unwrap_or(0);
        if parent == 0 {
            self.leave_to_root(push_history, now_ms);
        } else {
            self.focus_node(parent, push_history, now_ms);
        }
    }

    fn leave_to_root(&mut self, push_history: bool, now_ms: f64) {
        self.mark_activity(now_ms);
        let old = self.focused_node.take();
        self.cam.focus_hint = None;
        if push_history {
            route::push_route(&self.world, 0);
        }
        self.a11y.announce_focus(&self.world, None);
        self.hud.set_focused(&self.doc, &self.world, None, self.vp.is_phone(), self.reduced_motion);
        self.dawn_blend.to(0.0, 800.0);
        self.schematic_grow.to(0.0, if self.reduced_motion { 120.0 } else { 240.0 });
        self.tree_alpha.to(1.0, 420.0);

        if let Some(old_id) = old {
            self.hide_all_parts();
            for i in 1..self.world.nodes.len() {
                if self.world.node(i).depth == 1 {
                    self.visuals[i].hero_yaw.to(0.0, 300.0);
                    self.visuals[i].hero_pitch.to(0.0, 300.0);
                }
            }
            if self.reduced_motion {
                let edge = self.node_screen_edge_point(old_id);
                self.glass.start_retract(edge, true);
                self.cam.fly_to(&self.world, 0, self.vp, true);
                for i in 1..self.world.nodes.len() {
                    if self.world.node(i).depth == 1 {
                        self.visuals[i].opacity.to(1.0, 160.0);
                    }
                }
                self.dof_radius.to(0.0, 160.0);
                self.focus_phase = FocusPhase::None;
            } else {
                self.focus_phase = FocusPhase::Leaving {
                    old_node: old_id,
                    target_parent: None,
                    elapsed_ms: 0.0,
                    glass_retracted: false,
                    camera_started: false,
                };
            }
        } else {
            self.cam.fly_to(&self.world, 0, self.vp, self.reduced_motion);
            self.focus_phase = FocusPhase::None;
        }
    }

    fn show_parts_for(&mut self, parent_id: NodeId) {
        self.parts_visible_for = Some(parent_id);
        let children = self.world.node(parent_id).children.clone();
        for (idx, &cid) in children.iter().enumerate() {
            if self.reduced_motion {
                self.visuals[cid].opacity.snap(1.0);
                self.visuals[cid].rise_px.snap(0.0);
            } else {
                // Start 400 ms ease, 50 ms apart (stagger handled via delay or quick sequence)
                let dur = 400.0 + idx as f64 * 50.0;
                self.visuals[cid].opacity.to(1.0, dur);
                self.visuals[cid].rise_px.snap(8.0);
                self.visuals[cid].rise_px.to(0.0, dur);
            }
        }
    }

    fn hide_all_parts(&mut self) {
        for i in 1..self.world.nodes.len() {
            if self.world.node(i).depth >= 2 && self.visuals[i].opacity.target_val > 0.005 {
                let dur = if self.reduced_motion { 120.0 } else { 220.0 };
                self.visuals[i].opacity.to(0.0, dur);
                self.visuals[i].rise_px.to(8.0, dur);
            }
        }
        self.parts_visible_for = None;
    }

    fn fast_forward_opening(&mut self) {
        if matches!(self.opening.mode, OpeningMode::Playing | OpeningMode::SkippedFade) {
            self.opening.mode = OpeningMode::FastForward;
            self.opening.ff_elapsed_ms = 0.0;
        }
    }

    fn toggle_list_view(&mut self) {
        self.list_view = !self.list_view;
        self.hud.set_list_mode(self.list_view);
        if let Some(root) = self.doc.document_element() {
            if self.list_view {
                let _ = root.class_list().add_1("in-list-view");
                if let Some(lv) = self.doc.get_element_by_id("list-view") {
                    let _ = lv.remove_attribute("hidden");
                    if let Ok(he) = lv.dyn_into::<HtmlElement>() {
                        let _ = he.focus();
                    }
                }
            } else {
                let _ = root.class_list().remove_1("in-list-view");
                if let Some(lv) = self.doc.get_element_by_id("list-view") {
                    let _ = lv.set_attribute("hidden", "");
                }
            }
        }
    }

    fn step_opening(&mut self, dt_ms: f64) -> bool {
        match self.opening.mode {
            OpeningMode::Done => return false,
            OpeningMode::SkippedFade => {
                self.opening.elapsed_ms += dt_ms;
                let t = (self.opening.elapsed_ms / 400.0).clamp(0.0, 1.0);
                let e = ease(t);
                self.opening.grid_alpha = e;
                self.opening.hud_alpha = e;
                self.opening.hairline_alpha = e;
                self.tree_grow = if self.reduced_motion { 1.0 } else { e };
                self.tree_alpha.snap(if self.focused_node.is_some() { 0.45 * e } else { e });
                self.overlay.set_hero_text(&self.world.name, &self.world.tagline, false, 0.0);
                if self.focused_node.is_none() {
                    for &cid in &self.world.node(0).children {
                        self.visuals[cid].opacity.snap(e);
                        self.visuals[cid].rise_px.snap((1.0 - e) * 8.0);
                        self.visuals[cid].bloom.snap(1.0);
                    }
                }
                self.hud.set_opacity(e);
                if t >= 1.0 {
                    self.tree_grow = 1.0;
                    self.opening.mode = OpeningMode::Done;
                    if !self.reduced_motion && self.focused_node.is_none() {
                        self.opening.hint_shown = true;
                    }
                }
                return true;
            }
            OpeningMode::FastForward => {
                self.opening.ff_elapsed_ms += dt_ms;
                let t = (self.opening.ff_elapsed_ms / 120.0).clamp(0.0, 1.0);
                let e = ease(t);
                self.opening.grid_alpha = self.opening.grid_alpha.max(e);
                self.opening.hud_alpha = self.opening.hud_alpha.max(e);
                self.opening.hairline_alpha = self.opening.hairline_alpha.max(e);
                self.tree_grow = self.tree_grow.max(e);
                if self.focused_node.is_none() {
                    self.tree_alpha.to(1.0, 120.0);
                }
                self.overlay.set_hero_text(&self.world.name, &self.world.tagline, false, 0.0);
                let (end_p, end_s) = Camera::start_view_pose(&self.world, self.vp);
                if !self.opening.camera_started && self.focused_node.is_none() {
                    self.cam.fly_to_pose_in_root(end_p, end_s, &self.world, self.vp, Some(120.0));
                    self.opening.camera_started = true;
                }
                for &cid in &self.world.node(0).children {
                    if self.visuals[cid].opacity.target_val < 0.99 {
                        self.visuals[cid].opacity.to(1.0, 120.0);
                        self.visuals[cid].rise_px.to(0.0, 120.0);
                    }
                    if self.visuals[cid].bloom.target_val < 0.99 {
                        self.visuals[cid].bloom.to(1.0, 120.0);
                    }
                }
                self.hud.set_opacity(self.opening.hud_alpha);
                if t >= 1.0 {
                    self.tree_grow = 1.0;
                    self.opening.mode = OpeningMode::Done;
                    self.opening.hud_alpha = 1.0;
                    self.hud.set_opacity(1.0);
                }
                return true;
            }
            OpeningMode::Playing => {
                self.opening.elapsed_ms += dt_ms;
                let ms = self.opening.elapsed_ms;

                // Tree radial grow-out (260 ms .. 2200 ms) from roots & twin trunk out to all 8 boughs
                let tree_t = ((ms - 260.0) / 1940.0).clamp(0.0, 1.0);
                self.tree_grow = ease(tree_t);
                let tree_op_t = ((ms - 200.0) / 360.0).clamp(0.0, 1.0);
                self.tree_alpha.snap(ease(tree_op_t));

                // 0..300 ms grid fade in
                self.opening.grid_alpha = ease((ms / 300.0).clamp(0.0, 1.0));

                // Name typing 520..900 ms
                let name_n = self.opening.name_times.iter().filter(|&&t| ms >= t).count();
                self.opening.name_chars = name_n;
                let name_str: String = self.world.name.chars().take(name_n).collect();

                // Tagline typing starting at 1430 ms at 24 ms/char
                let tag_total = self.world.tagline.chars().count();
                let tag_n = if ms >= 1430.0 {
                    (((ms - 1430.0) / 24.0).floor() as usize).min(tag_total)
                } else {
                    0
                };
                self.opening.tag_chars = tag_n;
                let tag_str: String = self.world.tagline.chars().take(tag_n).collect();

                // Caret visibility & blink (150ms appear, 530ms blink, fades out over 300ms after tagline finishes)
                let tag_end_ms = 1430.0 + tag_total as f64 * 24.0;
                let (caret_vis, caret_op) = if ms < 150.0 {
                    (false, 0.0)
                } else if ms < 520.0 || (name_n >= self.world.name.chars().count() && ms < 1430.0) {
                    let blink = (((ms - 150.0) / 530.0).floor() as i32) % 2 == 0;
                    (true, if blink { 1.0 } else { 0.0 })
                } else if ms <= tag_end_ms {
                    (true, 1.0)
                } else if ms < tag_end_ms + 300.0 {
                    (true, 1.0 - (ms - tag_end_ms) / 300.0)
                } else {
                    (false, 0.0)
                };
                self.overlay.set_hero_text(&name_str, &tag_str, caret_vis, caret_op);

                // 1600 ms: camera eases from 1.12x to start view over 900 ms
                if ms >= 1600.0 && !self.opening.camera_started {
                    self.opening.camera_started = true;
                    let (end_p, end_s) = Camera::start_view_pose(&self.world, self.vp);
                    self.cam.fly_to_pose_in_root(end_p, end_s, &self.world, self.vp, Some(900.0));
                }

                // 1550 ms: 8 objects bloom outward along the growing branches
                let children = self.world.node(0).children.clone();
                for (i, &cid) in children.iter().enumerate() {
                    if i < 8 && !self.opening.objects_started[i] && ms >= 1550.0 + i as f64 * 55.0 {
                        self.opening.objects_started[i] = true;
                        self.visuals[cid].opacity.to(1.0, 480.0);
                        self.visuals[cid].rise_px.snap(8.0);
                        self.visuals[cid].rise_px.to(0.0, 480.0);
                        self.visuals[cid].bloom.snap(0.0);
                        self.visuals[cid].bloom.to(1.0, 680.0);
                        if self.world.node(cid).kind == ObjectKind::Kiln {
                            self.opening.hairline_alpha = 0.01;
                        }
                    }
                }
                if self.opening.objects_started[2] {
                    let kt = ((ms - 1700.0) / 400.0).clamp(0.0, 1.0);
                    self.opening.hairline_alpha = ease(kt);
                }

                // 2600 ms: HUD fades in over 300 ms
                if ms >= 2600.0 {
                    let ht = ((ms - 2600.0) / 300.0).clamp(0.0, 1.0);
                    self.opening.hud_alpha = ease(ht);
                    self.hud.set_opacity(self.opening.hud_alpha);
                }

                // 2800 ms: hint line fades in
                if ms >= 2800.0 {
                    self.opening.hint_shown = true;
                }

                let tag_end_ms = 1430.0 + tag_total as f64 * 24.0;
                if ms >= tag_end_ms + 300.0 {
                    self.tree_grow = 1.0;
                    self.overlay.set_hero_text(&self.world.name, &self.world.tagline, false, 0.0);
                    self.opening.mode = OpeningMode::Done;
                }
                return true;
            }
        }
    }

    fn step_focus_sequence(&mut self, dt_ms: f64) -> bool {
        match self.focus_phase.clone() {
            FocusPhase::None => false,
            FocusPhase::Focusing {
                node_id,
                flight_ms,
                mut elapsed_ms,
                mut hero_turned,
                mut glass_started,
                mut text_started,
                parts_started,
            } => {
                elapsed_ms += dt_ms;
                if !hero_turned && elapsed_ms >= 0.55 * flight_ms {
                    hero_turned = true;
                    self.visuals[node_id].hero_yaw.to(-18.0, 600.0);
                    self.visuals[node_id].hero_pitch.to(8.0, 600.0);
                }
                if !glass_started && elapsed_ms >= 0.70 * flight_ms {
                    glass_started = true;
                    let edge = self.node_screen_edge_point(node_id);
                    self.glass.start_condense(edge, self.vp, None, false);
                }
                if !text_started && elapsed_ms >= 0.70 * flight_ms + 600.0 {
                    text_started = true;
                    self.overlay.set_panel_content(&self.doc, &self.world, node_id, false);
                }
                if !parts_started && matches!(self.glass.phase, GlassPhase::Open) && elapsed_ms >= 0.70 * flight_ms + 920.0 {
                    self.show_parts_for(node_id);
                    self.focus_phase = FocusPhase::Focused { node_id, parts_started: true };
                    return true;
                }
                self.focus_phase = FocusPhase::Focusing {
                    node_id,
                    flight_ms,
                    elapsed_ms,
                    hero_turned,
                    glass_started,
                    text_started,
                    parts_started,
                };
                true
            }
            FocusPhase::Focused { node_id, parts_started } => {
                if !parts_started && matches!(self.glass.phase, GlassPhase::Open) {
                    self.show_parts_for(node_id);
                    self.focus_phase = FocusPhase::Focused { node_id, parts_started: true };
                    return true;
                }
                false
            }
            FocusPhase::Leaving {
                old_node,
                target_parent,
                mut elapsed_ms,
                mut glass_retracted,
                mut camera_started,
            } => {
                elapsed_ms += dt_ms;
                if !glass_retracted && elapsed_ms >= 100.0 {
                    glass_retracted = true;
                    let edge = self.node_screen_edge_point(old_node);
                    self.glass.start_retract(edge, false);
                }
                if !camera_started && elapsed_ms >= 180.0 {
                    camera_started = true;
                    self.cam.fly_to(&self.world, target_parent.unwrap_or(0), self.vp, false);
                    for i in 1..self.world.nodes.len() {
                        if self.world.node(i).depth == 1 {
                            self.visuals[i].opacity.to(1.0, 300.0);
                        }
                    }
                    self.dof_radius.to(0.0, 300.0);
                }
                if elapsed_ms >= 560.0 {
                    self.focus_phase = FocusPhase::None;
                } else {
                    self.focus_phase = FocusPhase::Leaving {
                        old_node,
                        target_parent,
                        elapsed_ms,
                        glass_retracted,
                        camera_started,
                    };
                }
                true
            }
        }
    }

    /// Liquid glass name: pours in once the typed opening is over (the DOM name fades out meanwhile),
    /// then follows the DOM name. Until the SDF has loaded the DOM name stays visible.
    fn step_hero(&mut self, now_ms: f64, dt_ms: f64) {
        if !self.hero.shown && self.hero.ready() && self.opening.mode != OpeningMode::Playing {
            let instant = self.opening.mode == OpeningMode::SkippedFade && !self.reduced_motion;
            self.hero.show(instant, self.reduced_motion);
            let fade_ms = if instant { 0.0 } else if self.reduced_motion { 150.0 } else { 900.0 };
            self.overlay.set_hero_glass(true, fade_ms);
        }
        let pointer = self.input.pointer_inside.then_some(self.input.pointer_px);
        let t_sec = (now_ms - self.start_ms) * 0.001;
        let vp = (self.vp.width, self.vp.height);
        self.hero.step(dt_ms, now_ms, t_sec, &self.overlay.hero_geom, vp, pointer, self.reduced_motion);
    }

    fn step_and_render(&mut self, now_ms: f64) {
        let raw_dt_ms = (now_ms - self.last_frame_ms).clamp(1.0, 250.0);
        let dt_ms = raw_dt_ms.min(50.0);
        self.last_frame_ms = now_ms;
        let dt_sec = dt_ms * 0.001;
        self.frame_dt_sec = dt_sec;

        // Optional debug 12-level zoom test (Section 5.2)
        if self.debug_zoom_active {
            self.debug_zoom_elapsed_ms += raw_dt_ms;
            let factor = 1.5_f64.powf(raw_dt_ms * 0.001);
            self.cam.zoom_around_screen(&self.world, self.vp.center(), factor, self.vp, true);
            if self.debug_zoom_elapsed_ms > 12000.0 {
                self.debug_zoom_active = false;
            }
        }

        let mut animating = false;
        animating |= self.step_opening(raw_dt_ms);
        animating |= self.step_focus_sequence(raw_dt_ms);
        animating |= self.cam.step(&self.world, self.vp, raw_dt_ms);

        // Seamless frame loop check
        if self.frame_gfx.check_seamless_loop(&mut self.cam, &self.world, self.vp) {
            animating = true;
        }

        // Zoom limit: ease back from any overshoot 140 ms after the last wheel/pinch (Section 9.1)
        if matches!(self.input.mode, GestureMode::Idle) && (now_ms - self.input.last_nav_activity_ms) >= 140.0 {
            self.cam.release_zoom_overshoot();
        }

        // Magnetic focus after 180 ms idle (zoom-in only, Section 9.2)
        if self.input.nav_activity_pending_focus
            && matches!(self.input.mode, GestureMode::Idle)
            && self.cam.flight.is_none()
            && self.cam.inertia_vel.length() < 0.02
            && (now_ms - self.input.last_nav_activity_ms) >= 180.0
        {
            self.input.nav_activity_pending_focus = false;
            if let Some(cand) = find_magnetic_target(&self.world, &self.cam, self.vp, self.focused_node) {
                self.focus_node(cand, true, now_ms);
                animating = true;
            }
        }

        // Unfocus when scale drops below 70% of focused item's framing scale (Section 9.2)
        if let Some(fid) = self.focused_node {
            if self.cam.flight.is_none() && matches!(self.focus_phase, FocusPhase::Focused { .. }) {
                let parent = self.world.node(fid).parent.unwrap_or(0);
                let (_, framing_scale) = self.cam.framing_pose_in_ancestor(&self.world, fid, parent, self.vp);
                if self.cam.scale < framing_scale * 0.70 {
                    self.leave_focus_one_level(true, now_ms);
                    animating = true;
                }
            }
        }

        // Preload screenshots when pointer rests on an object for 150 ms (Section 17)
        if let Some(hid) = self.input.hovered_node {
            self.input.hover_rest_ms += dt_ms;
            if self.input.hover_rest_ms >= 150.0 {
                let shots = self.world.node(hid).screenshots.clone();
                for s in shots {
                    if self.preloaded_shots.insert(s.src.clone()) {
                        if let Ok(img) = web_sys::HtmlImageElement::new() {
                            img.set_src(&s.src);
                        }
                    }
                }
            }
        }

        // Step node visual animations
        for nid in 1..self.world.nodes.len() {
            let v = &mut self.visuals[nid];
            animating |= v.opacity.step(raw_dt_ms);
            animating |= v.hover.step(raw_dt_ms);
            animating |= v.press.step(raw_dt_ms);
            animating |= v.flash.step(raw_dt_ms);
            animating |= v.tilt_yaw.step(dt_sec);
            animating |= v.tilt_pitch.step(dt_sec);
            animating |= v.hero_yaw.step(raw_dt_ms);
            animating |= v.hero_pitch.step(raw_dt_ms);
            animating |= v.rise_px.step(raw_dt_ms);
            animating |= v.bloom.step(raw_dt_ms);
            animating |= v.sig_mix.step(raw_dt_ms);
            if v.sig_active {
                v.sig_elapsed_ms += raw_dt_ms;
                animating = true;
                if v.sig_elapsed_ms >= v.sig_duration_ms {
                    v.sig_active = false;
                    v.sig_mix.to(0.0, 200.0);
                }
            }
            if self.world.node(nid).kind == ObjectKind::Uip
                && self.focused_node == Some(nid)
                && !self.reduced_motion
            {
                v.uip_spin_deg = (v.uip_spin_deg + dt_sec * 9.0) % 360.0; // 360 deg in 40 s
                animating = true;
            }
        }

        animating |= self.dof_radius.step(raw_dt_ms);
        animating |= self.dawn_blend.step(raw_dt_ms);
        animating |= self.kiln_ember_sleep.step(raw_dt_ms);
        animating |= self.tree_alpha.step(raw_dt_ms);
        animating |= self.schematic_grow.step(raw_dt_ms);

        // Parallax P: calm while navigating so the canvas stays steady
        let calm = !matches!(self.input.mode, GestureMode::Idle) || self.cam.flight.is_some();
        let par_pointer = self.input.pointer_inside.then_some(self.input.pointer_px);
        animating |= self.parallax.step(
            dt_sec,
            now_ms,
            DVec2::new(self.vp.width, self.vp.height),
            self.vp.is_phone(),
            par_pointer,
            calm,
            self.reduced_motion,
        );

        // Update tree cursor velocity & interactive shockwave/hover timers
        let ptr_world = if self.input.pointer_inside {
            self.cam.point_to_ancestor(
                &self.world,
                self.cam.anchor,
                0,
                self.cam.screen_to_anchor(self.input.pointer_px, self.vp),
            )
        } else {
            self.pointer_world_prev
        };
        let raw_vel = (ptr_world - self.pointer_world_prev) / dt_sec.max(0.008);
        self.pointer_world_prev = ptr_world;
        let vel_mix = (dt_sec * 10.0).min(1.0);
        self.pointer_world_vel = self.pointer_world_vel.lerp(raw_vel, vel_mix);

        if self.tree_ripple_t < 1.0 {
            self.tree_ripple_t = (self.tree_ripple_t + dt_sec * 1.05).min(1.0);
            animating = true;
        }
        if self.tree_hover_pulse_t < 1.0 {
            self.tree_hover_pulse_t = (self.tree_hover_pulse_t + dt_sec * 1.45).min(1.0);
            animating = true;
        }

        // Idle sleep fade for Kiln ember after 8 s idle (Section 4.4)
        if !animating && (now_ms - self.last_input_ms) > 7400.0 {
            self.kiln_ember_sleep.to(0.0, 600.0);
        }

        animating |= self.xray.step(raw_dt_ms);
        if !self.xray.active() {
            if let Some(xt) = self.xray.targets.take() {
                xt.destroy(&self.gl);
            }
        }

        let (glass_anim, _settled, absorb_flash) = self.glass.step(raw_dt_ms);
        animating |= glass_anim;
        if absorb_flash {
            if let Some(old_id) = match self.focus_phase {
                FocusPhase::Leaving { old_node, .. } => Some(old_node),
                _ => None,
            } {
                self.visuals[old_id].flash.snap(1.0);
                self.visuals[old_id].flash.to(0.0, 120.0);
            }
        }

        // Update HTML overlay & HUD
        let moving = animating || self.cam.flight.is_some() || self.cam.inertia_vel.length() > 0.02;
        self.overlay.update_hero_pos(&self.world, &self.cam, self.vp, self.opening.grid_alpha, moving);
        self.step_hero(now_ms, raw_dt_ms);
        self.overlay.update_connection_label(&self.world, &self.cam, self.vp, self.opening.hairline_alpha * (1.0 - self.dof_radius.current / 6.0).max(0.0) * zoom_label_fade(self.cam.scale / self.cam.base_scale), moving);
        let panel_left = if self.glass.alpha > 0.05 && !self.vp.is_phone() {
            Some(self.glass.rect.x)
        } else {
            None
        };
        let sch_alpha = if let Some(fid) = self.focused_node {
            if self.world.node(fid).depth >= 1 {
                self.visuals[fid].opacity.current * self.schematic_grow.current.min(1.0)
            } else {
                0.0
            }
        } else {
            0.0
        };
        self.overlay.update_schematic_tags(
            &self.world,
            &self.cam,
            self.vp,
            self.focused_node,
            self.schematic_grow.current,
            sch_alpha,
            panel_left,
            moving,
        );
        self.overlay.update_panel(&self.doc, &self.glass, self.vp, self.input.sheet_drag_offset_y, raw_dt_ms);
        self.overlay.update_sheet(&self.glass);

        self.hud.set_hint_visible(self.opening.hint_shown && !self.hud.hint_dismissed, raw_dt_ms);
        self.hud.update(
            &self.doc,
            &self.world,
            &self.cam,
            self.vp,
            self.focused_node,
            &self.perf,
            now_ms,
            raw_dt_ms,
        );

        // Render WebGL2 frame passes (Section 4.4)
        let t_draw_start = performance_now();
        self.render_gl(now_ms, moving);
        let draw_ms = performance_now() - t_draw_start;
        self.perf.record_frame(draw_ms.max(dt_ms * 0.25), now_ms);
        if let Some(at) = self.perf_log_at {
            if now_ms - self.start_ms >= at {
                self.perf_log_at = None;
                log_line(&format!(
                    "perf-log: avg {:.2} ms, {:.0} fps, quality step {}, particles {}",
                    self.perf.avg_ms,
                    self.perf.fps,
                    self.perf.quality_step,
                    self.particles.active_count()
                ));
            }
        }

        // Apply automatic quality step DPR resize if quality step changed
        if let Some(win) = web_sys::window() {
            let (_, desired_dpr) = Self::compute_viewport_and_dpr(&win, &self.perf);
            let want_half = self.perf.frame_half_res();
            let is_half = self.frame_gfx.feedback_a.width < self.targets.scene.width;
            if (desired_dpr - self.dpr).abs() > 0.1
                || self.perf.frost_divisor() != self.targets.frost_div
                || want_half != is_half
            {
                self.resize();
            }
        }
    }

    fn render_gl(&mut self, now_ms: f64, moving: bool) {
        let gl = self.gl.clone();
        let pw = (self.vp.width * self.dpr).round() as i32;
        let ph = (self.vp.height * self.dpr).round() as i32;
        let res_px = (pw as f32, ph as f32);
        let mut draws: u32 = 0;
        let xray_on = self.xray.active();
        if xray_on {
            self.ensure_xray_targets(pw, ph);
        }

        // 0. Update recursive frame feedback texture with root overview once per frame (Section 12.3)
        self.render_recursive_frame_pass(now_ms);

        // 0b. Particle simulation step (transform feedback, no framebuffer writes)
        let anchor = self.particle_anchor();
        self.particles.set_anchor(anchor);
        let anchor_css = self.cam.world_to_screen(&self.world, 0, anchor.center, self.vp);
        let anchor_r_css = anchor.radius * self.cam.scale;
        let p_alpha = self.particles.update(
            &gl,
            self.frame_dt_sec,
            (now_ms - self.start_ms) * 0.001,
            self.input.pointer_inside.then_some(self.input.pointer_px),
            (anchor_css, anchor_r_css),
            self.reduced_motion,
            self.perf.quality_step,
        );
        draws += 1;
        let p_cols = self.particle_colors(anchor);
        // Same look at any count and size: dim the field when particles crowd into a small screen area
        let density = self.particles.active_count() as f64 / (std::f64::consts::PI * anchor_r_css.max(40.0).powi(2));
        let p_alpha = p_alpha
            * (0.2 / density.max(1e-6)).min(1.0) as f32
            * if anchor.key.is_none() { 0.8 * self.opening.grid_alpha as f32 } else { 0.85 };
        let p_center = ((anchor_css.x * self.dpr) as f32, (anchor_css.y * self.dpr) as f32);
        let p_radius = (anchor_r_css * self.dpr) as f32;
        let particles_in_focus = self.focused_node.is_some() && self.dof_radius.current > 0.05;

        // 1. Render Back layer into B
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.targets.back.fbo));
            gl.viewport(0, 0, self.targets.back.width, self.targets.back.height);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
        }

        let t_sec = (now_ms - self.start_ms) * 0.001;
        let ptr_active = if self.input.pointer_inside && !self.reduced_motion { 1.0 } else { 0.0 };
        self.tree.draw(
            &gl,
            &self.cam,
            &TreeDrawParams {
                cam_root: self.cam.center_in_root(&self.world),
                scale: self.cam.scale,
                vp: self.vp,
                time_sec: t_sec,
                grow: self.tree_grow,
                pointer_world: self.pointer_world_prev,
                pointer_vel: self.pointer_world_vel,
                pointer_active: ptr_active,
                ripple_world: self.tree_ripple_world,
                ripple_t: self.tree_ripple_t,
                hover_branch: self.tree_hover_branch,
                hover_pulse_t: self.tree_hover_pulse_t,
                alpha: self.tree_alpha.current,
                hero_pos: self.world.name_pos,
            },
        );
        draws += 1;

        // Particles sit behind the nodes: in the back layer at the root, in the focus layer when focused
        if !particles_in_focus {
            self.particles.draw(&gl, p_center, p_radius, res_px, self.dpr as f32, p_cols, p_alpha);
            draws += 1;
        }

        // Precompute optional focused architectural blueprint info for focus/back pass
        let sch_params = self.focused_node.and_then(|fid| {
            let n = self.world.node(fid);
            if n.depth == 0 || self.vp.is_phone() || self.schematic_grow.current <= 0.004 {
                return None;
            }
            let op = self.visuals[fid].opacity.current as f32;
            if op <= 0.005 {
                return None;
            }
            let sp_css = self.cam.world_to_screen(&self.world, n.parent.unwrap_or(0), n.local_pos, self.vp);
            let r_css = n.local_radius * self.cam.scale;
            Some((
                kind_to_int(n.kind),
                ((sp_css.x * self.dpr) as f32, (sp_css.y * self.dpr) as f32),
                (r_css * self.dpr) as f32,
                op,
            ))
        });

        // Collect renderable nodes (level 0 + visible parts)
        let focus_id = self.focused_node;
        let mut back_nodes = Vec::new();
        let mut focus_nodes = Vec::new();
        for nid in 1..self.world.nodes.len() {
            let op = self.visuals[nid].opacity.current;
            if op <= 0.005 {
                // Keep label hidden
                self.overlay.update_label(nid, -500.0, -500.0, 0.0, false, moving, false);
                continue;
            }
            let is_focus = focus_id == Some(nid)
                || (focus_id.is_some() && self.world.node(nid).parent == focus_id);
            if is_focus && self.dof_radius.current > 0.05 {
                focus_nodes.push(nid);
            } else {
                back_nodes.push(nid);
            }
        }

        let ptr_phys = (
            (self.input.pointer_px.x * self.dpr) as f32,
            (self.input.pointer_px.y * self.dpr) as f32,
        );
        let ptr_on_f = ptr_active as f32;

        if self.dof_radius.current <= 0.05 {
            if let Some((skind, scenter, sr, sop)) = sch_params {
                self.schematic.draw(
                    &gl,
                    skind,
                    scenter,
                    sr,
                    res_px,
                    self.dpr as f32,
                    t_sec as f32,
                    self.schematic_grow.current as f32,
                    sop,
                    ptr_phys,
                    ptr_on_f,
                    self.overlay.hot_callout(),
                );
                draws += 1;
            }
        }

        draws += self.draw_node_list(&back_nodes, res_px, now_ms, moving, true);

        // 2. Render Focus layer into F
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.targets.focus.fbo));
            gl.viewport(0, 0, self.targets.focus.width, self.targets.focus.height);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
        }
        let mut drew_focus_sch = false;
        if particles_in_focus {
            self.particles.draw(&gl, p_center, p_radius, res_px, self.dpr as f32, p_cols, p_alpha);
            draws += 1;
            drew_focus_sch = true;
        }
        if self.dof_radius.current > 0.05 {
            if let Some((skind, scenter, sr, sop)) = sch_params {
                self.schematic.draw(
                    &gl,
                    skind,
                    scenter,
                    sr,
                    res_px,
                    self.dpr as f32,
                    t_sec as f32,
                    self.schematic_grow.current as f32,
                    sop,
                    ptr_phys,
                    ptr_on_f,
                    self.overlay.hot_callout(),
                );
                draws += 1;
                drew_focus_sch = true;
            }
        }
        if !focus_nodes.is_empty() {
            draws += self.draw_node_list(&focus_nodes, res_px, now_ms, moving, false);
        }

        // 3. Depth of field: dual Kawase blur B -> back_blur_a
        let dof_r = if self.perf.dof_enabled() {
            (self.dof_radius.current * self.dpr) as f32
        } else {
            0.0
        };
        // The X-ray shows the depth-of-field pass even when the composite does not use it
        if dof_r > 0.1 || xray_on {
            self.blur.dual_kawase(
                &gl,
                &self.targets.back,
                &self.targets.back_blur_a,
                &self.targets.back_blur_b,
                if dof_r > 0.1 { dof_r } else { (6.0 * self.dpr) as f32 },
                4,
            );
            draws += 4;
        }

        // 4. Composite into Scene S: Grid -> blurred B -> F -> hairline connections
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.targets.scene.fbo));
            gl.viewport(0, 0, self.targets.scene.width, self.targets.scene.height);
        }
        self.grid.draw(
            &gl,
            &self.cam,
            &self.world,
            self.vp,
            self.dpr,
            self.dawn_blend.current,
            self.opening.grid_alpha,
        );
        draws += 1;
        // X-ray: the grid on its own, for the Grid card
        if let Some(xt) = &self.xray.targets {
            unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(xt.grid.fbo));
                gl.viewport(0, 0, xt.grid.width, xt.grid.height);
            }
            self.grid.draw(&gl, &self.cam, &self.world, self.vp, self.dpr * xt.scale, self.dawn_blend.current, self.opening.grid_alpha);
            draws += 1;
            unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.targets.scene.fbo));
                gl.viewport(0, 0, self.targets.scene.width, self.targets.scene.height);
            }
        }

        unsafe {
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        }
        let b_tex = if dof_r > 0.1 {
            self.targets.back_blur_a.color
        } else {
            self.targets.back.color
        };
        self.blur.blit(&gl, b_tex, 1.0);
        draws += 1;

        if !focus_nodes.is_empty() || drew_focus_sch {
            self.blur.blit(&gl, self.targets.focus.color, 1.0);
            draws += 1;
        }

        // Hairline connection salivo -> kiln
        if let Some(conn) = self.world.connections.first() {
            let p0 = self.cam.world_to_screen(&self.world, 0, self.world.node(conn.from).local_pos, self.vp) * self.dpr;
            let p2 = self.cam.world_to_screen(&self.world, 0, self.world.node(conn.to).local_pos, self.vp) * self.dpr;
            let mid_world = (self.world.node(conn.from).local_pos + self.world.node(conn.to).local_pos) * 0.5
                + DVec2::new(-165.0, 95.0);
            let p1 = self.cam.world_to_screen(&self.world, 0, mid_world, self.vp) * self.dpr;
            let line_op = if self.focused_node.is_some() { 0.15 } else { 0.70 } * self.opening.hairline_alpha as f32;
            self.lines.draw_quadratic(&gl, p0, p1, p2, res_px, self.dpr, line_op);
            draws += 1;
        }

        // 5. Frost S -> frost_a (4 Kawase passes)
        if self.glass.alpha > 0.005 || self.glass.sheet_alpha > 0.005 || xray_on {
            self.blur.dual_kawase(
                &gl,
                &self.targets.scene,
                &self.targets.frost_a,
                &self.targets.frost_b,
                (14.0 * self.dpr) as f32,
                4,
            );
            draws += 4;
        }

        // 6. Glass + Present to default framebuffer (X-ray: into its final target, then present the cards)
        if let Some(xt) = self.xray.targets.as_ref().filter(|_| xray_on) {
            let (fw, fh) = (xt.final_.width, xt.final_.height);
            let scale = xt.scale;
            unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(xt.final_.fbo));
                gl.viewport(0, 0, fw, fh);
            }
            self.glass_gfx.draw(
                &gl,
                self.targets.scene.color,
                self.targets.frost_a.color,
                (fw as f32, fh as f32),
                (self.dpr * scale) as f32,
                &self.glass,
                &self.hero,
            );
            draws += 1;
            draws += self.present_xray(pw, ph, res_px);
        } else {
            unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                gl.viewport(0, 0, pw, ph);
            }
            self.glass_gfx.draw(
                &gl,
                self.targets.scene.color,
                self.targets.frost_a.color,
                res_px,
                self.dpr as f32,
                &self.glass,
                &self.hero,
            );
            draws += 1;
        }
        self.perf.draw_calls = draws;
    }

    /// Where the particle field sits: the nebula around the name at the root, otherwise a shell around the
    /// focused node shaped like its top-level project's mesh.
    fn particle_anchor(&self) -> Anchor {
        match self.focused_node {
            Some(fid) if fid != 0 => {
                let n = self.world.node(fid);
                let top = self.top_level_of(fid);
                Anchor {
                    key: Some(fid),
                    center: self.cam.point_to_ancestor(&self.world, n.parent.unwrap_or(0), 0, n.local_pos),
                    radius: n.local_radius * 1.6,
                    shape: Particles::shape_for_mesh(&self.world.node(top).mesh_name),
                    spin_dps: -6.0,
                }
            }
            _ => Anchor {
                key: None,
                center: self.world.name_pos,
                radius: 600.0,
                shape: 0,
                spin_dps: 2.4,
            },
        }
    }

    /// The depth-1 ancestor of a node (the project a part belongs to).
    fn top_level_of(&self, mut id: NodeId) -> NodeId {
        while self.world.node(id).depth > 1 {
            match self.world.node(id).parent {
                Some(p) => id = p,
                None => break,
            }
        }
        id
    }

    /// Two particle colors from the glows the tree uses: sky and violet at the root, the project's accent otherwise.
    fn particle_colors(&self, a: Anchor) -> ([f32; 3], [f32; 3]) {
        match a.key {
            None => (color_for_kind(ObjectKind::About), color_for_kind(ObjectKind::Frame)),
            Some(fid) => {
                let c = color_for_kind(self.world.node(self.top_level_of(fid)).kind);
                (c, [c[0] * 0.45 + 0.55, c[1] * 0.45 + 0.55, c[2] * 0.45 + 0.55])
            }
        }
    }

    fn render_recursive_frame_pass(&mut self, now_ms: f64) {
        let gl = &self.gl;
        let fw = self.frame_gfx.write_target().width;
        let fh = self.frame_gfx.write_target().height;
        let fbo = self.frame_gfx.write_target().fbo;
        let res_px = (fw as f32, fh as f32);
        let f_vp = Viewport { width: fw as f64, height: fh as f64 };
        let start_cam = Camera::new(&self.world, f_vp);

        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.viewport(0, 0, fw, fh);
            gl.clear_color(0.0431, 0.0510, 0.0784, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
        }
        self.grid.draw(gl, &start_cam, &self.world, f_vp, 1.0, 0.0, 1.0);

        for &nid in &self.world.node(0).children {
            let n = self.world.node(nid);
            let sp = start_cam.world_to_screen(&self.world, 0, n.local_pos, f_vp);
            let r_px = (n.local_radius * start_cam.scale) as f32;
            let mesh = self.meshes.mesh_for(&n.mesh_name);
            let center_y = mesh.center_y;
            let shadow_y = (sp.y as f32) + center_y * r_px * 0.92;
            self.shadows.draw(gl, (sp.x as f32, shadow_y), r_px, res_px, 0.0, 1.0);

            if n.kind == ObjectKind::Frame {
                let opening = mesh.frame_opening.unwrap_or([0.0, 0.0, 0.38, 0.25, 0.14]);
                self.frame_gfx.draw_inner(
                    gl,
                    (sp.x as f32, sp.y as f32),
                    r_px,
                    opening,
                    res_px,
                    Mat3::IDENTITY,
                    (0.0, 0.0),
                    1.0,
                );
            }
            let _ = now_ms;
            self.meshes.draw(
                gl,
                &n.mesh_name,
                &MeshDrawParams {
                    center_px: (sp.x as f32, sp.y as f32),
                    radius_px: r_px,
                    res_px,
                    rot: Mat3::IDENTITY,
                    kind: kind_to_int(n.kind),
                    face: face_index(n.kind, n.sibling_index),
                    opacity: 1.0,
                    hover: 0.0,
                    flash: 0.0,
                },
            );
        }
        self.frame_gfx.swap();
    }

    fn draw_node_list(&mut self, list: &[NodeId], res_px: (f32, f32), now_ms: f64, moving: bool, update_labels: bool) -> u32 {
        let gl = &self.gl;
        let mut draws = 0u32;
        let t_sec = (now_ms - self.start_ms) * 0.001;

        for &nid in list {
            let n = self.world.node(nid);
            let v = &self.visuals[nid];
            let op = v.opacity.current as f32;
            if op <= 0.005 {
                continue;
            }
            let parent = n.parent.unwrap_or(0);
            let (sp_css, r_css) = if n.depth == 1 && v.bloom.current < 0.999 {
                let bloom_e = ease(v.bloom.current.clamp(0.0, 1.0));
                let origin = DVec2::new(n.local_pos.x * 0.22, n.local_pos.y * 0.22 + 24.0);
                let eff_pos = origin.lerp(n.local_pos, bloom_e);
                (
                    self.cam.world_to_screen(&self.world, parent, eff_pos, self.vp),
                    n.local_radius * self.cam.scale * (0.38 + 0.62 * bloom_e),
                )
            } else {
                (
                    self.cam.world_to_screen(&self.world, parent, n.local_pos, self.vp),
                    n.local_radius * self.cam.scale,
                )
            };

            // Frustum culling in CSS pixels
            let margin = r_css * 1.5 + 120.0;
            if sp_css.x < -margin || sp_css.x > self.vp.width + margin || sp_css.y < -margin || sp_css.y > self.vp.height + margin {
                if update_labels || self.dof_radius.current > 0.05 {
                    self.overlay.update_label(nid, -500.0, -500.0, 0.0, false, moving, false);
                }
                continue;
            }

            let hover = v.hover.current as f32;
            let press_scale = (1.0 - 0.02 * v.press.current as f32) * (1.0 + 0.12 * hover);
            // Objects float: a slow bob and sway, each with its own phase (parts stay still)
            let floats = !self.reduced_motion && n.kind != ObjectKind::Part;
            let phase = nid as f64 * 1.7;
            let bob_css = if floats { (t_sec * 1.15 + phase).sin() * 0.045 * r_css } else { 0.0 };
            let sway_deg = if floats { ((t_sec * 0.42 + phase).sin() * 11.0) as f32 } else { 0.0 };
            let lift_css = -4.0 * hover as f64 + v.rise_px.current + bob_css;

            let sp_phys_x = (sp_css.x * self.dpr) as f32;
            let sp_phys_y = ((sp_css.y + lift_css) * self.dpr) as f32;
            let r_phys = (r_css * self.dpr) as f32 * press_scale;

            let mesh = self.meshes.mesh_for(&n.mesh_name);
            let center_y = mesh.center_y;

            // Contact shadow stays on ground plane (no lift), widens 6% on hover
            let shadow_y = ((sp_css.y + v.rise_px.current) * self.dpr) as f32 + center_y * ((r_css * self.dpr) as f32) * 0.92;
            self.shadows.draw(gl, (sp_phys_x, shadow_y), (r_css * self.dpr) as f32, res_px, hover, op);
            draws += 1;

            // Each object turns a little toward the middle of the canvas and leans forward,
            // so its thickness and bevel show
            let base_yaw = if n.kind == ObjectKind::Part { 16.0 } else { (-n.local_pos.x / 620.0 * 20.0) as f32 };
            // Parallax turns every object toward the viewer's angle (pointer or gyro)
            let (par_x, par_y) = self.parallax.norm();
            let yaw = (v.hero_yaw.current + v.tilt_yaw.value + v.uip_spin_deg) as f32 + sway_deg + base_yaw + par_x * parallax::TILT_DEG;
            let pitch = (v.hero_pitch.current + v.tilt_pitch.value) as f32 + 7.0 - par_y * parallax::TILT_DEG;
            let rot = rotation_from_euler(yaw, pitch);

            // If this is the Picture Frame, draw live Droste canvas inside first
            if n.kind == ObjectKind::Frame {
                let drift = if self.input.hovered_node == Some(nid) && !self.reduced_motion {
                    let dx = ((self.input.pointer_px.x - sp_css.x) / r_css.max(1.0)).clamp(-1.0, 1.0) * 0.02;
                    let dy = ((self.input.pointer_px.y - sp_css.y) / r_css.max(1.0)).clamp(-1.0, 1.0) * 0.02;
                    (dx as f32, -dy as f32)
                } else {
                    (0.0, 0.0)
                };
                let opening = mesh.frame_opening.unwrap_or([0.0, 0.0, 0.38, 0.25, 0.14]);
                self.frame_gfx.draw_inner(
                    gl,
                    (sp_phys_x, sp_phys_y),
                    r_phys,
                    opening,
                    res_px,
                    rot,
                    drift,
                    op,
                );
                draws += 1;
            }

            let is_focused = self.focused_node == Some(nid);
            self.meshes.draw(
                gl,
                &n.mesh_name,
                &MeshDrawParams {
                    center_px: (sp_phys_x, sp_phys_y),
                    radius_px: r_phys,
                    res_px,
                    rot,
                    kind: kind_to_int(n.kind),
                    face: face_index(n.kind, n.sibling_index),
                    opacity: op,
                    hover: hover.max(if is_focused { 1.0 } else { 0.0 }),
                    flash: v.flash.current as f32,
                },
            );
            draws += 1;

            // HTML label: 18 px under contact shadow (Section 6.1)
            // Labels fade to 0 when unfocused while something else is focused (Section 10.1)
            let label_op = if self.focused_node.is_some() && !is_focused && self.world.node(nid).parent != self.focused_node {
                0.0
            } else if is_focused {
                0.0
            } else if self.vp.is_phone() && self.focused_node.is_some() && self.world.node(nid).parent == self.focused_node {
                // On phone, bottom sheet lists parts cleanly without overlapping canvas labels
                0.0
            } else {
                v.opacity.current * zoom_label_fade(self.cam.scale / self.cam.base_scale)
            };
            let shadow_bot_css = sp_css.y + v.rise_px.current + (center_y as f64) * r_css * 0.92 + r_css * 0.175;
            let is_hov = self.input.hovered_node == Some(nid);
            let gap = if n.kind == ObjectKind::About { 10.0 } else if self.vp.is_phone() { 6.0 } else { 18.0 };
            if n.kind == ObjectKind::Part {
                // Parts sit in a column: their labels go beside them, never onto the next part
                let lx = sp_css.x - r_css * 1.05 - 12.0;
                self.overlay.update_label(nid, lx, sp_css.y + lift_css, label_op, is_hov, moving, true);
            } else {
                self.overlay.update_label(nid, sp_css.x, shadow_bot_css + gap, label_op, is_hov, moving, false);
            }
        }
        let _ = update_labels;
        draws
    }
}

/// Labels are fixed-size HTML: zoomed out past the start view they would overlap,
/// so they fade out between 0.85x and 0.7x of the start view.
fn zoom_label_fade(zoom: f64) -> f64 {
    ((zoom - 0.7) / 0.15).clamp(0.0, 1.0)
}

/// Coin-face texture slot: one per object kind (0..=8), then 9.. for part numbers 01..06.
fn face_index(k: ObjectKind, sibling: usize) -> usize {
    if k == ObjectKind::Part {
        9 + sibling.min(5)
    } else {
        kind_to_int(k) as usize
    }
}

fn kind_to_int(k: ObjectKind) -> i32 {
    match k {
        ObjectKind::About => 0,
        ObjectKind::Salivo => 1,
        ObjectKind::Kiln => 2,
        ObjectKind::Skills => 3,
        ObjectKind::Csotic => 4,
        ObjectKind::Ingrassia => 5,
        ObjectKind::Uip => 6,
        ObjectKind::Frame => 7,
        ObjectKind::Part | ObjectKind::Root => 8,
    }
}

/// Touch positions in CSS px (at most two are used).
fn touch_points(e: &TouchEvent) -> Vec<DVec2> {
    let t = e.touches();
    (0..t.length().min(2)).filter_map(|i| t.item(i)).map(|p| DVec2::new(p.client_x() as f64, p.client_y() as f64)).collect()
}

/// `console.log` through `Reflect`, so no new `web-sys` feature is needed (debug queries only).
fn log_line(msg: &str) {
    let global = js_sys::global();
    if let Ok(console) = js_sys::Reflect::get(&global, &"console".into()) {
        if let Ok(f) = js_sys::Reflect::get(&console, &"log".into()) {
            if let Ok(f) = f.dyn_into::<js_sys::Function>() {
                let _ = f.call1(&console, &msg.into());
            }
        }
    }
}

fn activate_no_webgl_fallback(doc: &Document) {
    if let Some(root) = doc.document_element() {
        let _ = root.class_list().add_1("no-webgl");
        let _ = root.class_list().add_1("in-list-view");
    }
    if let Some(lv) = doc.get_element_by_id("list-view") {
        let _ = lv.remove_attribute("hidden");
    }
    if let Some(banner) = doc.get_element_by_id("no-webgl-note") {
        let _ = banner.remove_attribute("hidden");
    }
}

#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    #[cfg(feature = "debug-hooks")]
    console_error_panic_hook::set_once();

    let win = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
    let doc = win.document().ok_or_else(|| JsValue::from_str("no document"))?;

    let canvas = match doc.get_element_by_id("gl-canvas") {
        Some(el) => el.dyn_into::<HtmlCanvasElement>()?,
        None => {
            activate_no_webgl_fallback(&doc);
            return Ok(());
        }
    };

    let ctx_opts = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&ctx_opts, &"alpha".into(), &false.into());
    let _ = js_sys::Reflect::set(&ctx_opts, &"antialias".into(), &true.into());
    let _ = js_sys::Reflect::set(&ctx_opts, &"powerPreference".into(), &"high-performance".into());

    let raw_gl = match canvas.get_context_with_context_options("webgl2", &ctx_opts) {
        Ok(Some(c)) => match c.dyn_into::<WebGl2RenderingContext>() {
            Ok(g) => g,
            Err(_) => {
                activate_no_webgl_fallback(&doc);
                return Ok(());
            }
        },
        _ => {
            activate_no_webgl_fallback(&doc);
            return Ok(());
        }
    };

    let gl = Rc::new(glow::Context::from_webgl2_context(raw_gl));
    let site_content = content::load_content();
    let mut world = World::from_content(&site_content);

    let reduced_motion = query_reduced_motion(&win);
    let is_touch = query_is_touch(&win);
    let parallax_debug = win.location().search().map(|q| q.contains("parallax-debug")).unwrap_or(false);
    let perf = PerfMonitor::new();
    let (vp, dpr) = App::compute_viewport_and_dpr(&win, &perf);
    world.relayout_for_viewport(vp.is_phone());

    let pw = (vp.width * dpr).round() as i32;
    let ph = (vp.height * dpr).round() as i32;
    canvas.set_width(pw.max(1) as u32);
    canvas.set_height(ph.max(1) as u32);

    let targets = PipelineTargets::new(&gl, pw, ph, 4).map_err(|e| JsValue::from_str(&e))?;
    let grid = GridRenderer::new(&gl).map_err(|e| JsValue::from_str(&e))?;
    let tree = TreeRenderer::new(&gl, &world, vp.is_phone()).map_err(|e| JsValue::from_str(&e))?;
    let schematic = SchematicRenderer::new(&gl).map_err(|e| JsValue::from_str(&e))?;
    let meshes = MeshRenderer::new(&gl).map_err(|e| JsValue::from_str(&e))?;
    let shadows = ShadowRenderer::new(&gl).map_err(|e| JsValue::from_str(&e))?;
    let lines = LineRenderer::new(&gl).map_err(|e| JsValue::from_str(&e))?;
    let blur = BlurRenderer::new(&gl).map_err(|e| JsValue::from_str(&e))?;
    let glass_gfx = GlassRenderer::new(&gl).map_err(|e| JsValue::from_str(&e))?;
    let frame_gfx = FrameRenderer::new(&gl, pw, ph).map_err(|e| JsValue::from_str(&e))?;
    let particles = Particles::new(&gl, vp.is_phone() || is_touch).map_err(|e| JsValue::from_str(&e))?;
    let perf_log = win.location().search().map(|q| q.contains("perf-log")).unwrap_or(false);

    let mut cam = Camera::new(&world, vp);
    let initial_hash_node = route::resolve_hash(&world);
    let _seen_before = win
        .session_storage()
        .ok()
        .flatten()
        .and_then(|s| s.get_item("ciel_seen").ok().flatten())
        .is_some();
    if let Ok(Some(s)) = win.session_storage() {
        let _ = s.set_item("ciel_seen", "1");
    }

    let skip_opening = reduced_motion || initial_hash_node != 0;
    if !skip_opening {
        // Opening camera starts at 1.12x start view centered on name (0, -150) (Section 8)
        let start_s = Camera::start_scale(vp) * 1.12;
        cam.offset = world.name_pos;
        cam.scale = start_s;
        cam.target_scale = start_s;
    }

    let mut visuals: Vec<NodeVisual> = (0..world.nodes.len()).map(|_| NodeVisual::new(0.0)).collect();
    if !skip_opening {
        for &cid in &world.node(0).children {
            visuals[cid].bloom.snap(0.0);
        }
    }
    let opening = OpeningState::new(&world, skip_opening);

    // Build shared App cell after creating callback closures via Weak / deferred Rc
    let app_cell: Rc<RefCell<Option<Rc<RefCell<App>>>>> = Rc::new(RefCell::new(None));
    let wake_fn: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    let make_wake = {
        let wf = wake_fn.clone();
        move || {
            if let Some(f) = wf.borrow().as_ref() {
                f();
            }
        }
    };

    let on_select_node = {
        let ac = app_cell.clone();
        let w = make_wake.clone();
        Rc::new(move |nid: NodeId| {
            if let Some(app_rc) = ac.borrow().as_ref() {
                app_rc.borrow_mut().focus_node(nid, true, performance_now());
            }
            w();
        })
    };
    let on_close_panel = {
        let ac = app_cell.clone();
        let w = make_wake.clone();
        Rc::new(move || {
            if let Some(app_rc) = ac.borrow().as_ref() {
                app_rc.borrow_mut().leave_to_root(true, performance_now());
            }
            w();
        })
    };
    let on_back = {
        let ac = app_cell.clone();
        let w = make_wake.clone();
        Rc::new(move || {
            if let Some(app_rc) = ac.borrow().as_ref() {
                app_rc.borrow_mut().leave_focus_one_level(true, performance_now());
            }
            w();
        })
    };
    let on_home = {
        let ac = app_cell.clone();
        let w = make_wake.clone();
        Rc::new(move || {
            if let Some(app_rc) = ac.borrow().as_ref() {
                app_rc.borrow_mut().leave_to_root(true, performance_now());
            }
            w();
        })
    };
    let on_help = {
        let ac = app_cell.clone();
        let w = make_wake.clone();
        Rc::new(move || {
            if let Some(app_rc) = ac.borrow().as_ref() {
                let mut app = app_rc.borrow_mut();
                let App { doc, glass, vp, reduced_motion, overlay, .. } = &mut *app;
                if overlay.sheet_open {
                    overlay.close_sheet(glass);
                } else {
                    overlay.open_help_sheet(doc, glass, *vp, *reduced_motion);
                }
            }
            w();
        })
    };
    let on_open_shot = {
        let ac = app_cell.clone();
        let w = make_wake.clone();
        Rc::new(move |src: String, alt: String, origin: DVec2| {
            if let Some(app_rc) = ac.borrow().as_ref() {
                let mut app = app_rc.borrow_mut();
                let App { doc, glass, vp, reduced_motion, overlay, .. } = &mut *app;
                overlay.open_shot_sheet(doc, glass, *vp, &src, &alt, origin, *reduced_motion);
            }
            w();
        })
    };
    let on_list_toggle = {
        let ac = app_cell.clone();
        let w = make_wake.clone();
        Rc::new(move || {
            if let Some(app_rc) = ac.borrow().as_ref() {
                app_rc.borrow_mut().toggle_list_view();
            }
            w();
        })
    };
    let on_scale_toggle = {
        let ac = app_cell.clone();
        let w = make_wake.clone();
        Rc::new(move || {
            if let Some(app_rc) = ac.borrow().as_ref() {
                let mut app = app_rc.borrow_mut();
                app.hud.engine_toggle = !app.hud.engine_toggle;
            }
            w();
        })
    };

    let overlay_root = doc
        .get_element_by_id("overlay-root")
        .ok_or_else(|| JsValue::from_str("missing #overlay-root"))?;

    let overlay = Overlay::build(
        &doc,
        &world,
        reduced_motion,
        on_select_node.clone(),
        on_close_panel,
        on_back,
        on_home,
        on_help,
        on_open_shot,
        {
            let ac = app_cell.clone();
            let w = make_wake.clone();
            Rc::new(move |_idx: usize, _label: String| {
                {
                    if let Some(app_rc) = ac.borrow().as_ref() {
                        let mut app = app_rc.borrow_mut();
                        let now = performance_now();
                        app.mark_activity(now);
                        if let Some(fid) = app.focused_node {
                            app.tree_ripple_world = app.world.node(fid).local_pos;
                            app.tree_ripple_t = 0.0;
                            app.visuals[fid].flash.snap(0.45);
                            app.visuals[fid].flash.to(0.0, 260.0);
                        }
                    }
                }
                w();
            })
        },
    )?;

    let hud = Hud::build(
        &doc,
        &overlay_root,
        is_touch,
        on_select_node.clone(),
        on_list_toggle.clone(),
        on_scale_toggle,
    )?;

    let xray_view = Xray::build(&doc, &overlay_root, reduced_motion, {
        let ac = app_cell.clone();
        let w = make_wake.clone();
        Rc::new(move || {
            if let Some(app_rc) = ac.borrow().as_ref() {
                app_rc.borrow_mut().xray.close();
            }
            w();
        })
    })?;
    let xray_gfx = XrayRenderer::new(&gl).map_err(|e| JsValue::from_str(&e))?;
    let xray_on_load = win.location().search().map(|q| q.contains("xray")).unwrap_or(false);
    {
        // HUD button next to the search pill
        let chip = doc.create_element("button")?.dyn_into::<HtmlElement>()?;
        chip.set_class_name("cmdk-chip xray-chip");
        chip.set_attribute("type", "button")?;
        chip.set_attribute("aria-label", "X-ray: take the renderer apart (X)")?;
        chip.set_inner_html("<svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M12 3.5l8 4-8 4-8-4z\"/><path d=\"M4 12l8 4 8-4\"/><path d=\"M4 16.5l8 4 8-4\"/></svg><span>X-ray</span><kbd>X</kbd>");
        let ac = app_cell.clone();
        let w = make_wake.clone();
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
            e.stop_propagation();
            if let Some(app_rc) = ac.borrow().as_ref() {
                let mut app = app_rc.borrow_mut();
                let App { doc, xray, .. } = &mut *app;
                xray.toggle(doc);
            }
            w();
        });
        chip.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
        cb.forget();
        overlay_root.append_child(&chip)?;
    }

    let a11y = A11yOutline::build(&doc, &world, on_select_node.clone(), on_list_toggle.clone())?;
    let palette = palette::Palette::build(&doc, &overlay_root, &world, {
        let ac = app_cell.clone();
        let w = make_wake.clone();
        let sel = on_select_node.clone();
        let list = on_list_toggle.clone();
        Rc::new(move |p: palette::Pick| {
            use palette::Pick;
            match p {
                Pick::Focus(nid) => sel(nid),
                Pick::List => list(),
                Pick::Url(u) => {
                    if let Some(win) = web_sys::window() {
                        let _ = win.open_with_url_and_target_and_features(&u, "_blank", "noopener,noreferrer");
                    }
                }
                Pick::Home | Pick::Help | Pick::Stats => {
                    if let Some(app_rc) = ac.borrow().as_ref() {
                        let mut app = app_rc.borrow_mut();
                        if app.list_view {
                            app.toggle_list_view();
                        }
                        match p {
                            Pick::Home => app.leave_to_root(true, performance_now()),
                            Pick::Stats => app.hud.engine_toggle = !app.hud.engine_toggle,
                            _ => {
                                let App { doc, glass, vp, reduced_motion, overlay, .. } = &mut *app;
                                if !overlay.sheet_open {
                                    overlay.open_help_sheet(doc, glass, *vp, *reduced_motion);
                                }
                            }
                        }
                    }
                    w();
                }
            }
        })
    })?;
    let load_bar_el = doc
        .get_element_by_id("load-bar")
        .and_then(|e| e.dyn_into::<HtmlElement>().ok());

    let now = performance_now();
    let app = Rc::new(RefCell::new(App {
        gl,
        canvas: canvas.clone(),
        doc: doc.clone(),
        world,
        cam,
        vp,
        dpr,
        reduced_motion,
        parallax: Parallax::new(is_touch, parallax_debug),
        list_view: false,
        palette,
        targets,
        grid,
        tree,
        schematic,
        meshes,
        shadows,
        lines,
        blur,
        glass_gfx,
        frame_gfx,
        glass: LiquidGlass::new(),
        hero: HeroGlass::new(),
        particles,
        frame_dt_sec: 1.0 / 60.0,
        perf_log_at: perf_log.then_some(10000.0),
        xray: xray_view,
        xray_gfx,
        overlay,
        hud,
        a11y,
        perf,
        input: InputState::new(),
        visuals,
        opening,
        focus_phase: FocusPhase::None,
        focused_node: None,
        dof_radius: Tween::new(0.0),
        dawn_blend: Tween::new(0.0),
        kiln_ember_sleep: Tween::new(1.0),
        tree_grow: if skip_opening && reduced_motion { 1.0 } else { 0.0 },
        tree_alpha: Tween::new(0.0),
        tree_ripple_world: DVec2::ZERO,
        tree_ripple_t: 1.0,
        tree_hover_branch: -1,
        tree_hover_pulse_t: 1.0,
        pointer_world_prev: DVec2::ZERO,
        pointer_world_vel: DVec2::ZERO,
        schematic_grow: Tween::new(0.0),
        parts_visible_for: None,
        preloaded_shots: HashSet::new(),
        debug_zoom_active: false,
        debug_zoom_elapsed_ms: 0.0,
        start_ms: now,
        last_frame_ms: now,
        last_input_ms: now,
        raf_id: None,
        hidden: false,
        assets_loaded: false,
        load_bar_el,
    }));
    *app_cell.borrow_mut() = Some(app.clone());

    // Frame loop + wake closure
    let f: Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>> = Rc::new(RefCell::new(None));
    let g = f.clone();
    {
        let app_l = app.clone();
        *g.borrow_mut() = Some(Closure::new(move |t_ms: f64| {
            let mut st = app_l.borrow_mut();
            st.raf_id = None;
            st.step_and_render(t_ms);
            // Objects float, so the loop only sleeps when nothing floats (reduced motion) or nothing shows
            let should_sleep = st.hidden || st.list_view || (st.reduced_motion && (t_ms - st.last_input_ms > 8000.0) && st.opening.mode == OpeningMode::Done && st.cam.flight.is_none() && st.cam.inertia_vel.length() < 0.02 && !st.debug_zoom_active);
            if !should_sleep {
                if let Some(w) = web_sys::window() {
                    if let Ok(id) = w.request_animation_frame(f.borrow().as_ref().unwrap().as_ref().unchecked_ref()) {
                        st.raf_id = Some(id);
                    }
                }
            }
        }));
    }

    let wake: Rc<dyn Fn()> = {
        let app_w = app.clone();
        let g_w = g.clone();
        Rc::new(move || {
            if let Ok(mut st) = app_w.try_borrow_mut() {
                st.mark_activity(performance_now());
                if !st.hidden && st.raf_id.is_none() {
                    if let Some(w) = web_sys::window() {
                        if let Ok(id) = w.request_animation_frame(g_w.borrow().as_ref().unwrap().as_ref().unchecked_ref()) {
                            st.raf_id = Some(id);
                        }
                    }
                }
            }
        })
    };
    *wake_fn.borrow_mut() = Some(wake.clone());

    // Bind DOM events
    bind_events(&win, &doc, &canvas, app.clone(), wake.clone())?;

    // If URL hash points to an item, fly straight there
    if initial_hash_node != 0 {
        app.borrow_mut().focus_node(initial_hash_node, false, now);
    }

    if xray_on_load {
        let mut st = app.borrow_mut();
        let App { doc, xray, .. } = &mut *st;
        xray.open_now(doc);
    }

    // Show 1px sky loading bar after 400 ms if assets still loading, and load assets asynchronously
    spawn_asset_loader(app.clone(), wake.clone(), now);

    wake();
    Ok(())
}

fn spawn_asset_loader(app: Rc<RefCell<App>>, wake: Rc<dyn Fn()>, start_ms: f64) {
    spawn_local(async move {
        let total = (LEVEL0_MESHES.len() + PART_MESHES.len() + FACE_TEXTURES.len()) as f64;
        let done_count = Rc::new(RefCell::new(0usize));

        let update_bar = {
            let app_b = app.clone();
            let dc = done_count.clone();
            move || {
                let d = *dc.borrow();
                let frac = (d as f64 / total).clamp(0.0, 1.0);
                let mut st = app_b.borrow_mut();
                if let Some(bar) = &st.load_bar_el {
                    let show = (performance_now() - start_ms) >= 400.0 && frac < 1.0;
                    let _ = bar.style().set_property("opacity", if show { "1" } else { "0" });
                    let _ = bar.style().set_property("transform", &format!("scaleX({frac:.3})"));
                }
                if d >= total as usize {
                    st.assets_loaded = true;
                    if let Some(bar) = &st.load_bar_el {
                        let _ = bar.style().set_property("opacity", "0");
                    }
                }
            }
        };

        // Load coin faces: avatar, official project logos, skills glyph
        {
            let (gl, faces) = {
                let st = app.borrow();
                (st.gl.clone(), st.meshes.face_tex.clone())
            };
            for (kind, url) in FACE_TEXTURES {
                let dc = done_count.clone();
                let ub = update_bar.clone();
                let wk = wake.clone();
                load_image_to_texture(
                    gl.clone(),
                    faces[*kind],
                    url,
                    Box::new(move || {
                        *dc.borrow_mut() += 1;
                        ub();
                        wk();
                    }),
                );
            }
        }

        // Load level-0 meshes first, then part shapes
        for name in LEVEL0_MESHES.iter().chain(PART_MESHES.iter()) {
            let url = format!("/assets/meshes/{name}");
            if let Ok(bytes) = fetch_bytes(&url).await {
                let parsed = parse_cmsh(&bytes).ok();
                let mut st = app.borrow_mut();
                if let Some(pm) = parsed {
                    let gl = st.gl.clone();
                    st.particles.set_mesh_shape(&gl, name, &pm);
                    if let Ok(gpu) = GpuMesh::upload(&st.gl, &pm) {
                        st.meshes.meshes.insert((*name).to_string(), gpu);
                    }
                }
            }
            *done_count.borrow_mut() += 1;
            update_bar();
            wake();
        }

        // Liquid glass name: the SDF texture and its geometry, after the first paint and the meshes.
        {
            let (gl, tex) = {
                let st = app.borrow();
                (st.gl.clone(), st.glass_gfx.hero_tex)
            };
            let (a, wk) = (app.clone(), wake.clone());
            load_image_checked(
                gl,
                tex,
                "/assets/hero/name_sdf.png",
                Box::new(move |ok| {
                    a.borrow_mut().hero.set_texture_loaded(ok);
                    wk();
                }),
            );
            if let Ok(bytes) = fetch_bytes("/assets/hero/name_sdf.json").await {
                if let Ok(meta) = serde_json::from_slice::<HeroMeta>(&bytes) {
                    app.borrow_mut().hero.set_meta(meta);
                    wake();
                }
            }
        }
    });
}

fn bind_events(
    win: &Window,
    doc: &Document,
    canvas: &HtmlCanvasElement,
    app: Rc<RefCell<App>>,
    wake: Rc<dyn Fn()>,
) -> Result<(), JsValue> {
    // Resize
    {
        let a = app.clone();
        let w = wake.clone();
        let cb = Closure::<dyn FnMut()>::new(move || {
            a.borrow_mut().resize();
            w();
        });
        win.add_event_listener_with_callback("resize", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // Visibility
    {
        let a = app.clone();
        let w = wake.clone();
        let cb = Closure::<dyn FnMut()>::new(move || {
            let hidden = web_sys::window().and_then(|wi| wi.document()).map(|d| d.hidden()).unwrap_or(false);
            a.borrow_mut().hidden = hidden;
            if !hidden {
                w();
            }
        });
        doc.add_event_listener_with_callback("visibilitychange", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // Popstate / Hashchange (drop borrow_mut before wake!)
    {
        let a = app.clone();
        let w = wake.clone();
        let cb = Closure::<dyn FnMut()>::new(move || {
            {
                if let Ok(mut st) = a.try_borrow_mut() {
                    let target = route::resolve_hash(&st.world);
                    st.focus_node(target, false, performance_now());
                }
            }
            w();
        });
        win.add_event_listener_with_callback("popstate", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // List view back button inside #list-view
    if let Some(btn) = doc.get_element_by_id("list-to-canvas-btn") {
        let a = app.clone();
        let w = wake.clone();
        let cb = Closure::<dyn FnMut()>::new(move || {
            a.borrow_mut().toggle_list_view();
            w();
        });
        btn.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // List view item links jump to canvas item
    if let Ok(links) = doc.query_selector_all(".lv-item-link") {
        for i in 0..links.length() {
            if let Some(node) = links.item(i) {
                if let Ok(el) = node.dyn_into::<web_sys::Element>() {
                    let slug = el.get_attribute("data-slug").unwrap_or_default();
                    let a = app.clone();
                    let w = wake.clone();
                    let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
                        e.prevent_default();
                        let mut st = a.borrow_mut();
                        if st.list_view {
                            st.toggle_list_view();
                        }
                        if let Some(id) = st.world.find_by_slug(&slug) {
                            st.focus_node(id, true, performance_now());
                        }
                        w();
                    });
                    el.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
                    cb.forget();
                }
            }
        }
    }

    // Guard against browser window scroll jumping while in canvas mode
    {
        let a = app.clone();
        let w_win = win.clone();
        let cb = Closure::<dyn FnMut()>::new(move || {
            if let Ok(st) = a.try_borrow() {
                if !st.list_view {
                    w_win.scroll_to_with_x_and_y(0.0, 0.0);
                }
            }
        });
        win.add_event_listener_with_callback("scroll", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // Pointer down on window (outside interactive DOM UI controls)
    {
        let a = app.clone();
        let w = wake.clone();
        let cb = Closure::<dyn FnMut(PointerEvent)>::new(move |e: PointerEvent| {
            if e.pointer_type() == "touch" {
                return;
            }
            // Prevent Windows Chrome middle-button autoscroll anywhere in canvas view
            if e.button() == 1 {
                e.prevent_default();
                return;
            }
            // X-ray open: a drag orbits the cards; its buttons and the HUD chips keep their clicks
            if a.borrow().xray.active() {
                let on_ui = e
                    .target()
                    .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                    .and_then(|t| t.closest("#xray-root button, .cmdk-chip").ok().flatten())
                    .is_some();
                if !on_ui {
                    a.borrow_mut().xray.pointer_down(DVec2::new(e.client_x() as f64, e.client_y() as f64));
                }
                w();
                return;
            }
            if let Some(t) = e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
                if t.closest("#glass-panel, #glass-sheet, #hud-root, .obj-label, .sch-tag, #cmdk, #list-view, #a11y-root").ok().flatten().is_some() {
                    return;
                }
            }
            let now = performance_now();
            let px = DVec2::new(e.client_x() as f64, e.client_y() as f64);
            {
                let mut st_guard = a.borrow_mut();
                let st = &mut *st_guard;
                if st.list_view {
                    return;
                }
                st.fast_forward_opening();
                st.overlay.fast_forward_panel_typing(&st.doc);
                st.cam.inertia_vel = DVec2::ZERO;
                st.input.pointer_px = px;
                st.input.pointer_inside = true;
                st.hero.tap = Some(px);

                if st.overlay.sheet_open {
                    let App { glass, overlay, .. } = &mut *st;
                    overlay.close_sheet(glass);
                } else {
                    let hit = hit_test_nodes(
                        &st.world,
                        &st.cam,
                        st.vp,
                        px,
                        st.focused_node,
                        st.parts_visible_for.is_some(),
                        false,
                    );
                    if let Some(nid) = hit {
                        st.visuals[nid].press.to(1.0, 120.0);
                        st.input.mode = GestureMode::PressedNode {
                            node_id: nid,
                            start_px: px,
                            start_ms: now,
                        };
                    } else {
                        let _ = st.canvas.style().set_property("cursor", "grabbing");
                        st.input.mode = GestureMode::Panning { start_px: px, last_px: px };
                    }
                }
            }
            w();
        });
        win.add_event_listener_with_callback("pointerdown", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // Pointer move on window
    {
        let a = app.clone();
        let w = wake.clone();
        let cb = Closure::<dyn FnMut(PointerEvent)>::new(move |e: PointerEvent| {
            if e.pointer_type() == "touch" {
                return;
            }
            let now = performance_now();
            let px = DVec2::new(e.client_x() as f64, e.client_y() as f64);
            let need_wake = {
                let mut st_guard = a.borrow_mut();
                let st = &mut *st_guard;
                if st.xray.active() {
                    let vp = st.vp;
                    st.xray.pointer_move(px, vp);
                    true
                } else if st.list_view {
                    false
                } else {
                    st.input.pointer_px = px;
                    st.input.pointer_inside = true;
                    st.parallax.pointer_moved();

                    match st.input.mode {
                        GestureMode::PressedNode { node_id, start_px, .. } => {
                            if (px - start_px).length() > 6.0 {
                                st.visuals[node_id].press.to(0.0, 120.0);
                                let _ = st.canvas.style().set_property("cursor", "grabbing");
                                st.input.mode = GestureMode::Panning { start_px, last_px: px };
                            }
                            false
                        }
                        GestureMode::Panning { start_px, last_px } => {
                            let delta = px - last_px;
                            st.cam.pan_by_screen(&st.world, delta);
                            st.input.record_pan_sample(now, delta);
                            st.input.mode = GestureMode::Panning { start_px, last_px: px };
                            st.input.last_nav_activity_ms = now;
                            st.input.nav_activity_pending_focus = false;
                            true
                        }
                        GestureMode::Idle => {
                            let hit = hit_test_nodes(
                                &st.world,
                                &st.cam,
                                st.vp,
                                px,
                                st.focused_node,
                                st.parts_visible_for.is_some(),
                                false,
                            );
                            if hit != st.input.hovered_node {
                                if let Some(old) = st.input.hovered_node {
                                    st.visuals[old].hover.to(0.0, 160.0);
                                    st.visuals[old].tilt_yaw.set_target(0.0);
                                    st.visuals[old].tilt_pitch.set_target(0.0);
                                }
                                if let Some(new_id) = hit {
                                    st.visuals[new_id].hover.to(1.0, 160.0);
                                    st.visuals[new_id].trigger_signature(st.world.node(new_id).kind, st.reduced_motion);
                                    let _ = st.canvas.style().set_property("cursor", "pointer");
                                } else {
                                    let _ = st.canvas.style().set_property("cursor", "grab");
                                }
                                st.input.hovered_node = hit;
                                st.input.hover_rest_ms = 0.0;
                                st.tree_hover_branch = hit
                                    .map(|id| branch_index_for_kind(st.world.node(id).kind))
                                    .unwrap_or(-1);
                                if st.tree_hover_branch >= 0 {
                                    st.tree_hover_pulse_t = 0.0;
                                }
                            }
                            if let Some(hid) = hit {
                                if !st.reduced_motion {
                                    let n = st.world.node(hid);
                                    let sp = st.cam.world_to_screen(&st.world, n.parent.unwrap_or(0), n.local_pos, st.vp);
                                    let r = (n.local_radius * st.cam.scale).max(40.0);
                                    let nx = ((px.x - sp.x) / r).clamp(-1.0, 1.0);
                                    let ny = ((px.y - sp.y) / r).clamp(-1.0, 1.0);
                                    st.visuals[hid].tilt_yaw.set_target(nx * 6.0);
                                    st.visuals[hid].tilt_pitch.set_target(-ny * 6.0);
                                }
                            }
                            true
                        }
                        _ => false,
                    }
                }
            };
            if need_wake {
                w();
            }
        });
        win.add_event_listener_with_callback("pointermove", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // Pointer up on window
    {
        let a = app.clone();
        let w = wake.clone();
        let cb = Closure::<dyn FnMut(PointerEvent)>::new(move |e: PointerEvent| {
            if e.pointer_type() == "touch" {
                return;
            }
            let now = performance_now();
            let px = DVec2::new(e.client_x() as f64, e.client_y() as f64);
            {
                let mut st_guard = a.borrow_mut();
                let st = &mut *st_guard;
                if st.xray.active() {
                    let vp = st.vp;
                    st.xray.pointer_up(px, vp);
                    drop(st_guard);
                    w();
                    return;
                }
                match st.input.mode {
                    GestureMode::PressedNode { node_id, .. } => {
                        st.input.mode = GestureMode::Idle;
                        st.visuals[node_id].press.to(0.0, 120.0);
                        st.focus_node(node_id, true, now);
                    }
                    GestureMode::Panning { start_px, .. } => {
                        st.input.mode = GestureMode::Idle;
                        let _ = st.canvas.style().set_property("cursor", "grab");
                        if !st.reduced_motion {
                            st.cam.inertia_vel = st.input.compute_release_velocity(now);
                        }
                        if (px - start_px).length() <= 6.0 {
                            st.tree_ripple_world = st.cam.point_to_ancestor(
                                &st.world,
                                st.cam.anchor,
                                0,
                                st.cam.screen_to_anchor(px, st.vp),
                            );
                            st.tree_ripple_t = 0.0;
                            if st.input.is_double_click(now, px) {
                                st.hud.dismiss_hint();
                                st.cam.zoom_around_screen(&st.world, px, 2.0, st.vp, false);
                            } else if st.focused_node.is_some() {
                                st.leave_to_root(true, now);
                            }
                        }
                    }
                    _ => {}
                }
            }
            w();
        });
        win.add_event_listener_with_callback("pointerup", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // Wheel on window (mouse + trackpad pinch) — captures even when cursor hovers labels/HUD
    {
        let a = app.clone();
        let w = wake.clone();
        let w_win = win.clone();
        let cb = Closure::<dyn FnMut(WheelEvent)>::new(move |e: WheelEvent| {
            {
                let mut st_guard = a.borrow_mut();
                let st = &mut *st_guard;
                if st.list_view {
                    return;
                }
                if st.xray.active() {
                    e.prevent_default();
                    let mut dy = e.delta_y();
                    if e.delta_mode() == 1 {
                        dy *= 16.0;
                    }
                    st.xray.wheel(dy.clamp(-140.0, 140.0));
                    drop(st_guard);
                    w();
                    return;
                }
                // Allow native scroll only inside scrollable panel body or sheet
                if let Some(t) = e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
                    if t.closest("#glass-panel, #glass-sheet, #list-view, #cmdk").ok().flatten().is_some() {
                        return;
                    }
                }
                e.prevent_default();
                w_win.scroll_to_with_x_and_y(0.0, 0.0);

                let now = performance_now();
                st.fast_forward_opening();
                st.opening.camera_started = true;
                st.hud.dismiss_hint();

                let mut dy = e.delta_y();
                match e.delta_mode() {
                    1 => dy *= 16.0,
                    2 => dy *= 400.0,
                    _ => {}
                }
                dy = dy.clamp(-140.0, 140.0);
                let factor_k = if e.ctrl_key() { 0.01 } else { 0.0015 };
                let zoom_factor = (-dy * factor_k).exp();
                let px = DVec2::new(e.client_x() as f64, e.client_y() as f64);
                st.cam.zoom_around_screen(&st.world, px, zoom_factor, st.vp, false);
                st.input.last_nav_activity_ms = now;
                st.input.nav_activity_pending_focus = zoom_factor > 1.001;
            }
            w();
        });
        let opts = web_sys::AddEventListenerOptions::new();
        opts.set_passive(false);
        win.add_event_listener_with_callback_and_add_event_listener_options("wheel", cb.as_ref().unchecked_ref(), &opts)?;
        cb.forget();
    }

    // Pointer leaves the window: parallax returns to rest
    {
        let a = app.clone();
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
            let gone = js_sys::Reflect::get(&e, &"relatedTarget".into()).map(|v| v.is_null()).unwrap_or(false);
            if gone {
                let mut st = a.borrow_mut();
                st.parallax.pointer_left();
                st.xray.pointer_left();
            }
        });
        win.add_event_listener_with_callback("mouseout", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // Device orientation drives parallax on touch devices (read through Reflect, no extra web-sys types)
    let (gyro_on, calm_pref) = {
        let st = app.borrow();
        (query_is_touch(&win), st.reduced_motion)
    };
    if gyro_on && !calm_pref {
        let a = app.clone();
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
            let get = |k: &str| js_sys::Reflect::get(&e, &k.into()).ok().and_then(|v| v.as_f64());
            if let (Some(beta), Some(gamma)) = (get("beta"), get("gamma")) {
                // Screen rotation in degrees, so landscape maps the sensor axes to the screen axes.
                let angle = web_sys::window()
                    .and_then(|w| {
                        let screen = js_sys::Reflect::get(&w, &"screen".into()).ok()?;
                        let o = js_sys::Reflect::get(&screen, &"orientation".into()).ok()?;
                        js_sys::Reflect::get(&o, &"angle".into()).ok()?.as_f64()
                            .or_else(|| js_sys::Reflect::get(&w, &"orientation".into()).ok()?.as_f64())
                    })
                    .unwrap_or(0.0);
                a.borrow_mut().parallax.on_orientation(beta, gamma, angle);
            }
        });
        win.add_event_listener_with_callback("deviceorientation", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // Touch events (one-finger pan, two-finger pinch + pan, tap)
    {
        let a = app.clone();
        let w = wake.clone();
        let cb = Closure::<dyn FnMut(TouchEvent)>::new(move |e: TouchEvent| {
            let active = {
                let mut st = a.borrow_mut();
                if st.xray.active() {
                    e.prevent_default();
                    let pts = touch_points(&e);
                    st.xray.touch_start(&pts);
                    true
                } else if st.list_view {
                    false
                } else {
                    e.prevent_default();
                    let now = performance_now();
                    st.fast_forward_opening();
                    st.opening.camera_started = true;
                    st.cam.inertia_vel = DVec2::ZERO;
                    st.parallax.on_touch_start(now);

                    let touches = e.touches();
                    if touches.length() == 1 {
                        if let Some(t) = touches.item(0) {
                            let px = DVec2::new(t.client_x() as f64, t.client_y() as f64);
                            st.hero.tap = Some(px);
                            let hit = hit_test_nodes(
                                &st.world,
                                &st.cam,
                                st.vp,
                                px,
                                st.focused_node,
                                st.parts_visible_for.is_some(),
                                true,
                            );
                            if let Some(nid) = hit {
                                st.visuals[nid].press.to(1.0, 120.0);
                                st.input.mode = GestureMode::PressedNode {
                                    node_id: nid,
                                    start_px: px,
                                    start_ms: now,
                                };
                            } else {
                                st.input.mode = GestureMode::Panning { start_px: px, last_px: px };
                            }
                        }
                    } else if touches.length() >= 2 {
                        if let (Some(t0), Some(t1)) = (touches.item(0), touches.item(1)) {
                            let p0 = DVec2::new(t0.client_x() as f64, t0.client_y() as f64);
                            let p1 = DVec2::new(t1.client_x() as f64, t1.client_y() as f64);
                            let dist = (p1 - p0).length().max(1.0);
                            let mid = (p0 + p1) * 0.5;
                            st.input.mode = GestureMode::TouchPinch { last_dist: dist, last_mid: mid };
                            st.hud.dismiss_hint();
                        }
                    }
                    true
                }
            };
            if active {
                w();
            }
        });
        let opts = web_sys::AddEventListenerOptions::new();
        opts.set_passive(false);
        canvas.add_event_listener_with_callback_and_add_event_listener_options("touchstart", cb.as_ref().unchecked_ref(), &opts)?;
        cb.forget();
    }
    {
        let a = app.clone();
        let w = wake.clone();
        let cb = Closure::<dyn FnMut(TouchEvent)>::new(move |e: TouchEvent| {
            let active = {
                let mut st_guard = a.borrow_mut();
                let st = &mut *st_guard;
                if st.xray.active() {
                    e.prevent_default();
                    let pts = touch_points(&e);
                    st.xray.touch_move(&pts);
                    true
                } else if st.list_view {
                    false
                } else {
                    e.prevent_default();
                    let now = performance_now();
                    let touches = e.touches();
                    if touches.length() == 1 {
                        if let Some(t) = touches.item(0) {
                            let px = DVec2::new(t.client_x() as f64, t.client_y() as f64);
                            match st.input.mode {
                                GestureMode::PressedNode { node_id, start_px, .. } => {
                                    if (px - start_px).length() > 8.0 {
                                        st.visuals[node_id].press.to(0.0, 120.0);
                                        st.input.mode = GestureMode::Panning { start_px, last_px: px };
                                    }
                                }
                                GestureMode::Panning { start_px, last_px } => {
                                    let delta = px - last_px;
                                    st.cam.pan_by_screen(&st.world, delta);
                                    st.input.record_pan_sample(now, delta);
                                    st.input.mode = GestureMode::Panning { start_px, last_px: px };
                                    st.input.last_nav_activity_ms = now;
                                    st.input.nav_activity_pending_focus = false;
                                }
                                _ => {}
                            }
                        }
                    } else if touches.length() >= 2 {
                        if let (Some(t0), Some(t1)) = (touches.item(0), touches.item(1)) {
                            let p0 = DVec2::new(t0.client_x() as f64, t0.client_y() as f64);
                            let p1 = DVec2::new(t1.client_x() as f64, t1.client_y() as f64);
                            let dist = (p1 - p0).length().max(1.0);
                            let mid = (p0 + p1) * 0.5;
                            if let GestureMode::TouchPinch { last_dist, last_mid } = st.input.mode {
                                let factor = (dist / last_dist).clamp(0.5, 2.0);
                                st.cam.pan_by_screen(&st.world, mid - last_mid);
                                st.cam.zoom_around_screen(&st.world, mid, factor, st.vp, true);
                                st.input.mode = GestureMode::TouchPinch { last_dist: dist, last_mid: mid };
                                st.input.last_nav_activity_ms = now;
                                st.input.nav_activity_pending_focus = factor > 1.001;
                            }
                        }
                    }
                    true
                }
            };
            if active {
                w();
            }
        });
        let opts = web_sys::AddEventListenerOptions::new();
        opts.set_passive(false);
        canvas.add_event_listener_with_callback_and_add_event_listener_options("touchmove", cb.as_ref().unchecked_ref(), &opts)?;
        cb.forget();
    }
    {
        let a = app.clone();
        let w = wake.clone();
        let cb = Closure::<dyn FnMut(TouchEvent)>::new(move |_e: TouchEvent| {
            let now = performance_now();
            {
                let mut st_guard = a.borrow_mut();
                let st = &mut *st_guard;
                st.parallax.on_touch_end();
                if st.xray.active() {
                    let vp = st.vp;
                    st.xray.touch_end(vp);
                    drop(st_guard);
                    w();
                    return;
                }
                st.cam.release_zoom_overshoot();
                match st.input.mode {
                    GestureMode::PressedNode { node_id, .. } => {
                        st.input.mode = GestureMode::Idle;
                        st.visuals[node_id].press.to(0.0, 120.0);
                        st.focus_node(node_id, true, now);
                    }
                    GestureMode::Panning { .. } => {
                        st.input.mode = GestureMode::Idle;
                        if !st.reduced_motion {
                            st.cam.inertia_vel = st.input.compute_release_velocity(now);
                        }
                    }
                    _ => {
                        st.input.mode = GestureMode::Idle;
                    }
                }
            }
            w();
        });
        canvas.add_event_listener_with_callback("touchend", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // Phone bottom-sheet drag-to-close (Section 16)
    {
        let a = app.clone();
        let w = wake.clone();
        let panel_el = app.borrow().overlay.panel_el.clone();
        let start_cb = Closure::<dyn FnMut(TouchEvent)>::new(move |e: TouchEvent| {
            let mut st = a.borrow_mut();
            if !st.vp.is_phone() || st.focused_node.is_none() {
                return;
            }
            if let Some(t) = e.touches().item(0) {
                let r = st.overlay.panel_el.get_bounding_client_rect();
                let rel_y = t.client_y() as f64 - r.top();
                let scroll_top = st.overlay.panel_scroll.scroll_top();
                if rel_y <= 32.0 || scroll_top <= 0 {
                    st.input.mode = GestureMode::SheetDragging {
                        start_y: t.client_y() as f64,
                        last_y: t.client_y() as f64,
                        last_ms: performance_now(),
                        vel_y: 0.0,
                    };
                }
            }
            w();
        });
        panel_el.add_event_listener_with_callback("touchstart", start_cb.as_ref().unchecked_ref())?;
        start_cb.forget();
    }
    {
        let a = app.clone();
        let w = wake.clone();
        let panel_el = app.borrow().overlay.panel_el.clone();
        let move_cb = Closure::<dyn FnMut(TouchEvent)>::new(move |e: TouchEvent| {
            let moved = {
                let mut st = a.borrow_mut();
                if let GestureMode::SheetDragging { start_y, last_y, last_ms, .. } = st.input.mode {
                    if let Some(t) = e.touches().item(0) {
                        let cy = t.client_y() as f64;
                        let dy = cy - start_y;
                        if dy > 0.0 {
                            e.prevent_default();
                            let now = performance_now();
                            let vel_y = (cy - last_y) / (now - last_ms).max(1.0);
                            st.input.sheet_drag_offset_y = dy;
                            st.input.mode = GestureMode::SheetDragging {
                                start_y,
                                last_y: cy,
                                last_ms: now,
                                vel_y,
                            };
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if moved {
                w();
            }
        });
        let opts = web_sys::AddEventListenerOptions::new();
        opts.set_passive(false);
        panel_el.add_event_listener_with_callback_and_add_event_listener_options("touchmove", move_cb.as_ref().unchecked_ref(), &opts)?;
        move_cb.forget();
    }
    {
        let a = app.clone();
        let w = wake.clone();
        let panel_el = app.borrow().overlay.panel_el.clone();
        let end_cb = Closure::<dyn FnMut(TouchEvent)>::new(move |_e: TouchEvent| {
            let ended = {
                let mut st = a.borrow_mut();
                if let GestureMode::SheetDragging { vel_y, .. } = st.input.mode {
                    st.input.mode = GestureMode::Idle;
                    let h = st.glass.rect.h.max(1.0);
                    if st.input.sheet_drag_offset_y > h * 0.30 || vel_y > 0.5 {
                        st.input.sheet_drag_offset_y = 0.0;
                        st.leave_to_root(true, performance_now());
                    } else {
                        st.input.sheet_drag_offset_y = 0.0;
                    }
                    true
                } else {
                    false
                }
            };
            if ended {
                w();
            }
        });
        panel_el.add_event_listener_with_callback("touchend", end_cb.as_ref().unchecked_ref())?;
        end_cb.forget();
    }

    // Keyboard controls (Section 9.3)
    {
        let a = app.clone();
        let w = wake.clone();
        let cb = Closure::<dyn FnMut(KeyboardEvent)>::new(move |e: KeyboardEvent| {
            let now = performance_now();
            let need_wake = {
                let mut st_guard = a.borrow_mut();
                let st = &mut *st_guard;
                let key = e.key();
                let typing = st
                    .doc
                    .active_element()
                    .map(|ae| matches!(ae.tag_name().as_str(), "INPUT" | "TEXTAREA") || ae.closest("#cmdk").ok().flatten().is_some())
                    .unwrap_or(false);
                if st.xray.open {
                    // X-ray owns the keyboard while open: X or Esc closes, Tab cycles the passes
                    match key.as_str() {
                        "Escape" | "x" | "X" => {
                            e.prevent_default();
                            st.xray.close();
                        }
                        "Tab" => {
                            e.prevent_default();
                            st.xray.cycle_focus(&st.doc, e.shift_key());
                        }
                        _ => {}
                    }
                    drop(st_guard);
                    w();
                    return;
                }
                if (key == "x" || key == "X") && !typing && !st.list_view && !st.overlay.sheet_open && !e.ctrl_key() && !e.meta_key() && !e.alt_key() {
                    e.prevent_default();
                    let App { doc, xray, .. } = &mut *st;
                    xray.open_now(doc);
                    drop(st_guard);
                    w();
                    return;
                }
                st.fast_forward_opening();

                if ((e.ctrl_key() || e.meta_key()) && (key == "k" || key == "K")) || (key == "/" && !st.list_view) {
                    e.prevent_default();
                    st.palette.open();
                    true
                } else if key == "F9" || (e.alt_key() && (key == "z" || key == "Z")) {
                    e.prevent_default();
                    st.debug_zoom_active = !st.debug_zoom_active;
                    st.debug_zoom_elapsed_ms = 0.0;
                    true
                } else if key == "l" || key == "L" {
                    e.prevent_default();
                    st.toggle_list_view();
                    true
                } else if st.list_view {
                    if key == "Escape" {
                        e.prevent_default();
                        st.toggle_list_view();
                        true
                    } else {
                        false
                    }
                } else if st.overlay.sheet_open {
                    if key == "Escape" || key == "?" {
                        e.prevent_default();
                        let App { glass, overlay, .. } = &mut *st;
                        overlay.close_sheet(glass);
                        true
                    } else {
                        false
                    }
                } else {
                    match key.as_str() {
                        "?" => {
                            e.prevent_default();
                            let App { doc, glass, vp, reduced_motion, overlay, .. } = &mut *st;
                            overlay.open_help_sheet(doc, glass, *vp, *reduced_motion);
                        }
                        "h" | "H" => {
                            e.prevent_default();
                            st.leave_to_root(true, now);
                        }
                        "Escape" | "Backspace" => {
                            e.prevent_default();
                            if st.focused_node.is_some() {
                                st.leave_focus_one_level(true, now);
                            }
                        }
                        "Enter" | " " => {
                            let inside_ui = st
                                .doc
                                .active_element()
                                .and_then(|ae| {
                                    let in_panel = ae.closest("#glass-panel, #hud-root, #a11y-root").ok().flatten().is_some();
                                    let in_a11y = ae.closest("#a11y-root").ok().flatten().is_some();
                                    if in_panel && ae.tag_name() != "BODY" && !in_a11y {
                                        Some(())
                                    } else {
                                        None
                                    }
                                })
                                .is_some();
                            if !inside_ui {
                                if let Some(fid) = st.focused_node {
                                    if let Some(&first_part) = st.world.node(fid).children.first() {
                                        e.prevent_default();
                                        st.focus_node(first_part, true, now);
                                    }
                                }
                            }
                        }
                        "Tab" => {
                            let at_body = st
                                .doc
                                .active_element()
                                .map(|ae| ae.tag_name() == "BODY")
                                .unwrap_or(false);
                            if at_body && !e.shift_key() && st.focused_node.is_none() {
                                st.a11y.focus_skip_link();
                                e.prevent_default();
                            } else {
                                e.prevent_default();
                                let dir = if e.shift_key() { -1isize } else { 1isize };
                                let level_parent = st.focused_node.and_then(|f| st.world.node(f).parent).unwrap_or(0);
                                let next_id = {
                                    let siblings = &st.world.node(level_parent).children;
                                    if siblings.is_empty() {
                                        None
                                    } else {
                                        Some(match st.focused_node {
                                            None => {
                                                if dir > 0 { siblings[0] } else { *siblings.last().unwrap() }
                                            }
                                            Some(cur) => {
                                                let pos = siblings.iter().position(|&id| id == cur).unwrap_or(0) as isize;
                                                let next_pos = (pos + dir).rem_euclid(siblings.len() as isize) as usize;
                                                siblings[next_pos]
                                            }
                                        })
                                    }
                                };
                                if let Some(nid) = next_id {
                                    st.focus_node(nid, true, now);
                                }
                            }
                        }
                        "ArrowLeft" | "ArrowRight" => {
                            e.prevent_default();
                            let dir = if key == "ArrowLeft" { -1isize } else { 1isize };
                            if let Some(cur) = st.focused_node {
                                let parent = st.world.node(cur).parent.unwrap_or(0);
                                let next_id = {
                                    let siblings = &st.world.node(parent).children;
                                    if siblings.is_empty() {
                                        None
                                    } else {
                                        let pos = siblings.iter().position(|&id| id == cur).unwrap_or(0) as isize;
                                        let next_pos = (pos + dir).rem_euclid(siblings.len() as isize) as usize;
                                        Some(siblings[next_pos])
                                    }
                                };
                                if let Some(nid) = next_id {
                                    st.focus_node(nid, true, now);
                                }
                            } else {
                                st.cam.pan_by_screen(&st.world, DVec2::new(if key == "ArrowLeft" { 120.0 } else { -120.0 }, 0.0));
                            }
                        }
                        "ArrowUp" | "ArrowDown" => {
                            e.prevent_default();
                            let scroll_el = &st.overlay.panel_scroll;
                            if st.focused_node.is_some() && scroll_el.scroll_height() > scroll_el.client_height() {
                                let dy = if key == "ArrowDown" { 64 } else { -64 };
                                scroll_el.set_scroll_top(scroll_el.scroll_top() + dy);
                            } else {
                                st.cam.pan_by_screen(&st.world, DVec2::new(0.0, if key == "ArrowUp" { 120.0 } else { -120.0 }));
                            }
                        }
                        "+" | "=" => {
                            e.prevent_default();
                            st.hud.dismiss_hint();
                            st.cam.zoom_around_screen(&st.world, st.vp.center(), 1.5, st.vp, false);
                        }
                        "-" | "_" => {
                            e.prevent_default();
                            st.hud.dismiss_hint();
                            st.cam.zoom_around_screen(&st.world, st.vp.center(), 1.0 / 1.5, st.vp, false);
                        }
                        _ => {}
                    }
                    true
                }
            };
            if need_wake {
                w();
            }
        });
        win.add_event_listener_with_callback("keydown", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // Focus sync from hidden a11y outline when user tabs inside it
    {
        let a = app.clone();
        let w = wake.clone();
        let cb = Closure::<dyn FnMut(FocusEvent)>::new(move |e: FocusEvent| {
            if let Some(t) = e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
                if t.closest(".a11y-nav").ok().flatten().is_some() {
                    if let Some(href) = t.get_attribute("href") {
                        let slug = href.trim_start_matches("#/");
                        let need_wake = {
                            if let Ok(mut st) = a.try_borrow_mut() {
                                if let Some(id) = st.world.find_by_slug(slug) {
                                    if st.focused_node != Some(id) {
                                        st.focus_node(id, true, performance_now());
                                        true
                                    } else {
                                        false
                                    }
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        };
                        if need_wake {
                            w();
                        }
                    }
                }
            }
        });
        doc.add_event_listener_with_callback("focusin", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    Ok(())
}

fn main() {}
