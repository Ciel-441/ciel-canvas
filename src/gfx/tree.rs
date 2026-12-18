use crate::camera::{Camera, Viewport};
use crate::gfx::compile_program;
use crate::world::{ObjectKind, World};
use glam::DVec2;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use glow::HasContext;

/// Vertex layout: 12 f32s = 48 bytes:
/// pos(2), dir(2), half_w(1), edge(1), grow_t(1), branch(1), color(3), kind(1)
const STRIDE: i32 = 48;

pub struct TreeRenderer {
    prog: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    ibo: glow::Buffer,
    icount: i32,
    built_is_phone: bool,

    u_cam_root: Option<glow::UniformLocation>,
    u_scale: Option<glow::UniformLocation>,
    u_vp_css: Option<glow::UniformLocation>,
    u_time: Option<glow::UniformLocation>,
    u_grow: Option<glow::UniformLocation>,
    u_pointer_world: Option<glow::UniformLocation>,
    u_pointer_vel: Option<glow::UniformLocation>,
    u_pointer_active: Option<glow::UniformLocation>,
    u_ripple_world: Option<glow::UniformLocation>,
    u_ripple_t: Option<glow::UniformLocation>,
    u_hover_branch: Option<glow::UniformLocation>,
    u_hover_pulse_t: Option<glow::UniformLocation>,
    u_alpha: Option<glow::UniformLocation>,
    u_hero_pos: Option<glow::UniformLocation>,
}

pub struct TreeDrawParams {
    pub cam_root: DVec2,
    pub scale: f64,
    pub vp: Viewport,
    pub time_sec: f64,
    pub grow: f64,
    pub pointer_world: DVec2,
    pub pointer_vel: DVec2,
    pub pointer_active: f64,
    pub ripple_world: DVec2,
    pub ripple_t: f64,
    pub hover_branch: i32,
    pub hover_pulse_t: f64,
    pub alpha: f64,
    pub hero_pos: DVec2,
}

impl TreeRenderer {
    pub fn new(gl: &glow::Context, world: &World, is_phone: bool) -> Result<Self, String> {
        let prog = compile_program(
            gl,
            include_str!("../../shaders/tree.vert"),
            include_str!("../../shaders/tree.frag"),
        )?;
        unsafe {
            let vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            let ibo = gl.create_buffer().map_err(|e| e.to_string())?;

            let mut tr = Self {
                u_cam_root: gl.get_uniform_location(prog, "u_cam_root"),
                u_scale: gl.get_uniform_location(prog, "u_scale"),
                u_vp_css: gl.get_uniform_location(prog, "u_vp_css"),
                u_time: gl.get_uniform_location(prog, "u_time"),
                u_grow: gl.get_uniform_location(prog, "u_grow"),
                u_pointer_world: gl.get_uniform_location(prog, "u_pointer_world"),
                u_pointer_vel: gl.get_uniform_location(prog, "u_pointer_vel"),
                u_pointer_active: gl.get_uniform_location(prog, "u_pointer_active"),
                u_ripple_world: gl.get_uniform_location(prog, "u_ripple_world"),
                u_ripple_t: gl.get_uniform_location(prog, "u_ripple_t"),
                u_hover_branch: gl.get_uniform_location(prog, "u_hover_branch"),
                u_hover_pulse_t: gl.get_uniform_location(prog, "u_hover_pulse_t"),
                u_alpha: gl.get_uniform_location(prog, "u_alpha"),
                u_hero_pos: gl.get_uniform_location(prog, "u_hero_pos"),
                prog,
                vao,
                vbo,
                ibo,
                icount: 0,
                built_is_phone: is_phone,
            };
            tr.rebuild(gl, world, is_phone);
            Ok(tr)
        }
    }

    pub fn ensure_layout(&mut self, gl: &glow::Context, world: &World, is_phone: bool) {
        if self.built_is_phone != is_phone {
            self.rebuild(gl, world, is_phone);
        }
    }

    pub fn rebuild(&mut self, gl: &glow::Context, world: &World, is_phone: bool) {
        self.built_is_phone = is_phone;
        let (verts, indices) = build_tree_geometry(world, is_phone);
        self.icount = indices.len() as i32;

        unsafe {
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                std::slice::from_raw_parts(verts.as_ptr() as *const u8, verts.len() * 4),
                glow::STATIC_DRAW,
            );
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.ibo));
            gl.buffer_data_u8_slice(
                glow::ELEMENT_ARRAY_BUFFER,
                std::slice::from_raw_parts(indices.as_ptr() as *const u8, indices.len() * 4),
                glow::STATIC_DRAW,
            );

            // pos(2), dir(2), half_w(1), edge(1), grow_t(1), branch(1), color(3), kind(1)
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, STRIDE, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, STRIDE, 8);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(2, 1, glow::FLOAT, false, STRIDE, 16);
            gl.enable_vertex_attrib_array(3);
            gl.vertex_attrib_pointer_f32(3, 1, glow::FLOAT, false, STRIDE, 20);
            gl.enable_vertex_attrib_array(4);
            gl.vertex_attrib_pointer_f32(4, 1, glow::FLOAT, false, STRIDE, 24);
            gl.enable_vertex_attrib_array(5);
            gl.vertex_attrib_pointer_f32(5, 1, glow::FLOAT, false, STRIDE, 28);
            gl.enable_vertex_attrib_array(6);
            gl.vertex_attrib_pointer_f32(6, 3, glow::FLOAT, false, STRIDE, 32);
            gl.enable_vertex_attrib_array(7);
            gl.vertex_attrib_pointer_f32(7, 1, glow::FLOAT, false, STRIDE, 44);
            gl.bind_vertex_array(None);
        }
    }

    pub fn draw(&self, gl: &glow::Context, cam: &Camera, p: &TreeDrawParams) {
        if p.alpha <= 0.005 || p.grow <= 0.005 || self.icount == 0 {
            return;
        }
        let _ = cam;
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(self.prog));

            gl.uniform_2_f32(self.u_cam_root.as_ref(), p.cam_root.x as f32, p.cam_root.y as f32);
            gl.uniform_1_f32(self.u_scale.as_ref(), p.scale as f32);
            gl.uniform_2_f32(self.u_vp_css.as_ref(), p.vp.width as f32, p.vp.height as f32);
            gl.uniform_1_f32(self.u_time.as_ref(), p.time_sec as f32);
            gl.uniform_1_f32(self.u_grow.as_ref(), p.grow as f32);
            gl.uniform_2_f32(
                self.u_pointer_world.as_ref(),
                p.pointer_world.x as f32,
                p.pointer_world.y as f32,
            );
            gl.uniform_2_f32(
                self.u_pointer_vel.as_ref(),
                p.pointer_vel.x as f32,
                p.pointer_vel.y as f32,
            );
            gl.uniform_1_f32(self.u_pointer_active.as_ref(), p.pointer_active as f32);
            gl.uniform_2_f32(
                self.u_ripple_world.as_ref(),
                p.ripple_world.x as f32,
                p.ripple_world.y as f32,
            );
            gl.uniform_1_f32(self.u_ripple_t.as_ref(), p.ripple_t as f32);
            gl.uniform_1_f32(self.u_hover_branch.as_ref(), p.hover_branch as f32);
            gl.uniform_1_f32(self.u_hover_pulse_t.as_ref(), p.hover_pulse_t as f32);
            gl.uniform_1_f32(self.u_alpha.as_ref(), p.alpha as f32);
            gl.uniform_2_f32(self.u_hero_pos.as_ref(), p.hero_pos.x as f32, p.hero_pos.y as f32);

            gl.bind_vertex_array(Some(self.vao));
            gl.draw_elements(glow::TRIANGLES, self.icount, glow::UNSIGNED_INT, 0);
            gl.bind_vertex_array(None);
        }
    }
}

pub fn branch_index_for_kind(k: ObjectKind) -> i32 {
    match k {
        ObjectKind::About => 1,
        ObjectKind::Salivo => 2,
        ObjectKind::Kiln => 3,
        ObjectKind::Skills => 4,
        ObjectKind::Frame => 5,
        ObjectKind::Csotic => 6,
        ObjectKind::Ingrassia => 7,
        ObjectKind::Uip => 8,
        _ => 0,
    }
}

pub fn color_for_kind(k: ObjectKind) -> [f32; 3] {
    match k {
        ObjectKind::About => [0.46, 0.75, 1.00],
        ObjectKind::Salivo => [0.95, 0.16, 0.25],
        ObjectKind::Kiln => [0.97, 0.56, 0.20],
        ObjectKind::Skills => [0.40, 0.68, 0.98],
        ObjectKind::Frame => [0.58, 0.52, 0.96],
        ObjectKind::Csotic => [0.76, 0.30, 0.98],
        ObjectKind::Ingrassia => [0.92, 0.16, 0.34],
        ObjectKind::Uip => [0.94, 0.28, 0.66],
        _ => [0.58, 0.72, 0.95],
    }
}

// Sprite kinds (match shaders/tree.frag): 1 haze, 2 leaf, 3 blossom, 6 firefly, 7 soft back leaf.
const K_HAZE: f32 = 1.0;
const K_LEAF: f32 = 2.0;
const K_BLOSSOM: f32 = 3.0;
const K_FIREFLY: f32 = 6.0;
const K_BACK_LEAF: f32 = 7.0;

struct Builder {
    verts: Vec<f32>,
    indices: Vec<u32>,
}

impl Builder {
    #[allow(clippy::too_many_arguments)]
    fn push_vert(
        &mut self,
        pos: DVec2,
        dir: DVec2,
        half_w: f64,
        edge: f64,
        grow_t: f64,
        branch: i32,
        color: [f32; 3],
        kind: f32,
    ) -> u32 {
        let idx = (self.verts.len() / 12) as u32;
        self.verts.extend_from_slice(&[
            pos.x as f32,
            pos.y as f32,
            dir.x as f32,
            dir.y as f32,
            half_w as f32,
            edge as f32,
            grow_t as f32,
            branch as f32,
            color[0],
            color[1],
            color[2],
            kind,
        ]);
        idx
    }

    /// Bark ribbon along a cubic spine, tapering w0 -> w1, with a slight organic sway.
    #[allow(clippy::too_many_arguments)]
    fn add_cubic_branch(
        &mut self,
        p0: DVec2,
        c1: DVec2,
        c2: DVec2,
        p3: DVec2,
        w0: f64,
        w1: f64,
        g0: f64,
        g1: f64,
        branch: i32,
        col0: [f32; 3],
        col1: [f32; 3],
        segs: usize,
    ) {
        let mut prev: Option<(u32, u32, u32)> = None;
        let wiggle_freq = 4.2 + (branch as f64) * 0.9;
        for i in 0..=segs {
            let t = i as f64 / segs as f64;
            let (base_pt, ang) = eval_cubic(p0, c1, c2, p3, t);
            let n = DVec2::new(-ang.sin(), ang.cos());
            let gnarl = (t * wiggle_freq + w0).sin() * (w0 * 0.22 * (t * (1.0 - t) * 4.0));
            let pt = base_pt + n * gnarl;
            // Taper eases out so limbs stay thick near the joint, like real wood.
            let taper = 1.0 - (1.0 - t).powf(1.6);
            let hw = w0 + (w1 - w0) * taper;
            let gt = g0 + (g1 - g0) * t;
            let col = lerp3(col0, col1, t as f32);
            let il = self.push_vert(pt, n, -hw, -1.0, gt, branch, col, 0.0);
            let ic = self.push_vert(pt, n, 0.0, 0.0, gt, branch, col, 0.0);
            let ir = self.push_vert(pt, n, hw, 1.0, gt, branch, col, 0.0);
            if let Some((pl, pc, pr)) = prev {
                self.indices.extend_from_slice(&[pl, pc, ic, pl, ic, il]);
                self.indices.extend_from_slice(&[pc, pr, ir, pc, ir, ic]);
            }
            prev = Some((il, ic, ir));
        }
    }

    fn add_sprite(&mut self, s: &PendingSprite) {
        let dir_u = unit(s.angle);
        let dir_v = DVec2::new(-dir_u.y, dir_u.x);
        let corners = [(-1.0_f64, -1.0_f64), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        let mut ids = [0u32; 4];
        for (k, (u, v)) in corners.iter().enumerate() {
            let off = dir_u * (*u * s.half_u) + dir_v * (*v * s.half_v);
            ids[k] = self.push_vert(s.center, off, *u, *v, s.grow_t, s.branch, s.col, s.kind);
        }
        self.indices
            .extend_from_slice(&[ids[0], ids[1], ids[2], ids[0], ids[2], ids[3]]);
    }
}

#[derive(Clone, Copy)]
struct PendingSprite {
    center: DVec2,
    angle: f64,
    half_u: f64,
    half_v: f64,
    grow_t: f64,
    branch: i32,
    col: [f32; 3],
    kind: f32,
}

fn eval_cubic(p0: DVec2, c1: DVec2, c2: DVec2, p3: DVec2, t: f64) -> (DVec2, f64) {
    let inv = 1.0 - t;
    let pt = p0 * (inv * inv * inv)
        + c1 * (3.0 * inv * inv * t)
        + c2 * (3.0 * inv * t * t)
        + p3 * (t * t * t);
    let tan = (c1 - p0) * (3.0 * inv * inv)
        + (c2 - c1) * (6.0 * inv * t)
        + (p3 - c2) * (3.0 * t * t);
    (pt, tan.y.atan2(tan.x))
}

fn hash01(seed: u32) -> f64 {
    let mut x = seed.wrapping_mul(0x9E37_79B9);
    x ^= x >> 16;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    ((x & 0xFFFF) as f64) / 65535.0
}

/// Smooth value noise in 0..1 over cells of `cell` world units.
fn vnoise(p: DVec2, cell: f64) -> f64 {
    let q = p / cell;
    let (i, f) = (q.floor(), q - q.floor());
    let u = f * f * (DVec2::splat(3.0) - f * 2.0);
    let h = |x: f64, y: f64| hash01(((x as i32).wrapping_mul(73_856_093) ^ (y as i32).wrapping_mul(19_349_663)) as u32);
    let a = h(i.x, i.y) + (h(i.x + 1.0, i.y) - h(i.x, i.y)) * u.x;
    let b = h(i.x, i.y + 1.0) + (h(i.x + 1.0, i.y + 1.0) - h(i.x, i.y + 1.0)) * u.x;
    a + (b - a) * u.y
}

fn unit(a: f64) -> DVec2 {
    DVec2::new(a.cos(), a.sin())
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Turn angle `a` a fraction `k` of the way toward `target` (shortest way round).
fn bias(a: f64, target: f64, k: f64) -> f64 {
    let mut d = target - a;
    while d > PI {
        d -= TAU;
    }
    while d < -PI {
        d += TAU;
    }
    a + d * k
}

fn in_ellipse(p: DVec2, c: DVec2, r: DVec2) -> bool {
    ((p - c) / r).length_squared() < 1.0
}

/// Procedural tree: trunk, roots, one limb per object, recursive twigs and layered foliage.
struct Gen {
    b: Builder,
    sprites: Vec<PendingSprite>,
    seed: u32,
    phone: bool,
    /// World length that maps to grow_t 1.0 (grow front runs along the wood, root to tip).
    g_norm: f64,
    /// No foliage inside these ellipses (hero text, object labels).
    clear: Vec<(DVec2, DVec2)>,
    /// Only soft back leaves inside these circles (object logos).
    logos: Vec<(DVec2, f64)>,
    /// Foliage near each object takes on its colour.
    tints: Vec<(DVec2, [f32; 3])>,
}

impl Gen {
    fn rnd(&mut self) -> f64 {
        self.seed = self.seed.wrapping_add(1);
        hash01(self.seed)
    }

    fn palette(&self, p: DVec2) -> [f32; 3] {
        let tx = (p.x / 1100.0 * 0.5 + 0.5).clamp(0.0, 1.0) as f32;
        let mut c = lerp3([0.20, 0.50, 0.96], [0.60, 0.33, 0.95], tx);
        let up = ((420.0 - p.y) / 900.0).clamp(0.0, 1.0) as f32;
        c = lerp3(c, [0.52, 0.80, 1.0], 0.22 * up);
        let reach = if self.phone { 150.0 } else { 230.0 };
        for (np, nc) in &self.tints {
            let d = (p - *np).length() / reach;
            c = lerp3(c, *nc, (0.55 * (-d * d).exp()) as f32);
        }
        c
    }

    fn bark(&mut self, p0: DVec2, c1: DVec2, c2: DVec2, p3: DVec2, w: (f64, f64), g: (f64, f64), br: i32, segs: usize) {
        let (col0, col1) = (self.palette(p0), self.palette(p3));
        self.b.add_cubic_branch(p0, c1, c2, p3, w.0, w.1, g.0, g.1, br, col0, col1, segs);
    }

    /// `lit` 0..1: inner shaded leaves are darker than sunlit outer ones.
    fn leaf(&mut self, p: DVec2, ang: f64, size: f64, g: f64, br: i32, lit: f64) {
        if self.clear.iter().any(|(c, r)| in_ellipse(p, *c, *r)) {
            return;
        }
        // Foliage grows in clumps with gaps between them, not as an even wreath.
        let density = 0.25 + 1.1 * vnoise(p, if self.phone { 110.0 } else { 170.0 });
        if self.rnd() > density {
            return;
        }
        let j = ((0.42 + 0.45 * lit) * (0.80 + 0.35 * self.rnd())) as f32;
        let col = self.palette(p).map(|v| v * j);
        let g = g.min(0.98);
        let behind_logo = self.logos.iter().any(|(c, r)| (p - *c).length() < *r);
        if !behind_logo {
            self.sprites.push(PendingSprite {
                center: p,
                angle: ang,
                half_u: size,
                half_v: size * 0.5,
                grow_t: g,
                branch: br,
                col,
                kind: K_LEAF,
            });
        }
        // Out-of-focus leaves behind the sharp ones give the canopy depth and softness.
        if behind_logo || self.rnd() < 0.55 {
            let off = unit(self.rnd() * TAU) * (8.0 + self.rnd() * 16.0);
            let a = ang + (self.rnd() - 0.5) * 1.2;
            self.sprites.push(PendingSprite {
                center: p + off,
                angle: a,
                half_u: size * 1.55,
                half_v: size * 0.8,
                grow_t: (g + 0.01).min(0.99),
                branch: br,
                col,
                kind: K_BACK_LEAF,
            });
        }
        if !behind_logo && self.rnd() < 0.012 {
            let a = self.rnd() * TAU;
            self.sprites.push(PendingSprite {
                center: p,
                angle: a,
                half_u: size * 0.7,
                half_v: size * 0.7,
                grow_t: (g + 0.03).min(0.99),
                branch: br,
                col: lerp3(col, [1.0, 0.90, 0.95], 0.35),
                kind: K_BLOSSOM,
            });
        }
    }

    /// Recursive branch: forks `depth` more times; leafy twigs carry foliage.
    /// `up` > 0 bends children skyward, < 0 earthward (roots).
    #[allow(clippy::too_many_arguments)]
    fn twig(&mut self, start: DVec2, ang: f64, len: f64, w: f64, g: f64, depth: u32, br: i32, up: f64, leafy: bool) {
        let bend = (self.rnd() - 0.5) * 0.7;
        let end = start + unit(ang + bend * 0.4) * len;
        let c1 = start + unit(ang - bend * 0.3) * (len * 0.36);
        let c2 = end - unit(ang + bend) * (len * 0.30);
        let g1 = (g + len / self.g_norm).min(0.98);
        let w1 = (w * 0.6).max(0.9);
        let segs = ((len / 16.0) as usize).clamp(4, 16);
        self.bark(start, c1, c2, end, (w, w1), (g, g1), br, segs);

        if leafy && depth <= 1 {
            let n = match (depth, self.phone) {
                (0, false) => 9,
                (0, true) => 6,
                (_, false) => 4,
                (_, true) => 2,
            };
            let sz = if self.phone { 0.72 } else { 1.0 };
            for i in 0..n {
                let t = 0.30 + 0.70 * (i as f64 + self.rnd() * 0.6) / n as f64;
                let (lp, la) = eval_cubic(start, c1, c2, end, t);
                let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                let size = (10.5 + self.rnd() * 8.0) * sz;
                let lang = la + side * (0.55 + self.rnd() * 0.6);
                let lit = if depth == 0 { 0.55 + 0.45 * t } else { 0.25 + 0.3 * t };
                self.leaf(lp + unit(lang) * (size * 0.85), lang, size, g + (g1 - g) * t + 0.015, br, lit);
            }
            if depth == 0 {
                for k in [-0.75, 0.0, 0.75] {
                    let lang = ang + bend * 0.4 + k + (self.rnd() - 0.5) * 0.4;
                    let size = (12.0 + self.rnd() * 7.0) * sz;
                    self.leaf(end + unit(lang) * (size * 0.85), lang, size, g1 + 0.015, br, 1.0);
                }
            }
        }

        if depth > 0 {
            let target = if up >= 0.0 { -FRAC_PI_2 } else { FRAC_PI_2 };
            let k = 0.18 * up.abs();
            for s in [-1.0, 1.0] {
                let a = bias(ang + s * (0.30 + self.rnd() * 0.32), target, k);
                let l = len * (0.66 + self.rnd() * 0.14);
                self.twig(end, a, l, w1 * 0.9, g1, depth - 1, br, up, leafy);
            }
            if self.rnd() < 0.35 {
                let (mp, ma) = eval_cubic(start, c1, c2, end, 0.55);
                let s = if self.rnd() < 0.5 { -1.0 } else { 1.0 };
                let a = bias(ma + s * (0.7 + self.rnd() * 0.3), target, k);
                self.twig(mp, a, len * 0.55, (w + w1) * 0.3, g + (g1 - g) * 0.55, depth - 1, br, up, leafy);
            }
        }
    }

    /// Main limb from the trunk to an object, with side branches and a crown of twigs around it.
    #[allow(clippy::too_many_arguments)]
    fn limb(&mut self, a: DVec2, c1: DVec2, c2: DVec2, p: DVec2, w0: f64, g0: f64, br: i32, hub: DVec2, crown: f64) {
        let chord = (p - a).length();
        let g1 = (g0 + chord * 1.15 / self.g_norm).min(0.9);
        let w1 = (w0 * 0.38).max(2.0);
        self.bark(a, c1, c2, p, (w0, w1), (g0, g1), br, 24);

        let sides = if self.phone { 3 } else { 5 };
        for i in 0..sides {
            let t = 0.30 + 0.62 * (i as f64 + 0.5) / sides as f64 + (self.rnd() - 0.5) * 0.06;
            let (sp, sa) = eval_cubic(a, c1, c2, p, t);
            let s = if i % 2 == 0 { 1.0 } else { -1.0 };
            let ang = bias(sa + s * (0.55 + self.rnd() * 0.35), -FRAC_PI_2, 0.22);
            let min_len = if self.phone { 45.0 } else { 70.0 };
            let l = (chord * (0.24 + self.rnd() * 0.10) * (1.15 - t * 0.5)).max(min_len);
            let w = (w0 + (w1 - w0) * t) * 0.55;
            self.twig(sp, ang, l, w, g0 + (g1 - g0) * t, 2, br, 1.0, true);
        }

        let out = (p - hub).y.atan2((p - hub).x);
        let crown_len = crown * if self.phone { 80.0 } else { 135.0 };
        for k in [-0.8, 0.0, 0.8] {
            let ang = out + k + (self.rnd() - 0.5) * 0.3;
            let l = crown_len * (0.8 + self.rnd() * 0.4);
            self.twig(p, ang, l, w1, g1, 2, br, 0.6, true);
        }
    }
}

fn build_tree_geometry(world: &World, is_phone: bool) -> (Vec<f32>, Vec<u32>) {
    let (base, hub) = if is_phone {
        (DVec2::new(0.0, crate::world::PHONE_FRAME_Y + 80.0), DVec2::new(0.0, -175.0))
    } else {
        (DVec2::new(0.0, 515.0), DVec2::new(0.0, 260.0))
    };

    let objects: Vec<_> = world.node(0).children.iter().map(|&id| world.node(id)).collect();
    let hero = (
        world.name_pos + DVec2::new(0.0, 102.0),
        if is_phone { DVec2::new(175.0, 120.0) } else { DVec2::new(300.0, 150.0) },
    );
    let mut clear = vec![hero];
    let mut logos = Vec::new();
    let mut tints = Vec::new();
    for n in &objects {
        let r = n.local_radius;
        clear.push((n.local_pos + DVec2::new(0.0, r * 1.5), DVec2::new(r * 1.75, r * 0.85)));
        logos.push((n.local_pos, r * 0.95));
        tints.push((n.local_pos, color_for_kind(n.kind)));
    }

    let mut g = Gen {
        b: Builder { verts: Vec::with_capacity(60_000 * 12), indices: Vec::with_capacity(90_000) },
        sprites: Vec::with_capacity(12_000),
        seed: 17,
        phone: is_phone,
        g_norm: if is_phone { 1450.0 } else { 1250.0 },
        clear,
        logos,
        tints,
    };

    // 1. Soft atmospheric haze behind the canopy, trunk foot and each object.
    let haze = |center: DVec2, hu: f64, hv: f64, grow_t: f64, branch: i32, col: [f32; 3]| PendingSprite {
        center,
        angle: 0.0,
        half_u: hu,
        half_v: hv,
        grow_t,
        branch,
        col,
        kind: K_HAZE,
    };
    g.sprites.push(haze(
        hub.lerp(base, 0.45),
        if is_phone { 190.0 } else { 320.0 },
        if is_phone { 160.0 } else { 220.0 },
        0.25,
        0,
        [0.36, 0.56, 0.96],
    ));
    g.sprites.push(haze(
        base + DVec2::new(0.0, 45.0),
        if is_phone { 240.0 } else { 470.0 },
        130.0,
        0.16,
        9,
        [0.52, 0.44, 0.92],
    ));
    for n in &objects {
        let rad = if is_phone { 135.0 } else { 215.0 };
        g.sprites.push(haze(n.local_pos, rad, rad * 0.85, 0.48, branch_index_for_kind(n.kind), color_for_kind(n.kind)));
    }

    // 2. Trunk: one thick tapered stem plus two bark ribs for relief.
    let (tw0, tw1) = if is_phone { (28.0, 15.0) } else { (42.0, 26.0) };
    let trunk_g = (base - hub).length() / g.g_norm;
    let tc1 = base.lerp(hub, 0.35) + DVec2::new(16.0, 0.0);
    let tc2 = base.lerp(hub, 0.70) + DVec2::new(-12.0, 0.0);
    g.bark(base, tc1, tc2, hub, (tw0, tw1), (0.0, trunk_g), 0, 24);
    for (dx, wk) in [(-0.42, 0.30), (0.40, 0.28)] {
        let o0 = DVec2::new(dx * tw0, 0.0);
        let o1 = DVec2::new(dx * tw1, 0.0);
        g.bark(base + o0, tc1 + o0, tc2 + o1, hub + o1, (tw0 * wk, tw1 * wk), (0.0, trunk_g), 0, 24);
    }

    // 3. Roots: asymmetric flares that fork and creep sideways along the ground.
    let roots: &[(f64, f64, f64)] = if is_phone {
        &[(0.95, 190.0, 11.0), (0.78, 130.0, 9.0), (0.55, 90.0, 8.0), (0.30, 120.0, 9.0), (0.07, 200.0, 11.0)]
    } else {
        &[
            (0.95, 330.0, 17.0),
            (0.82, 230.0, 14.0),
            (0.64, 150.0, 12.0),
            (0.42, 170.0, 12.0),
            (0.22, 250.0, 14.0),
            (0.05, 340.0, 17.0),
        ]
    };
    for &(turn, len, w) in roots {
        let ang = PI * turn;
        let start = base + DVec2::new(ang.cos() * tw0 * 0.5, -6.0);
        g.twig(start, ang, len * 0.55, w, 0.0, 2, 9, -0.4, false);
    }

    // 4. One limb per object, plus twin leaders arching around the hero up to About.
    for n in &objects {
        let br = branch_index_for_kind(n.kind);
        let p = n.local_pos;
        match n.kind {
            ObjectKind::About => {
                for side in [-1.0_f64, 1.0] {
                    let lean = if side < 0.0 { DVec2::new(-30.0, -25.0) } else { DVec2::ZERO };
                    let a = hub + DVec2::new(side * 10.0, 0.0);
                    let (c1, c2, tip) = if is_phone {
                        (
                            DVec2::new(side * 150.0, hub.y - 60.0),
                            DVec2::new(side * 140.0, p.y + 80.0),
                            p + DVec2::new(side * 80.0, 30.0) + lean * 0.5,
                        )
                    } else {
                        (
                            DVec2::new(side * 360.0, hub.y - 150.0),
                            DVec2::new(side * 300.0, p.y + 40.0),
                            p + DVec2::new(side * 150.0, 10.0) + lean,
                        )
                    };
                    g.limb(a, c1, c2, tip, if is_phone { 13.0 } else { 20.0 }, trunk_g, br, hub, 0.7);
                }
            }
            ObjectKind::Frame => {
                let y = p.y + 40.0;
                let g0 = (base.y - y).max(0.0) / g.g_norm;
                for side in [-1.0_f64, 1.0] {
                    let ang = if side < 0.0 { PI - 0.18 } else { 0.18 };
                    let len = if is_phone { 95.0 } else { 150.0 };
                    g.twig(DVec2::new(side * 8.0, y), ang, len, 9.0, g0, 1, br, 0.5, true);
                }
            }
            _ => {
                let side = if p.x < 0.0 { -1.0 } else { 1.0 };
                let ay = (p.y + 0.35 * p.x.abs()).clamp(hub.y, base.y - 60.0);
                let a = DVec2::new(side * 6.0, ay);
                let d = p - a;
                // Rise steeply out of the trunk, then arch over and settle onto the object.
                let c1 = a + DVec2::new(d.x * 0.30, d.y * 0.55 - 0.12 * d.x.abs());
                let c2 = a + DVec2::new(d.x * 0.72, d.y * 0.95 - 0.10 * d.x.abs());
                let w0 = (if ay <= hub.y + 1.0 { 22.0 } else { 16.0 }) * (if is_phone { 0.65 } else { 1.0 });
                let g0 = (base.y - ay) / g.g_norm;
                g.limb(a, c1, c2, p, w0, g0, br, hub, 1.0);
            }
        }
    }

    // 5. A few drifting fireflies in the canopy.
    let (fx, fy0, fy1, count) = if is_phone { (230.0, -720.0, 450.0, 16) } else { (760.0, -520.0, 330.0, 34) };
    for _ in 0..count {
        let p = DVec2::new((g.rnd() * 2.0 - 1.0) * fx, fy0 + g.rnd() * (fy1 - fy0));
        if g.clear.iter().any(|(c, r)| in_ellipse(p, *c, *r)) {
            continue;
        }
        let r = 4.5 + g.rnd() * 5.0;
        let col = lerp3(g.palette(p), [0.85, 0.92, 1.0], 0.6);
        let grow_t = 0.85 + g.rnd() * 0.12;
        g.sprites.push(PendingSprite { center: p, angle: 0.0, half_u: r, half_v: r, grow_t, branch: 0, col, kind: K_FIREFLY });
    }

    // Draw order: haze, soft back leaves, wood, sharp leaves, blossoms, fireflies.
    let wood = std::mem::take(&mut g.b.indices);
    let sprites = std::mem::take(&mut g.sprites);
    for kind in [K_HAZE, K_BACK_LEAF] {
        sprites.iter().filter(|s| s.kind == kind).for_each(|s| g.b.add_sprite(s));
    }
    g.b.indices.extend_from_slice(&wood);
    for kind in [K_LEAF, K_BLOSSOM, K_FIREFLY] {
        sprites.iter().filter(|s| s.kind == kind).for_each(|s| g.b.add_sprite(s));
    }
    (g.b.verts, g.b.indices)
}
