//! Open Bot Avatar's fluffy shaders (`dist/dom/fluffy/shaders.js`, MIT,
//! Copyright (c) 2026 Dominik Scholz) on the CPU, as `FluffyShaders.swift`
//! has them in Metal: one program for the body with its eyes seated in it,
//! shells of pile lifted off it, and single strands.
//!
//! One thing differs, for the cost: the pile's height is worked out once a
//! vertex and interpolated, not once a pixel. The mesh is cut to triangles of
//! about a pixel, so the two come to the same.
use super::textures::{Levels, SOCKET_PAD, TILE, mix};

pub type Vec3 = [f32; 3];

pub const DYE_RAMP_RANGE: f32 = 2.4;
const FAR: f32 = SOCKET_PAD;

pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn scale(a: Vec3, by: f32) -> Vec3 {
    [a[0] * by, a[1] * by, a[2] * by]
}
fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn normal(a: Vec3) -> Vec3 {
    scale(a, 1.0 / dot(a, a).sqrt().max(1e-6))
}
pub fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// One eye's place, as the uniforms `eyeRegion` and `eyeSize` hold it.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct EyeRegion {
    pub centre: [f32; 2],
    pub span: f32,
    pub depth: f32,
    pub size: [f32; 2],
}

/// Everything about a frame that is the same for every vertex and pixel.
pub struct Uniforms<'a> {
    /// The view's columns.
    pub view: [Vec3; 3],
    pub pivot: Vec3,
    pub extent: Vec3,
    pub eyes: [EyeRegion; 2],
    /// Each eye's distance tile.
    pub tiles: [&'a [f32]; 2],
    pub colour: Vec3,
    pub ink: Vec3,
    pub radius: f32,
    /// The width of the step between coat and bead (`fwidth`).
    pub soft: f32,
    pub ramp: &'a [[f32; 4]],
    pub fibres: &'a Levels,
    pub roots: &'a Levels,
    pub fibre_level: usize,
    pub root_level: usize,
    pub tuft_level: usize,
}

/// Where in an eye's tile a point of the surface falls.
#[derive(Clone, Copy)]
struct Socket {
    distance: f32,
    eye: usize,
    uv: [f32; 2],
    local: [f32; 3],
}

impl Uniforms<'_> {
    /// `view * v`.
    pub fn turn(&self, v: Vec3) -> Vec3 {
        let [a, b, c] = self.view;
        add(add(scale(a, v[0]), scale(b, v[1])), scale(c, v[2]))
    }

    /// `transpose(view) * v`.
    fn back(&self, v: Vec3) -> Vec3 {
        let [a, b, c] = self.view;
        [dot(a, v), dot(b, v), dot(c, v)]
    }

    /// A tile's value at a point of it, linear and clamped.
    fn field(&self, eye: usize, u: f32, v: f32) -> f32 {
        let tile = self.tiles[eye];
        let last = (TILE - 1) as f32;
        let x = (u * TILE as f32 - 0.5).clamp(0.0, last);
        let y = (v * TILE as f32 - 0.5).clamp(0.0, last);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(TILE - 1), (y0 + 1).min(TILE - 1));
        let row = |y: usize| mix(tile[y * TILE + x0], tile[y * TILE + x1], x - x0 as f32);
        mix(row(y0), row(y1), y - y0 as f32)
    }

    /// Distance to the nearer eye's contour, viewBox units.
    fn socket(&self, p: Vec3, n: Vec3) -> Socket {
        let none = Socket {
            distance: FAR,
            eye: 0,
            uv: [0.0; 2],
            local: [0.0; 3],
        };
        if n[2] < 0.03 || p[2] < -0.05 {
            return none;
        }
        for (eye, e) in self.eyes.iter().enumerate() {
            let delta = [p[0] - e.centre[0], p[1] - e.centre[1]];
            if e.span > 0.0 && p[2] <= e.depth && delta[0].abs().max(delta[1].abs()) < e.span * 0.49
            {
                let uv = [delta[0] / e.span + 0.5, delta[1] / e.span + 0.5];
                let d = (self.field(eye, uv[0], uv[1]) - 0.5) * (2.0 * FAR);
                if d >= 3.77 {
                    continue;
                }
                let flat = smooth(0.35, 1.5, e.size[1] / e.size[0].max(0.01));
                return Socket {
                    distance: d * mix(1.5, 1.0, flat),
                    eye,
                    uv,
                    local: [
                        2.0 * delta[0] / e.size[0].max(0.01),
                        2.0 * delta[1] / e.size[1].max(0.01),
                        flat,
                    ],
                };
            }
        }
        none
    }

    /// The same roots at every view: only the direction of the short filter
    /// changes.
    fn height(&self, pile: Vec3, lean: Vec3) -> f32 {
        let uvw = scale(pile, 1.0 / 15.0);
        let step = scale(lean, 0.019);
        let sample = |at: Vec3| self.roots.deep(self.root_level, at);
        let mut locks = 4.0 * sample(uvw);
        for i in 1..=3 {
            let delta = scale(step, i as f32);
            locks += (4 - i) as f32 * (sample(add(uvw, delta)) + sample(sub(uvw, delta)));
        }
        let tuft = self.roots.deep(self.tuft_level, scale(uvw, 0.42));
        (0.5 + 1.65 * (locks / 16.0 - 0.5) + 0.16 * (tuft - 0.5)).clamp(0.0, 1.0)
    }

    fn fibre(&self, p: Vec3, n: Vec3) -> f32 {
        let w = n.map(|v| {
            let v = v.abs();
            v * v * v * v * v
        });
        let total = (w[0] + w[1] + w[2]).max(0.001);
        let at = |a: f32, b: f32| self.fibres.flat(self.fibre_level, a / 16.0, b / 16.0);
        (w[0] * at(p[2], p[1]) + w[1] * at(p[0], p[2]) + w[2] * at(p[0], p[1])) / total
    }
}

/// What a point of the surface is, before a shell or a strand is lifted off
/// it: the part of the vertex shader all of them share.
pub struct Base {
    n: Vec3,
    pub position: Vec3,
    lifted: Vec3,
    shading: Vec3,
    pub lean: Vec3,
    loft: f32,
    seat: f32,
    lip: f32,
    distance: f32,
    local: [f32; 3],
}

impl Uniforms<'_> {
    pub fn base(&self, position: Vec3, surface_normal: Vec3) -> Base {
        let n = normal(surface_normal);
        let rounded: Vec3 =
            std::array::from_fn(|at| (position[at] - self.pivot[at]) / self.extent[at]);
        // Broadly bend the lighting normals across flat front faces.
        let shading = normal(add(n, scale(rounded, 0.78)));
        // Sweep across the visible surface, with a downwards bias.
        let wave = 0.21 * dot(position, [0.11, 0.045, 0.08]).sin()
            + 0.14 * (0.13 * position[1] - 0.07 * position[2]).sin();
        let angle = 0.22 + 0.94 * self.turn(shading)[0] + wave;
        let sweep = self.back([angle.sin(), angle.cos(), 0.18]);
        let lean = sub(sweep, scale(n, dot(n, sweep)));
        let socket = self.socket(position, n);
        let d = socket.distance;
        let seat = (position[2].max(0.0) * 0.40).min(1.55);
        let local = socket.local;
        // The rounded cap sits below the packed pile at the mouth.
        let dome = (1.0 - local[0] * local[0] - local[1] * local[1])
            .max(0.0)
            .sqrt();
        let cap = mix(smooth(0.0, 1.3, -d), dome, local[2]) * smooth(-0.15, 0.38, -d);
        let floor = 1.0 - smooth(-0.15, 1.65, d);
        let mut lifted = position;
        lifted[2] += seat * (0.56 * cap - 0.98 * floor);
        Base {
            n,
            position,
            lifted,
            shading,
            lean,
            // Compressed fibres lie along the lip.
            loft: mix(0.07, 1.0, smooth(0.75, 3.7, d)),
            seat,
            lip: smooth(-0.10, 1.0, d) * (1.0 - smooth(1.0, 2.85, d)),
            distance: d,
            local,
        }
    }
}

/// What the fragment shader is given, interpolated across a triangle.
#[derive(Clone, Copy, Default)]
pub struct Varyings {
    /// Across the image in viewBox units from its middle, and away.
    pub at: Vec3,
    pub p: Vec3,
    pub n: Vec3,
    pub v: Vec3,
    pub height: f32,
    pub tip: f32,
    pub variation: f32,
    pub across: f32,
    pub pocket: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pass {
    Body,
    /// How far up the pile it is, 0 to 1.
    Shell(f32),
    Strand,
}

impl Uniforms<'_> {
    /// The pile's height at a vertex of the body and of its shells.
    pub fn height_at(&self, base: &Base) -> f32 {
        let mut pile = base.position;
        pile[2] = base.lifted[2] + base.seat * 0.15 * base.lip;
        self.height(pile, base.lean)
    }

    fn placed(&self, p: Vec3, out: &mut Varyings, position: Vec3, base: &Base) {
        out.at = self.turn(sub(p, self.pivot));
        out.pocket = dot(sub(position, p), base.n) / base.seat.max(0.01);
        out.p = [p[0], p[1], position[2]];
    }

    /// A vertex of the body or of a shell.
    pub fn surface(&self, base: &Base, pass: Pass, height: f32) -> Varyings {
        let mut p = base.lifted;
        match pass {
            Pass::Body => p[2] += base.seat * 0.15 * base.lip,
            Pass::Shell(shell) => {
                p = add(p, scale(base.n, shell * 1.10 * base.loft));
                p = add(p, scale(base.lean, 1.05 * shell * base.loft));
            }
            Pass::Strand => {}
        }
        let mut out = Varyings {
            n: self.turn(base.shading),
            v: base.n,
            height,
            variation: 0.5,
            ..Varyings::default()
        };
        self.placed(p, &mut out, base.position, base);
        out
    }

    /// A strand as the two corners at its root and its tip. The original
    /// bends it over four cross-sections, which at a ring's size is a pixel.
    pub fn strand(&self, root: &[f32; 8], width_by: f32) -> [Varyings; 3] {
        let position = [root[0], root[1], root[2]];
        let base = self.base(position, [root[3], root[4], root[5]]);
        let (seed, length_seed) = (root[6], root[7]);
        let n = base.n;
        let mut p = base.lifted;
        let axis = if n[1].abs() < 0.93 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let tangent = normal(cross(n, axis));
        let bitangent = cross(n, tangent);
        let flow = 2.3 * (0.24 * p[0] + 0.13 * p[2] + (0.22 * p[1]).sin()).sin()
            + 1.3 * (0.32 * p[1] - 0.15 * p[0]).sin();
        let turn = flow + (seed - 0.5) * 2.6;
        let (sin, cos) = turn.sin_cos();
        let mut comb = add(
            base.lean,
            scale(add(scale(tangent, cos), scale(bitangent, sin)), 0.24),
        );
        let d = base.distance;
        if d < 3.5 {
            // Around a socket the strands lie along its edge.
            let (x, y) = (base.local[0] * 1.7 + 0.001, base.local[1] + 0.001);
            let long = x.hypot(y).max(1e-6);
            let edge = [-y / long, x / long];
            let way = if comb[0] * edge[0] + comb[1] * edge[1] < 0.0 {
                -1.0
            } else {
                1.0
            };
            let pull = 0.88 * (1.0 - smooth(0.4, 3.5, d));
            comb[0] = mix(comb[0], edge[0] * way, pull);
            comb[1] = mix(comb[1], edge[1] * way, pull);
        }
        let bend = cross(n, comb);
        let length = mix(1.6, 3.8, length_seed) * base.loft;
        let pile = add(base.position, scale(comb, 0.35 * length));
        let height = self.height(pile, base.lean);
        p = add(p, scale(n, 0.52 * base.loft + 0.065));
        let width = (0.073 + 0.11 * length_seed) * width_by;
        let shading = self.turn(normal(add(base.shading, scale(comb, 0.19))));
        let point = |tip: f32, across: f32| {
            let direction = add(
                add(scale(n, 0.30 + 0.18 * tip), scale(comb, 0.93 - 0.12 * tip)),
                scale(bend, (seed - 0.5) * 0.45 * tip),
            );
            let screen = self.turn(add(direction, scale(comb, 0.06)));
            let (x, y) = (-screen[1] + 0.0001, screen[0]);
            let long = x.hypot(y).max(1e-6);
            let side = across * width * (1.0 - 0.94 * tip);
            let end = add(
                add(p, scale(direction, length * tip)),
                self.back([x / long * side, y / long * side, 0.0]),
            );
            let mut out = Varyings {
                n: shading,
                v: n,
                height,
                tip,
                across,
                variation: seed,
                ..Varyings::default()
            };
            self.placed(end, &mut out, base.position, &base);
            out
        };
        [point(0.0, -1.0), point(0.0, 1.0), point(1.0, 0.0)]
    }

    /// The colour of a pixel, or None where the pass leaves it alone.
    pub fn fragment(&self, v: &Varyings, pass: Pass) -> Option<Vec3> {
        let n = normal(v.n);
        let light = [-0.437_2, -0.697_8, 0.521_3];
        let diffuse = dot(n, light);
        let wrap = ((diffuse + 0.65) / 1.65).clamp(0.0, 1.0);
        let facing = (0.66 + 0.34 * diffuse).clamp(0.0, 1.0);
        let mut level = 0.87 + 0.13 * wrap;
        let mut sheen = 0.014 * wrap * wrap;
        let mut rim = 1.0;

        // Pile gives way to the eye.
        let surface_normal = normal(v.v);
        let socket = self.socket(v.p, surface_normal);
        let d = socket.distance;
        match pass {
            Pass::Shell(_) if d < 0.1 => return None,
            Pass::Strand if d < 0.10 - 0.08 * v.variation => return None,
            _ => {}
        }
        let height = v.height;
        let fill = 0.925 + 0.075 * smooth(0.22, 0.81, height);
        if pass == Pass::Strand {
            let edge = v.across.abs().min(1.0);
            let glint = smooth(0.08, 0.82, v.tip) * (1.0 - 0.32 * edge * edge);
            level *= 0.935 + 0.11 * v.variation + 0.035 * v.tip.clamp(0.0, 1.0);
            sheen += (0.012 + 0.20 * glint) * (0.44 + 0.56 * v.variation) * facing;
        } else {
            let layer = match pass {
                Pass::Shell(shell) => shell,
                _ => 0.0,
            };
            // A shell keeps only the locks that reach its height.
            if matches!(pass, Pass::Shell(_)) && height < 0.21 + 0.59 * layer {
                return None;
            }
            level *= 0.895 + 0.16 * height + 0.035 * layer;
            sheen += (0.012 + 0.13 * smooth(0.41, 0.86, height) + 0.022 * layer) * facing;
            rim = 0.80 + 0.34 * layer;
        }

        // A soft light behind the right shoulder grazes the pile.
        let grazing = 1.0 - smooth(0.09, 0.83, n[2].abs());
        let backlit = smooth(-0.20, 0.79, n[0] * 0.66 - n[1] * 0.75);

        // Around a socket: a crease, and light on its rolled lip.
        let (mut upper, mut crease, mut relief, mut contact, mut lip_light) =
            (0.0, 0.0, 0.0, 0.0, 0.0);
        if d < 3.7 {
            // A texel of the original's two tiles side by side.
            let (du, dv) = (1.0 / TILE as f32, 1.0 / TILE as f32);
            let [u, w] = socket.uv;
            let g = [
                self.field(socket.eye, u + du, w) - self.field(socket.eye, u - du, w),
                self.field(socket.eye, u, w + dv) - self.field(socket.eye, u, w - dv),
            ];
            let long = g[0].hypot(g[1]).max(0.001);
            let outward = [g[0] / long, g[1] / long];
            upper = outward[0] * 0.96 - outward[1] * 0.28;
            let fibres = self.fibre(v.p, surface_normal);
            let buried = smooth(-0.12, 0.82, v.pocket);
            crease = (1.0 - smooth(-0.12, 1.65 + 1.30 * upper + 0.6 * (fibres - 0.5), d))
                * mix(0.24, 1.0, buried);
            if pass == Pass::Strand {
                relief =
                    ((v.tip - 0.46) * 0.16 + (fibres - 0.48) * 0.11) * (1.0 - smooth(1.5, 3.65, d));
            }
            contact = (1.0 - smooth(-0.04, 0.38, d)) * mix(0.35, 1.0, buried);
            let lip = smooth(0.03, 0.49, d) * (1.0 - smooth(1.10, 3.65, d));
            let gathered = (0.22 - 0.52 * outward[0] + 1.14 * outward[1]).clamp(0.0, 1.22);
            lip_light = (0.14 + 0.22 * fibres) * gathered * lip * mix(0.40, 1.0, socket.local[2]);
        }
        let occlusion = crease * (0.76 + 0.18 * upper);
        let fibre_light = (sheen + 0.46 * grazing * backlit * rim) * (1.0 - crease) + lip_light;
        level =
            (level * (1.0 - 0.48 * occlusion) + relief) * (1.0 - (0.36 + 0.04 * upper) * contact);

        let backing = level * fill;
        let exposure = backing * backing * (0.72 + 0.39 * wrap) + 1.45 * fibre_light * fill;
        let ramp = self.dyed(exposure / DYE_RAMP_RANGE);
        let mut base = [ramp[0], ramp[1], ramp[2]];
        if ramp[3] > 0.0 {
            let colour = self.colour;
            let value = colour[0].max(colour[1]).max(colour[2]);
            let dye = scale(colour, 1.0 / value.max(0.001));
            let weakest = dye[0].min(dye[1]).min(dye[2]);
            let amount = (1.85 * fibre_light).clamp(0.0, 1.0);
            let brightness = (value * level + (0.35 + 0.65 * value) * fibre_light).clamp(0.0, 1.0);
            base = std::array::from_fn(|at| {
                let scatter = (1.0 - dye[at]) * (0.09 + 0.91 * (dye[at] - weakest)) * amount;
                mix(base[at], (dye[at] + scatter) * brightness * fill, ramp[3])
            });
        }

        if pass == Pass::Body && d < 3.7 {
            // The eye: a glossy bead in the socket.
            let curve = [socket.local[0] * 0.94, socket.local[1] * 0.94];
            let dome = normal([
                curve[0],
                curve[1],
                (1.0 - curve[0] * curve[0] - curve[1] * curve[1])
                    .max(0.02)
                    .sqrt(),
            ]);
            let bead = normal(self.turn(dome));
            let key = [bead[0] - 0.59, bead[1] + 0.865];
            let key = [(key[0] - 0.76 * key[1]) / 0.55, key[1] / 0.70];
            let fill = [bead[0] - 0.61, bead[1] + 0.195];
            let fill = [(fill[0] - 0.37 * fill[1]) / 0.47, fill[1] / 1.01];
            let strip = 0.38 * (-(key[0] * key[0] + key[1] * key[1])).exp();
            let side = 0.13 * (-(fill[0] * fill[0] + fill[1] * fill[1])).exp();
            let bounce = 0.003 + 0.018 * (1.0 - bead[2].clamp(0.0, 1.0)).powf(1.6);
            let ink = self.ink;
            let value = ink[0].max(ink[1]).max(ink[2]);
            let lit = smooth(-0.12, 0.55, -d);
            let edge = smooth(-self.soft * 0.5, self.soft * 0.5, d);
            base = std::array::from_fn(|at| {
                let glass = ink[at] * value.sqrt() * (0.40 + 0.24 * bead[2] + 0.24 * value)
                    + self.colour[at] * bounce
                    + (mix(1.0, self.colour[at], 0.28) * strip
                        + mix(1.0, self.colour[at], 0.72) * side)
                        * lit;
                mix(glass, base[at], edge)
            });
        }
        Some(base.map(|channel| channel.clamp(0.0, 1.0)))
    }

    fn dyed(&self, at: f32) -> [f32; 4] {
        let last = self.ramp.len().saturating_sub(1);
        let x = (at * self.ramp.len() as f32 - 0.5).clamp(0.0, last as f32);
        let first = x as usize;
        let second = (first + 1).min(last);
        std::array::from_fn(|c| mix(self.ramp[first][c], self.ramp[second][c], x - first as f32))
    }
}
