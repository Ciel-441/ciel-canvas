use crate::gfx::compile_program;
use glow::HasContext;

pub struct ShadowRenderer {
    prog: glow::Program,
    vao: glow::VertexArray,
    _vbo: glow::Buffer,
    u_center: Option<glow::UniformLocation>,
    u_half: Option<glow::UniformLocation>,
    u_res: Option<glow::UniformLocation>,
    u_opacity: Option<glow::UniformLocation>,
    u_softness: Option<glow::UniformLocation>,
}

impl ShadowRenderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let prog = compile_program(
            gl,
            include_str!("../../shaders/shadow.vert"),
            include_str!("../../shaders/shadow.frag"),
        )?;
        let verts: [f32; 12] = [
            -1.0, -1.0, 1.0, -1.0, 1.0, 1.0,
            -1.0, -1.0, 1.0, 1.0, -1.0, 1.0,
        ];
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
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 8, 0);
            gl.bind_vertex_array(None);

            Ok(Self {
                u_center: gl.get_uniform_location(prog, "u_center_px"),
                u_half: gl.get_uniform_location(prog, "u_half_size_px"),
                u_res: gl.get_uniform_location(prog, "u_resolution"),
                u_opacity: gl.get_uniform_location(prog, "u_opacity"),
                u_softness: gl.get_uniform_location(prog, "u_softness"),
                prog,
                vao,
                _vbo: vbo,
            })
        }
    }

    pub fn draw(
        &self,
        gl: &glow::Context,
        center_px: (f32, f32),
        radius_px: f32,
        res_px: (f32, f32),
        hover: f32,
        object_opacity: f32,
    ) {
        if object_opacity <= 0.005 {
            return;
        }
        // 1.6r x 0.35r, widens 6% on hover, 38% opacity at rest (Section 6.1)
        let widen = 1.0 + 0.06 * hover;
        let hw = radius_px * 0.80 * widen;
        let hh = radius_px * 0.175 * widen;
        let op = 0.38 * (1.0 - 0.12 * hover) * object_opacity;
        let soft = 1.0 + 0.18 * hover;

        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(self.prog));
            gl.uniform_2_f32(self.u_center.as_ref(), center_px.0, center_px.1);
            gl.uniform_2_f32(self.u_half.as_ref(), hw, hh);
            gl.uniform_2_f32(self.u_res.as_ref(), res_px.0, res_px.1);
            gl.uniform_1_f32(self.u_opacity.as_ref(), op);
            gl.uniform_1_f32(self.u_softness.as_ref(), soft);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 6);
            gl.bind_vertex_array(None);
        }
    }
}
