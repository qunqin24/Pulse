//! The shaders' textures, made as the original makes them (`renderer.js` and
//! `socket.js`; `FluffyTextures.swift`). The original draws two of them on a
//! browser canvas, so those are drawn here by hand.
use crate::geometry::outline;

/// Pixels a side of an eye's distance tile (`SOCKET_TILE`).
pub const TILE: usize = 96;
/// How far around an eye the coat is pressed down, viewBox units, and the
/// range of the distance field (`SOCKET_PAD`).
pub const SOCKET_PAD: f32 = 3.8;
const FIBRE_SIDE: usize = 128;
const ROOT_SIDE: usize = 64;

/// The original's seeded generator, so a coat is the same every launch.
struct Random(u32);

impl Random {
    fn step(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0
    }

    fn next(&mut self) -> f64 {
        f64::from(self.step()) / 4_294_967_296.0
    }
}

/// A repeating texture in two or three dimensions, with its halved copies.
pub struct Levels {
    levels: Vec<(usize, Vec<f32>)>,
}

impl Levels {
    fn new(side: usize, texels: Vec<f32>, deep: bool) -> Self {
        let mut levels = vec![(side, texels)];
        let mut side = side;
        while side > 1 {
            let half = side / 2;
            let depth = if deep { half } else { 1 };
            let from = &levels[levels.len() - 1].1;
            let mut next = Vec::with_capacity(half * half * depth);
            for z in 0..depth {
                for y in 0..half {
                    for x in 0..half {
                        let mut sum = 0.0;
                        let layers = if deep { 2 } else { 1 };
                        for dz in 0..layers {
                            for dy in 0..2 {
                                for dx in 0..2 {
                                    let (x, y, z) = (2 * x + dx, 2 * y + dy, 2 * z + dz);
                                    sum += from[(z * side + y) * side + x];
                                }
                            }
                        }
                        next.push(sum / (4 * layers) as f32);
                    }
                }
            }
            levels.push((half, next));
            side = half;
        }
        Self { levels }
    }

    /// The level whose texels are nearest the size of a pixel's footprint,
    /// given in texels of the full texture.
    pub fn level(&self, footprint: f64) -> usize {
        (footprint.max(1.0).log2().round() as usize).min(self.levels.len() - 1)
    }

    /// Linear, repeating; `u` and `v` count textures, not texels.
    pub fn flat(&self, level: usize, u: f32, v: f32) -> f32 {
        let (side, texels) = &self.levels[level];
        let (x0, x1, fx) = wrap(u, *side);
        let (y0, y1, fy) = wrap(v, *side);
        let row = |y: usize| mix(texels[y * side + x0], texels[y * side + x1], fx);
        mix(row(y0), row(y1), fy)
    }

    pub fn deep(&self, level: usize, at: [f32; 3]) -> f32 {
        let (side, texels) = &self.levels[level];
        let (x0, x1, fx) = wrap(at[0], *side);
        let (y0, y1, fy) = wrap(at[1], *side);
        let (z0, z1, fz) = wrap(at[2], *side);
        let row = |y: usize, z: usize| {
            let start = (z * side + y) * side;
            mix(texels[start + x0], texels[start + x1], fx)
        };
        mix(
            mix(row(y0, z0), row(y1, z0), fy),
            mix(row(y0, z1), row(y1, z1), fy),
            fz,
        )
    }
}

/// The two texels about a coordinate and how far between them it is. The side
/// is a power of two.
fn wrap(at: f32, side: usize) -> (usize, usize, f32) {
    let texel = at * side as f32 - 0.5;
    let floor = texel.floor();
    let first = (floor as i64 & (side as i64 - 1)) as usize;
    (first, (first + 1) & (side - 1), texel - floor)
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn segment_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - dx * t).hypot(p[1] - a[1] - dy * t)
}

/// `fiberTile`: a tileable square of short curved fibres, for the compressed
/// pile around the eye sockets.
pub fn fibres() -> Levels {
    let side = FIBRE_SIDE as f64;
    let mut pixels = vec![f64::from(0x25) / 255.0; FIBRE_SIDE * FIBRE_SIDE];
    let mut random = Random(9213);
    for _ in 0..1400 {
        let (x, y) = (random.next() * side, random.next() * side);
        let angle = 2.4 * (y * std::f64::consts::PI / 32.0).sin()
            + 1.4 * (x * std::f64::consts::PI / 32.0).cos()
            + (random.next() - 0.5) * 3.3;
        let (dx, dy) = (angle.cos(), angle.sin());
        let length = 3.0 + random.next() * 8.0;
        let curl = (random.next() - 0.5) * length;
        let grey = (55.0 + 200.0 * random.next()).round() / 255.0;
        let half = (0.8 + random.next() * 1.5) / 2.0;
        let end = [x + dx * length, y + dy * length];
        let control = [
            x + dx * length * 0.5 - dy * curl,
            y + dy * length * 0.5 + dx * curl,
        ];
        let points: [[f64; 2]; 7] = std::array::from_fn(|step| {
            let t = step as f64 / 6.0;
            let u = 1.0 - t;
            std::array::from_fn(|axis| {
                u * u * [x, y][axis] + 2.0 * u * t * control[axis] + t * t * end[axis]
            })
        });
        let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
        for point in points {
            for axis in 0..2 {
                low[axis] = low[axis].min(point[axis] - half - 1.0);
                high[axis] = high[axis].max(point[axis] + half + 1.0);
            }
        }
        // Past an edge a fibre comes back in at the other, so the tile wraps.
        for py in low[1].floor() as i64..=high[1].ceil() as i64 {
            for px in low[0].floor() as i64..=high[0].ceil() as i64 {
                let at = [px as f64 + 0.5, py as f64 + 0.5];
                let distance = points
                    .windows(2)
                    .map(|pair| segment_distance(at, pair[0], pair[1]))
                    .fold(f64::MAX, f64::min);
                let cover = (half + 0.5 - distance).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let wrapped = |value: i64| value.rem_euclid(FIBRE_SIDE as i64) as usize;
                    let pixel = &mut pixels[wrapped(py) * FIBRE_SIDE + wrapped(px)];
                    *pixel += (grey - *pixel) * cover;
                }
            }
        }
    }
    let texels = pixels.into_iter().map(|value| value as f32).collect();
    Levels::new(FIBRE_SIDE, texels, false)
}

/// `rootVolume`: random root density in a repeating cube.
pub fn roots() -> Levels {
    let mut random = Random(73021);
    let texels = (0..ROOT_SIDE * ROOT_SIDE * ROOT_SIDE)
        .map(|_| (random.step() >> 24) as f32 / 255.0)
        .collect();
    Levels::new(ROOT_SIDE, texels, true)
}

/// An eye's mark as the original's `EyeMark` gives it, in face coordinates.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(tag = "shape", rename_all = "camelCase")]
pub enum EyeMark {
    Pill {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        radius: f64,
    },
    Arc {
        d: String,
        #[serde(rename = "strokeWidth")]
        stroke_width: f64,
    },
    Path {
        d: String,
    },
}

/// Where an eye's tile sits, as the original's `socketRegion` and
/// `exposedHeight` measure it.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
pub struct Region {
    pub cx: f64,
    pub cy: f64,
    pub w: f64,
    pub h: f64,
    pub span: f64,
    pub exposed: f64,
}

/// How much of each pixel of the tile the mark covers, 0 to 255: the mark
/// centred on the region, `scale` pixels a unit, its height scaled by the
/// region's exposure.
fn coverage(mark: &EyeMark, region: Region) -> Vec<f64> {
    let scale = TILE as f64 / region.span;
    let half = TILE as f64 / 2.0;
    let place = |[x, y]: [f64; 2]| {
        [
            (x - region.cx) * scale + half,
            (y - region.cy) * region.exposed * scale + half,
        ]
    };
    let mut drawn = vec![0.0; TILE * TILE];
    // Every pixel whose middle may be within `reach` pixels of a box.
    let around = |low: [f64; 2], high: [f64; 2], reach: f64, each: &mut dyn FnMut(usize, usize)| {
        let range = |axis: usize| {
            let last = TILE as f64;
            ((low[axis] - reach).floor().clamp(0.0, last) as usize)
                ..((high[axis] + reach).ceil().clamp(0.0, last) as usize)
        };
        for y in range(1) {
            for x in range(0) {
                each(x, y);
            }
        }
    };
    match mark {
        EyeMark::Pill {
            x,
            y,
            width,
            height,
            radius,
        } => {
            let low = place([*x, *y]);
            let high = place([x + width, y + height]);
            let corner = radius.min(width / 2.0).min(height / 2.0).max(0.0);
            let (rx, ry) = (corner * scale, corner * region.exposed * scale);
            around(low, high, 1.0, &mut |px, py| {
                let inner = |at: f64, axis: usize, r: f64| {
                    let middle = (low[axis] + high[axis]) / 2.0;
                    let half = (high[axis] - low[axis]) / 2.0;
                    let offset = (at - middle).abs();
                    (offset - (half - r), offset - half)
                };
                let (dx, ex) = inner(px as f64 + 0.5, 0, rx);
                let (dy, ey) = inner(py as f64 + 0.5, 1, ry);
                let signed = if dx > 0.0 && dy > 0.0 {
                    // The corner, an ellipse once the height is exposed.
                    ((dx / rx.max(1e-6)).hypot(dy / ry.max(1e-6)) - 1.0) * rx.min(ry)
                } else {
                    ex.max(ey)
                };
                drawn[py * TILE + px] = (0.5 - signed).clamp(0.0, 1.0) * 255.0;
            });
        }
        EyeMark::Arc { d, stroke_width } => {
            let width = stroke_width / 2.0 * scale;
            for line in outline(d) {
                for pair in line.windows(2) {
                    let (a, b) = (place(pair[0]), place(pair[1]));
                    let low = [a[0].min(b[0]), a[1].min(b[1])];
                    let high = [a[0].max(b[0]), a[1].max(b[1])];
                    around(low, high, width + 1.0, &mut |px, py| {
                        let at = [px as f64 + 0.5, py as f64 + 0.5];
                        let cover = width + 0.5 - segment_distance(at, a, b);
                        let pixel = &mut drawn[py * TILE + px];
                        *pixel = f64::max(*pixel, cover.clamp(0.0, 1.0) * 255.0);
                    });
                }
            }
        }
        EyeMark::Path { d } => {
            // Four lines across each row of pixels, filled by winding number
            // between the edges they cross.
            const ROWS: usize = 4;
            let lines: Vec<Vec<[f64; 2]>> = outline(d)
                .into_iter()
                .map(|line| line.into_iter().map(place).collect())
                .collect();
            let mut crossings = Vec::new();
            for sub in 0..TILE * ROWS {
                let y = (sub as f64 + 0.5) / ROWS as f64;
                crossings.clear();
                for line in &lines {
                    let next = line.iter().cycle().skip(1);
                    for (a, b) in line.iter().zip(next) {
                        if (a[1] <= y) != (b[1] <= y) {
                            let x = a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                            crossings.push((x, if b[1] > a[1] { 1 } else { -1 }));
                        }
                    }
                }
                crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut winding = 0;
                let mut from = 0.0_f64;
                for &(x, turn) in &crossings {
                    if winding != 0 {
                        let (from, to) = (from.clamp(0.0, TILE as f64), x.clamp(0.0, TILE as f64));
                        for px in from as usize..(to.ceil() as usize).min(TILE) {
                            let cover = to.min(px as f64 + 1.0) - f64::max(from, px as f64);
                            drawn[sub / ROWS * TILE + px] += cover.max(0.0) * 255.0 / ROWS as f64;
                        }
                    }
                    winding += turn;
                    from = x;
                }
            }
        }
    }
    drawn
}

/// `socketTile`: signed distance to the eye's seated contour, in units of
/// twice `SOCKET_PAD` around 0.5 (inside is below).
pub fn socket(mark: &EyeMark, region: Region) -> Vec<f32> {
    const SIZE: usize = TILE;
    let Region { w, h, exposed, .. } = region;
    let scale = SIZE as f64 / region.span;
    let half = SIZE as f64 / 2.0;
    // The surrounding nap hides a little of the top and bottom of the bead.
    let drawn = self::coverage(mark, region);
    // Round out the straight sides of the stadium into a soft bead profile.
    let mut coverage = vec![0u8; SIZE * SIZE];
    let cap = (w / h).min(1.0);
    for y in 0..SIZE {
        let v = ((y as f64 + 0.5 - half) / (scale * h * exposed / 2.0))
            .abs()
            .min(0.9999);
        let cap_y = ((v - 1.0 + cap) / cap).max(0.0);
        let stadium = (1.0 - cap_y * cap_y).sqrt();
        let oval = (1.0 - v.powf(2.2)).powf(1.0 / 2.2);
        let taper = if h > w {
            (oval / stadium).min(1.0)
        } else {
            1.0
        };
        // A slight cant in the seated oval is most visible on an open eye.
        let cant = 0.04 * (1.0 - cap).max(0.0) * (y as f64 + 0.5 - half);
        for x in 0..SIZE {
            let source = (x as f64 + 0.5 - half - cant) / taper + half - 0.5;
            let left = source.floor();
            if !(0.0..(SIZE - 1) as f64).contains(&left) {
                continue;
            }
            let at = y * SIZE + left as usize;
            let value = drawn[at] + (drawn[at + 1] - drawn[at]) * (source - left);
            coverage[y * SIZE + x] = value.round().clamp(0.0, 255.0) as u8;
        }
    }
    // Start on each side of the antialiased boundary, then sweep the distance
    // out both ways. Single precision, as the original's Float32Array.
    let mut distance = vec![SIZE as f32; SIZE * SIZE];
    for i in SIZE + 1..SIZE * SIZE - SIZE - 1 {
        let a = f32::from(coverage[i]) / 255.0;
        let within = a >= 0.5;
        if (a > 0.0 && a < 1.0)
            || [i - 1, i + 1, i - SIZE, i + SIZE]
                .iter()
                .any(|&near| (coverage[near] >= 128) != within)
        {
            distance[i] = (a - 0.5).abs();
        }
    }
    let diagonal = std::f32::consts::SQRT_2;
    for forward in [true, false] {
        for j in 1..SIZE - 1 {
            for k in 1..SIZE - 1 {
                let (i, step, previous) = if forward {
                    let i = j * SIZE + k;
                    (i, i - 1, i - SIZE)
                } else {
                    let i = (SIZE - 1 - j) * SIZE + SIZE - 1 - k;
                    (i, i + 1, i + SIZE)
                };
                let straight = distance[step].min(distance[previous]) + 1.0;
                let slanted = distance[previous - 1].min(distance[previous + 1]) + diagonal;
                distance[i] = distance[i].min(straight.min(slanted));
            }
        }
    }
    (0..SIZE * SIZE)
        .map(|i| {
            let signed = if coverage[i] >= 128 {
                -distance[i]
            } else {
                distance[i]
            };
            (0.5 + signed / scale as f32 / (2.0 * SOCKET_PAD)).clamp(0.0, 1.0)
        })
        .collect()
}
