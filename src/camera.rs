use crate::motion::ease;
use crate::world::{NodeId, World, PHONE_NAME_Y};
use glam::DVec2;

/// Relative-coordinate camera (Section 5.2) + van Wijk & Nuij flight (Section 9.4).
pub struct Camera {
    pub anchor: NodeId,
    /// Camera center in `anchor`'s local coordinate frame.
    pub offset: DVec2,
    /// Pixels per `anchor`-local unit.
    pub scale: f64,
    /// Target scale for smooth mouse-wheel/pinch exponential settling (60 ms half-life).
    pub target_scale: f64,
    pub zoom_anchor_screen: DVec2,
    /// Active camera flight state.
    pub flight: Option<Flight>,
    /// Drag inertia velocity in screen pixels / ms.
    pub inertia_vel: DVec2,
    /// Leaf overshoot bounce-back tween.
    pub overshoot_back: Option<OvershootReturn>,
    /// Recursive frame loop counter (Section 12.3).
    pub loop_count: u32,
    /// Item currently in focus (set by the app), so zoom limits never fight the framing.
    pub focus_hint: Option<NodeId>,
    /// Zoom limit at the last zoom point; `None` means unlimited (inside the frame).
    pub zoom_cap: Option<f64>,
    /// Start-view scale for the current viewport (kept up to date by `step`).
    pub base_scale: f64,
    /// Viewport size in CSS pixels (kept up to date by `step`), for view-aware pan limits.
    pub view_px: DVec2,
}

#[derive(Debug, Clone)]
pub struct Flight {
    pub common_anchor: NodeId,
    pub start_pos: DVec2,
    pub start_w: f64,
    pub end_pos: DVec2,
    pub end_w: f64,
    pub duration_ms: f64,
    pub elapsed_ms: f64,
    pub s_total: f64,
    pub r0: f64,
    pub u1: f64,
    pub rho: f64,
}

#[derive(Debug, Clone)]
pub struct OvershootReturn {
    pub start_scale: f64,
    pub target_scale: f64,
    pub elapsed_ms: f64,
    pub duration_ms: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Viewport {
    pub width: f64,
    pub height: f64,
}

impl Viewport {
    pub fn center(&self) -> DVec2 {
        DVec2::new(self.width * 0.5, self.height * 0.5)
    }

    pub fn is_phone(&self) -> bool {
        self.width < 768.0
    }

    pub fn is_tablet(&self) -> bool {
        self.width >= 768.0 && self.width < 1024.0
    }
}

impl Camera {
    pub fn new(world: &World, vp: Viewport) -> Self {
        let (pos, scale) = Self::start_view_pose(world, vp);
        Self {
            anchor: 0,
            offset: pos,
            scale,
            target_scale: scale,
            zoom_anchor_screen: vp.center(),
            flight: None,
            inertia_vel: DVec2::ZERO,
            overshoot_back: None,
            loop_count: 1,
            focus_hint: None,
            zoom_cap: None,
            base_scale: scale,
            view_px: DVec2::new(vp.width, vp.height),
        }
    }

    /// Start view: fits 8-object constellation on both desktop and portrait phones (Section 5.3).
    pub fn start_view_pose(_world: &World, vp: Viewport) -> (DVec2, f64) {
        let scale = Self::start_scale(vp);
        if vp.is_phone() {
            // Hero name sits at y=-395 around 0.26*H so 2-column gallery fits cleanly below above hint
            let cam_y = PHONE_NAME_Y + (0.24 * vp.height) / scale;
            (DVec2::new(0.0, cam_y), scale)
        } else {
            // Place name (0, -70) at 42% viewport height:
            let cam_y = -70.0 + (0.08 * vp.height) / scale;
            (DVec2::new(0.0, cam_y), scale)
        }
    }

    pub fn start_scale(vp: Viewport) -> f64 {
        if vp.is_phone() {
            let sx = (vp.width * 0.88) / 510.0;
            let sy = (vp.height * 0.82) / 1500.0;
            // Labels have fixed pixel sizes, so a row needs about 98 px: on short phones the
            // constellation runs past the bottom and the rest is reached by dragging.
            return sx.min(sy).max(0.44);
        }
        let pad_w = vp.width * 0.86;
        // When name (y = -70) sits at 0.42*H:
        //   top margin leaves 0.34*H above name (y -440..-70 => 370 units)
        //   bottom margin leaves 0.50*H below name (y -70..560 => 630 units incl. frame label & bottom clearance)
        let sx = pad_w / 1420.0;
        let sy_top = (vp.height * 0.34) / 370.0;
        let sy_bot = (vp.height * 0.50) / 630.0;
        sx.min(sy_top).min(sy_bot).max(0.05)
    }

    /// Desired camera `(pos_in_parent, scale_in_parent)` to frame `node_id` (Section 9.4).
    pub fn framing_pose_in_ancestor(
        &self,
        world: &World,
        node_id: NodeId,
        ancestor: NodeId,
        vp: Viewport,
    ) -> (DVec2, f64) {
        if node_id == 0 {
            let (p, s) = Self::start_view_pose(world, vp);
            return (self.point_to_ancestor(world, 0, ancestor, p), s);
        }
        let node = world.node(node_id);
        let (target_fx, target_fy, radius_frac) = if vp.is_phone() {
            (0.50, 0.22, 0.16)
        } else if vp.is_tablet() {
            (0.35, 0.50, 0.22)
        } else {
            (0.34, 0.50, 0.24)
        };

        let target_screen_r = if vp.is_phone() {
            // Two coin columns sit at 1.24 R on each side: keep them inside the width, and keep the
            // object between the header and the bottom sheet (top edge at 0.38 H - 12).
            (vp.width * 0.29).min(vp.height * 0.16 - 16.0).min(vp.height * 0.22 - 60.0)
        } else {
            vp.height * radius_frac
        };
        let scale_in_parent = target_screen_r / node.local_radius.max(1e-6);

        // screen = center + (node.local_pos - cam_offset_in_parent) * scale_in_parent
        // => cam_offset_in_parent = node.local_pos - (target_screen - center) / scale_in_parent
        let desired_screen = DVec2::new(vp.width * target_fx, vp.height * target_fy);
        let delta_screen = desired_screen - vp.center();
        let cam_in_parent = node.local_pos - delta_screen / scale_in_parent;

        let parent = node.parent.unwrap_or(0);
        let pos = self.point_to_ancestor(world, parent, ancestor, cam_in_parent);
        let scale = self.scale_to_ancestor(world, parent, ancestor, scale_in_parent);
        (pos, scale)
    }

    /// Convert a point from `from` frame into `target` frame safely (works for any tree relationship).
    pub fn point_to_ancestor(
        &self,
        world: &World,
        from: NodeId,
        target: NodeId,
        pt: DVec2,
    ) -> DVec2 {
        if from == target {
            return pt;
        }
        let anc = world.common_ancestor(from, target);
        let mut out = pt;
        let mut cur = from;
        while cur != anc {
            let n = world.node(cur);
            out += n.local_pos;
            match n.parent {
                Some(p) => cur = p,
                None => break,
            }
        }
        let mut tcur = target;
        while tcur != anc {
            let n = world.node(tcur);
            out -= n.local_pos;
            match n.parent {
                Some(p) => tcur = p,
                None => break,
            }
        }
        out
    }

    pub fn scale_to_ancestor(
        &self,
        _world: &World,
        _from: NodeId,
        _ancestor: NodeId,
        scale: f64,
    ) -> f64 {
        // Every frame shares parent's coordinate unit (children store smaller local_radius = parent_r / 6),
        // wait: for 12+ deep zoom without precision loss, we ALSO support frame-relative scaling!
        // Let's check: when node radius in parent is R, if we normalize child's unit scale to 1.0 = child.local_radius
        // OR keep world-unit scaling relative to anchor?
        // Wait: in Section 5.2:
        // "a child's position and size are stored relative to its parent; a child's size is about 1/6 of its parent's.
        //  The camera stores: anchor, offset (relative to anchor), scale (relative to anchor's frame).
        //  When the visible area becomes smaller than an anchor child's box, re-anchor to the child."
        // If every child frame has unit = `child.local_radius` (normalized so child's own radius = 100 units,
        // or scale_factor = parent_radius / child_radius = 6.0!), THEN `scale` stays O(1) at 12 levels deep!
        // Let's double check! If `node` frame uses units where `1 unit = (node.local_radius / 100.0)` in parent,
        // then `offset` and `scale` stay ~1.0 at EVERY depth 0..1000!
        scale
    }

    /// World point (relative to `self.anchor`) under screen pixel `screen`.
    pub fn screen_to_anchor(&self, screen: DVec2, vp: Viewport) -> DVec2 {
        self.offset + (screen - vp.center()) / self.scale
    }

    /// Screen pixel position of a point in `node`'s parent frame.
    pub fn world_to_screen(&self, world: &World, frame: NodeId, pt: DVec2, vp: Viewport) -> DVec2 {
        let anc = world.common_ancestor(self.anchor, frame);
        let p_anc = self.point_to_ancestor(world, frame, anc, pt);
        let c_anc = self.point_to_ancestor(world, self.anchor, anc, self.offset);
        vp.center() + (p_anc - c_anc) * self.scale
    }

    /// Re-anchor camera to child or parent so `offset` stays near zero (Section 5.2).
    pub fn reanchor_if_needed(&mut self, world: &World, vp: Viewport) {
        let vis_w = vp.width / self.scale;
        let vis_h = vp.height / self.scale;

        // Try descending into a child of `self.anchor`
        let children = world.node(self.anchor).children.clone();
        for child_id in children {
            let child = world.node(child_id);
            let box_size = child.local_radius * 2.0;
            if vis_w < box_size && vis_h < box_size {
                let d = self.offset - child.local_pos;
                if d.x.abs() <= child.local_radius && d.y.abs() <= child.local_radius {
                    // Re-anchor into child: origin shifts to child.local_pos
                    self.offset -= child.local_pos;
                    self.anchor = child_id;
                    return;
                }
            }
        }

        // Try ascending to parent if visible area > 1.5x anchor's box
        if let Some(parent_id) = world.node(self.anchor).parent {
            let anc_node = world.node(self.anchor);
            let box_size = anc_node.local_radius * 2.0;
            if vis_w > box_size * 1.5 || vis_h > box_size * 1.5 {
                self.offset += anc_node.local_pos;
                self.anchor = parent_id;
            }
        }
    }

    pub fn pan_by_screen(&mut self, world: &World, delta_screen: DVec2) {
        self.flight = None;
        self.overshoot_back = None;
        self.offset -= delta_screen / self.scale;
        self.clamp_to_content(world);
    }

    pub fn zoom_around_screen(&mut self, world: &World, screen: DVec2, factor: f64, vp: Viewport, immediate: bool) {
        self.flight = None;
        self.overshoot_back = None;
        self.zoom_anchor_screen = screen;

        self.view_px = DVec2::new(vp.width, vp.height);
        let min_scale = Self::start_scale(vp) * 0.85;
        self.zoom_cap = self.content_max_scale(world, screen, vp);
        let new_target = (self.target_scale * factor).max(min_scale);
        let new_target = self.apply_zoom_cap(new_target);

        if immediate {
            let before = self.screen_to_anchor(screen, vp);
            self.scale = new_target;
            self.target_scale = new_target;
            let after = self.screen_to_anchor(screen, vp);
            self.offset += before - after;
            self.reanchor_if_needed(world, vp);
            self.clamp_to_content(world);
        } else {
            self.target_scale = new_target;
        }
    }

    /// Camera center in root coordinates.
    pub fn center_in_root(&self, world: &World) -> DVec2 {
        self.point_to_ancestor(world, self.anchor, 0, self.offset)
    }

    /// Deepest item whose circle (with slack) contains root point `p`, starting below `from`.
    fn deepest_at(world: &World, p: DVec2, slack: f64) -> NodeId {
        let mut cur: NodeId = 0;
        let mut origin = DVec2::ZERO; // root position of `cur`'s frame origin
        loop {
            let mut next = None;
            for &cid in &world.node(cur).children {
                let c = world.node(cid);
                let cp = origin + c.local_pos;
                if (p - cp).length() <= c.local_radius * slack {
                    next = Some((cid, cp));
                    break;
                }
            }
            match next {
                Some((cid, cp)) => {
                    cur = cid;
                    origin = cp;
                }
                None => return cur,
            }
        }
    }

    fn inside_frame(world: &World, mut n: NodeId) -> bool {
        while n != 0 {
            if world.node(n).kind == crate::world::ObjectKind::Frame {
                return true;
            }
            n = world.node(n).parent.unwrap_or(0);
        }
        false
    }

    /// How far the visitor may zoom at `screen` (Section 9.1 zoom limits).
    /// Empty canvas stops just past the start view; an item stops a little past its own
    /// framing so magnetic focus can catch it; a leaf stops when it fills 3x the viewport;
    /// inside the picture frame there is no limit, because the frame recurses.
    pub fn content_max_scale(&self, world: &World, screen: DVec2, vp: Viewport) -> Option<f64> {
        let p_root = self.point_to_ancestor(world, self.anchor, 0, self.screen_to_anchor(screen, vp));
        let mut n = Self::deepest_at(world, p_root, 1.25);
        if let Some(f) = self.focus_hint {
            if world.node(f).depth > world.node(n).depth {
                n = f;
            }
        }
        if Self::inside_frame(world, n) {
            return None;
        }
        let cap = if n == 0 {
            Self::start_scale(vp) * 2.0
        } else {
            let node = world.node(n);
            let parent = node.parent.unwrap_or(0);
            let (_, framing) = self.framing_pose_in_ancestor(world, n, parent, vp);
            if node.children.is_empty() {
                framing * 1.35
            } else {
                framing * 1.6
            }
        };
        Some(cap.max(Self::start_scale(vp)))
    }

    fn apply_zoom_cap(&self, desired: f64) -> f64 {
        if let Some(max_s) = self.zoom_cap {
            if desired > max_s {
                let x = (desired - max_s) / max_s;
                let damped = x / (1.0 + x);
                return max_s * (1.0 + damped * 0.35);
            }
        }
        desired
    }

    /// Ease back from a zoom overshoot past the limit, 300 ms (Section 9.1).
    pub fn release_zoom_overshoot(&mut self) {
        if self.flight.is_some() || self.overshoot_back.is_some() {
            return;
        }
        if let Some(max_s) = self.zoom_cap {
            if self.target_scale > max_s * 1.0001 {
                self.overshoot_back = Some(OvershootReturn {
                    start_scale: self.scale,
                    target_scale: max_s,
                    elapsed_ms: 0.0,
                    duration_ms: 300.0,
                });
                self.target_scale = max_s;
            }
        }
    }

    /// Keep the view over the content, so panning and zooming never drift into empty space.
    /// At the top level the whole viewport must stay over the constellation (plus a margin);
    /// on an axis where the view is wider than the content it stays at the start view.
    /// While an item is open, its own framing (panel offset) is allowed, so only the center is kept in.
    pub fn clamp_to_content(&mut self, world: &World) {
        let mut lo = DVec2::splat(f64::MAX);
        let mut hi = DVec2::splat(f64::MIN);
        for &cid in &world.node(0).children {
            let c = world.node(cid);
            lo = lo.min(c.local_pos - DVec2::splat(c.local_radius));
            hi = hi.max(c.local_pos + DVec2::splat(c.local_radius));
        }
        if lo.x > hi.x {
            return;
        }
        let c = self.center_in_root(world);
        let cc = if self.anchor == 0 && self.focus_hint.is_none() {
            let phone = self.view_px.x < 768.0;
            let margin = if phone { DVec2::new(60.0, 90.0) } else { DVec2::new(170.0, 150.0) };
            let (lo, hi) = (lo - margin, hi + margin);
            let half = self.view_px * 0.5 / self.scale.max(1e-9);
            let (mut min_c, mut max_c) = (lo + half, hi - half);
            let vp = Viewport { width: self.view_px.x, height: self.view_px.y };
            let (home, _) = Self::start_view_pose(world, vp);
            if phone {
                // On a short phone the start view may sit outside the margins; it must stay reachable.
                min_c = min_c.min(home);
                max_c = max_c.max(home);
            }
            let axis = |v: f64, a: f64, b: f64, h: f64| if a > b { h } else { v.clamp(a, b) };
            DVec2::new(axis(c.x, min_c.x, max_c.x, home.x), axis(c.y, min_c.y, max_c.y, home.y))
        } else {
            c.clamp(lo, hi)
        };
        if cc != c {
            let shift = cc - c;
            if shift.x != 0.0 {
                self.inertia_vel.x = 0.0;
            }
            if shift.y != 0.0 {
                self.inertia_vel.y = 0.0;
            }
            self.offset += shift;
        }
    }

    /// Start van Wijk & Nuij smooth zoom-and-pan flight to `target_node` (Section 9.4).
    pub fn fly_to(&mut self, world: &World, target_node: NodeId, vp: Viewport, reduced_motion: bool) {
        self.inertia_vel = DVec2::ZERO;
        self.overshoot_back = None;
        self.zoom_cap = None;

        let target_parent = if target_node == 0 {
            0
        } else {
            world.node(target_node).parent.unwrap_or(0)
        };
        let common = world.common_ancestor(self.anchor, target_parent);
        let start_pos = self.point_to_ancestor(world, self.anchor, common, self.offset);
        let start_w = vp.height / self.scale;

        let (end_pos, end_scale) = self.framing_pose_in_ancestor(world, target_node, common, vp);
        let end_w = vp.height / end_scale;

        if reduced_motion {
            self.anchor = common;
            self.offset = end_pos;
            self.scale = end_scale;
            self.target_scale = end_scale;
            self.flight = None;
            self.reanchor_if_needed(world, vp);
            return;
        }

        let rho = 1.3_f64;
        let d = (end_pos - start_pos).length();
        let (s_total, r0, u1) = compute_vwn_params(start_w, end_w, d, rho);
        let duration_ms = (480.0 + 220.0 * s_total).clamp(520.0, 1400.0);

        self.flight = Some(Flight {
            common_anchor: common,
            start_pos,
            start_w,
            end_pos,
            end_w,
            duration_ms,
            elapsed_ms: 0.0,
            s_total,
            r0,
            u1,
            rho,
        });
    }

    pub fn fly_to_pose_in_root(&mut self, end_pos: DVec2, end_scale: f64, world: &World, vp: Viewport, duration_override: Option<f64>) {
        self.inertia_vel = DVec2::ZERO;
        self.overshoot_back = None;
        self.zoom_cap = None;
        let start_pos = self.point_to_ancestor(world, self.anchor, 0, self.offset);
        let start_w = vp.height / self.scale;
        let end_w = vp.height / end_scale;
        let rho = 1.3_f64;
        let d = (end_pos - start_pos).length();
        let (s_total, r0, u1) = compute_vwn_params(start_w, end_w, d, rho);
        let duration_ms = duration_override.unwrap_or_else(|| (480.0 + 220.0 * s_total).clamp(520.0, 1400.0));
        self.flight = Some(Flight {
            common_anchor: 0,
            start_pos,
            start_w,
            end_pos,
            end_w,
            duration_ms,
            elapsed_ms: 0.0,
            s_total,
            r0,
            u1,
            rho,
        });
    }

    /// Step flight, wheel smoothing, and inertia. Returns true if camera moved.
    pub fn step(&mut self, world: &World, vp: Viewport, dt_ms: f64) -> bool {
        let mut moved = false;
        self.base_scale = Self::start_scale(vp);
        self.view_px = DVec2::new(vp.width, vp.height);

        if let Some(mut fl) = self.flight.take() {
            fl.elapsed_ms += dt_ms;
            let raw_t = (fl.elapsed_ms / fl.duration_ms).clamp(0.0, 1.0);
            let t = ease(raw_t);
            let (pos, w) = eval_vwn(&fl, t);
            self.anchor = fl.common_anchor;
            self.offset = pos;
            self.scale = (vp.height / w).max(1e-6);
            self.target_scale = self.scale;
            self.reanchor_if_needed(world, vp);
            moved = true;
            if raw_t < 1.0 {
                self.flight = Some(fl);
            }
            return moved;
        }

        // Smooth wheel/pinch target scale with 60 ms half-life
        if (self.scale - self.target_scale).abs() / self.scale.max(1e-9) > 1e-4 {
            let alpha = 1.0 - (-dt_ms * std::f64::consts::LN_2 / 60.0).exp();
            let before = self.screen_to_anchor(self.zoom_anchor_screen, vp);
            self.scale += (self.target_scale - self.scale) * alpha;
            let after = self.screen_to_anchor(self.zoom_anchor_screen, vp);
            self.offset += before - after;
            self.reanchor_if_needed(world, vp);
            self.clamp_to_content(world);
            moved = true;
        }

        // Leaf overshoot return (300 ms ease)
        if let Some(mut ov) = self.overshoot_back.take() {
            ov.elapsed_ms += dt_ms;
            let t = (ov.elapsed_ms / ov.duration_ms).clamp(0.0, 1.0);
            let s = ov.start_scale + (ov.target_scale - ov.start_scale) * ease(t);
            let before = self.screen_to_anchor(self.zoom_anchor_screen, vp);
            self.scale = s;
            self.target_scale = s;
            let after = self.screen_to_anchor(self.zoom_anchor_screen, vp);
            self.offset += before - after;
            self.reanchor_if_needed(world, vp);
            self.clamp_to_content(world);
            moved = true;
            if t < 1.0 {
                self.overshoot_back = Some(ov);
            }
        }

        // Drag inertia: v *= exp(-dt / 325 ms), stop below 0.02 px/ms (Section 9.1)
        let speed = self.inertia_vel.length();
        if speed >= 0.02 {
            let step = self.inertia_vel * dt_ms;
            self.offset -= step / self.scale;
            self.inertia_vel *= (-dt_ms / 325.0).exp();
            self.reanchor_if_needed(world, vp);
            self.clamp_to_content(world);
            moved = true;
        } else if speed > 0.0 {
            self.inertia_vel = DVec2::ZERO;
        }

        moved
    }

    pub fn effective_zoom_ratio(&self, world: &World, vp: Viewport) -> f64 {
        let base = Self::start_scale(vp);
        let depth_mul = 6.0_f64.powi(0); // anchor coordinates keep same unit, so scale / base is true zoom!
        let _ = world;
        (self.scale / base) * depth_mul
    }

    pub fn depth_level(&self, world: &World, vp: Viewport) -> f64 {
        let ratio = self.effective_zoom_ratio(world, vp).max(1.0);
        let _ = world;
        (ratio.ln() / 6.0_f64.ln()).max(0.0) + (self.loop_count.saturating_sub(1) as f64) * 2.0
    }
}

fn compute_vwn_params(w0: f64, w1: f64, u1: f64, rho: f64) -> (f64, f64, f64) {
    let rho2 = rho * rho;
    let rho4 = rho2 * rho2;
    if u1 < 1e-4 {
        let s = (w1 / w0).ln().abs() / rho;
        return (s, 0.0, 0.0);
    }
    let b0 = (w1 * w1 - w0 * w0 + rho4 * u1 * u1) / (2.0 * w0 * rho2 * u1);
    let b1 = (w1 * w1 - w0 * w0 - rho4 * u1 * u1) / (2.0 * w1 * rho2 * u1);
    let r0 = ((b0 * b0 + 1.0).sqrt() - b0).ln();
    let r1 = ((b1 * b1 + 1.0).sqrt() - b1).ln();
    let s = (r1 - r0) / rho;
    (s.abs(), r0, u1)
}

fn eval_vwn(fl: &Flight, t: f64) -> (DVec2, f64) {
    if fl.s_total < 1e-6 {
        return (fl.end_pos, fl.end_w);
    }
    if fl.u1 < 1e-4 {
        let w = fl.start_w * (fl.end_w / fl.start_w).powf(t);
        return (fl.end_pos, w);
    }
    let s = t * fl.s_total;
    let rho = fl.rho;
    let rho2 = rho * rho;
    let cosh_r0 = fl.r0.cosh();
    let sinh_r0 = fl.r0.sinh();
    let u = (fl.start_w / rho2) * (cosh_r0 * (rho * s + fl.r0).tanh() - sinh_r0);
    let w = fl.start_w * cosh_r0 / (rho * s + fl.r0).cosh();
    let dir = (fl.end_pos - fl.start_pos) / fl.u1;
    let pos = fl.start_pos + dir * u.clamp(0.0, fl.u1);
    (pos, w)
}
