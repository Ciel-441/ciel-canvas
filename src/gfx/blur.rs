use crate::gfx::{compile_program, RenderTarget};
use glow::HasContext;

pub struct BlurRenderer {
    blur_prog: glow::Program,
    blit_prog: glow::Program,
    empty_vao: glow::VertexArray,
    u_tex: Option<glow::UniformLocation>,
    u_texel: Option<glow::UniformLocation>,
    u_offset: Option<glow::UniformLocation>,
    u_mode: Option<glow::UniformLocation>,
    u_blit_tex: Option<glow::UniformLocation>,
    u_blit_op: Option<glow::UniformLocation>,
}

impl BlurRenderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let vert = include_str!("../../shaders/quad.vert");
        let blur_prog = compile_program(gl, vert, include_str!("../../shaders/blur.frag"))?;
        let blit_prog = compile_program(gl, vert, include_str!("../../shaders/blit.frag"))?;
        let empty_vao = unsafe { gl.create_vertex_array().map_err(|e| e.to_string())? };

        unsafe {
            Ok(Self {
                u_tex: gl.get_uniform_location(blur_prog, "u_tex"),
                u_texel: gl.get_uniform_location(blur_prog, "u_texel_size"),
                u_offset: gl.get_uniform_location(blur_prog, "u_offset"),
                u_mode: gl.get_uniform_location(blur_prog, "u_mode"),
                u_blit_tex: gl.get_uniform_location(blit_prog, "u_tex"),
                u_blit_op: gl.get_uniform_location(blit_prog, "u_opacity"),
                blur_prog,
                blit_prog,
                empty_vao,
            })
        }
    }

    pub fn blit(&self, gl: &glow::Context, tex: glow::Texture, opacity: f32) {
        unsafe {
            gl.use_program(Some(self.blit_prog));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.uniform_1_i32(self.u_blit_tex.as_ref(), 0);
            gl.uniform_1_f32(self.u_blit_op.as_ref(), opacity);
            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
        }
    }

    /// Dual Kawase blur from `src` through `ping`/`pong`, ending in `ping`.
    pub fn dual_kawase(&self, gl: &glow::Context, src: &RenderTarget, ping: &RenderTarget, pong: &RenderTarget, radius_px: f32, passes: usize) {
        if radius_px <= 0.05 {
            unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(ping.fbo));
                gl.viewport(0, 0, ping.width, ping.height);
                gl.disable(glow::DEPTH_TEST);
                gl.disable(glow::BLEND);
                self.blit(gl, src.color, 1.0);
            }
            return;
        }

        let step = (radius_px / passes.max(1) as f32).max(0.5);
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::BLEND);
            gl.use_program(Some(self.blur_prog));
            gl.bind_vertex_array(Some(self.empty_vao));

            // Downsample 0: src -> ping
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(ping.fbo));
            gl.viewport(0, 0, ping.width, ping.height);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(src.color));
            gl.uniform_1_i32(self.u_tex.as_ref(), 0);
            gl.uniform_2_f32(self.u_texel.as_ref(), 1.0 / src.width as f32, 1.0 / src.height as f32);
            gl.uniform_1_f32(self.u_offset.as_ref(), step);
            gl.uniform_1_i32(self.u_mode.as_ref(), 0);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            let mut cur_in = ping;
            let mut cur_out = pong;
            for i in 1..passes {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(cur_out.fbo));
                gl.viewport(0, 0, cur_out.width, cur_out.height);
                gl.bind_texture(glow::TEXTURE_2D, Some(cur_in.color));
                gl.uniform_2_f32(self.u_texel.as_ref(), 1.0 / cur_in.width as f32, 1.0 / cur_in.height as f32);
                gl.uniform_1_f32(self.u_offset.as_ref(), step * (i as f32 * 0.5 + 1.0));
                gl.uniform_1_i32(self.u_mode.as_ref(), if i < passes / 2 { 0 } else { 1 });
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
                std::mem::swap(&mut cur_in, &mut cur_out);
            }

            // Ensure final result sits in `ping`
            if cur_in.fbo != ping.fbo {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(ping.fbo));
                gl.viewport(0, 0, ping.width, ping.height);
                gl.bind_texture(glow::TEXTURE_2D, Some(cur_in.color));
                gl.uniform_2_f32(self.u_texel.as_ref(), 1.0 / cur_in.width as f32, 1.0 / cur_in.height as f32);
                gl.uniform_1_f32(self.u_offset.as_ref(), step);
                gl.uniform_1_i32(self.u_mode.as_ref(), 1);
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }

            gl.bind_vertex_array(None);
        }
    }
}
