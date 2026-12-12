use crate::camera::{Camera, Viewport};
use crate::gfx::compile_program;
use crate::world::World;
use glow::HasContext;

pub struct GridRenderer {
    prog: glow::Program,
    empty_vao: glow::VertexArray,
    u_res: Option<glow::UniformLocation>,
    u_dpr: Option<glow::UniformLocation>,
    u_bg: Option<glow::UniformLocation>,
    u_off_f: Option<glow::UniformLocation>,
    u_off_c: Option<glow::UniformLocation>,
    u_fine_px: Option<glow::UniformLocation>,
    u_coarse_px: Option<glow::UniformLocation>,
    u_blend: Option<glow::UniformLocation>,
    u_alpha: Option<glow::UniformLocation>,
}

impl GridRenderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let prog = compile_program(
            gl,
            include_str!("../../shaders/quad.vert"),
            include_str!("../../shaders/grid.frag"),
        )?;
        let empty_vao = unsafe { gl.create_vertex_array().map_err(|e| e.to_string())? };
        unsafe {
            Ok(Self {
                u_res: gl.get_uniform_location(prog, "u_resolution"),
                u_dpr: gl.get_uniform_location(prog, "u_dpr"),
                u_bg: gl.get_uniform_location(prog, "u_bg_color"),
                u_off_f: gl.get_uniform_location(prog, "u_grid_off_fine"),
                u_off_c: gl.get_uniform_location(prog, "u_grid_off_coarse"),
                u_fine_px: gl.get_uniform_location(prog, "u_fine_px"),
                u_coarse_px: gl.get_uniform_location(prog, "u_coarse_px"),
                u_blend: gl.get_uniform_location(prog, "u_blend"),
                u_alpha: gl.get_uniform_location(prog, "u_grid_alpha"),
                prog,
                empty_vao,
            })
        }
    }

    pub fn draw(
        &self,
        gl: &glow::Context,
        cam: &Camera,
        world: &World,
        vp: Viewport,
        dpr: f64,
        dawn_blend: f64,
        grid_alpha: f64,
    ) {
        // Compute grid step n so s * scale in [24, 144] CSS px (Section 5.4)
        let log6 = cam.scale.max(1e-9).log(6.0);
        let n = (-log6).ceil();
        let s_fine = 24.0 * 6.0_f64.powf(n);
        let s_coarse = s_fine * 6.0;
        let fine_css = s_fine * cam.scale;
        let coarse_css = s_coarse * cam.scale;

        // Ensure fine_css stays in [24, 144]
        let (s_fine, s_coarse, fine_css, coarse_css) = if fine_css < 24.0 {
            (s_fine * 6.0, s_coarse * 6.0, fine_css * 6.0, coarse_css * 6.0)
        } else if fine_css > 144.0 {
            (s_fine / 6.0, s_coarse / 6.0, fine_css / 6.0, coarse_css / 6.0)
        } else {
            (s_fine, s_coarse, fine_css, coarse_css)
        };

        let blend = (fine_css / 24.0).log(6.0).clamp(0.0, 1.0);

        // Compute fractional cell offsets in f64 relative to root origin so deep zoom never jitters
        let cam_root = cam.point_to_ancestor(world, cam.anchor, 0, cam.offset);
        let off_f_x = ((cam_root.x / s_fine).rem_euclid(1.0)) as f32;
        let off_f_y = ((cam_root.y / s_fine).rem_euclid(1.0)) as f32;
        let off_c_x = ((cam_root.x / s_coarse).rem_euclid(1.0)) as f32;
        let off_c_y = ((cam_root.y / s_coarse).rem_euclid(1.0)) as f32;

        // ink-0 (#0B0D14) -> ink-dawn (#100F13)
        let t = dawn_blend.clamp(0.0, 1.0) as f32;
        let bg_r = (11.0 + (16.0 - 11.0) * t) / 255.0;
        let bg_g = (13.0 + (15.0 - 13.0) * t) / 255.0;
        let bg_b = (20.0 + (19.0 - 20.0) * t) / 255.0;

        let res_w = (vp.width * dpr) as f32;
        let res_h = (vp.height * dpr) as f32;

        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::BLEND);
            gl.use_program(Some(self.prog));
            gl.uniform_2_f32(self.u_res.as_ref(), res_w, res_h);
            gl.uniform_1_f32(self.u_dpr.as_ref(), dpr as f32);
            gl.uniform_3_f32(self.u_bg.as_ref(), bg_r, bg_g, bg_b);
            gl.uniform_2_f32(self.u_off_f.as_ref(), off_f_x, off_f_y);
            gl.uniform_2_f32(self.u_off_c.as_ref(), off_c_x, off_c_y);
            gl.uniform_1_f32(self.u_fine_px.as_ref(), (fine_css * dpr) as f32);
            gl.uniform_1_f32(self.u_coarse_px.as_ref(), (coarse_css * dpr) as f32);
            gl.uniform_1_f32(self.u_blend.as_ref(), blend as f32);
            gl.uniform_1_f32(self.u_alpha.as_ref(), grid_alpha as f32);

            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
        }
    }
}
