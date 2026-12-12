use crate::camera::{Camera, Viewport};
use crate::world::{NodeId, World};
use glam::DVec2;
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GestureMode {
    Idle,
    PressedNode {
        node_id: NodeId,
        start_px: DVec2,
        start_ms: f64,
    },
    Panning {
        start_px: DVec2,
        last_px: DVec2,
    },
    TouchPinch {
        last_dist: f64,
        last_mid: DVec2,
    },
    SheetDragging {
        start_y: f64,
        last_y: f64,
        last_ms: f64,
        vel_y: f64,
    },
}

pub struct InputState {
    pub mode: GestureMode,
    pub pointer_px: DVec2,
    pub pointer_inside: bool,
    pub hovered_node: Option<NodeId>,
    pub hover_rest_ms: f64,
    pub last_nav_activity_ms: f64,
    pub nav_activity_pending_focus: bool,
    pub sheet_drag_offset_y: f64,
    vel_samples: VecDeque<(f64, DVec2)>,
    last_click_ms: f64,
    last_click_px: DVec2,
}

impl InputState {
    pub fn new() -> Self {
        Self {
            mode: GestureMode::Idle,
            pointer_px: DVec2::ZERO,
            pointer_inside: false,
            hovered_node: None,
            hover_rest_ms: 0.0,
            last_nav_activity_ms: 0.0,
            nav_activity_pending_focus: false,
            sheet_drag_offset_y: 0.0,
            vel_samples: VecDeque::with_capacity(16),
            last_click_ms: -10000.0,
            last_click_px: DVec2::ZERO,
        }
    }

    pub fn record_pan_sample(&mut self, now_ms: f64, delta_px: DVec2) {
        self.vel_samples.push_back((now_ms, delta_px));
        while let Some(&(t, _)) = self.vel_samples.front() {
            if now_ms - t > 80.0 {
                self.vel_samples.pop_front();
            } else {
                break;
            }
        }
    }

    /// Average velocity over the last 80 ms in px/ms (Section 9.1).
    pub fn compute_release_velocity(&mut self, now_ms: f64) -> DVec2 {
        while let Some(&(t, _)) = self.vel_samples.front() {
            if now_ms - t > 80.0 {
                self.vel_samples.pop_front();
            } else {
                break;
            }
        }
        if self.vel_samples.is_empty() {
            return DVec2::ZERO;
        }
        let sum: DVec2 = self.vel_samples.iter().map(|(_, d)| *d).sum();
        let oldest = self.vel_samples.front().map(|(t, _)| *t).unwrap_or(now_ms);
        let span = (now_ms - oldest).max(16.0);
        self.vel_samples.clear();
        sum / span
    }

    pub fn is_double_click(&mut self, now_ms: f64, px: DVec2) -> bool {
        let dt = now_ms - self.last_click_ms;
        let dist = (px - self.last_click_px).length();
        self.last_click_ms = now_ms;
        self.last_click_px = px;
        dt < 320.0 && dist < 12.0
    }
}

/// Hit-test visible nodes at current level + focused item's parts (with >= 44px touch target).
pub fn hit_test_nodes(
    world: &World,
    cam: &Camera,
    vp: Viewport,
    screen_px: DVec2,
    focused_node: Option<NodeId>,
    parts_visible: bool,
    is_touch: bool,
) -> Option<NodeId> {
    let min_r = if is_touch { 30.0 } else { 22.0 };

    // Test parts of focused_node first when visible
    if parts_visible {
        if let Some(fid) = focused_node {
            for &cid in &world.node(fid).children {
                let c = world.node(cid);
                let sp = cam.world_to_screen(world, fid, c.local_pos, vp);
                let r = (c.local_radius * cam.scale).max(min_r);
                if (screen_px - sp).length() <= r {
                    return Some(cid);
                }
            }
        }
    }

    // Test focused node's siblings or level-0 objects
    let candidates: &[NodeId] = if let Some(fid) = focused_node {
        let parent = world.node(fid).parent.unwrap_or(0);
        &world.node(parent).children
    } else {
        &world.node(0).children
    };

    for &nid in candidates.iter().rev() {
        let n = world.node(nid);
        let parent = n.parent.unwrap_or(0);
        let sp = cam.world_to_screen(world, parent, n.local_pos, vp);
        let r = (n.local_radius * cam.scale).max(min_r);
        if (screen_px - sp).length() <= r {
            return Some(nid);
        }
    }

    // Also test level-0 nodes if anchored deeper
    if focused_node.is_some() {
        for &nid in world.node(0).children.iter().rev() {
            let n = world.node(nid);
            let sp = cam.world_to_screen(world, 0, n.local_pos, vp);
            let r = (n.local_radius * cam.scale).max(min_r);
            if (screen_px - sp).length() <= r {
                return Some(nid);
            }
        }
    }

    None
}

/// Magnetic focus check after 140 ms with no wheel/pinch/drag (Section 9.2).
pub fn find_magnetic_target(
    world: &World,
    cam: &Camera,
    vp: Viewport,
    focused_node: Option<NodeId>,
) -> Option<NodeId> {
    let shorter = vp.width.min(vp.height);
    let center = vp.center();
    let max_center_dist = shorter * 0.30;

    // Candidate pool: children of current anchor, plus children of focused_node, plus root children
    let mut pool: Vec<NodeId> = Vec::new();
    pool.extend_from_slice(&world.node(cam.anchor).children);
    if let Some(fid) = focused_node {
        pool.extend_from_slice(&world.node(fid).children);
    }
    pool.extend_from_slice(&world.node(0).children);

    let mut best: Option<(NodeId, f64)> = None;
    for nid in pool {
        if Some(nid) == focused_node {
            continue;
        }
        let n = world.node(nid);
        let parent = n.parent.unwrap_or(0);
        let sp = cam.world_to_screen(world, parent, n.local_pos, vp);
        let r_px = n.local_radius * cam.scale;
        let box_size = 2.0 * r_px;
        // Wheel and pinch zoom keep the item under the pointer, not under the center:
        // an item that holds the zoom point counts as centered.
        let under_zoom_point = (cam.zoom_anchor_screen - sp).length() <= r_px;
        let dist = if under_zoom_point { 0.0 } else { (sp - center).length() };
        if box_size >= shorter * 0.52 && dist <= max_center_dist {
            if best.map(|(_, bd)| dist < bd).unwrap_or(true) {
                best = Some((nid, dist));
            }
        }
    }
    best.map(|(id, _)| id)
}
