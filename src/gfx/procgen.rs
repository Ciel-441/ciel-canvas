//! Meshes built in code at start-up: the Salivo blades and the project coins.
//!
//! Vertex `glaze` channel selects the material in `mesh.frag`:
//! 0.0 = body, 0.5 = accent (bezel / carbon blade), 1.0 = face (logo decal).
//! Meshes stand upright facing +Z, origin at the bottom (y = 0), inside a unit sphere.

use super::mesh::ParsedMesh;
use glam::{Vec2, Vec3};

struct Builder {
    pos: Vec<f32>,
    nrm: Vec<f32>,
    tag: Vec<f32>,
    idx: Vec<u16>,
}

impl Builder {
    fn new() -> Self {
        Self { pos: Vec::new(), nrm: Vec::new(), tag: Vec::new(), idx: Vec::new() }
    }

    fn vert(&mut self, p: Vec3, n: Vec3, tag: f32) -> u16 {
        let i = (self.pos.len() / 3) as u16;
        self.pos.extend_from_slice(&[p.x, p.y, p.z]);
        let n = n.normalize_or_zero();
        self.nrm.extend_from_slice(&[n.x, n.y, n.z]);
        self.tag.push(tag);
        i
    }

    fn tri(&mut self, a: u16, b: u16, c: u16) {
        self.idx.extend_from_slice(&[a, b, c]);
    }

    /// Flat-shaded quad a-b-c-d (counter-clockwise seen from outside).
    fn quad_flat(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, tag: f32) {
        let n = (b - a).cross(d - a).normalize_or_zero();
        let n = if n == Vec3::ZERO { (c - b).cross(a - b).normalize_or_zero() } else { n };
        let i = self.vert(a, n, tag);
        let j = self.vert(b, n, tag);
        let k = self.vert(c, n, tag);
        let l = self.vert(d, n, tag);
        self.tri(i, j, k);
        self.tri(i, k, l);
    }

    fn finish(mut self, shift_y: f32) -> ParsedMesh {
        let mut min_y = f32::MAX;
        let mut max_y = f32::MIN;
        for i in 0..self.pos.len() / 3 {
            self.pos[i * 3 + 1] += shift_y;
            min_y = min_y.min(self.pos[i * 3 + 1]);
            max_y = max_y.max(self.pos[i * 3 + 1]);
        }
        ParsedMesh {
            positions: self.pos,
            normals: self.nrm,
            glaze: self.tag,
            indices: self.idx,
            center_y: 0.5 * (min_y + max_y),
            min_y,
            max_y,
            frame_opening: None,
        }
    }
}

/// Coin radius in mesh units; `mesh.frag` maps the logo onto the face with the same number.
pub const COIN_R: f32 = 0.86;

/// A thick metal coin with chamfered edges, a raised round bezel and a flat face for the logo.
pub fn coin() -> ParsedMesh {
    let mut b = Builder::new();
    let segs = 72usize;
    let r = COIN_R;
    let t = 0.085; // half thickness
    let c = 0.03; // chamfer
    let face_r = r - 0.075;
    let ring = |a: f32, rad: f32, z: f32| Vec3::new(a.cos() * rad, a.sin() * rad, z);

    for s in 0..segs {
        let a0 = s as f32 / segs as f32 * std::f32::consts::TAU;
        let a1 = (s + 1) as f32 / segs as f32 * std::f32::consts::TAU;
        let (n0, n1) = (Vec3::new(a0.cos(), a0.sin(), 0.0), Vec3::new(a1.cos(), a1.sin(), 0.0));

        // Side wall, smooth around the rim
        let i0 = b.vert(ring(a0, r, -t + c), n0, 0.0);
        let i1 = b.vert(ring(a1, r, -t + c), n1, 0.0);
        let i2 = b.vert(ring(a1, r, t - c), n1, 0.0);
        let i3 = b.vert(ring(a0, r, t - c), n0, 0.0);
        b.tri(i0, i1, i2);
        b.tri(i0, i2, i3);

        // Front and back chamfers
        let f0 = (n0 + Vec3::Z).normalize();
        let f1 = (n1 + Vec3::Z).normalize();
        let j0 = b.vert(ring(a0, r, t - c), f0, 0.0);
        let j1 = b.vert(ring(a1, r, t - c), f1, 0.0);
        let j2 = b.vert(ring(a1, r - c, t), f1, 0.0);
        let j3 = b.vert(ring(a0, r - c, t), f0, 0.0);
        b.tri(j0, j1, j2);
        b.tri(j0, j2, j3);
        let k0 = (n0 - Vec3::Z).normalize();
        let k1 = (n1 - Vec3::Z).normalize();
        let m0 = b.vert(ring(a0, r - c, -t), k0, 0.0);
        let m1 = b.vert(ring(a1, r - c, -t), k1, 0.0);
        let m2 = b.vert(ring(a1, r, -t + c), k1, 0.0);
        let m3 = b.vert(ring(a0, r, -t + c), k0, 0.0);
        b.tri(m0, m1, m2);
        b.tri(m0, m2, m3);

        // Front ring between face and chamfer (body), back disc (body)
        let p0 = b.vert(ring(a0, face_r, t), Vec3::Z, 0.0);
        let p1 = b.vert(ring(a1, face_r, t), Vec3::Z, 0.0);
        let p2 = b.vert(ring(a1, r - c, t), Vec3::Z, 0.0);
        let p3 = b.vert(ring(a0, r - c, t), Vec3::Z, 0.0);
        b.tri(p0, p1, p2);
        b.tri(p0, p2, p3);
        let q = b.vert(Vec3::new(0.0, 0.0, -t), -Vec3::Z, 0.0);
        let q0 = b.vert(ring(a0, r - c, -t), -Vec3::Z, 0.0);
        let q1 = b.vert(ring(a1, r - c, -t), -Vec3::Z, 0.0);
        b.tri(q, q1, q0);

        // Logo face
        let fc = b.vert(Vec3::new(0.0, 0.0, t - 0.004), Vec3::Z, 1.0);
        let fa = b.vert(ring(a0, face_r, t - 0.004), Vec3::Z, 1.0);
        let fb = b.vert(ring(a1, face_r, t - 0.004), Vec3::Z, 1.0);
        b.tri(fc, fa, fb);
    }

    // Bezel: a torus sitting on the face edge
    let major = face_r + 0.012;
    let minor = 0.032;
    let tube = 12usize;
    let base = (b.pos.len() / 3) as u16;
    for s in 0..=segs {
        let a = s as f32 / segs as f32 * std::f32::consts::TAU;
        let dir = Vec3::new(a.cos(), a.sin(), 0.0);
        for k in 0..=tube {
            let v = k as f32 / tube as f32 * std::f32::consts::TAU;
            let n = dir * v.cos() + Vec3::Z * v.sin();
            let p = dir * major + n * minor + Vec3::Z * t;
            b.vert(p, n, 0.5);
        }
    }
    let row = (tube + 1) as u16;
    for s in 0..segs as u16 {
        for k in 0..tube as u16 {
            let a = base + s * row + k;
            let bb = a + row;
            b.tri(a, bb, a + 1);
            b.tri(a + 1, bb, bb + 1);
        }
    }

    b.finish(r)
}

/// Official Salivo mark: two 9-point chevron blades (measured on the 425 x 435 logo),
/// the bottom blade is the top one turned 180 degrees.
const TOP_BLADE: [[f32; 2]; 9] = [
    [162.0, 3.0], [420.0, 3.0], [331.0, 82.0], [185.0, 82.0],
    [88.0, 168.0], [241.0, 302.0], [116.0, 302.0], [18.0, 208.0], [18.0, 130.0],
];

fn signed_area(p: &[Vec2]) -> f32 {
    let mut a = 0.0;
    for i in 0..p.len() {
        let j = (i + 1) % p.len();
        a += p[i].x * p[j].y - p[j].x * p[i].y;
    }
    0.5 * a
}

/// Ear clipping for a simple counter-clockwise polygon.
fn triangulate(p: &[Vec2]) -> Vec<[usize; 3]> {
    let mut idx: Vec<usize> = (0..p.len()).collect();
    let mut out = Vec::new();
    let cross = |o: Vec2, a: Vec2, b: Vec2| (a - o).perp_dot(b - o);
    let mut guard = 0;
    while idx.len() > 3 && guard < 1000 {
        guard += 1;
        let n = idx.len();
        let mut clipped = false;
        for i in 0..n {
            let (ia, ib, ic) = (idx[(i + n - 1) % n], idx[i], idx[(i + 1) % n]);
            let (a, bb, c) = (p[ia], p[ib], p[ic]);
            if cross(a, bb, c) <= 1e-7 {
                continue;
            }
            let inside = idx.iter().any(|&k| {
                if k == ia || k == ib || k == ic {
                    return false;
                }
                let q = p[k];
                cross(a, bb, q) >= 0.0 && cross(bb, c, q) >= 0.0 && cross(c, a, q) >= 0.0
            });
            if inside {
                continue;
            }
            out.push([ia, ib, ic]);
            idx.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

/// Move each vertex of a counter-clockwise polygon inward by `d` along its mitered bisector.
fn inset(p: &[Vec2], d: f32) -> Vec<Vec2> {
    let n = p.len();
    (0..n)
        .map(|i| {
            let prev = p[(i + n - 1) % n];
            let cur = p[i];
            let next = p[(i + 1) % n];
            let e0 = (cur - prev).normalize();
            let e1 = (next - cur).normalize();
            let n0 = Vec2::new(-e0.y, e0.x);
            let n1 = Vec2::new(-e1.y, e1.x);
            let bis = (n0 + n1).normalize_or_zero();
            let cos = bis.dot(n0).max(0.35);
            cur + bis * (d / cos)
        })
        .collect()
}

/// Extrude a polygon to depth 2h with a chamfer of size `c` on both faces.
fn extrude(b: &mut Builder, outline: &[Vec2], h: f32, c: f32, tag: f32) {
    let inner = inset(outline, c);
    let n = outline.len();
    for i in 0..n {
        let j = (i + 1) % n;
        let (o0, o1, i0, i1) = (outline[i], outline[j], inner[i], inner[j]);
        let v = |p: Vec2, z: f32| Vec3::new(p.x, p.y, z);
        // back chamfer, side, front chamfer
        b.quad_flat(v(i0, -h), v(i1, -h), v(o1, -h + c), v(o0, -h + c), tag);
        b.quad_flat(v(o0, -h + c), v(o1, -h + c), v(o1, h - c), v(o0, h - c), tag);
        b.quad_flat(v(o0, h - c), v(o1, h - c), v(i1, h), v(i0, h), tag);
    }
    for [a, bb, cc] in triangulate(&inner) {
        let fa = b.vert(Vec3::new(inner[a].x, inner[a].y, h), Vec3::Z, tag);
        let fb = b.vert(Vec3::new(inner[bb].x, inner[bb].y, h), Vec3::Z, tag);
        let fc = b.vert(Vec3::new(inner[cc].x, inner[cc].y, h), Vec3::Z, tag);
        b.tri(fa, fb, fc);
        let ka = b.vert(Vec3::new(inner[a].x, inner[a].y, -h), -Vec3::Z, tag);
        let kb = b.vert(Vec3::new(inner[bb].x, inner[bb].y, -h), -Vec3::Z, tag);
        let kc = b.vert(Vec3::new(inner[cc].x, inner[cc].y, -h), -Vec3::Z, tag);
        b.tri(ka, kc, kb);
    }
}

/// The Salivo mark as two solid blades: top blade = body (crimson), bottom = accent (carbon).
pub fn salivo_blades() -> ParsedMesh {
    let to_local = |x: f32, y: f32| Vec2::new(x - 212.5, -(y - 217.5));
    let mut top: Vec<Vec2> = TOP_BLADE.iter().map(|p| to_local(p[0], p[1])).collect();
    let mut bot: Vec<Vec2> = TOP_BLADE.iter().map(|p| to_local(425.0 - p[0], 435.0 - p[1])).collect();
    // Fit the mark (with its thickness) inside radius 0.86
    let reach = top.iter().chain(bot.iter()).map(|p| p.length()).fold(0.0_f32, f32::max);
    let s = 0.84 / reach;
    for p in top.iter_mut().chain(bot.iter_mut()) {
        *p *= s;
    }
    if signed_area(&top) < 0.0 {
        top.reverse();
    }
    if signed_area(&bot) < 0.0 {
        bot.reverse();
    }
    let mut b = Builder::new();
    let h = 0.11;
    let c = 0.03;
    extrude(&mut b, &top, h, c, 0.0);
    extrude(&mut b, &bot, h, c, 0.5);
    let shift = -bot.iter().chain(top.iter()).map(|p| p.y).fold(f32::MAX, f32::min);
    b.finish(shift)
}

/// Code brackets `</>` as three chamfered 3D bars: `<` and `>` = body (sky), `/` = accent.
pub fn skills_brackets() -> ParsedMesh {
    let mut left = vec![
        Vec2::new(-0.36, 0.56),
        Vec2::new(-0.96, 0.0),
        Vec2::new(-0.36, -0.56),
        Vec2::new(-0.25, -0.44),
        Vec2::new(-0.714, 0.0),
        Vec2::new(-0.25, 0.44),
    ];
    let mut right = vec![
        Vec2::new(0.36, 0.56),
        Vec2::new(0.25, 0.44),
        Vec2::new(0.714, 0.0),
        Vec2::new(0.25, -0.44),
        Vec2::new(0.36, -0.56),
        Vec2::new(0.96, 0.0),
    ];
    let mut slash = vec![
        Vec2::new(0.1116, 0.6440),
        Vec2::new(-0.2684, -0.5960),
        Vec2::new(-0.1116, -0.6440),
        Vec2::new(0.2684, 0.5960),
    ];

    let reach = left
        .iter()
        .chain(right.iter())
        .chain(slash.iter())
        .map(|p| p.length())
        .fold(0.0_f32, f32::max);
    let s = 0.84 / reach;
    for p in left.iter_mut().chain(right.iter_mut()).chain(slash.iter_mut()) {
        *p *= s;
    }
    for poly in [&mut left, &mut right, &mut slash] {
        if signed_area(poly) < 0.0 {
            poly.reverse();
        }
    }

    let mut b = Builder::new();
    let h = 0.105;
    let c = 0.026;
    extrude(&mut b, &left, h, c, 0.0);
    extrude(&mut b, &right, h, c, 0.0);
    extrude(&mut b, &slash, h, c, 0.5);
    let shift = -left
        .iter()
        .chain(right.iter())
        .chain(slash.iter())
        .map(|p| p.y)
        .fold(f32::MAX, f32::min);
    b.finish(shift)
}
