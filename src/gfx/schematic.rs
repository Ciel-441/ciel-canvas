use crate::gfx::compile_program;
use glam::DVec2;
use glow::HasContext;
use std::collections::HashMap;
use std::f64::consts::TAU;

/// 11 f32s = 44 bytes per vertex:
/// local(2), dir(2), half_w(1), edge(1), order(1), color(3), rot_grp(1), dash(1) => 12 f32s = 48 bytes
const STRIDE: i32 = 48;

/// Where callout tag `i` sits, in units of the object's radius from its centre, and how the tag
/// element is anchored there (see `overlay::apply_transform_if_dirty`): top tag grows upward,
/// side tags grow to the right, bottom tag grows downward. Leader lines in the blueprint end here.
pub fn callout_anchor(i: usize) -> ((f64, f64), u8) {
    match i {
        0 => ((0.0, -1.52), 4),
        1 => ((1.40, -0.62), 3),
        2 => ((1.40, 0.62), 3),
        _ => ((0.0, 1.52), 0),
    }
}

struct GpuBlueprint {
    vao: glow::VertexArray,
    _vbo: glow::Buffer,
    _ibo: glow::Buffer,
    icount: i32,
}

pub struct SchematicRenderer {
    prog: glow::Program,
    blueprints: HashMap<i32, GpuBlueprint>,
    u_center: Option<glow::UniformLocation>,
    u_radius: Option<glow::UniformLocation>,
    u_res: Option<glow::UniformLocation>,
    u_dpr: Option<glow::UniformLocation>,
    u_time: Option<glow::UniformLocation>,
    u_grow: Option<glow::UniformLocation>,
    u_pointer: Option<glow::UniformLocation>,
    u_pointer_on: Option<glow::UniformLocation>,
    u_alpha: Option<glow::UniformLocation>,
    u_hot: Option<glow::UniformLocation>,
}

impl SchematicRenderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let prog = compile_program(
            gl,
            include_str!("../../shaders/schematic.vert"),
            include_str!("../../shaders/schematic.frag"),
        )?;
        let mut blueprints = HashMap::new();
        for kind_i in 0..=8 {
            let (verts, indices) = build_blueprint_for_kind(kind_i);
            let bp = upload_blueprint(gl, &verts, &indices)?;
            blueprints.insert(kind_i, bp);
        }
        unsafe {
            Ok(Self {
                u_center: gl.get_uniform_location(prog, "u_center_px"),
                u_radius: gl.get_uniform_location(prog, "u_radius_px"),
                u_res: gl.get_uniform_location(prog, "u_resolution"),
                u_dpr: gl.get_uniform_location(prog, "u_dpr"),
                u_time: gl.get_uniform_location(prog, "u_time"),
                u_grow: gl.get_uniform_location(prog, "u_grow"),
                u_pointer: gl.get_uniform_location(prog, "u_pointer_px"),
                u_pointer_on: gl.get_uniform_location(prog, "u_pointer_on"),
                u_alpha: gl.get_uniform_location(prog, "u_alpha"),
                u_hot: gl.get_uniform_location(prog, "u_hot"),
                prog,
                blueprints,
            })
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        gl: &glow::Context,
        kind: i32,
        center_px: (f32, f32),
        radius_px: f32,
        res_px: (f32, f32),
        dpr: f32,
        time_sec: f32,
        grow: f32,
        alpha: f32,
        pointer_px: (f32, f32),
        pointer_on: f32,
        hot: i32,
    ) {
        if alpha <= 0.004 || grow <= 0.004 {
            return;
        }
        let Some(bp) = self.blueprints.get(&kind) else {
            return;
        };
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(self.prog));

            gl.uniform_2_f32(self.u_center.as_ref(), center_px.0, center_px.1);
            gl.uniform_1_f32(self.u_radius.as_ref(), radius_px);
            gl.uniform_2_f32(self.u_res.as_ref(), res_px.0, res_px.1);
            gl.uniform_1_f32(self.u_dpr.as_ref(), dpr);
            gl.uniform_1_f32(self.u_time.as_ref(), time_sec);
            gl.uniform_1_f32(self.u_grow.as_ref(), grow);
            gl.uniform_2_f32(self.u_pointer.as_ref(), pointer_px.0, pointer_px.1);
            gl.uniform_1_f32(self.u_pointer_on.as_ref(), pointer_on);
            gl.uniform_1_f32(self.u_alpha.as_ref(), alpha);
            gl.uniform_1_f32(self.u_hot.as_ref(), hot as f32);

            gl.bind_vertex_array(Some(bp.vao));
            gl.draw_elements(glow::TRIANGLES, bp.icount, glow::UNSIGNED_SHORT, 0);
            gl.bind_vertex_array(None);
        }
    }
}

fn upload_blueprint(gl: &glow::Context, verts: &[f32], indices: &[u16]) -> Result<GpuBlueprint, String> {
    unsafe {
        let vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
        let vbo = gl.create_buffer().map_err(|e| e.to_string())?;
        let ibo = gl.create_buffer().map_err(|e| e.to_string())?;

        gl.bind_vertex_array(Some(vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        gl.buffer_data_u8_slice(
            glow::ARRAY_BUFFER,
            std::slice::from_raw_parts(verts.as_ptr() as *const u8, verts.len() * 4),
            glow::STATIC_DRAW,
        );
        gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ibo));
        gl.buffer_data_u8_slice(
            glow::ELEMENT_ARRAY_BUFFER,
            std::slice::from_raw_parts(indices.as_ptr() as *const u8, indices.len() * 2),
            glow::STATIC_DRAW,
        );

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
        gl.vertex_attrib_pointer_f32(5, 3, glow::FLOAT, false, STRIDE, 28);
        gl.enable_vertex_attrib_array(6);
        gl.vertex_attrib_pointer_f32(6, 1, glow::FLOAT, false, STRIDE, 40);
        gl.enable_vertex_attrib_array(7);
        gl.vertex_attrib_pointer_f32(7, 1, glow::FLOAT, false, STRIDE, 44);
        gl.bind_vertex_array(None);

        Ok(GpuBlueprint {
            vao,
            _vbo: vbo,
            _ibo: ibo,
            icount: indices.len() as i32,
        })
    }
}

struct SchBuilder {
    verts: Vec<f32>,
    indices: Vec<u16>,
}

impl SchBuilder {
    fn new() -> Self {
        Self {
            verts: Vec::with_capacity(1400 * 12),
            indices: Vec::with_capacity(2000 * 3),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        local: DVec2,
        dir: DVec2,
        half_w: f64,
        edge: f64,
        order: f64,
        col: [f32; 3],
        rot_grp: f32,
        dash: f32,
    ) -> u16 {
        let idx = (self.verts.len() / 12) as u16;
        self.verts.extend_from_slice(&[
            local.x as f32,
            local.y as f32,
            dir.x as f32,
            dir.y as f32,
            half_w as f32,
            edge as f32,
            order as f32,
            col[0],
            col[1],
            col[2],
            rot_grp,
            dash,
        ]);
        idx
    }

    #[allow(clippy::too_many_arguments)]
    fn add_line(&mut self, a: DVec2, b: DVec2, hw_px: f64, order: f64, col: [f32; 3], rot_grp: f32, dashed: bool) {
        let d = b - a;
        let len = d.length().max(1e-5);
        let n = DVec2::new(-d.y / len, d.x / len);
        let segs = if dashed { 14usize } else { 1usize };
        let mut prev = None;
        for i in 0..=segs {
            let t = i as f64 / segs as f64;
            let p = a.lerp(b, t);
            let dash_v = if dashed { (t * len * 3.0) as f32 } else { 0.0 };
            let i0 = self.push(p, n, -hw_px, -1.0, order, col, rot_grp, dash_v);
            let i1 = self.push(p, n, hw_px, 1.0, order, col, rot_grp, dash_v);
            if let Some((p0, p1)) = prev {
                self.indices.extend_from_slice(&[p0, p1, i1, p0, i1, i0]);
            }
            prev = Some((i0, i1));
        }
    }

    fn add_circle(&mut self, cx: f64, cy: f64, r: f64, hw_px: f64, order: f64, col: [f32; 3], rot_grp: f32, dashed: bool, segs: usize) {
        let mut prev = None;
        for i in 0..=segs {
            let frac = i as f64 / segs as f64;
            let ang = frac * TAU;
            let dir = DVec2::new(ang.cos(), ang.sin());
            let pt = DVec2::new(cx, cy) + dir * r;
            let dash_v = if dashed { (frac * r * 10.0) as f32 } else { 0.0 };
            let i0 = self.push(pt, dir, -hw_px, -1.0, order, col, rot_grp, dash_v);
            let i1 = self.push(pt, dir, hw_px, 1.0, order, col, rot_grp, dash_v);
            if let Some((p0, p1)) = prev {
                self.indices.extend_from_slice(&[p0, p1, i1, p0, i1, i0]);
            }
            prev = Some((i0, i1));
        }
    }
}

/// Drafting rings around the focused object: a slowly turning protractor scale, a counter-turning
/// accent arc, a dashed outer ring, corner brackets, and leader lines out to the callout tags.
/// Kind 8 (parts) gets the rings only.
fn build_blueprint_for_kind(kind_i: i32) -> (Vec<f32>, Vec<u16>) {
    let mut b = SchBuilder::new();
    let c_line = [0.46, 0.52, 0.66];
    let accent = match kind_i {
        1 => [0.95, 0.30, 0.38],
        2 => [0.95, 0.65, 0.35],
        4 => [0.76, 0.42, 0.98],
        5 => [0.92, 0.30, 0.46],
        6 => [0.94, 0.38, 0.70],
        _ => [0.61, 0.76, 1.00],
    };

    // Protractor: fine ring with a tick every 5 degrees, longer every 30 (turns clockwise).
    b.add_circle(0.0, 0.0, 1.16, 0.55, 0.04, c_line, 1.0, false, 96);
    for k in 0..72 {
        let a = k as f64 / 72.0 * TAU;
        let d = DVec2::new(a.cos(), a.sin());
        let long = k % 6 == 0;
        let (len, w) = if long { (0.075, 0.8) } else { (0.032, 0.55) };
        b.add_line(d * 1.16, d * (1.16 + len), w, 0.06 + k as f64 / 72.0 * 0.12, if long { accent } else { c_line }, 1.0, false);
    }

    // Accent arc in three sweeps (turns counter-clockwise).
    for k in 0..3 {
        let a0 = k as f64 / 3.0 * TAU + 0.35;
        let segs = 22;
        let mut prev: Option<DVec2> = None;
        for i in 0..=segs {
            let a = a0 + i as f64 / segs as f64 * 1.25;
            let p = DVec2::new(a.cos(), a.sin()) * 1.30;
            if let Some(q) = prev {
                b.add_line(q, p, 1.05, 0.14 + k as f64 * 0.04, accent, 2.0, false);
            }
            prev = Some(p);
        }
    }

    // Dashed outer ring and corner brackets.
    b.add_circle(0.0, 0.0, 1.44, 0.6, 0.2, c_line, 0.0, true, 80);
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let corner = DVec2::new(sx * 1.34, sy * 1.34);
        b.add_line(corner, corner - DVec2::new(sx * 0.18, 0.0), 0.9, 0.24, c_line, 0.0, false);
        b.add_line(corner, corner - DVec2::new(0.0, sy * 0.18), 0.9, 0.24, c_line, 0.0, false);
    }

    if kind_i == 8 {
        return (b.verts, b.indices);
    }

    // Leader lines from the rim out to each callout tag (group 10 + i lights up with its tag).
    for i in 0..4 {
        let ((tx, ty), _) = callout_anchor(i);
        let tag = DVec2::new(tx, ty);
        let grp = 10.0 + i as f32;
        let order = 0.36 + i as f64 * 0.08;
        let rim = tag.normalize() * 1.12;
        if tx.abs() < 0.01 {
            b.add_line(rim, tag, 0.9, order, accent, grp, false);
        } else {
            let elbow = DVec2::new(tx - 0.12, ty);
            b.add_line(rim, elbow, 0.9, order, accent, grp, false);
            b.add_line(elbow, tag, 0.9, order + 0.04, accent, grp, false);
        }
        b.add_circle(rim.x, rim.y, 0.022, 1.4, order, accent, grp, false, 10);
    }

    (b.verts, b.indices)
}
