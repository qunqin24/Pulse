//! A coat's mesh, as the original's `buildMesh` makes it in the script, cut
//! down to what a ring's few dozen pixels can show.
use std::collections::HashMap;

/// What the script's `mesh` returns, copied out of it.
pub struct Raw {
    /// Position and normal, six numbers a vertex.
    pub vertices: Vec<f32>,
    /// The coarse surface's triangles.
    pub indices: Vec<u32>,
    /// Position, normal and two random numbers a root, pass by pass.
    pub roots: Vec<f32>,
    /// minX, minY, maxX, maxY of the figure.
    pub bounds: [f64; 4],
    pub half_depth: f64,
    pub eye_z: [f64; 2],
}

/// The mesh stores its roots in this many passes (`ROOT_PASSES`).
pub const ROOT_PASSES: usize = 8;
/// Room around the body for the pile, viewBox units (`PILE_REACH`).
const PILE_REACH: f64 = 4.0;

pub struct Mesh {
    pub vertices: Vec<[f32; 6]>,
    pub triangles: Vec<[u32; 3]>,
    pub roots: Vec<[f32; 8]>,
    pub centre: [f32; 2],
    pub extent: [f32; 3],
    /// Half the side of the square an image of it covers, viewBox units.
    pub radius: f64,
    pub eye_z: [f32; 2],
}

/// `rootsIn`: how many of `total` roots the first `passes` passes hold.
fn roots_in(total: usize, passes: usize) -> usize {
    (0..passes)
        .map(|pass| (total + ROOT_PASSES - 1).saturating_sub(pass) / ROOT_PASSES)
        .sum()
}

/// Merges the vertices that fall into one cube of side `cell` and face much
/// the same way. The original draws hundreds of pixels across and needs its
/// tens of thousands of triangles; a ring would put dozens under each pixel.
fn decimate(vertices: &[f32], indices: &[u32], cell: f32) -> (Vec<[f32; 6]>, Vec<[u32; 3]>) {
    let mut clusters: HashMap<(i32, i32, i32, u8), u32> = HashMap::new();
    let mut sums: Vec<([f32; 6], f32)> = Vec::new();
    let mut moved = vec![u32::MAX; vertices.len() / 6];
    let mut triangles = Vec::new();
    for corner in indices.chunks_exact(3) {
        let mut triangle = [0u32; 3];
        for (slot, &index) in triangle.iter_mut().zip(corner) {
            let Some(vertex) = vertices.get(index as usize * 6..index as usize * 6 + 6) else {
                return (Vec::new(), Vec::new());
            };
            let known = &mut moved[index as usize];
            if *known == u32::MAX {
                let at = |axis: usize| (vertex[axis] / cell).floor() as i32;
                let normal = &vertex[3..6];
                let axis = (0..3)
                    .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
                    .unwrap_or(2);
                let side = (axis * 2) as u8 + u8::from(normal[axis] < 0.0);
                *known = *clusters
                    .entry((at(0), at(1), at(2), side))
                    .or_insert_with(|| {
                        sums.push(([0.0; 6], 0.0));
                        sums.len() as u32 - 1
                    });
                let (sum, count) = &mut sums[*known as usize];
                for (total, value) in sum.iter_mut().zip(vertex) {
                    *total += value;
                }
                *count += 1.0;
            }
            *slot = *known;
        }
        if triangle[0] != triangle[1] && triangle[1] != triangle[2] && triangle[0] != triangle[2] {
            triangles.push(triangle);
        }
    }
    triangles.sort_unstable();
    triangles.dedup();
    let vertices = sums
        .into_iter()
        .map(|(sum, count)| sum.map(|value| value / count))
        .collect();
    (vertices, triangles)
}

/// How finely a mesh is cut for `scale` pixels a viewBox unit: about a pixel,
/// and no coarser than the eyes' sockets can take.
pub fn cell(scale: f64) -> f64 {
    (1.0 / scale).clamp(1.2, 3.0)
}

impl Mesh {
    /// Cut to `cell` viewBox units, with the roots of the first `passes`
    /// passes.
    pub fn new(raw: &Raw, cell: f64, passes: usize) -> Option<Self> {
        let [min_x, min_y, max_x, max_y] = raw.bounds;
        let (rx, ry, rz) = ((max_x - min_x) / 2.0, (max_y - min_y) / 2.0, raw.half_depth);
        if ![rx, ry, rz]
            .iter()
            .all(|side| side.is_finite() && *side > 0.0)
        {
            return None;
        }
        let (vertices, triangles) = decimate(&raw.vertices, &raw.indices, cell as f32);
        if triangles.is_empty() {
            return None;
        }
        let kept = roots_in(raw.roots.len() / 8, passes.min(ROOT_PASSES));
        let roots = raw
            .roots
            .chunks_exact(8)
            .take(kept)
            .map(|root| std::array::from_fn(|at| root[at]))
            .collect();
        Some(Self {
            vertices,
            triangles,
            roots,
            centre: [(min_x + rx) as f32, (min_y + ry) as f32],
            extent: [rx as f32, ry as f32, rz as f32],
            radius: ((rx * rx + ry * ry + rz * rz).sqrt() + PILE_REACH).ceil(),
            eye_z: [raw.eye_z[0] as f32, raw.eye_z[1] as f32],
        })
    }
}
