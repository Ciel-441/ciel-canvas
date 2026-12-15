use crate::content::{ArchData, CalloutData, ConfirmNote, FactData, LinkData, PartData, ScreenshotData, SiteContent};
use glam::DVec2;

pub type NodeId = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectKind {
    Root,
    About,
    Salivo,
    Kiln,
    Skills,
    Csotic,
    Ingrassia,
    Uip,
    Frame,
    Part,
}

#[derive(Debug, Clone)]
pub struct WorldNode {
    pub id: NodeId,
    pub slug: String,
    pub label: String,
    pub category: String,
    pub eyebrow: String,
    pub title: String,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub depth: u32,
    pub sibling_index: usize,
    pub sibling_count: usize,
    /// Position in parent's local coordinate frame.
    pub local_pos: DVec2,
    /// Radius in parent's local coordinate frame.
    pub local_radius: f64,
    pub desktop_pos: DVec2,
    pub desktop_radius: f64,
    /// Mesh filename (or part shape).
    pub mesh_name: String,
    pub shape_index: String,
    pub kind: ObjectKind,
    pub body: Vec<String>,
    pub confirm_notes: Vec<ConfirmNote>,
    pub facts: Vec<FactData>,
    pub links: Vec<LinkData>,
    pub screenshots: Vec<ScreenshotData>,
    pub callouts: Vec<CalloutData>,
    pub architecture: Option<ArchData>,
}

#[derive(Debug, Clone)]
pub struct Connection {
    pub from: NodeId,
    pub to: NodeId,
    pub label: String,
    #[allow(dead_code)]
    pub control_offset_y: f64,
}

pub struct World {
    pub name: String,
    pub tagline: String,
    pub name_pos: DVec2,
    pub nodes: Vec<WorldNode>,
    pub connections: Vec<Connection>,
}

impl World {
    pub fn from_content(content: &SiteContent) -> Self {
        let mut nodes = Vec::new();
        // Root node (id = 0)
        nodes.push(WorldNode {
            id: 0,
            slug: String::new(),
            label: content.name.clone(),
            category: String::new(),
            eyebrow: String::new(),
            title: content.name.clone(),
            parent: None,
            children: Vec::new(),
            depth: 0,
            sibling_index: 0,
            sibling_count: 1,
            local_pos: DVec2::ZERO,
            local_radius: 820.0,
            desktop_pos: DVec2::ZERO,
            desktop_radius: 820.0,
            mesh_name: String::new(),
            shape_index: String::new(),
            kind: ObjectKind::Root,
            body: Vec::new(),
            confirm_notes: Vec::new(),
            facts: Vec::new(),
            links: Vec::new(),
            screenshots: Vec::new(),
            callouts: Vec::new(),
            architecture: None,
        });

        let top_count = content.items.len();
        for (idx, item) in content.items.iter().enumerate() {
            let kind = match item.id.as_str() {
                "about" => ObjectKind::About,
                "salivo" => ObjectKind::Salivo,
                "kiln" => ObjectKind::Kiln,
                "skills" => ObjectKind::Skills,
                "csotic" => ObjectKind::Csotic,
                "ingrassia" => ObjectKind::Ingrassia,
                "uip" => ObjectKind::Uip,
                "frame" => ObjectKind::Frame,
                _ => ObjectKind::Part,
            };
            let node_id = nodes.len();
            nodes.push(WorldNode {
                id: node_id,
                slug: item.id.clone(),
                label: item.label.clone(),
                category: item.category.clone(),
                eyebrow: item.eyebrow.clone(),
                title: item.title.clone(),
                parent: Some(0),
                children: Vec::new(),
                depth: 1,
                sibling_index: idx,
                sibling_count: top_count,
                local_pos: DVec2::new(item.x, item.y),
                local_radius: item.radius,
                desktop_pos: DVec2::new(item.x, item.y),
                desktop_radius: item.radius,
                mesh_name: item.mesh.clone(),
                shape_index: String::new(),
                kind,
                body: item.body.clone(),
                confirm_notes: item
                    .confirm_note
                    .iter()
                    .map(|t| ConfirmNote {
                        text: t.clone(),
                        confirm: true,
                    })
                    .collect(),
                facts: item.facts.clone(),
                links: item.links.clone(),
                screenshots: item.screenshots.clone(),
                callouts: item.callouts.clone(),
                architecture: item.architecture.clone(),
            });
            nodes[0].children.push(node_id);

            let parts_count = item.parts.len();
            for (p_idx, part) in item.parts.iter().enumerate() {
                add_part_recursive(&mut nodes, node_id, item.radius, part, p_idx, parts_count, 2);
            }
        }

        let mut connections = Vec::new();
        for c in &content.connections {
            let from = nodes.iter().find(|n| n.slug == c.from).map(|n| n.id);
            let to = nodes.iter().find(|n| n.slug == c.to).map(|n| n.id);
            if let (Some(f), Some(t)) = (from, to) {
                connections.push(Connection {
                    from: f,
                    to: t,
                    label: c.label.clone(),
                    control_offset_y: c.control_offset_y,
                });
            }
        }

        Self {
            name: content.name.clone(),
            tagline: content.tagline.clone(),
            name_pos: DVec2::new(0.0, -70.0),
            nodes,
            connections,
        }
    }

    pub fn node(&self, id: NodeId) -> &WorldNode {
        &self.nodes[id]
    }

    pub fn find_by_slug(&self, slug: &str) -> Option<NodeId> {
        let clean = slug.trim_matches('/');
        if clean.is_empty() {
            return Some(0);
        }
        self.nodes.iter().find(|n| n.slug == clean).map(|n| n.id)
    }

    /// Breadcrumb chain from root down to `id` (excluding root).
    pub fn path_to(&self, id: NodeId) -> Vec<NodeId> {
        let mut chain = Vec::new();
        let mut cur = Some(id);
        while let Some(n) = cur {
            if n == 0 {
                break;
            }
            chain.push(n);
            cur = self.nodes[n].parent;
        }
        chain.reverse();
        chain
    }

    /// Returns true if `ancestor` is an ancestor of `node` (or equal).
    pub fn is_ancestor(&self, ancestor: NodeId, mut node: NodeId) -> bool {
        loop {
            if node == ancestor {
                return true;
            }
            match self.nodes[node].parent {
                Some(p) => node = p,
                None => return false,
            }
        }
    }

    pub fn relayout_for_viewport(&mut self, is_phone: bool) {
        if is_phone {
            self.name_pos = DVec2::new(0.0, PHONE_NAME_Y);
            for n in &mut self.nodes {
                if n.depth != 1 {
                    continue;
                }
                let (x, y, r) = match n.slug.as_str() {
                    "about" => (0.0, PHONE_ABOUT_Y, 60.0),
                    "salivo" => (-PHONE_COL_X, PHONE_ROW_Y[0], PHONE_RADIUS),
                    "csotic" => (PHONE_COL_X, PHONE_ROW_Y[0], PHONE_RADIUS),
                    "kiln" => (-PHONE_COL_X, PHONE_ROW_Y[1], PHONE_RADIUS),
                    "ingrassia" => (PHONE_COL_X, PHONE_ROW_Y[1], PHONE_RADIUS),
                    "skills" => (-PHONE_COL_X, PHONE_ROW_Y[2], PHONE_RADIUS),
                    "uip" => (PHONE_COL_X, PHONE_ROW_Y[2], PHONE_RADIUS),
                    "frame" => (0.0, PHONE_FRAME_Y, PHONE_RADIUS),
                    _ => continue,
                };
                n.local_pos = DVec2::new(x, y);
                n.local_radius = r;
            }
        } else {
            self.name_pos = DVec2::new(0.0, -70.0);
            for n in &mut self.nodes {
                if n.depth == 1 {
                    n.local_pos = n.desktop_pos;
                    n.local_radius = n.desktop_radius;
                }
            }
        }
        // Parts follow their parent's current radius; node ids are depth-first, so parents come first.
        for id in 0..self.nodes.len() {
            if self.nodes[id].depth < 2 {
                continue;
            }
            let parent_radius = self.nodes[self.nodes[id].parent.unwrap_or(0)].local_radius;
            let (pos, radius) = part_layout(is_phone, self.nodes[id].sibling_index, self.nodes[id].sibling_count, parent_radius);
            self.nodes[id].local_pos = pos;
            self.nodes[id].local_radius = radius;
        }
    }

    pub fn common_ancestor(&self, mut a: NodeId, mut b: NodeId) -> NodeId {
        while self.nodes[a].depth > self.nodes[b].depth {
            a = self.nodes[a].parent.unwrap_or(0);
        }
        while self.nodes[b].depth > self.nodes[a].depth {
            b = self.nodes[b].parent.unwrap_or(0);
        }
        while a != b {
            a = self.nodes[a].parent.unwrap_or(0);
            b = self.nodes[b].parent.unwrap_or(0);
        }
        a
    }
}

fn add_part_recursive(
    nodes: &mut Vec<WorldNode>,
    parent_id: NodeId,
    parent_radius: f64,
    part: &PartData,
    idx: usize,
    count: usize,
    depth: u32,
) {
    let (local_pos, child_radius) = part_layout(false, idx, count, parent_radius);

    let mesh_name = "coin".to_string();

    let node_id = nodes.len();
    nodes.push(WorldNode {
        id: node_id,
        slug: part.id.clone(),
        label: part.label.clone(),
        category: String::new(),
        eyebrow: part.eyebrow.clone(),
        title: part.title.clone(),
        parent: Some(parent_id),
        children: Vec::new(),
        depth,
        sibling_index: idx,
        sibling_count: count,
        local_pos,
        local_radius: child_radius,
        desktop_pos: local_pos,
        desktop_radius: child_radius,
        mesh_name,
        shape_index: part.index.clone(),
        kind: ObjectKind::Part,
        body: part.body.clone(),
        confirm_notes: part.confirm_notes.clone(),
        facts: part.facts.clone(),
        links: part.links.clone(),
        screenshots: part.screenshots.clone(),
        callouts: Vec::new(),
        architecture: None,
    });
    nodes[parent_id].children.push(node_id);

    let sub_count = part.parts.len();
    for (s_idx, sub) in part.parts.iter().enumerate() {
        add_part_recursive(nodes, node_id, child_radius, sub, s_idx, sub_count, depth + 1);
    }
}

/// Phone constellation (world units): name, About, two columns of three, then the Frame.
pub const PHONE_NAME_Y: f64 = -395.0;
pub const PHONE_ABOUT_Y: f64 = -600.0;
pub const PHONE_COL_X: f64 = 148.0;
pub const PHONE_RADIUS: f64 = 56.0;
/// Row centers; the spacing leaves room for a two line label under each icon at phone scale.
pub const PHONE_ROW_Y: [f64; 3] = [-20.0, 202.0, 424.0];
pub const PHONE_FRAME_Y: f64 = 646.0;

/// Local position and radius of part `idx` of `count` around a parent of radius `parent_radius`.
/// Desktop: a shallow arc left of the object. Phone: two columns beside it, 01 left, 02 right and so on,
/// so every coin stays inside the screen width and above the bottom sheet.
pub fn part_layout(is_phone: bool, idx: usize, count: usize, parent_radius: f64) -> (DVec2, f64) {
    let child_radius = parent_radius / 7.2;
    if is_phone {
        let rows = count.div_ceil(2);
        let spacing = if rows > 1 { (0.52 * parent_radius).min(1.44 * parent_radius / (rows - 1) as f64) } else { 0.0 };
        let x = if idx % 2 == 0 { -1.24 } else { 1.24 } * parent_radius;
        let y = ((idx / 2) as f64 - (rows as f64 - 1.0) * 0.5) * spacing;
        return (DVec2::new(x, y), child_radius);
    }
    // The arc keeps the parts clear of the focused sculpture (Section 6.4).
    let arc_radius = parent_radius * 1.48;
    let spread = if count <= 1 { 0.0 } else { (idx as f64 / (count - 1) as f64) * 2.0 - 1.0 };
    let max_half_angle = 0.56; // ~32 deg shallow arc on left side
    let angle = std::f64::consts::PI - spread * max_half_angle;
    (DVec2::new(arc_radius * angle.cos(), arc_radius * angle.sin()), child_radius)
}
