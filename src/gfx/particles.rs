//! GPU particle field (showpiece U3).
//!
//! A cloud of particles simulated entirely on the GPU with transform feedback. At the root it forms a slow
//! three-armed nebula around the name; when a project is focused it flows into a holographic shell shaped
//! like that project's mesh. The pointer pushes particles away.
//!
//! State: two interleaved buffers, `vec4 pos (xyz, seed)` and `vec4 vel (xyz, unused)`, ping-ponged each
//! frame (`particles_update.vert`, drawn with `RASTERIZER_DISCARD`). Positions live in anchor space: unit
//! radius around the anchor, x right, y up, z toward the viewer, the same unit space `mesh.vert` uses, so a
//! shape sampled from a mesh lines up with the drawn mesh.
//!
//! Shapes: one `RGBA32F` 128 x 128 texture per shape (16384 target points), built once on the CPU: a
//! procedural nebula, and area-weighted surface samples of each top-level mesh (procedural meshes at start,
//! `.cmsh` meshes when they load).
//!
//! Anchor changes: the state is remapped once into the new anchor space so no particle jumps, then each
//! particle keeps flying to its old target for `hash x 0.7 s` before it heads to the new shape.

use crate::gfx::compile_program_tf;
use crate::gfx::mesh::ParsedMesh;
use glam::{DVec2, Mat3};
use glow::HasContext;

const SHAPE_SIDE: i32 = 128;
const SHAPE_SAMPLES: usize = (SHAPE_SIDE * SHAPE_SIDE) as usize;

/// Shape slots: 0 is the nebula, the rest are the top-level meshes by name.
const SHAPE_MESHES: [&str; 8] = [
    "coin",
    "salivo_blades",
    "skills_brackets",
    "frame.cmsh",
    "csotic_solid.cmsh",
    "uip_solid.cmsh",
    "kiln_solid.cmsh",
    "ingrassia_solid.cmsh",
];

/// Where the field is centered and what it forms, in root world units (y down, like the world).
#[derive(Clone, Copy, PartialEq)]
pub struct Anchor {
    /// `None` at the root (nebula), otherwise the focused node.
    pub key: Option<usize>,
    pub center: DVec2,
    pub radius: f64,
    /// Shape slot from `Particles::shape_for_mesh`.
    pub shape: usize,
    /// Spin direction and rate in degrees per second (0 keeps the shape still).
    pub spin_dps: f64,
}

pub struct Particles {
    count: i32,
    update_prog: glow::Program,
    draw_prog: glow::Program,
    bufs: [glow::Buffer; 2],
    vaos: [glow::VertexArray; 2],
    cur: usize,
    shapes: Vec<Option<glow::Texture>>,

    // Update uniforms
    u_shape: Option<glow::UniformLocation>,
    u_shape_prev: Option<glow::UniformLocation>,
    u_rot: Option<glow::UniformLocation>,
    u_rot_prev: Option<glow::UniformLocation>,
    u_prev_map: Option<glow::UniformLocation>,
    u_remap: Option<glow::UniformLocation>,
    u_morph_t: Option<glow::UniformLocation>,
    u_dt: Option<glow::UniformLocation>,
    u_time: Option<glow::UniformLocation>,
    u_noise: Option<glow::UniformLocation>,
    u_snap: Option<glow::UniformLocation>,
    u_pointer: Option<glow::UniformLocation>,

    // Draw uniforms
    d_center: Option<glow::UniformLocation>,
    d_radius: Option<glow::UniformLocation>,
    d_res: Option<glow::UniformLocation>,
    d_size: Option<glow::UniformLocation>,
    d_col_a: Option<glow::UniformLocation>,
    d_col_b: Option<glow::UniformLocation>,
    d_alpha: Option<glow::UniformLocation>,

    // Anchor and morph state
    anchor: Option<Anchor>,
    prev_shape: usize,
    prev_map: [f32; 3],
    pending_remap: Option<[f32; 3]>,
    morph_t: f64,
    spin_deg: f64,
    rot: Mat3,
    rot_prev: Mat3,
    /// Particles updated and drawn this frame (scaled by the quality step).
    active: i32,
}

/// Deterministic hash for CPU-side sampling (no per-frame use).
fn hash01(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// Approximate standard normal from two hashes (Box-Muller).
fn gauss(n: u32) -> f32 {
    let u = hash01(n).max(1e-6);
    let v = hash01(n ^ 0x5bd1_e995);
    (-2.0 * u.ln()).sqrt() * (std::f32::consts::TAU * v).cos()
}

/// A tilted spiral disc with three arms and a soft halo, in the disc's own frame (disc in the x-z plane).
fn nebula_samples() -> Vec<f32> {
    let mut out = Vec::with_capacity(SHAPE_SAMPLES * 4);
    for i in 0..SHAPE_SAMPLES as u32 {
        let k = i.wrapping_mul(4);
        if hash01(k) < 0.86 {
            let arm = (i % 3) as f32;
            let r = 0.12 + 0.88 * hash01(k + 1).powf(0.7);
            let spread = gauss(k + 2) * 0.17 * (1.0 - 0.4 * r);
            let th = arm * std::f32::consts::TAU / 3.0 + r * 3.4 + spread;
            let thick = gauss(k + 3) * 0.05 * (1.15 - r);
            out.extend_from_slice(&[r * th.cos(), thick, r * th.sin(), 1.0]);
        } else {
            let z = hash01(k + 1) * 2.0 - 1.0;
            let a = hash01(k + 2) * std::f32::consts::TAU;
            let s = (1.0 - z * z).max(0.0).sqrt();
            let r = 0.3 + 0.85 * hash01(k + 3).sqrt();
            out.extend_from_slice(&[r * s * a.cos(), r * z * 0.55, r * s * a.sin(), 0.6]);
        }
    }
    out
}

/// Area-weighted surface samples of a mesh, centered like `mesh.vert` (y minus `center_y`).
fn mesh_samples(m: &ParsedMesh) -> Vec<f32> {
    let p = &m.positions;
    let tri = m.indices.len() / 3;
    let vert = |i: u16| {
        let i = i as usize * 3;
        glam::Vec3::new(p[i], p[i + 1] - m.center_y, p[i + 2])
    };
    let mut cum = Vec::with_capacity(tri);
    let mut total = 0.0f32;
    for t in 0..tri {
        let a = vert(m.indices[t * 3]);
        let b = vert(m.indices[t * 3 + 1]);
        let c = vert(m.indices[t * 3 + 2]);
        total += (b - a).cross(c - a).length() * 0.5;
        cum.push(total);
    }
    let mut out = Vec::with_capacity(SHAPE_SAMPLES * 4);
    for i in 0..SHAPE_SAMPLES as u32 {
        let k = i.wrapping_mul(3) ^ 0xA511_E9B3;
        let pick = hash01(k) * total;
        let t = cum.partition_point(|&c| c < pick).min(tri.saturating_sub(1));
        let a = vert(m.indices[t * 3]);
        let b = vert(m.indices[t * 3 + 1]);
        let c = vert(m.indices[t * 3 + 2]);
        let (mut u, mut v) = (hash01(k + 1), hash01(k + 2));
        if u + v > 1.0 {
            u = 1.0 - u;
            v = 1.0 - v;
        }
        let q = a + (b - a) * u + (c - a) * v;
        out.extend_from_slice(&[q.x, q.y, q.z, 1.0]);
    }
    out
}

fn upload_shape(gl: &glow::Context, data: &[f32]) -> Result<glow::Texture, String> {
    unsafe {
        let tex = gl.create_texture().map_err(|e| e.to_string())?;
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA32F as i32,
            SHAPE_SIDE,
            SHAPE_SIDE,
            0,
            glow::RGBA,
            glow::FLOAT,
            glow::PixelUnpackData::Slice(Some(std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 4))),
        );
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        gl.bind_texture(glow::TEXTURE_2D, None);
        Ok(tex)
    }
}

/// Rotation that spins a shape about its own vertical axis, then tilts it toward the viewer.
fn spin_tilt(spin_deg: f64, tilt_deg: f32) -> Mat3 {
    Mat3::from_rotation_x(tilt_deg.to_radians()) * Mat3::from_rotation_y((spin_deg as f32).to_radians())
}

impl Particles {
    /// `small` picks the phone and touch count (65536) instead of the desktop count (131072).
    pub fn new(gl: &glow::Context, small: bool) -> Result<Self, String> {
        let count: i32 = if small { 65536 } else { 131072 };
        let update_prog = compile_program_tf(
            gl,
            include_str!("../../shaders/particles_update.vert"),
            include_str!("../../shaders/particles_update.frag"),
            &["v_pos", "v_vel"],
        )?;
        let draw_prog = compile_program_tf(
            gl,
            include_str!("../../shaders/particles.vert"),
            include_str!("../../shaders/particles.frag"),
            &[],
        )?;

        // Start as a loose ball so the field gathers into the nebula on the first frames.
        let mut init = Vec::with_capacity(count as usize * 8);
        for i in 0..count as u32 {
            let k = i.wrapping_mul(5) ^ 0x1234_5677;
            let r = 1.25 * hash01(k).cbrt();
            let z = hash01(k + 1) * 2.0 - 1.0;
            let a = hash01(k + 2) * std::f32::consts::TAU;
            let s = (1.0 - z * z).max(0.0).sqrt();
            init.extend_from_slice(&[r * s * a.cos(), r * z, r * s * a.sin(), hash01(k + 3), 0.0, 0.0, 0.0, 0.0]);
        }

        let mut shapes: Vec<Option<glow::Texture>> = vec![None; SHAPE_MESHES.len() + 1];
        shapes[0] = Some(upload_shape(gl, &nebula_samples())?);
        shapes[1] = Some(upload_shape(gl, &mesh_samples(&super::procgen::coin()))?);
        shapes[2] = Some(upload_shape(gl, &mesh_samples(&super::procgen::salivo_blades()))?);
        shapes[3] = Some(upload_shape(gl, &mesh_samples(&super::procgen::skills_brackets()))?);

        unsafe {
            let bufs = [gl.create_buffer().map_err(|e| e.to_string())?, gl.create_buffer().map_err(|e| e.to_string())?];
            let vaos = [gl.create_vertex_array().map_err(|e| e.to_string())?, gl.create_vertex_array().map_err(|e| e.to_string())?];
            let bytes = std::slice::from_raw_parts(init.as_ptr() as *const u8, init.len() * 4);
            for i in 0..2 {
                gl.bind_vertex_array(Some(vaos[i]));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(bufs[i]));
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::DYNAMIC_COPY);
                gl.enable_vertex_attrib_array(0);
                gl.vertex_attrib_pointer_f32(0, 4, glow::FLOAT, false, 32, 0);
                gl.enable_vertex_attrib_array(1);
                gl.vertex_attrib_pointer_f32(1, 4, glow::FLOAT, false, 32, 16);
            }
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);

            let ul = |p, n| gl.get_uniform_location(p, n);
            Ok(Self {
                count,
                u_shape: ul(update_prog, "u_shape"),
                u_shape_prev: ul(update_prog, "u_shape_prev"),
                u_rot: ul(update_prog, "u_rot"),
                u_rot_prev: ul(update_prog, "u_rot_prev"),
                u_prev_map: ul(update_prog, "u_prev_map"),
                u_remap: ul(update_prog, "u_remap"),
                u_morph_t: ul(update_prog, "u_morph_t"),
                u_dt: ul(update_prog, "u_dt"),
                u_time: ul(update_prog, "u_time"),
                u_noise: ul(update_prog, "u_noise"),
                u_snap: ul(update_prog, "u_snap"),
                u_pointer: ul(update_prog, "u_pointer"),
                d_center: ul(draw_prog, "u_center_px"),
                d_radius: ul(draw_prog, "u_radius_px"),
                d_res: ul(draw_prog, "u_resolution"),
                d_size: ul(draw_prog, "u_size_px"),
                d_col_a: ul(draw_prog, "u_col_a"),
                d_col_b: ul(draw_prog, "u_col_b"),
                d_alpha: ul(draw_prog, "u_alpha"),
                update_prog,
                draw_prog,
                bufs,
                vaos,
                cur: 0,
                shapes,
                anchor: None,
                prev_shape: 0,
                prev_map: [1.0, 0.0, 0.0],
                pending_remap: None,
                morph_t: 10.0,
                spin_deg: 0.0,
                rot: Mat3::IDENTITY,
                rot_prev: Mat3::IDENTITY,
                active: count,
            })
        }
    }

    /// Shape slot for a top-level mesh name (0, the nebula, when the name is unknown).
    pub fn shape_for_mesh(name: &str) -> usize {
        SHAPE_MESHES.iter().position(|&m| m == name).map(|i| i + 1).unwrap_or(0)
    }

    /// Build the shape for a `.cmsh` mesh once it has loaded (ignored for names without a slot).
    pub fn set_mesh_shape(&mut self, gl: &glow::Context, name: &str, mesh: &ParsedMesh) {
        let slot = Self::shape_for_mesh(name);
        if slot == 0 || mesh.indices.is_empty() {
            return;
        }
        if let Ok(tex) = upload_shape(gl, &mesh_samples(mesh)) {
            if let Some(old) = self.shapes[slot].replace(tex) {
                unsafe { gl.delete_texture(old) };
            }
        }
    }

    /// Shape texture for a slot, falling back to the coin while a `.cmsh` shape is still loading.
    fn shape_tex(&self, slot: usize) -> Option<glow::Texture> {
        self.shapes.get(slot).copied().flatten().or(self.shapes[1])
    }

    /// Point the field at a new anchor. A change of key remaps the state and starts the morph.
    pub fn set_anchor(&mut self, a: Anchor) {
        match self.anchor {
            Some(old) if old.key == a.key => {
                // Same anchor: follow layout changes (phone relayout) without a morph.
                self.anchor = Some(Anchor { spin_dps: a.spin_dps, ..a });
            }
            Some(old) => {
                let s = (old.radius / a.radius.max(1e-6)) as f32;
                let ox = ((old.center.x - a.center.x) / a.radius.max(1e-6)) as f32;
                let oy = (-(old.center.y - a.center.y) / a.radius.max(1e-6)) as f32;
                self.pending_remap = Some([s, ox, oy]);
                self.prev_map = [s, ox, oy];
                self.prev_shape = old.shape;
                self.rot_prev = self.rot;
                self.morph_t = 0.0;
                self.spin_deg = 0.0;
                self.anchor = Some(a);
            }
            None => {
                self.anchor = Some(a);
                self.prev_shape = a.shape;
            }
        }
    }

    fn tilt_for(slot: usize) -> f32 {
        if slot == 0 { 58.0 } else { 7.0 }
    }

    /// Run one simulation step. `pointer` is the pointer in CSS px, `anchor_px` the anchor's screen center
    /// and radius in CSS px. Returns the alpha the draw should use (fades only with reduced motion).
    pub fn update(
        &mut self,
        gl: &glow::Context,
        dt_sec: f64,
        time_sec: f64,
        pointer: Option<DVec2>,
        anchor_px: (DVec2, f64),
        reduced: bool,
        quality_step: u8,
    ) -> f32 {
        let Some(a) = self.anchor else { return 0.0 };
        self.morph_t += dt_sec;
        if !reduced {
            self.spin_deg = (self.spin_deg + a.spin_dps * dt_sec) % 360.0;
        }
        self.rot = spin_tilt(self.spin_deg, Self::tilt_for(a.shape));

        self.active = match quality_step {
            0 | 1 => self.count,
            2 | 3 => self.count / 2,
            _ => self.count / 4,
        };
        let remap = self.pending_remap.take();
        let n = if remap.is_some() { self.count } else { self.active };

        let (c, r) = anchor_px;
        let ptr = match pointer {
            Some(p) if !reduced && r > 1.0 => [((p.x - c.x) / r) as f32, (-(p.y - c.y) / r) as f32, 1.0],
            _ => [0.0, 0.0, 0.0],
        };
        // Reduced motion: hold the old shape for 100 ms, then snap to the new one; the draw fades through 0.
        let morph_t = if reduced { if self.morph_t < 0.1 { -1.0 } else { 10.0 } } else { self.morph_t as f32 };
        let alpha = if reduced && self.morph_t < 0.2 { ((self.morph_t - 0.1).abs() / 0.1) as f32 } else { 1.0 };

        let src = self.cur;
        let dst = 1 - src;
        unsafe {
            gl.use_program(Some(self.update_prog));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, self.shape_tex(a.shape));
            gl.uniform_1_i32(self.u_shape.as_ref(), 0);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, self.shape_tex(self.prev_shape));
            gl.uniform_1_i32(self.u_shape_prev.as_ref(), 1);
            gl.uniform_matrix_3_f32_slice(self.u_rot.as_ref(), false, &self.rot.to_cols_array());
            gl.uniform_matrix_3_f32_slice(self.u_rot_prev.as_ref(), false, &self.rot_prev.to_cols_array());
            gl.uniform_3_f32_slice(self.u_prev_map.as_ref(), &self.prev_map);
            gl.uniform_3_f32_slice(self.u_remap.as_ref(), &remap.unwrap_or([1.0, 0.0, 0.0]));
            gl.uniform_1_f32(self.u_morph_t.as_ref(), morph_t);
            gl.uniform_1_f32(self.u_dt.as_ref(), dt_sec as f32);
            gl.uniform_1_f32(self.u_time.as_ref(), time_sec as f32);
            // The nebula may drift more than a shell, which has to keep its mesh's outline.
            let noise = if a.shape == 0 && a.key.is_none() { 0.22 } else { 0.09 };
            gl.uniform_1_f32(self.u_noise.as_ref(), if reduced { 0.0 } else { noise });
            gl.uniform_1_f32(self.u_snap.as_ref(), if reduced { 1.0 } else { 0.0 });
            gl.uniform_3_f32_slice(self.u_pointer.as_ref(), &ptr);

            gl.bind_vertex_array(Some(self.vaos[src]));
            gl.bind_buffer_base(glow::TRANSFORM_FEEDBACK_BUFFER, 0, Some(self.bufs[dst]));
            gl.enable(glow::RASTERIZER_DISCARD);
            gl.begin_transform_feedback(glow::POINTS);
            gl.draw_arrays(glow::POINTS, 0, n);
            gl.end_transform_feedback();
            gl.disable(glow::RASTERIZER_DISCARD);
            gl.bind_buffer_base(glow::TRANSFORM_FEEDBACK_BUFFER, 0, None);
            gl.bind_vertex_array(None);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
        }
        self.cur = dst;
        alpha
    }

    /// Draw the field into the bound framebuffer. Center and radius in physical px.
    pub fn draw(
        &self,
        gl: &glow::Context,
        center_px: (f32, f32),
        radius_px: f32,
        res_px: (f32, f32),
        dpr: f32,
        cols: ([f32; 3], [f32; 3]),
        alpha: f32,
    ) {
        if alpha <= 0.004 || self.anchor.is_none() {
            return;
        }
        // The phone count is half the desktop count: larger sprites keep the same density.
        let size_css = if self.count < 131072 { 1.8 } else { 1.5 };
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE);
            gl.use_program(Some(self.draw_prog));
            gl.uniform_2_f32(self.d_center.as_ref(), center_px.0, center_px.1);
            gl.uniform_1_f32(self.d_radius.as_ref(), radius_px);
            gl.uniform_2_f32(self.d_res.as_ref(), res_px.0, res_px.1);
            gl.uniform_1_f32(self.d_size.as_ref(), size_css * dpr);
            gl.uniform_3_f32_slice(self.d_col_a.as_ref(), &cols.0);
            gl.uniform_3_f32_slice(self.d_col_b.as_ref(), &cols.1);
            gl.uniform_1_f32(self.d_alpha.as_ref(), alpha);
            gl.bind_vertex_array(Some(self.vaos[self.cur]));
            gl.draw_arrays(glow::POINTS, 0, self.active);
            gl.bind_vertex_array(None);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        }
    }

    pub fn active_count(&self) -> i32 {
        self.active
    }
}
