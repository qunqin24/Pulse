//! What the fluffy robots wear: the meshes, built on a thread of their own so
//! that no ring waits for one, the dye, and the pompoms of `thinking` and
//! `blocked` (`BotAvatarEngine.dress` on the Mac).
use crate::{
    drawing::{Bounds, Dress, Frame},
    fluffy::{self, Eye, Look, Mesh, Renderer},
    rules::{Ink, Role},
    script::Script,
};
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{self, TryRecvError},
};

/// The meshes and pompoms kept at most: more than a full rail of robots needs
/// at once, since one that is let go and wanted again is made anew each frame.
const MESHES: usize = 40;
const SPRITES: usize = 64;
/// A coat is drawn at this many pixels a unit of the figure's box at most (a
/// figure of 27 points at 220 %), and the window scales it past that: the cost
/// of a frame grows with the pixels, and a coat this small hides the rest.
const FINEST: f64 = 0.6;
/// A dot or a bar is a capsule this many units in radius.
const MARK_RADIUS: f64 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum What {
    Figure(&'static str),
    /// Height to width, in thousandths.
    Mark(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    what: What,
    /// In hundredths of a unit.
    cell: u32,
    passes: usize,
}

/// A kept pompom: its shape, colour and density, then the number of its image
/// and the half side it covers.
type Sprite = ((u32, [u8; 3], u32), u32, f64);

/// One robot's coat: the image the window keeps for it, under one number.
#[derive(Default)]
pub struct Coat {
    number: Option<u32>,
    last: Option<fluffy::Drawn>,
    /// Which mesh the last image was drawn from.
    of: Option<Key>,
}

impl Coat {
    /// The window has let go of its image.
    pub fn forget(&mut self) {
        self.last = None;
    }
}

struct Builder {
    jobs: mpsc::Sender<Key>,
    built: mpsc::Receiver<(Key, Option<Mesh>)>,
}

pub struct Wardrobe {
    renderer: Renderer,
    /// Oldest use first.
    meshes: Vec<(Key, Mesh)>,
    pending: HashSet<Key>,
    failed: HashSet<Key>,
    /// Only while something is being built.
    builder: Option<Builder>,
    dyes: HashMap<[u8; 3], Vec<[f32; 4]>>,
    /// The pompoms, oldest first.
    sprites: Vec<Sprite>,
    numbers: u32,
    images: Vec<(u32, usize, String)>,
}

fn bytes(hex: &str) -> Option<[u8; 3]> {
    Ink::from_hex(hex)
        .map(|ink| [ink.red, ink.green, ink.blue].map(|part| (part * 255.0).round() as u8))
}

/// The thread that builds meshes, with a script of its own, which the figures
/// that are drawing meanwhile do not wait for. It ends, and its memory goes,
/// when the sender does.
fn builder() -> Option<Builder> {
    let (jobs, wanted) = mpsc::channel::<Key>();
    let (done, built) = mpsc::channel();
    std::thread::Builder::new()
        .name("pulse-robot-mesh".into())
        .stack_size(4 * 1024 * 1024)
        .spawn(move || {
            let script = Script::load();
            for key in wanted {
                let mesh =
                    script
                        .as_ref()
                        .map_err(Clone::clone)
                        .and_then(|script| match key.what {
                            What::Figure(figure) => script.mesh(figure),
                            What::Mark(aspect) => script.mark_mesh(f64::from(aspect) / 1000.0),
                        });
                let mesh = match mesh {
                    Ok(raw) => Mesh::new(&raw, f64::from(key.cell) / 100.0, key.passes),
                    Err(error) => {
                        eprintln!("Pulse: a fluffy mesh could not be built: {error}");
                        None
                    }
                };
                if done.send((key, mesh)).is_err() {
                    return;
                }
            }
        })
        .ok()?;
    Some(Builder { jobs, built })
}

impl Wardrobe {
    pub fn new() -> Self {
        Self {
            renderer: Renderer::new(),
            meshes: Vec::new(),
            pending: HashSet::new(),
            failed: HashSet::new(),
            builder: None,
            dyes: HashMap::new(),
            sprites: Vec::new(),
            numbers: 0,
            images: Vec::new(),
        }
    }

    pub fn waiting(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Takes in what has been built. True if anything was.
    pub fn collect(&mut self) -> bool {
        let Some(builder) = &self.builder else {
            return false;
        };
        let mut came = false;
        loop {
            match builder.built.try_recv() {
                Ok((key, mesh)) => {
                    came = true;
                    self.pending.remove(&key);
                    match mesh {
                        Some(mesh) => {
                            if self.meshes.len() >= MESHES {
                                self.meshes.remove(0);
                            }
                            self.meshes.push((key, mesh));
                        }
                        None => {
                            self.failed.insert(key);
                        }
                    }
                }
                Err(TryRecvError::Empty) => break,
                // The thread is gone: what it had stays flat.
                Err(TryRecvError::Disconnected) => {
                    self.failed.extend(self.pending.drain());
                    break;
                }
            }
        }
        if self.pending.is_empty() {
            self.builder = None;
        }
        came
    }

    /// The window has let go of its images.
    pub fn forget_sent(&mut self) {
        self.sprites.clear();
    }

    /// The images made since the last time.
    pub fn take_images(&mut self) -> Vec<(u32, usize, String)> {
        std::mem::take(&mut self.images)
    }

    /// Where a mesh is kept, or None after seeing that it gets built.
    fn mesh(&mut self, key: Key) -> Option<usize> {
        if let Some(at) = self.meshes.iter().position(|(kept, _)| *kept == key) {
            let used = self.meshes.remove(at);
            self.meshes.push(used);
            return Some(self.meshes.len() - 1);
        }
        if !self.failed.contains(&key) && !self.pending.contains(&key) {
            if self.builder.is_none() {
                self.builder = builder();
            }
            match &self.builder {
                Some(builder) if builder.jobs.send(key).is_ok() => {
                    self.pending.insert(key);
                }
                _ => {
                    self.failed.insert(key);
                }
            }
        }
        None
    }

    fn key(what: What, scale: f64) -> Key {
        Key {
            what,
            cell: (fluffy::cell(scale) * 100.0).round() as u32,
            passes: fluffy::detail(scale).1,
        }
    }

    fn number(&mut self) -> u32 {
        self.numbers += 1;
        self.numbers
    }

    /// The coat and the pompoms for a frame, at `scale` pixels a unit of the
    /// figure's box. What is not ready, or cannot be drawn, stays flat.
    pub fn dress(
        &mut self,
        script: &Script,
        role: &Role,
        frame: &Frame,
        scale: f64,
        coat: &mut Coat,
    ) -> Dress {
        let scale = scale.min(FINEST);
        let mut dress = Dress::default();
        let (Some(body), Some(ink)) = (bytes(&role.body), bytes(role.eyes)) else {
            return dress;
        };
        if let std::collections::hash_map::Entry::Vacant(empty) = self.dyes.entry(body) {
            match script.ramp(body) {
                Ok(ramp) if ramp.len() == fluffy::RAMP => {
                    empty.insert(ramp);
                }
                _ => return dress,
            }
        }
        // The whole body and its eyes as one image, unless it has shrunk away
        // into a mark.
        if let Some(surface) = &frame.surface
            && surface.scale > 0.001
            && frame.has_body()
        {
            let key = Self::key(What::Figure(role.figure), scale);
            if let Some(at) = self.mesh(key) {
                let eyes = surface
                    .eyes
                    .iter()
                    .zip(&frame.sockets)
                    .map(|(eye, socket)| Eye {
                        mark: eye.mark.clone(),
                        region: socket.region,
                        key: socket.key.clone(),
                        dx: eye.dx,
                        dy: eye.dy,
                    })
                    .collect();
                let look = Look {
                    colour: body,
                    ink,
                    eyes,
                };
                if coat.of != Some(key) {
                    coat.of = Some(key);
                    coat.last = None;
                }
                let mesh = &self.meshes[at].1;
                let ramp = &self.dyes[&body];
                let image =
                    self.renderer
                        .render(mesh, surface.view, &look, scale, ramp, &mut coat.last);
                let centre = [f64::from(mesh.centre[0]), f64::from(mesh.centre[1])];
                let radius = mesh.radius * surface.scale;
                let number = match coat.number {
                    Some(number) => number,
                    None => *coat.number.insert(self.number()),
                };
                if let Some(image) = image {
                    self.images
                        .push((number, image.side, base64(&image.pixels)));
                }
                dress.coat = Some((number, centre, radius));
            }
        }
        dress.marks = frame
            .marks()
            .into_iter()
            .map(|bounds| self.sprite(bounds, body, scale))
            .collect();
        dress
    }

    /// `paintFluffyMark`: a mark face-on as a fluffy ball or capsule, rendered
    /// once per shape, colour and density and kept, since the dots and the
    /// exclamation mark only ever move, squash and fade.
    fn sprite(&mut self, bounds: Bounds, body: [u8; 3], scale: f64) -> Option<(u32, f64)> {
        if !(bounds.w > 0.0 && bounds.h > 0.0) {
            return None;
        }
        let aspect = (1000.0 * bounds.h / bounds.w).round() as u32;
        let unit = bounds.w / (2.0 * MARK_RADIUS);
        // Whole powers of two, so a mark that grows or shrinks keeps the same
        // fibres.
        let density = (1.12 * scale * unit).log2().ceil().exp2().clamp(0.5, 8.0);
        let name = (aspect, body, (density * 1000.0) as u32);
        let kept = self.sprites.iter().find(|(kept, ..)| *kept == name);
        let (number, radius) = match kept {
            Some(&(_, number, radius)) => (number, radius),
            None => {
                let at = self.mesh(Self::key(What::Mark(aspect), density))?;
                let mesh = &self.meshes[at].1;
                let look = Look {
                    colour: body,
                    ink: body,
                    eyes: Vec::new(),
                };
                let ramp = &self.dyes[&body];
                let image =
                    self.renderer
                        .render(mesh, fluffy::FRONT, &look, density, ramp, &mut None)?;
                let radius = mesh.radius;
                // The one let go passes its number on, so that the window
                // never holds more images than are kept here.
                let number = if self.sprites.len() >= SPRITES {
                    self.sprites.remove(0).1
                } else {
                    self.number()
                };
                self.images
                    .push((number, image.side, base64(&image.pixels)));
                self.sprites.push((name, number, radius));
                (number, radius)
            }
        };
        // The image's side in the mark's own box.
        Some((number, radius * bounds.w / (2.0 * MARK_RADIUS)))
    }
}

/// The pixels as the message carries them.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let part = |at: usize| u32::from(chunk.get(at).copied().unwrap_or(0));
        let word = part(0) << 16 | part(1) << 8 | part(2);
        for at in 0..4 {
            text.push(if at <= chunk.len() {
                char::from(ALPHABET[(word >> (18 - 6 * at)) as usize & 63])
            } else {
                '='
            });
        }
    }
    text
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{drawing::Outlines, rules::AUTOMATIC, script::Ask};
    use std::time::Instant;

    fn role(figure: &'static str, size: f64) -> Role {
        Role {
            id: figure.into(),
            figure,
            mood: crate::rules::Mood::Idle,
            gesture: None,
            body: "#4285f4".into(),
            eyes: "#151515",
            size,
            room: 28.0,
            phase: 0.0,
            fluffy: true,
        }
    }

    fn frame(script: &Script, role: &Role, index: u32, state: &str) -> Frame {
        let json = script
            .frame(&Ask {
                key: role.figure,
                figure: role.figure,
                now: f64::from(index) * 33.3,
                time: f64::from(index) / 30.0,
                state,
                mood: "neutral",
                still: false,
                size: role.size,
                colour: &role.body,
                all: true,
                fluffy: true,
            })
            .unwrap();
        Frame::parse(&json, &mut Outlines::default()).unwrap()
    }

    /// What the docs say a coat costs. `cargo test --release -p pulse-robot
    /// -- --ignored --nocapture coat`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn coat_measure() {
        let start = Instant::now();
        let script = Script::load().unwrap();
        println!("loading the script: {:?}", start.elapsed());
        let states = ["idle", "working", "thinking", "waiting", "blocked", "done"];
        // Pixels a unit of the box: a 27 point figure at 100 to 300 %, and the
        // Mac's own reference size.
        for pixels in [1.0, 1.5, 2.0, 3.0] {
            // Past `FINEST` the cost is the same as at it.
            let scale = 0.27 * pixels;
            let mut wardrobe = Wardrobe::new();
            let (mut built, mut frames, mut bytes) = (Vec::new(), Vec::new(), 0);
            for figure in AUTOMATIC {
                let role = role(figure, 27.0);
                let mut coat = Coat::default();
                let first = frame(&script, &role, 0, "idle");
                let start = Instant::now();
                wardrobe.dress(&script, &role, &first, scale, &mut coat);
                while wardrobe.waiting() {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    wardrobe.collect();
                }
                built.push(start.elapsed().as_secs_f64() * 1000.0);
                for index in 0..90 {
                    let state = states[(index as usize / 15) % states.len()];
                    let next = frame(&script, &role, index, state);
                    let start = Instant::now();
                    wardrobe.dress(&script, &role, &next, scale, &mut coat);
                    let images = wardrobe.take_images();
                    let took = start.elapsed().as_secs_f64() * 1000.0;
                    bytes += images.iter().map(|image| image.2.len()).sum::<usize>();
                    if !images.is_empty() {
                        frames.push(took);
                    }
                }
            }
            let sorted = |values: &mut Vec<f64>| values.sort_by(f64::total_cmp);
            sorted(&mut built);
            sorted(&mut frames);
            println!(
                "at {pixels}x: mesh {:.0} to {:.0} ms; a drawn coat {:.2} ms in the middle, \
                 {:.2} ms for 99 of 100, {:.1} at most; {} of {} frames drawn; {} bytes each",
                built[0],
                built[built.len() - 1],
                frames[frames.len() / 2],
                frames[frames.len() * 99 / 100],
                frames[frames.len() - 1],
                frames.len(),
                90 * AUTOMATIC.len(),
                bytes / frames.len()
            );
        }
    }

    #[test]
    fn pixels_are_written_in_base64() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
