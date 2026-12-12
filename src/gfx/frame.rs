use crate::camera::{Camera, Viewport};
use crate::gfx::{compile_program, RenderTarget};
use crate::world::{ObjectKind, World};
use glam::{DVec2, Mat3};
use glow::HasContext;

/// Recursive picture frame renderer and seamless loop detector (Section 12.3).
pub struct FrameRenderer {
    prog: glow::Program,
    vao: glow::VertexArray,
    _vbo: glow::Buffer,
    pub feedback_a: RenderTarget,
    pub feedback_b: RenderTarget,
    pub ping: bool,
    u_rot: Option<glow::UniformLocation>,
    u_center: Option<glow::UniformLocation>,
    u_radius: Option<glow::UniformLocation>,
    u_opening: Option<glow::UniformLocation>,
    u_open_z: Option<glow::UniformLocation>,
    u_res: Option<glow::UniformLocation>,
    u_drift: Option<glow::UniformLocation>,
    u_tex: Option<glow::UniformLocation>,
    u_opacity: Option<glow::UniformLocation>,
    u_uv_scale: Option<glow::UniformLocation>,
}

impl FrameRenderer {
    pub fn new(gl: &glow::Context, width: i32, height: i32) -> Result<Self, String> {
        let prog = compile_program(
            gl,
            include_str!("../../shaders/frame_inner.vert"),
            include_str!("../../shaders/frame_inner.frag"),
        )?;
        // Quad (pos.xy, uv.xy)
        let verts: [f32; 24] = [
            -1.0, -1.0, 0.0, 0.0,
             1.0, -1.0, 1.0, 0.0,
             1.0,  1.0, 1.0, 1.0,
            -1.0, -1.0, 0.0, 0.0,
             1.0,  1.0, 1.0, 1.0,
            -1.0,  1.0, 0.0, 1.0,
        ];

        let feedback_a = RenderTarget::new(gl, width.max(1), height.max(1), false)?;
        let feedback_b = RenderTarget::new(gl, width.max(1), height.max(1), false)?;

        unsafe {
            let vao = gl.create_vertex_array().map_err(|e| e.to_string())?;
            let vbo = gl.create_buffer().map_err(|e| e.to_string())?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.buffer_data_u8_slice(
                glow::ARRAY_BUFFER,
                std::slice::from_raw_parts(verts.as_ptr() as *const u8, std::mem::size_of_val(&verts)),
                glow::STATIC_DRAW,
            );
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 16, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, 16, 8);
            gl.bind_vertex_array(None);

            Ok(Self {
                u_rot: gl.get_uniform_location(prog, "u_rot"),
                u_center: gl.get_uniform_location(prog, "u_center_px"),
                u_radius: gl.get_uniform_location(prog, "u_radius_px"),
                u_opening: gl.get_uniform_location(prog, "u_opening"),
                u_open_z: gl.get_uniform_location(prog, "u_open_z"),
                u_res: gl.get_uniform_location(prog, "u_resolution"),
                u_drift: gl.get_uniform_location(prog, "u_drift_uv"),
                u_tex: gl.get_uniform_location(prog, "u_tex"),
                u_opacity: gl.get_uniform_location(prog, "u_opacity"),
                u_uv_scale: gl.get_uniform_location(prog, "u_uv_scale"),
                prog,
                vao,
                _vbo: vbo,
                feedback_a,
                feedback_b,
                ping: false,
            })
        }
    }

    pub fn resize(&mut self, gl: &glow::Context, width: i32, height: i32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.feedback_a.width == w && self.feedback_a.height == h {
            return;
        }
        self.feedback_a.destroy(gl);
        self.feedback_b.destroy(gl);
        if let Ok(a) = RenderTarget::new(gl, w, h, false) {
            self.feedback_a = a;
        }
        if let Ok(b) = RenderTarget::new(gl, w, h, false) {
            self.feedback_b = b;
        }
    }

    pub fn read_tex(&self) -> glow::Texture {
        if self.ping {
            self.feedback_a.color
        } else {
            self.feedback_b.color
        }
    }

    pub fn write_target(&self) -> &RenderTarget {
        if self.ping {
            &self.feedback_b
        } else {
            &self.feedback_a
        }
    }

    pub fn swap(&mut self) {
        self.ping = !self.ping;
    }

    pub fn draw_inner(
        &self,
        gl: &glow::Context,
        center_px: (f32, f32),
        radius_px: f32,
        opening: [f32; 5],
        res_px: (f32, f32),
        rot: Mat3,
        drift_uv: (f32, f32),
        opacity: f32,
    ) {
        if opacity <= 0.005 {
            return;
        }
        let rot_cols = rot.to_cols_array();
        unsafe {
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(self.prog));
            gl.uniform_matrix_3_f32_slice(self.u_rot.as_ref(), false, &rot_cols);
            gl.uniform_2_f32(self.u_center.as_ref(), center_px.0, center_px.1);
            gl.uniform_1_f32(self.u_radius.as_ref(), radius_px);
            gl.uniform_4_f32(self.u_opening.as_ref(), opening[0], opening[1], opening[2], opening[3]);
            gl.uniform_1_f32(self.u_open_z.as_ref(), opening[4]);
            gl.uniform_2_f32(self.u_res.as_ref(), res_px.0, res_px.1);
            gl.uniform_2_f32(self.u_drift.as_ref(), drift_uv.0, drift_uv.1);

            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.read_tex()));
            gl.uniform_1_i32(self.u_tex.as_ref(), 0);
            gl.uniform_1_f32(self.u_opacity.as_ref(), opacity);
            let frame_aspect = (opening[2] / opening[3].max(0.01)).max(0.2);
            let view_aspect = (res_px.0 / res_px.1.max(1.0)).max(0.1);
            let (ux, uy) = if view_aspect > frame_aspect {
                (frame_aspect / view_aspect, 1.0)
            } else {
                (1.0, view_aspect / frame_aspect)
            };
            gl.uniform_2_f32(self.u_uv_scale.as_ref(), ux, uy);

            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 6);
            gl.bind_vertex_array(None);
        }
    }

    /// Seamless loop wrap (Section 12.3):
    /// When zooming into `frame` makes its inner rectangle cover the viewport, switch camera
    /// back to world root at the exact matching view and increment `loop_count`.
    pub fn check_seamless_loop(&self, cam: &mut Camera, world: &World, vp: Viewport) -> bool {
        let Some(frame_node) = world.nodes.iter().find(|n| n.kind == ObjectKind::Frame) else {
            return false;
        };
        if !frame_node.children.is_empty() && cam.anchor != 0 && cam.anchor != frame_node.id {
            // Only wrap when looking directly inside the frame at root or frame anchor
            return false;
        }
        let frame_screen = cam.world_to_screen(world, 0, frame_node.local_pos, vp);
        let frame_r_css = frame_node.local_radius * cam.scale;
        // Inner opening is 0.54 * 2 * frame_r_css wide and 0.36 * 2 * frame_r_css tall
        let inner_w = frame_r_css * 1.08;
        let inner_h = frame_r_css * 0.72;

        if inner_w >= vp.width * 1.05 && inner_h >= vp.height * 1.05 {
            // Check camera center is inside the frame opening
            let dx = vp.width * 0.5 - frame_screen.x;
            let dy = vp.height * 0.5 - frame_screen.y;
            if dx.abs() < inner_w * 0.45 && dy.abs() < inner_h * 0.45 {
                let (start_pos, start_scale) = Camera::start_view_pose(world, vp);
                let ratio = (inner_w / vp.width).min(inner_h / vp.height).max(1.0);
                cam.anchor = 0;
                cam.offset = start_pos + DVec2::new(dx / inner_w * vp.width, dy / inner_h * vp.height) / (start_scale * ratio);
                cam.scale = start_scale * ratio;
                cam.target_scale = cam.scale;
                cam.flight = None;
                cam.loop_count = cam.loop_count.saturating_add(1);
                return true;
            }
        }
        false
    }
}
