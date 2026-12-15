use crate::camera::Viewport;
use crate::gfx::compile_program;
use crate::gfx::hero::HeroGlass;
use crate::motion::ease;
use glam::DVec2;
use glow::HasContext;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassPhase {
    Hidden,
    Condensing,
    Open,
    SiblingMorph,
    Retracting,
}

#[derive(Debug, Clone, Copy)]
pub struct GlassRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Droplet {
    pub x: f64,
    pub y: f64,
    pub r: f64,
}

pub struct LiquidGlass {
    pub phase: GlassPhase,
    pub elapsed_ms: f64,
    pub rect: GlassRect,
    pub start_rect: GlassRect,
    pub target_rect: GlassRect,
    pub droplets: [Droplet; 3],
    pub alpha: f64,
    pub origin_pt: DVec2,
    pub reduced_motion: bool,
    pub settled_notified: bool,

    // Secondary glass sheet (keyboard help or full-size screenshot)
    pub sheet_phase: GlassPhase,
    pub sheet_elapsed_ms: f64,
    pub sheet_rect: GlassRect,
    pub sheet_target: GlassRect,
    pub sheet_origin: DVec2,
    pub sheet_droplets: [Droplet; 3],
    pub sheet_alpha: f64,
}

impl LiquidGlass {
    pub fn new() -> Self {
        let zero = GlassRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
        let empty_drop = Droplet { x: 0.0, y: 0.0, r: 0.0 };
        Self {
            phase: GlassPhase::Hidden,
            elapsed_ms: 0.0,
            rect: zero,
            start_rect: zero,
            target_rect: zero,
            droplets: [empty_drop; 3],
            alpha: 0.0,
            origin_pt: DVec2::ZERO,
            reduced_motion: false,
            settled_notified: false,
            sheet_phase: GlassPhase::Hidden,
            sheet_elapsed_ms: 0.0,
            sheet_rect: zero,
            sheet_target: zero,
            sheet_origin: DVec2::ZERO,
            sheet_droplets: [empty_drop; 3],
            sheet_alpha: 0.0,
        }
    }

    /// Compute docked panel geometry per Section 11.1 & Section 16.
    pub fn compute_panel_rect(vp: Viewport, desired_h: Option<f64>) -> GlassRect {
        if vp.is_phone() {
            // Bottom sheet: full width minus 12 px on each side, 62% viewport height
            let w = (vp.width - 24.0).max(200.0);
            let h = (vp.height * 0.62).max(240.0);
            GlassRect {
                x: 12.0,
                y: vp.height - h - 12.0,
                w,
                h,
            }
        } else {
            // Desktop/tablet: right 24 px, top 64 px (clear of top-right List view), bottom 24 px
            let w = (vp.width * 0.34).clamp(380.0, 520.0).min(vp.width - 48.0);
            let max_h = (vp.height - 88.0).max(240.0);
            let h = desired_h.map(|dh| dh.clamp(280.0, max_h)).unwrap_or(max_h);
            let y = 64.0 + (max_h - h) * 0.5;
            GlassRect {
                x: vp.width - w - 24.0,
                y,
                w,
                h,
            }
        }
    }

    pub fn start_condense(&mut self, origin_pt: DVec2, vp: Viewport, desired_h: Option<f64>, reduced: bool) {
        self.reduced_motion = reduced;
        self.origin_pt = origin_pt;
        self.target_rect = Self::compute_panel_rect(vp, desired_h);
        self.settled_notified = false;
        if reduced {
            self.rect = self.target_rect;
            self.start_rect = self.target_rect;
            self.droplets = [Droplet { x: 0.0, y: 0.0, r: 0.0 }; 3];
            self.phase = GlassPhase::Condensing;
            self.elapsed_ms = 0.0;
            self.alpha = 0.0;
        } else {
            self.start_rect = GlassRect {
                x: origin_pt.x - 14.0,
                y: origin_pt.y - 14.0,
                w: 28.0,
                h: 28.0,
            };
            self.rect = GlassRect { x: origin_pt.x, y: origin_pt.y, w: 0.0, h: 0.0 };
            self.phase = GlassPhase::Condensing;
            self.elapsed_ms = 0.0;
            self.alpha = 1.0;
        }
    }

    pub fn start_sibling_morph(&mut self, vp: Viewport, desired_h: Option<f64>, reduced: bool) {
        self.reduced_motion = reduced;
        if self.phase == GlassPhase::Hidden {
            self.start_condense(vp.center(), vp, desired_h, reduced);
            return;
        }
        self.start_rect = self.rect;
        self.target_rect = Self::compute_panel_rect(vp, desired_h);
        self.phase = GlassPhase::SiblingMorph;
        self.elapsed_ms = 0.0;
        self.droplets = [Droplet { x: 0.0, y: 0.0, r: 0.0 }; 3];
        self.alpha = 1.0;
    }

    pub fn start_retract(&mut self, origin_pt: DVec2, reduced: bool) {
        self.reduced_motion = reduced;
        if self.phase == GlassPhase::Hidden {
            return;
        }
        self.origin_pt = origin_pt;
        self.start_rect = self.rect;
        self.target_rect = GlassRect {
            x: origin_pt.x - 14.0,
            y: origin_pt.y - 14.0,
            w: 28.0,
            h: 28.0,
        };
        self.phase = GlassPhase::Retracting;
        self.elapsed_ms = 0.0;
    }

    pub fn open_sheet(&mut self, origin: DVec2, target: GlassRect, reduced: bool) {
        self.reduced_motion = reduced;
        self.sheet_origin = origin;
        self.sheet_target = target;
        self.sheet_phase = GlassPhase::Condensing;
        self.sheet_elapsed_ms = 0.0;
        if reduced {
            self.sheet_rect = target;
            self.sheet_alpha = 0.0;
        } else {
            self.sheet_rect = GlassRect {
                x: origin.x - 14.0,
                y: origin.y - 14.0,
                w: 28.0,
                h: 28.0,
            };
            self.sheet_alpha = 1.0;
        }
    }

    pub fn close_sheet(&mut self) {
        if self.sheet_phase == GlassPhase::Hidden {
            return;
        }
        self.sheet_phase = GlassPhase::Retracting;
        self.sheet_elapsed_ms = 0.0;
    }

    pub fn resize_open_panel(&mut self, vp: Viewport, desired_h: Option<f64>) {
        if self.phase == GlassPhase::Open {
            self.target_rect = Self::compute_panel_rect(vp, desired_h);
            self.rect = self.target_rect;
        }
    }

    /// Returns `(animating, just_settled, retract_absorbed_flash)`.
    pub fn step(&mut self, dt_ms: f64) -> (bool, bool, bool) {
        let mut animating = false;
        let mut just_settled = false;
        let mut absorb_flash = false;

        match self.phase {
            GlassPhase::Hidden => {}
            GlassPhase::Open => {
                self.alpha = 1.0;
                self.droplets = [Droplet { x: 0.0, y: 0.0, r: 0.0 }; 3];
            }
            GlassPhase::Condensing => {
                animating = true;
                self.elapsed_ms += dt_ms;
                if self.reduced_motion {
                    let t = (self.elapsed_ms / 200.0).clamp(0.0, 1.0);
                    self.alpha = ease(t);
                    self.rect = self.target_rect;
                    if t >= 1.0 {
                        self.phase = GlassPhase::Open;
                        just_settled = true;
                    }
                } else {
                    // Exact Section 11.3 720 ms condensing sequence
                    let ms = self.elapsed_ms;
                    let p = self.origin_pt;
                    let t_rect = self.target_rect;

                    // Droplet A: 0-120 grow 0->14 at p; 380-470 shrink 14->0 toward object
                    let r_a = if ms < 120.0 {
                        14.0 * ease(ms / 120.0)
                    } else if ms < 380.0 {
                        14.0
                    } else if ms < 470.0 {
                        14.0 * (1.0 - ease((ms - 380.0) / 90.0))
                    } else {
                        0.0
                    };
                    self.droplets[0] = Droplet { x: p.x, y: p.y, r: r_a };

                    // Panel rectangle: 60-420 grows 28x28 -> near-final; 420-720 settles to final
                    if ms < 60.0 {
                        self.rect = GlassRect { x: p.x, y: p.y, w: 0.0, h: 0.0 };
                    } else if ms < 420.0 {
                        let k = ease((ms - 60.0) / 360.0) * 0.90;
                        self.rect = lerp_rect(self.start_rect, t_rect, k);
                    } else {
                        let k = 0.90 + 0.10 * ease((ms - 420.0) / 300.0);
                        self.rect = lerp_rect(self.start_rect, t_rect, k);
                    }

                    // Droplet B: 300-420 rides bridge middle (r 10->6), 380-470 breaks toward panel
                    if ms >= 300.0 && ms < 470.0 {
                        let mid_x = p.x + (self.rect.x + self.rect.w * 0.15 - p.x) * 0.52;
                        let mid_y = p.y + (self.rect.y + self.rect.h * 0.5 - p.y) * 0.52;
                        let r_b = if ms < 380.0 {
                            10.0 - 4.0 * ease((ms - 300.0) / 120.0)
                        } else {
                            6.0 * (1.0 - ease((ms - 380.0) / 90.0))
                        };
                        let bx = if ms >= 380.0 {
                            mid_x + (self.rect.x - mid_x) * ease((ms - 380.0) / 90.0)
                        } else {
                            mid_x
                        };
                        self.droplets[1] = Droplet { x: bx, y: mid_y, r: r_b };
                    } else {
                        self.droplets[1] = Droplet { x: 0.0, y: 0.0, r: 0.0 };
                    }
                    self.droplets[2] = Droplet { x: 0.0, y: 0.0, r: 0.0 };
                    self.alpha = 1.0;

                    if ms >= 720.0 {
                        self.rect = t_rect;
                        self.droplets = [Droplet { x: 0.0, y: 0.0, r: 0.0 }; 3];
                        self.phase = GlassPhase::Open;
                        just_settled = true;
                    }
                }
            }
            GlassPhase::SiblingMorph => {
                animating = true;
                self.elapsed_ms += dt_ms;
                let t = (self.elapsed_ms / 300.0).clamp(0.0, 1.0);
                self.rect = lerp_rect(self.start_rect, self.target_rect, ease(t));
                if t >= 1.0 {
                    self.rect = self.target_rect;
                    self.phase = GlassPhase::Open;
                    just_settled = true;
                }
            }
            GlassPhase::Retracting => {
                animating = true;
                self.elapsed_ms += dt_ms;
                if self.reduced_motion {
                    let t = (self.elapsed_ms / 200.0).clamp(0.0, 1.0);
                    self.alpha = 1.0 - ease(t);
                    if t >= 1.0 {
                        self.phase = GlassPhase::Hidden;
                        self.alpha = 0.0;
                    }
                } else {
                    // Section 11.4: 460 ms reverse sequence
                    let ms = self.elapsed_ms;
                    let p = self.origin_pt;
                    if ms < 300.0 {
                        let k = ease(ms / 300.0);
                        self.rect = lerp_rect(self.start_rect, self.target_rect, k);
                    } else {
                        self.rect = GlassRect { x: p.x, y: p.y, w: 0.0, h: 0.0 };
                    }
                    // Bridge droplet at 200..460 ms
                    if ms >= 200.0 && ms < 380.0 {
                        let k = ease((ms - 200.0) / 180.0);
                        let mx = (self.rect.x + p.x) * 0.5;
                        let my = (self.rect.y + self.rect.h * 0.5 + p.y) * 0.5;
                        self.droplets[0] = Droplet { x: mx, y: my, r: 10.0 * k };
                    } else if ms >= 380.0 && ms < 460.0 {
                        let k = ease((ms - 380.0) / 80.0);
                        self.droplets[0] = Droplet { x: p.x, y: p.y, r: 14.0 * (1.0 - k) };
                        if ms - dt_ms < 380.0 {
                            absorb_flash = true;
                        }
                    } else {
                        self.droplets[0] = Droplet { x: 0.0, y: 0.0, r: 0.0 };
                    }
                    self.droplets[1] = Droplet { x: 0.0, y: 0.0, r: 0.0 };
                    if ms >= 460.0 {
                        self.phase = GlassPhase::Hidden;
                        self.alpha = 0.0;
                        self.droplets = [Droplet { x: 0.0, y: 0.0, r: 0.0 }; 3];
                    }
                }
            }
        }

        // Secondary sheet (520 ms condense / 220 ms close)
        match self.sheet_phase {
            GlassPhase::Hidden => {}
            GlassPhase::Open => {}
            GlassPhase::Condensing => {
                animating = true;
                self.sheet_elapsed_ms += dt_ms;
                let dur = if self.reduced_motion { 180.0 } else { 520.0 };
                let t = (self.sheet_elapsed_ms / dur).clamp(0.0, 1.0);
                let e = ease(t);
                if self.reduced_motion {
                    self.sheet_rect = self.sheet_target;
                    self.sheet_alpha = e;
                } else {
                    let sr = GlassRect {
                        x: self.sheet_origin.x - 14.0,
                        y: self.sheet_origin.y - 14.0,
                        w: 28.0,
                        h: 28.0,
                    };
                    self.sheet_rect = lerp_rect(sr, self.sheet_target, e);
                    self.sheet_droplets[0] = Droplet {
                        x: self.sheet_origin.x,
                        y: self.sheet_origin.y,
                        r: if t < 0.55 { 12.0 * (1.0 - t / 0.55) } else { 0.0 },
                    };
                    self.sheet_alpha = 1.0;
                }
                if t >= 1.0 {
                    self.sheet_rect = self.sheet_target;
                    self.sheet_droplets = [Droplet { x: 0.0, y: 0.0, r: 0.0 }; 3];
                    self.sheet_phase = GlassPhase::Open;
                }
            }
            GlassPhase::Retracting | GlassPhase::SiblingMorph => {
                animating = true;
                self.sheet_elapsed_ms += dt_ms;
                let t = (self.sheet_elapsed_ms / 220.0).clamp(0.0, 1.0);
                self.sheet_alpha = 1.0 - ease(t);
                if t >= 1.0 {
                    self.sheet_phase = GlassPhase::Hidden;
                    self.sheet_alpha = 0.0;
                }
            }
        }

        (animating, just_settled, absorb_flash)
    }

    pub fn is_text_ready(&self) -> bool {
        if self.phase == GlassPhase::Open || self.phase == GlassPhase::SiblingMorph {
            return true;
        }
        if self.phase == GlassPhase::Condensing {
            if self.reduced_motion {
                return self.alpha > 0.35;
            }
            // Section 11.5: invisible until panel has settled to within 2% of its final size
            let dw = (self.target_rect.w - self.rect.w).abs() / self.target_rect.w.max(1.0);
            let dh = (self.target_rect.h - self.rect.h).abs() / self.target_rect.h.max(1.0);
            return dw <= 0.02 && dh <= 0.02;
        }
        false
    }
}

fn lerp_rect(a: GlassRect, b: GlassRect, t: f64) -> GlassRect {
    GlassRect {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
        w: a.w + (b.w - a.w) * t,
        h: a.h + (b.h - a.h) * t,
    }
}

pub struct GlassRenderer {
    prog: glow::Program,
    empty_vao: glow::VertexArray,
    u_scene: Option<glow::UniformLocation>,
    u_scene_blur: Option<glow::UniformLocation>,
    u_res: Option<glow::UniformLocation>,
    u_dpr: Option<glow::UniformLocation>,
    u_rect: Option<glow::UniformLocation>,
    u_radius: Option<glow::UniformLocation>,
    u_drop: [Option<glow::UniformLocation>; 3],
    u_alpha: Option<glow::UniformLocation>,
    u_sheet_rect: Option<glow::UniformLocation>,
    u_sheet_radius: Option<glow::UniformLocation>,
    u_sheet_drop: [Option<glow::UniformLocation>; 3],
    u_sheet_alpha: Option<glow::UniformLocation>,
    /// SDF texture of the hero name (uploaded after first paint, 1x1 transparent until then).
    pub hero_tex: glow::Texture,
    u_hero_tex: Option<glow::UniformLocation>,
    u_hero_rect: Option<glow::UniformLocation>,
    u_hero_map: Option<glow::UniformLocation>,
    u_hero_ink: Option<glow::UniformLocation>,
    u_hero_p: Option<glow::UniformLocation>,
    u_hero_q: Option<glow::UniformLocation>,
    u_hero_rip: [Option<glow::UniformLocation>; 4],
}

impl GlassRenderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let prog = compile_program(
            gl,
            include_str!("../../shaders/quad.vert"),
            include_str!("../../shaders/glass.frag"),
        )?;
        let empty_vao = unsafe { gl.create_vertex_array().map_err(|e| e.to_string())? };
        let hero_tex = unsafe { gl.create_texture().map_err(|e| e.to_string())? };
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(hero_tex));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA as i32,
                1,
                1,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&[0, 0, 0, 0])),
            );
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        }
        unsafe {
            Ok(Self {
                hero_tex,
                u_hero_tex: gl.get_uniform_location(prog, "u_hero_tex"),
                u_hero_rect: gl.get_uniform_location(prog, "u_hero_rect"),
                u_hero_map: gl.get_uniform_location(prog, "u_hero_map"),
                u_hero_ink: gl.get_uniform_location(prog, "u_hero_ink"),
                u_hero_p: gl.get_uniform_location(prog, "u_hero_p"),
                u_hero_q: gl.get_uniform_location(prog, "u_hero_q"),
                u_hero_rip: [
                    gl.get_uniform_location(prog, "u_hero_rip[0]"),
                    gl.get_uniform_location(prog, "u_hero_rip[1]"),
                    gl.get_uniform_location(prog, "u_hero_rip[2]"),
                    gl.get_uniform_location(prog, "u_hero_rip[3]"),
                ],
                u_scene: gl.get_uniform_location(prog, "u_scene"),
                u_scene_blur: gl.get_uniform_location(prog, "u_scene_blur"),
                u_res: gl.get_uniform_location(prog, "u_resolution"),
                u_dpr: gl.get_uniform_location(prog, "u_dpr"),
                u_rect: gl.get_uniform_location(prog, "u_rect"),
                u_radius: gl.get_uniform_location(prog, "u_radius"),
                u_drop: [
                    gl.get_uniform_location(prog, "u_drop[0]"),
                    gl.get_uniform_location(prog, "u_drop[1]"),
                    gl.get_uniform_location(prog, "u_drop[2]"),
                ],
                u_alpha: gl.get_uniform_location(prog, "u_alpha"),
                u_sheet_rect: gl.get_uniform_location(prog, "u_sheet_rect"),
                u_sheet_radius: gl.get_uniform_location(prog, "u_sheet_radius"),
                u_sheet_drop: [
                    gl.get_uniform_location(prog, "u_sheet_drop[0]"),
                    gl.get_uniform_location(prog, "u_sheet_drop[1]"),
                    gl.get_uniform_location(prog, "u_sheet_drop[2]"),
                ],
                u_sheet_alpha: gl.get_uniform_location(prog, "u_sheet_alpha"),
                prog,
                empty_vao,
            })
        }
    }

    pub fn draw(
        &self,
        gl: &glow::Context,
        scene_tex: glow::Texture,
        scene_blur_tex: glow::Texture,
        res_px: (f32, f32),
        dpr: f32,
        glass: &LiquidGlass,
        hero: &HeroGlass,
    ) {
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::BLEND);
            gl.use_program(Some(self.prog));

            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(scene_tex));
            gl.uniform_1_i32(self.u_scene.as_ref(), 0);

            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(scene_blur_tex));
            gl.uniform_1_i32(self.u_scene_blur.as_ref(), 1);

            gl.uniform_2_f32(self.u_res.as_ref(), res_px.0, res_px.1);
            gl.uniform_1_f32(self.u_dpr.as_ref(), dpr);

            gl.uniform_4_f32(
                self.u_rect.as_ref(),
                glass.rect.x as f32,
                glass.rect.y as f32,
                glass.rect.w as f32,
                glass.rect.h as f32,
            );
            gl.uniform_1_f32(self.u_radius.as_ref(), 20.0);
            for i in 0..3 {
                gl.uniform_3_f32(
                    self.u_drop[i].as_ref(),
                    glass.droplets[i].x as f32,
                    glass.droplets[i].y as f32,
                    glass.droplets[i].r as f32,
                );
            }
            gl.uniform_1_f32(self.u_alpha.as_ref(), glass.alpha as f32);

            gl.uniform_4_f32(
                self.u_sheet_rect.as_ref(),
                glass.sheet_rect.x as f32,
                glass.sheet_rect.y as f32,
                glass.sheet_rect.w as f32,
                glass.sheet_rect.h as f32,
            );
            gl.uniform_1_f32(self.u_sheet_radius.as_ref(), 20.0);
            for i in 0..3 {
                gl.uniform_3_f32(
                    self.u_sheet_drop[i].as_ref(),
                    glass.sheet_droplets[i].x as f32,
                    glass.sheet_droplets[i].y as f32,
                    glass.sheet_droplets[i].r as f32,
                );
            }
            gl.uniform_1_f32(self.u_sheet_alpha.as_ref(), glass.sheet_alpha as f32);

            // Hero name: alpha 0 makes the shader skip it, so only that uniform is needed then.
            gl.uniform_4_f32(self.u_hero_p.as_ref(), hero.alpha, hero.pour, hero.time, hero.motion);
            if hero.alpha > 0.0 {
                gl.active_texture(glow::TEXTURE2);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.hero_tex));
                gl.uniform_1_i32(self.u_hero_tex.as_ref(), 2);
                let r = hero.rect;
                gl.uniform_4_f32(self.u_hero_rect.as_ref(), r[0], r[1], r[2], r[3]);
                let m = hero.map;
                gl.uniform_4_f32(self.u_hero_map.as_ref(), m[0], m[1], m[2], m[3]);
                let k = hero.ink;
                gl.uniform_4_f32(self.u_hero_ink.as_ref(), k[0], k[1], k[2], k[3]);
                gl.uniform_4_f32(self.u_hero_q.as_ref(), hero.em, hero.spread_em, hero.pointer[0], hero.pointer[1]);
                for i in 0..4 {
                    let rp = hero.ripples[i];
                    gl.uniform_3_f32(self.u_hero_rip[i].as_ref(), rp[0], rp[1], rp[2]);
                }
                gl.active_texture(glow::TEXTURE0);
            }

            gl.bind_vertex_array(Some(self.empty_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
        }
    }
}
