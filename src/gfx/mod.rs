use glow::HasContext;

pub mod blur;
pub mod frame;
pub mod glass;
pub mod grid;
pub mod hero;
pub mod mesh;
pub mod particles;
pub mod procgen;
pub mod schematic;
pub mod shadow;
pub mod tree;
pub mod xray;

pub fn compile_program(gl: &glow::Context, vert_src: &str, frag_src: &str) -> Result<glow::Program, String> {
    compile_program_tf(gl, vert_src, frag_src, &[])
}

/// Like `compile_program`, but records the named vertex outputs into transform feedback buffers
/// (interleaved, in the order given) before the program is linked.
pub fn compile_program_tf(gl: &glow::Context, vert_src: &str, frag_src: &str, varyings: &[&str]) -> Result<glow::Program, String> {
    unsafe {
        let vs = gl.create_shader(glow::VERTEX_SHADER).map_err(|e| e.to_string())?;
        gl.shader_source(vs, vert_src);
        gl.compile_shader(vs);
        if !gl.get_shader_compile_status(vs) {
            let log = gl.get_shader_info_log(vs);
            gl.delete_shader(vs);
            return Err(format!("vert compile: {log}"));
        }

        let fs = gl.create_shader(glow::FRAGMENT_SHADER).map_err(|e| e.to_string())?;
        gl.shader_source(fs, frag_src);
        gl.compile_shader(fs);
        if !gl.get_shader_compile_status(fs) {
            let log = gl.get_shader_info_log(fs);
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            return Err(format!("frag compile: {log}"));
        }

        let prog = gl.create_program().map_err(|e| e.to_string())?;
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        if !varyings.is_empty() {
            gl.transform_feedback_varyings(prog, varyings, glow::INTERLEAVED_ATTRIBS);
        }
        gl.link_program(prog);
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        if !gl.get_program_link_status(prog) {
            let log = gl.get_program_info_log(prog);
            gl.delete_program(prog);
            return Err(format!("program link: {log}"));
        }
        Ok(prog)
    }
}

pub struct RenderTarget {
    pub fbo: glow::Framebuffer,
    pub color: glow::Texture,
    pub depth: Option<glow::Renderbuffer>,
    pub width: i32,
    pub height: i32,
}

impl RenderTarget {
    pub fn new(gl: &glow::Context, width: i32, height: i32, with_depth: bool) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
        unsafe {
            let fbo = gl.create_framebuffer().map_err(|e| e.to_string())?;
            let color = gl.create_texture().map_err(|e| e.to_string())?;
            gl.bind_texture(glow::TEXTURE_2D, Some(color));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w,
                h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);

            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(color),
                0,
            );

            let depth = if with_depth {
                let rb = gl.create_renderbuffer().map_err(|e| e.to_string())?;
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb));
                gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT16, w, h);
                gl.framebuffer_renderbuffer(
                    glow::FRAMEBUFFER,
                    glow::DEPTH_ATTACHMENT,
                    glow::RENDERBUFFER,
                    Some(rb),
                );
                Some(rb)
            } else {
                None
            };

            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            Ok(Self {
                fbo,
                color,
                depth,
                width: w,
                height: h,
            })
        }
    }

    pub fn destroy(&self, gl: &glow::Context) {
        unsafe {
            gl.delete_framebuffer(self.fbo);
            gl.delete_texture(self.color);
            if let Some(d) = self.depth {
                gl.delete_renderbuffer(d);
            }
        }
    }
}

pub struct PipelineTargets {
    pub back: RenderTarget,        // B (full res, depth)
    pub back_blur_a: RenderTarget, // B_blur ping
    pub back_blur_b: RenderTarget, // B_blur pong
    pub focus: RenderTarget,       // F (full res, depth)
    pub scene: RenderTarget,       // S (full res)
    pub frost_a: RenderTarget,     // S_blur ping (1/4 or 1/8)
    pub frost_b: RenderTarget,     // S_blur pong
    pub frost_div: i32,
}

impl PipelineTargets {
    pub fn new(gl: &glow::Context, width: i32, height: i32, frost_div: i32) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
        let hw = (w / 2).max(1);
        let hh = (h / 2).max(1);
        let fw = (w / frost_div).max(1);
        let fh = (h / frost_div).max(1);
        Ok(Self {
            back: RenderTarget::new(gl, w, h, true)?,
            back_blur_a: RenderTarget::new(gl, hw, hh, false)?,
            back_blur_b: RenderTarget::new(gl, hw, hh, false)?,
            focus: RenderTarget::new(gl, w, h, true)?,
            scene: RenderTarget::new(gl, w, h, false)?,
            frost_a: RenderTarget::new(gl, fw, fh, false)?,
            frost_b: RenderTarget::new(gl, fw, fh, false)?,
            frost_div,
        })
    }

    pub fn destroy(&self, gl: &glow::Context) {
        self.back.destroy(gl);
        self.back_blur_a.destroy(gl);
        self.back_blur_b.destroy(gl);
        self.focus.destroy(gl);
        self.scene.destroy(gl);
        self.frost_a.destroy(gl);
        self.frost_b.destroy(gl);
    }
}
