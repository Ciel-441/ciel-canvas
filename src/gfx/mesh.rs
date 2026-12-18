use crate::gfx::compile_program;
use glam::{DVec2, Mat3, Vec3};
use glow::HasContext;
use std::collections::HashMap;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{HtmlImageElement, Request, RequestInit, RequestMode, Response};

#[allow(dead_code)]
pub struct GpuMesh {
    pub vao: glow::VertexArray,
    pub vbo: glow::Buffer,
    pub ibo: glow::Buffer,
    pub icount: i32,
    pub center_y: f32,
    pub min_y: f32,
    pub max_y: f32,
    /// Extracted inner opening bounds for `frame.cmsh`: (cx, cy, hw, hh, z)
    pub frame_opening: Option<[f32; 5]>,
}

pub struct ParsedMesh {
    pub positions: Vec<f32>, // vcount * 3
    pub normals: Vec<f32>,   // vcount * 3
    pub glaze: Vec<f32>,     // vcount
    pub indices: Vec<u16>,
    pub center_y: f32,
    pub min_y: f32,
    pub max_y: f32,
    pub frame_opening: Option<[f32; 5]>,
}

/// Parse `.cmsh` binary format strictly; returns Err on any mismatch (Section 6.3).
pub fn parse_cmsh(bytes: &[u8]) -> Result<ParsedMesh, &'static str> {
    if bytes.len() < 16 {
        return Err("too short");
    }
    if &bytes[0..4] != b"CMSH" {
        return Err("bad magic");
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != 1 {
        return Err("bad version");
    }
    let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
    let has_glaze = (flags & 1) != 0;
    let vcount = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let icount = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;

    if vcount == 0 || icount == 0 || vcount > 65535 || icount % 3 != 0 {
        return Err("bad counts");
    }

    let pos_bytes = vcount.checked_mul(12).ok_or("overflow")?;
    let norm_bytes = vcount.checked_mul(6).ok_or("overflow")?;
    let glaze_bytes = if has_glaze { vcount } else { 0 };
    let idx_bytes = icount.checked_mul(2).ok_or("overflow")?;

    let expected_len = 16usize
        .checked_add(pos_bytes)
        .and_then(|n| n.checked_add(norm_bytes))
        .and_then(|n| n.checked_add(glaze_bytes))
        .and_then(|n| n.checked_add(idx_bytes))
        .ok_or("overflow")?;

    if bytes.len() != expected_len {
        return Err("size mismatch");
    }

    let mut off = 16;
    let mut positions = Vec::with_capacity(vcount * 3);
    let mut min_y = f32::MAX;
    let mut max_y = f32::MIN;
    let mut g_min_x = f32::MAX;
    let mut g_max_x = f32::MIN;
    let mut g_min_y = f32::MAX;
    let mut g_max_y = f32::MIN;
    let mut g_sum_z = 0.0_f32;
    let mut g_count = 0usize;

    for _ in 0..vcount {
        let x = f32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
        let y = f32::from_le_bytes([bytes[off + 4], bytes[off + 5], bytes[off + 6], bytes[off + 7]]);
        let z = f32::from_le_bytes([bytes[off + 8], bytes[off + 9], bytes[off + 10], bytes[off + 11]]);
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return Err("non-finite position");
        }
        min_y = min_y.min(y);
        max_y = max_y.max(y);
        positions.push(x);
        positions.push(y);
        positions.push(z);
        off += 12;
    }

    let mut normals = Vec::with_capacity(vcount * 3);
    for _ in 0..(vcount * 3) {
        let n = i16::from_le_bytes([bytes[off], bytes[off + 1]]) as f32 / 32767.0;
        normals.push(n);
        off += 2;
    }

    let mut glaze = Vec::with_capacity(vcount);
    if has_glaze {
        for i in 0..vcount {
            let g = bytes[off + i] as f32 / 255.0;
            glaze.push(g);
            if g > 0.5 {
                let x = positions[i * 3];
                let y = positions[i * 3 + 1];
                let z = positions[i * 3 + 2];
                g_min_x = g_min_x.min(x);
                g_max_x = g_max_x.max(x);
                g_min_y = g_min_y.min(y);
                g_max_y = g_max_y.max(y);
                g_sum_z += z;
                g_count += 1;
            }
        }
        off += vcount;
    } else {
        glaze.resize(vcount, 0.0);
    }

    let mut indices = Vec::with_capacity(icount);
    for _ in 0..icount {
        let idx = u16::from_le_bytes([bytes[off], bytes[off + 1]]);
        if idx as usize >= vcount {
            return Err("index out of range");
        }
        indices.push(idx);
        off += 2;
    }

    let center_y = 0.5 * (min_y + max_y);
    let frame_opening = if g_count > 8 && (g_max_x - g_min_x) > 0.1 && (g_max_y - g_min_y) > 0.1 {
        let fw = g_max_x - g_min_x;
        let fh = g_max_y - g_min_y;
        // Moulding thickness is ~13/124 of outer width
        let bar = fw * (0.13 / 1.24);
        Some([
            0.5 * (g_min_x + g_max_x),
            0.5 * (g_min_y + g_max_y) - center_y,
            (fw * 0.5 - bar).max(0.05),
            (fh * 0.5 - bar).max(0.05),
            g_sum_z / g_count as f32,
        ])
    } else {
        None
    };

    Ok(ParsedMesh {
        positions,
        normals,
        glaze,
        indices,
        center_y,
        min_y,
        max_y,
        frame_opening,
    })
}

/// Fallback plain sphere mesh when a `.cmsh` fails validation (Section 6.3).
pub fn fallback_sphere_mesh() -> ParsedMesh {
    let rings = 16usize;
    let segs = 24usize;
    let r = 0.85_f32;
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut glaze = Vec::new();
    let mut indices = Vec::new();

    for i in 0..=rings {
        let v = i as f32 / rings as f32;
        let phi = v * std::f32::consts::PI;
        for j in 0..=segs {
            let u = j as f32 / segs as f32;
            let theta = u * std::f32::consts::TAU;
            let nx = phi.sin() * theta.cos();
            let ny = phi.cos();
            let nz = phi.sin() * theta.sin();
            positions.extend_from_slice(&[nx * r, (ny + 1.0) * r, nz * r]);
            normals.extend_from_slice(&[nx, ny, nz]);
            glaze.push(0.0);
        }
    }
    let stride = segs + 1;
    for i in 0..rings {
        for j in 0..segs {
            let a = (i * stride + j) as u16;
            let b = (a as usize + stride) as u16;
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    ParsedMesh {
        positions,
        normals,
        glaze,
        indices,
        center_y: r,
        min_y: 0.0,
        max_y: 2.0 * r,
        frame_opening: None,
    }
}

impl GpuMesh {
    pub fn upload(gl: &glow::Context, parsed: &ParsedMesh) -> Result<Self, String> {
        let vcount = parsed.positions.len() / 3;
        // Interleave pos(3) + norm(3) + glaze(1) = 7 f32s = 28 bytes
        let mut interleaved = Vec::with_capacity(vcount * 7);
        for i in 0..vcount {
            interleaved.push(parsed.positions[i * 3]);
            interleaved.push(parsed.positions[i * 3 + 1]);
            interleaved.push(parsed.positions[i * 3 + 2]);
            interleaved.push(parsed.normals[i * 3]);
            interleaved.push(parsed.normals[i * 3 + 1]);
            interleaved.push(parsed.normals[i * 3 + 2]);
            interleaved.push(parsed.glaze[i]);
        }

        unsafe {
            let vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            let ibo = gl.create_buffer().map_err(|e| e.to_string())?;

            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                std::slice::from_raw_parts(
                    interleaved.as_ptr() as *const u8,
                    interleaved.len() * 4,
                ),
                glow::STATIC_DRAW,
            );

            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ibo));
            gl.buffer_data_u8_slice(
                glow::ELEMENT_ARRAY_BUFFER,
                std::slice::from_raw_parts(
                    parsed.indices.as_ptr() as *const u8,
                    parsed.indices.len() * 2,
                ),
                glow::STATIC_DRAW,
            );

            let stride = 28;
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, stride, 12);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(2, 1, glow::FLOAT, false, stride, 24);
            gl.bind_vertex_array(None);

            Ok(Self {
                vao,
                vbo,
                ibo,
                icount: parsed.indices.len() as i32,
                center_y: parsed.center_y,
                min_y: parsed.min_y,
                max_y: parsed.max_y,
                frame_opening: parsed.frame_opening,
            })
        }
    }
}

pub struct MeshDrawParams {
    pub center_px: (f32, f32),
    pub radius_px: f32,
    pub res_px: (f32, f32),
    pub rot: Mat3,
    pub kind: i32,
    /// Index into `MeshRenderer::face_tex`.
    pub face: usize,
    pub opacity: f32,
    pub hover: f32,
    pub flash: f32,
}

/// Surface look of one object: body, accent (bezel / second blade) and its face.
struct Material {
    body: [f32; 4],     // sRGB rgb, metalness
    body_rc: [f32; 2],  // roughness, clearcoat
    acc: [f32; 4],      // sRGB rgb, metalness
    acc_rce: [f32; 3],  // roughness, clearcoat, emissive
    /// 0: face uses the accent material, 1: logo on a dark coin face, 2: the face is the logo (solid logo)
    face_mode: i32,
}

fn hex(c: u32) -> [f32; 3] {
    [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0]
}

/// A dark metal coin with a glowing bezel in the project's color.
fn coin_material(bezel: u32) -> Material {
    let b = hex(bezel);
    Material {
        body: [0.075, 0.082, 0.105, 0.72],
        body_rc: [0.28, 0.65],
        acc: [b[0], b[1], b[2], 0.72],
        acc_rce: [0.22, 0.4, 0.28],
        face_mode: 1,
    }
}

/// A logo cut out as a solid: the front face shows the logo, the sides are a deep tone of it.
fn solid_logo_material(side: [f32; 3]) -> Material {
    Material {
        body: [side[0], side[1], side[2], 0.12],
        body_rc: [0.38, 0.7],
        acc: [side[0], side[1], side[2], 0.12],
        acc_rce: [0.3, 0.8, 0.0],
        face_mode: 2,
    }
}

fn material_for(kind: i32) -> Material {
    match kind {
        0 => coin_material(0x9CC3FF),           // about: sky
        1 => Material {                         // Salivo: crimson blade + carbon blade
            body: [0.851, 0.016, 0.086, 0.28],
            body_rc: [0.18, 1.0],
            acc: [0.20, 0.215, 0.26, 0.85],
            acc_rce: [0.16, 0.9, 0.0],
            face_mode: 0,
        },
        2 => solid_logo_material([0.74, 0.30, 0.10]), // Kiln: white/ember artwork front, burnt-ember sides
        3 => Material {                         // skills: sky-blue brackets + bright silver-sky slash
            body: [0.46, 0.68, 0.98, 0.62],
            body_rc: [0.20, 0.9],
            acc: [0.88, 0.94, 1.0, 0.88],
            acc_rce: [0.14, 1.0, 0.20],
            face_mode: 0,
        },
        4 => solid_logo_material([0.36, 0.07, 0.30]), // Csotic: the logo itself, plum sides
        5 => solid_logo_material([0.52, 0.06, 0.09]), // Ingrassia: faceted red/silver front, crimson sides
        6 => solid_logo_material([0.50, 0.05, 0.27]), // UIP: the logo itself, deep pink sides
        7 => Material {                         // frame: gunmetal easel, champagne moulding
            body: [0.10, 0.11, 0.135, 0.75],
            body_rc: [0.3, 0.5],
            acc: [0.86, 0.76, 0.55, 0.9],
            acc_rce: [0.25, 0.6, 0.0],
            face_mode: 0,
        },
        _ => coin_material(0x9CC3FF),           // parts: small sky coins with their number
    }
}

pub struct MeshRenderer {
    prog: glow::Program,
    pub meshes: HashMap<String, GpuMesh>,
    pub fallback: GpuMesh,
    /// Coin-face textures: per object kind (0..=8), then part numbers 01..06 (9..=14). Transparent until loaded.
    pub face_tex: Vec<glow::Texture>,
    u_rot: Option<glow::UniformLocation>,
    u_center: Option<glow::UniformLocation>,
    u_radius: Option<glow::UniformLocation>,
    u_center_y: Option<glow::UniformLocation>,
    u_res: Option<glow::UniformLocation>,
    u_body: Option<glow::UniformLocation>,
    u_body_rc: Option<glow::UniformLocation>,
    u_acc: Option<glow::UniformLocation>,
    u_acc_rce: Option<glow::UniformLocation>,
    u_face_mode: Option<glow::UniformLocation>,
    u_face_r: Option<glow::UniformLocation>,
    u_face: Option<glow::UniformLocation>,
    u_opacity: Option<glow::UniformLocation>,
    u_hover: Option<glow::UniformLocation>,
    u_flash: Option<glow::UniformLocation>,
}

impl MeshRenderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let prog = compile_program(
            gl,
            include_str!("../../shaders/mesh.vert"),
            include_str!("../../shaders/mesh.frag"),
        )?;
        let fallback = GpuMesh::upload(gl, &fallback_sphere_mesh())?;
        let mut face_tex = Vec::with_capacity(15);
        for _ in 0..15 {
            face_tex.push(make_solid_tex(gl, [0, 0, 0, 0])?);
        }
        let mut meshes = HashMap::new();
        meshes.insert("coin".to_string(), GpuMesh::upload(gl, &super::procgen::coin())?);
        meshes.insert("salivo_blades".to_string(), GpuMesh::upload(gl, &super::procgen::salivo_blades())?);
        meshes.insert("skills_brackets".to_string(), GpuMesh::upload(gl, &super::procgen::skills_brackets())?);

        unsafe {
            Ok(Self {
                u_rot: gl.get_uniform_location(prog, "u_rot"),
                u_center: gl.get_uniform_location(prog, "u_center_px"),
                u_radius: gl.get_uniform_location(prog, "u_radius_px"),
                u_center_y: gl.get_uniform_location(prog, "u_center_y"),
                u_res: gl.get_uniform_location(prog, "u_resolution"),
                u_body: gl.get_uniform_location(prog, "u_body"),
                u_body_rc: gl.get_uniform_location(prog, "u_body_rc"),
                u_acc: gl.get_uniform_location(prog, "u_acc"),
                u_acc_rce: gl.get_uniform_location(prog, "u_acc_rce"),
                u_face_mode: gl.get_uniform_location(prog, "u_face_mode"),
                u_face_r: gl.get_uniform_location(prog, "u_face_r"),
                u_face: gl.get_uniform_location(prog, "u_face"),
                u_opacity: gl.get_uniform_location(prog, "u_opacity"),
                u_hover: gl.get_uniform_location(prog, "u_hover"),
                u_flash: gl.get_uniform_location(prog, "u_flash"),
                prog,
                meshes,
                fallback,
                face_tex,
            })
        }
    }

    pub fn mesh_for(&self, name: &str) -> &GpuMesh {
        self.meshes.get(name).unwrap_or(&self.fallback)
    }

    pub fn draw(&self, gl: &glow::Context, mesh_name: &str, p: &MeshDrawParams) {
        if p.opacity <= 0.005 {
            return;
        }
        let mesh = self.mesh_for(mesh_name);
        let rot_cols = p.rot.to_cols_array();
        let m = material_for(p.kind);
        let face = self.face_tex[p.face.min(self.face_tex.len() - 1)];
        unsafe {
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);

            gl.use_program(Some(self.prog));
            gl.uniform_matrix_3_f32_slice(self.u_rot.as_ref(), false, &rot_cols);
            gl.uniform_2_f32(self.u_center.as_ref(), p.center_px.0, p.center_px.1);
            gl.uniform_1_f32(self.u_radius.as_ref(), p.radius_px);
            gl.uniform_1_f32(self.u_center_y.as_ref(), mesh.center_y);
            gl.uniform_2_f32(self.u_res.as_ref(), p.res_px.0, p.res_px.1);

            gl.uniform_4_f32_slice(self.u_body.as_ref(), &m.body);
            gl.uniform_2_f32_slice(self.u_body_rc.as_ref(), &m.body_rc);
            gl.uniform_4_f32_slice(self.u_acc.as_ref(), &m.acc);
            gl.uniform_3_f32_slice(self.u_acc_rce.as_ref(), &m.acc_rce);
            gl.uniform_1_i32(self.u_face_mode.as_ref(), m.face_mode);
            gl.uniform_1_f32(self.u_face_r.as_ref(), super::procgen::COIN_R - 0.075);

            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(face));
            gl.uniform_1_i32(self.u_face.as_ref(), 0);

            gl.uniform_1_f32(self.u_opacity.as_ref(), p.opacity);
            gl.uniform_1_f32(self.u_hover.as_ref(), p.hover);
            gl.uniform_1_f32(self.u_flash.as_ref(), p.flash);

            gl.bind_vertex_array(Some(mesh.vao));
            gl.draw_elements(glow::TRIANGLES, mesh.icount, glow::UNSIGNED_SHORT, 0);
            gl.bind_vertex_array(None);
        }
    }
}

pub struct LineRenderer {
    prog: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    u_res: Option<glow::UniformLocation>,
    u_opacity: Option<glow::UniformLocation>,
}

impl LineRenderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let prog = compile_program(
            gl,
            include_str!("../../shaders/line.vert"),
            include_str!("../../shaders/line.frag"),
        )?;
        unsafe {
            let vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 12, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 1, glow::FLOAT, false, 12, 8);
            gl.bind_vertex_array(None);

            Ok(Self {
                u_res: gl.get_uniform_location(prog, "u_resolution"),
                u_opacity: gl.get_uniform_location(prog, "u_opacity"),
                prog,
                vao,
                vbo,
            })
        }
    }

    pub fn draw_quadratic(
        &self,
        gl: &glow::Context,
        p0: DVec2,
        p1: DVec2,
        p2: DVec2,
        res_px: (f32, f32),
        dpr: f64,
        opacity: f32,
    ) {
        if opacity <= 0.005 {
            return;
        }
        let segs = 28usize;
        let half_w = (0.75 * dpr).max(0.75);
        let mut verts = Vec::with_capacity((segs + 1) * 6);
        for i in 0..=segs {
            let t = i as f64 / segs as f64;
            let inv = 1.0 - t;
            let pt = p0 * (inv * inv) + p1 * (2.0 * inv * t) + p2 * (t * t);
            let tan = (p1 - p0) * (2.0 * inv) + (p2 - p1) * (2.0 * t);
            let len = tan.length().max(1e-5);
            let n = DVec2::new(-tan.y / len, tan.x / len) * half_w;
            let a = pt - n;
            let b = pt + n;
            verts.extend_from_slice(&[a.x as f32, a.y as f32, -1.0]);
            verts.extend_from_slice(&[b.x as f32, b.y as f32, 1.0]);
        }

        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(self.prog));
            gl.uniform_2_f32(self.u_res.as_ref(), res_px.0, res_px.1);
            gl.uniform_1_f32(self.u_opacity.as_ref(), opacity);
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                std::slice::from_raw_parts(verts.as_ptr() as *const u8, verts.len() * 4),
                glow::DYNAMIC_DRAW,
            );
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, ((segs + 1) * 2) as i32);
            gl.bind_vertex_array(None);
        }
    }
}

fn make_solid_tex(gl: &glow::Context, rgba: [u8; 4]) -> Result<glow::Texture, String> {
    unsafe {
        let tex = gl.create_texture().map_err(|e| e.to_string())?;
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            1,
            1,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(&rgba)),
        );
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        Ok(tex)
    }
}

pub async fn fetch_bytes(url: &str) -> Result<Vec<u8>, JsValue> {
    let opts = RequestInit::new();
    opts.set_method("GET");
    opts.set_mode(RequestMode::SameOrigin);
    let req = Request::new_with_str_and_init(url, &opts)?;
    let win = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
    let resp_val = JsFuture::from(win.fetch_with_request(&req)).await?;
    let resp: Response = resp_val.dyn_into()?;
    if !resp.ok() {
        return Err(JsValue::from_str("fetch failed"));
    }
    let buf_val = JsFuture::from(resp.array_buffer()?).await?;
    let arr = js_sys::Uint8Array::new(&buf_val);
    Ok(arr.to_vec())
}

pub fn load_image_to_texture(gl: std::rc::Rc<glow::Context>, tex: glow::Texture, url: &str, on_done: Box<dyn FnOnce()>) {
    load_image_checked(gl, tex, url, Box::new(move |_| on_done()));
}

/// Like `load_image_to_texture`, but `on_done` learns whether the image was uploaded.
pub fn load_image_checked(gl: std::rc::Rc<glow::Context>, tex: glow::Texture, url: &str, on_done: Box<dyn FnOnce(bool)>) {
    let img = match HtmlImageElement::new() {
        Ok(i) => i,
        Err(_) => {
            on_done(false);
            return;
        }
    };
    let img_c = img.clone();
    let cb_cell = std::rc::Rc::new(std::cell::RefCell::new(Some(on_done)));
    let cb_ok = cb_cell.clone();
    let cb_err = cb_cell.clone();

    let onload = Closure::once(move || {
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            let _ = gl.tex_image_2d_with_html_image(
                glow::TEXTURE_2D,
                0,
                glow::RGBA as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                &img_c,
            );
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        }
        if let Some(f) = cb_ok.borrow_mut().take() {
            f(true);
        }
    });
    let onerror = Closure::once(move || {
        if let Some(f) = cb_err.borrow_mut().take() {
            f(false);
        }
    });
    img.set_onload(Some(onload.as_ref().unchecked_ref()));
    img.set_onerror(Some(onerror.as_ref().unchecked_ref()));
    onload.forget();
    onerror.forget();
    img.set_src(url);
}

pub fn rotation_from_euler(yaw_deg: f32, pitch_deg: f32) -> Mat3 {
    let yaw = yaw_deg.to_radians();
    let pitch = pitch_deg.to_radians();
    Mat3::from_rotation_y(yaw) * Mat3::from_rotation_x(pitch)
}

#[allow(dead_code)]
fn _keep_vec3(_v: Vec3) {}
