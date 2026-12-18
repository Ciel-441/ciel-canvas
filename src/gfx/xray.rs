//! Renderer for the X-ray view (showpiece U4): draws a render target as a textured card placed in 3D.
//! The pose, camera and input live in `crate::xray`.

use crate::gfx::compile_program;
use glam::Mat4;
use glow::HasContext;

pub struct XrayRenderer {
    prog: glow::Program,
    empty_vao: glow::VertexArray,
    u_mvp: Option<glow::UniformLocation>,
    u_tex: Option<glow::UniformLocation>,
    u_alpha: Option<glow::UniformLocation>,
    u_card: Option<glow::UniformLocation>,
    u_border: Option<glow::UniformLocation>,
    u_opaque: Option<glow::UniformLocation>,
    u_tint: Option<glow::UniformLocation>,
}

/// How one layer card is drawn.
pub struct LayerDraw {
    pub tex: glow::Texture,
    pub mvp: Mat4,
    pub alpha: f32,
    pub card: f32,
    pub border: f32,
    pub opaque: bool,
    pub tint: [f32; 3],
}

impl XrayRenderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let prog = compile_program(gl, include_str!("../../shaders/xray.vert"), include_str!("../../shaders/xray.frag"))?;
        unsafe {
            Ok(Self {
                u_mvp: gl.get_uniform_location(prog, "u_mvp"),
                u_tex: gl.get_uniform_location(prog, "u_tex"),
                u_alpha: gl.get_uniform_location(prog, "u_alpha"),
                u_card: gl.get_uniform_location(prog, "u_card"),
                u_border: gl.get_uniform_location(prog, "u_border"),
                u_opaque: gl.get_uniform_location(prog, "u_opaque"),
                u_tint: gl.get_uniform_location(prog, "u_tint"),
                empty_vao: gl.create_vertex_array().map_err(|e| e.to_string())?,
                prog,
            })
        }
    }

    /// Draw one card into the bound framebuffer (premultiplied blend, no depth test).
    pub fn draw(&self, gl: &glow::Context, l: &LayerDraw) {
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(self.prog));
            gl.uniform_matrix_4_f32_slice(self.u_mvp.as_ref(), false, &l.mvp.to_cols_array());
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(l.tex));
            gl.uniform_1_i32(self.u_tex.as_ref(), 0);
            gl.uniform_1_f32(self.u_alpha.as_ref(), l.alpha);
            gl.uniform_1_f32(self.u_card.as_ref(), l.card);
            gl.uniform_1_f32(self.u_border.as_ref(), l.border);
            gl.uniform_1_f32(self.u_opaque.as_ref(), if l.opaque { 1.0 } else { 0.0 });
            gl.uniform_3_f32_slice(self.u_tint.as_ref(), &l.tint);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.bind_vertex_array(None);
        }
    }
}
