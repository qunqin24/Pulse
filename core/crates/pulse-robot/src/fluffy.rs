//! Open Bot Avatar's fluffy material, drawn on the CPU into the image a ring
//! paints: the passes, level of detail and eyes of `renderer.js`, as
//! `FluffyRenderer.swift` ports them for Metal. The mesh is the original's
//! own, built by the script; the drawing is here. The passes and textures are
//! derived from Open Bot Avatar (MIT, Copyright (c) 2026 Dominik Scholz); see
//! THIRD_PARTY_NOTICES.md.
//!
//! What differs from the Mac, for the cost of doing it without a GPU: the
//! mesh is cut to triangles of about a pixel, the strands are half as many
//! again fewer and twice as wide, and each is one triangle.
mod mesh;
mod raster;
mod shader;
mod textures;

pub use mesh::{Mesh, Raw, cell};
pub use textures::{EyeMark, Region};

use raster::Target;
use shader::{Base, EyeRegion, Pass, Uniforms, Varyings};
use textures::Levels;

/// Texels of the dye ramp.
pub const RAMP: usize = 96;
/// The eyes sit this far above their host's surface at most.
const SOCKET_RISE: f32 = 0.8;
/// A view this close to the last one drawn, in pixels of surface movement,
/// reuses its image.
const SAME_VIEW: f64 = 0.1;
/// Largest and smallest image, pixels a side.
const PIXELS: (usize, usize) = (32, 512);

/// Shells of pile and passes of strand roots to draw at a scale
/// (`fluffyDetail`, with half the strands).
pub fn detail(scale: f64) -> (usize, usize) {
    let detail = (scale / 2.56).min(1.0);
    let shells = ((5.0 * detail).ceil() as usize).max(2);
    let passes = ((mesh::ROOT_PASSES as f64 * detail.sqrt() / 2.0).ceil() as usize).max(2);
    (shells, passes)
}

/// The view's rotation, as `liveFrame` reports it in `surface.view`.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub c_y: f64,
    pub s_y: f64,
    pub c_p: f64,
    pub s_p: f64,
    pub facing: f64,
}

pub const FRONT: View = View {
    c_y: 1.0,
    s_y: 0.0,
    c_p: 1.0,
    s_p: 0.0,
    facing: 1.0,
};

/// One eye on the body's surface.
#[derive(Clone, Debug)]
pub struct Eye {
    pub mark: EyeMark,
    pub region: Region,
    /// What the original's `socketKey` says of it: the same for the same tile.
    pub key: String,
    pub dx: f64,
    pub dy: f64,
}

/// What a coat is dyed and how its eyes sit.
#[derive(Clone, Debug)]
pub struct Look {
    pub colour: [u8; 3],
    pub ink: [u8; 3],
    pub eyes: Vec<Eye>,
}

/// What the last image was drawn from.
#[derive(Clone)]
pub struct Drawn {
    view: View,
    colour: [u8; 3],
    ink: [u8; 3],
    keys: Vec<String>,
    places: [EyeRegion; 2],
    pixels: usize,
}

/// A rendered coat of the square `radius` either side of the mesh's centre.
pub struct Image {
    pub side: usize,
    /// Premultiplied BGRA, row by row from the top.
    pub pixels: Vec<u8>,
}

/// The textures every coat samples, and the eyes' distance tiles by contour:
/// both eyes usually share one, and a figure returns to the same few.
pub struct Renderer {
    fibres: Levels,
    roots: Levels,
    tiles: Vec<(String, Vec<f32>)>,
    empty: Vec<f32>,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    pub fn new() -> Self {
        Self {
            fibres: textures::fibres(),
            roots: textures::roots(),
            tiles: Vec::new(),
            empty: vec![1.0; textures::TILE * textures::TILE],
        }
    }

    fn tile(&mut self, eye: &Eye) {
        if self.tiles.iter().any(|(key, _)| *key == eye.key) {
            return;
        }
        if self.tiles.len() >= 48 {
            self.tiles.remove(0);
        }
        self.tiles
            .push((eye.key.clone(), textures::socket(&eye.mark, eye.region)));
    }

    /// The coat of `mesh` under `view` at `scale` pixels a viewBox unit, or
    /// None where `last` shows it already. `ramp` is the original's dye ramp
    /// for the colour.
    pub fn render(
        &mut self,
        mesh: &Mesh,
        view: View,
        look: &Look,
        scale: f64,
        ramp: &[[f32; 4]],
        last: &mut Option<Drawn>,
    ) -> Option<Image> {
        let side = ((2.0 * mesh.radius * scale).ceil() as usize).clamp(PIXELS.0, PIXELS.1);
        let mut places = [EyeRegion::default(); 2];
        for (slot, eye) in look.eyes.iter().take(2).enumerate() {
            places[slot] = EyeRegion {
                centre: [
                    (eye.region.cx + eye.dx) as f32,
                    (eye.region.cy + eye.dy) as f32,
                ],
                span: eye.region.span as f32,
                depth: mesh.eye_z[slot] + SOCKET_RISE,
                size: [
                    eye.region.w as f32,
                    (eye.region.h * eye.region.exposed) as f32,
                ],
            };
        }
        let keys: Vec<String> = look
            .eyes
            .iter()
            .take(2)
            .map(|eye| eye.key.clone())
            .collect();
        // Root motion is composited by the painter, so only a turn of the
        // surface or a change of look needs a new image.
        if let Some(last) = last
            && last.pixels == side
            && last.colour == look.colour
            && last.ink == look.ink
            && last.keys == keys
            && last.places == places
        {
            let old = last.view;
            let turn = (view.c_y - old.c_y).abs()
                + (view.s_y - old.s_y).abs()
                + (view.s_p - old.s_p).abs()
                + (view.c_p - old.c_p).abs();
            if turn < SAME_VIEW / (mesh.radius * scale) {
                return None;
            }
        }
        *last = Some(Drawn {
            view,
            colour: look.colour,
            ink: look.ink,
            keys,
            places,
            pixels: side,
        });

        for eye in look.eyes.iter().take(2) {
            self.tile(eye);
        }
        let tile = |slot: usize| {
            look.eyes
                .get(slot)
                .and_then(|eye| self.tiles.iter().find(|(key, _)| *key == eye.key))
                .map_or(self.empty.as_slice(), |(_, tile)| tile)
        };
        let v = view;
        let colour = |bytes: [u8; 3]| bytes.map(|byte| f32::from(byte) / 255.0);
        // Pixels a viewBox unit, as the image has them.
        let per_unit = side as f64 / (2.0 * mesh.radius);
        let uniforms = Uniforms {
            view: [
                [v.c_y, v.s_y * v.s_p, -v.s_y * v.c_p].map(|n| n as f32),
                [0.0, v.c_p, v.s_p].map(|n| n as f32),
                [v.s_y, -v.c_y * v.s_p, v.facing].map(|n| n as f32),
            ],
            pivot: [mesh.centre[0], mesh.centre[1], 0.0],
            extent: mesh.extent,
            eyes: places,
            tiles: [tile(0), tile(1)],
            colour: colour(look.colour),
            ink: colour(look.ink),
            radius: mesh.radius as f32,
            soft: (1.0 / per_unit).max(0.15) as f32,
            ramp,
            fibres: &self.fibres,
            roots: &self.roots,
            fibre_level: self.fibres.level(8.0 / per_unit),
            root_level: self.roots.level(64.0 / 15.0 / per_unit),
            tuft_level: self.roots.level(0.42 * 64.0 / 15.0 / per_unit),
        };
        Some(draw(mesh, &uniforms, side, scale))
    }
}

fn draw(mesh: &Mesh, uniforms: &Uniforms<'_>, side: usize, scale: f64) -> Image {
    let (shells, passes) = detail(scale);
    let mut target = Target::new(side);
    let bases: Vec<Base> = mesh
        .vertices
        .iter()
        .map(|v| uniforms.base([v[0], v[1], v[2]], [v[3], v[4], v[5]]))
        .collect();
    // What is turned well away is hidden by the rest.
    let seen: Vec<bool> = mesh
        .vertices
        .iter()
        .map(|v| uniforms.turn(shader::normal([v[3], v[4], v[5]]))[2] > -0.3)
        .collect();
    let front: Vec<&[u32; 3]> = mesh
        .triangles
        .iter()
        .filter(|t| t.iter().any(|&i| seen[i as usize]))
        .collect();
    let mut needed = vec![false; bases.len()];
    for triangle in &front {
        for &i in *triangle {
            needed[i as usize] = true;
        }
    }
    let heights: Vec<f32> = bases
        .iter()
        .zip(&needed)
        .map(|(base, &needed)| {
            if needed {
                uniforms.height_at(base)
            } else {
                0.0
            }
        })
        .collect();
    let layers = std::iter::once(Pass::Body)
        .chain((1..=shells).map(|layer| Pass::Shell(layer as f32 / shells as f32)));
    let mut placed = vec![Varyings::default(); bases.len()];
    for pass in layers {
        for (i, base) in bases.iter().enumerate() {
            if needed[i] {
                placed[i] = uniforms.surface(base, pass, heights[i]);
            }
        }
        for triangle in &front {
            let [a, b, c] = **triangle;
            target.triangle(
                uniforms,
                pass,
                [
                    &placed[a as usize],
                    &placed[b as usize],
                    &placed[c as usize],
                ],
            );
        }
    }
    // The roots were cut to the passes the mesh was made for.
    let width = mesh::ROOT_PASSES as f32 / passes as f32;
    for root in &mesh.roots {
        if uniforms.turn([root[3], root[4], root[5]])[2] > -0.3 {
            let [a, b, c] = uniforms.strand(root, width);
            target.triangle(uniforms, Pass::Strand, [&a, &b, &c]);
        }
    }
    Image {
        side,
        pixels: target.resolve(),
    }
}
