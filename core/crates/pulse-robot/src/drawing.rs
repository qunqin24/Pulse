//! One frame of the script as what the window paints: shapes back to front,
//! each a path, a matrix into the figure's 0 0 100 100 box and a fill, a stroke
//! or a gradient (`BotAvatarFrame.draw` on the Mac).
use crate::{
    fluffy::{EyeMark, Region, View},
    geometry,
    rules::Ink,
};
use serde::{Deserialize, Serialize};
use std::{cell::OnceCell, collections::HashMap, rc::Rc};

/// a, b, c, d, tx, ty, as the script and WPF's `Matrix` both take them.
pub type Matrix = [f64; 6];

/// One frame as the script lists it.
#[derive(Deserialize)]
pub struct Frame {
    root: Matrix,
    shapes: Vec<Listed>,
    /// The outlines no frame before it named.
    #[serde(default)]
    paths: Vec<Outline>,
    /// The body as one surface, only when asked for in fluffy.
    pub surface: Option<Surface>,
    /// Each eye's place, in the order of the surface's eyes.
    #[serde(default)]
    pub sockets: Vec<Socket>,
}

/// The view's rotation, how much of its size the body keeps as it gives way to
/// a mark, and both eyes.
#[derive(Deserialize)]
pub struct Surface {
    pub view: View,
    pub scale: f64,
    pub eyes: Vec<Seated>,
}

#[derive(Deserialize)]
pub struct Seated {
    pub mark: EyeMark,
    #[serde(default)]
    pub dx: f64,
    #[serde(default)]
    pub dy: f64,
}

#[derive(Deserialize)]
pub struct Socket {
    #[serde(flatten)]
    pub region: Region,
    pub key: String,
}

/// An outline's box, which says how a mark is shaped.
#[derive(Clone, Copy, Default, Deserialize)]
pub struct Bounds {
    pub w: f64,
    pub h: f64,
}

impl Frame {
    pub fn parse(json: &str, outlines: &mut Outlines) -> Result<Self, String> {
        let mut frame: Self = serde_json::from_str(json).map_err(|error| error.to_string())?;
        for outline in frame.paths.drain(..) {
            outlines.0.insert(outline.id.clone(), Rc::new(outline));
        }
        for listed in &mut frame.shapes {
            listed.outline = listed
                .path
                .as_ref()
                .and_then(|id| outlines.0.get(id))
                .cloned();
        }
        Ok(frame)
    }

    /// Whether there is a body to put a coat on.
    pub fn has_body(&self) -> bool {
        self.shapes
            .iter()
            .any(|listed| listed.kind == "slice" && !listed.is_mark())
    }

    /// The box of each dot or bar this frame draws in place of the body.
    pub fn marks(&self) -> Vec<Bounds> {
        self.shapes
            .iter()
            .filter(|listed| listed.is_mark())
            .filter_map(|listed| listed.outline.as_ref())
            .map(|outline| outline.bounds)
            .collect()
    }
}

/// The outlines the frames so far have named. The script hands each over once.
#[derive(Default)]
pub struct Outlines(HashMap<String, Rc<Outline>>);

impl Outlines {
    /// Before a frame: whether the script is to hand over all of them.
    pub fn all(&mut self) -> bool {
        if self.0.len() > KEPT {
            self.0.clear();
        }
        self.0.is_empty()
    }
}

/// The images a fluffy frame is painted with: the coat, in place of the body
/// and its eyes, and a pompom for each mark that has one, by its box.
#[derive(Default)]
pub struct Dress {
    /// The image's number, its centre and half its side in the figure's box.
    pub coat: Option<(u32, [f64; 2], f64)>,
    /// The image's number and half its side in the mark's own box.
    pub marks: Vec<Option<(u32, f64)>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Outline {
    id: String,
    d: String,
    #[serde(default)]
    even_odd: bool,
    #[serde(default, rename = "box")]
    bounds: Bounds,
    /// `d` for WPF, once it has been asked for.
    #[serde(skip)]
    wpf: OnceCell<String>,
}

#[derive(Deserialize)]
struct Listed {
    kind: String,
    #[serde(default)]
    key: Option<String>,
    matrix: Matrix,
    path: Option<String>,
    #[serde(skip)]
    outline: Option<Rc<Outline>>,
    mark: Option<Eye>,
    d: Option<String>,
    gradient: Option<Gradient>,
}

impl Listed {
    fn is_mark(&self) -> bool {
        self.kind == "slice"
            && self
                .key
                .as_ref()
                .is_some_and(|key| key.starts_with("mark-"))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Eye {
    shape: String,
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
    #[serde(default)]
    width: f64,
    #[serde(default)]
    height: f64,
    #[serde(default)]
    radius: f64,
    d: Option<String>,
    stroke_width: Option<f64>,
}

#[derive(Deserialize)]
struct Gradient {
    stops: Vec<String>,
    #[serde(default)]
    x1: f64,
    #[serde(default)]
    y1: f64,
    #[serde(default)]
    x2: f64,
    #[serde(default)]
    y2: f64,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Shape {
    /// Which of the paths sent so far.
    pub p: u32,
    pub m: Matrix,
    /// Which of the images, in place of a path: it covers 0 0 1 1 under `m`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub i: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stops: Option<Vec<String>>,
    /// Where the gradient starts and ends.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<[f64; 4]>,
}

impl Shape {
    fn new(p: u32, m: Matrix) -> Self {
        Self {
            p,
            m,
            i: None,
            fill: None,
            stroke: None,
            width: None,
            stops: None,
            line: None,
        }
    }
}

/// The paths are sent once and then named, since a body's outlines run to tens
/// of thousands of letters and most of them are the same from frame to frame.
/// The window keeps them until it is told to start afresh.
#[derive(Default)]
pub struct Paths {
    known: HashMap<String, u32>,
    new: Vec<(u32, String)>,
    fresh: bool,
}

/// The window lets go of what it kept once there are this many.
const KEPT: usize = 4000;

impl Paths {
    /// Before a frame: whether the window is to forget, and begin again.
    pub fn turn(&mut self) -> bool {
        self.fresh = self.known.len() > KEPT;
        if self.fresh {
            self.known.clear();
        }
        self.fresh
    }

    fn name(&mut self, path: &str) -> u32 {
        if let Some(known) = self.known.get(path) {
            return *known;
        }
        let number = self.known.len() as u32;
        self.known.insert(path.to_owned(), number);
        self.new.push((number, path.to_owned()));
        number
    }
}

#[derive(Serialize)]
pub struct Drawing<'a> {
    pub id: &'a str,
    /// The side of the circle the matrices are for.
    pub room: f64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fresh: bool,
    pub paths: Vec<(u32, String)>,
    /// New images: number, side and premultiplied BGRA pixels in base64.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<(u32, usize, String)>,
    pub shapes: Vec<Shape>,
}

/// `inner` then `outer`.
fn then(inner: Matrix, outer: Matrix) -> Matrix {
    let [a, b, c, d, x, y] = inner;
    let [oa, ob, oc, od, ox, oy] = outer;
    [
        a * oa + b * oc,
        a * ob + b * od,
        c * oa + d * oc,
        c * ob + d * od,
        x * oa + y * oc + ox,
        x * ob + y * od + oy,
    ]
    .map(|value| (value * 10_000.0).round() / 10_000.0)
}

/// The script's colours are its own output, but only `#rrggbb` is passed on:
/// the window converts it without asking.
fn colour(text: &str) -> Option<String> {
    Ink::from_hex(text).map(Ink::hex)
}

/// Lays the figure's 0 0 100 100 box, `size` points a side, over the middle of
/// a circle `room` points across.
fn fit(size: f64, room: f64) -> Matrix {
    let scale = size / 100.0;
    let edge = (room - size) / 2.0;
    [scale, 0.0, 0.0, scale, edge, edge]
}

/// Reads one frame into the space of the circle it is painted in. A shape that
/// cannot be read is left out, as on the Mac.
pub fn read<'a>(
    id: &'a str,
    frame: &Frame,
    dress: &Dress,
    body: &str,
    eyes: &str,
    (size, room): (f64, f64),
    paths: &mut Paths,
) -> Drawing<'a> {
    let root = then(frame.root, fit(size, room));
    // An image of half side `r` about a point, under a matrix.
    let image = |number: u32, [x, y]: [f64; 2], r: f64, under: Matrix| {
        let square = [2.0 * r, 0.0, 0.0, 2.0 * r, x - r, y - r];
        let mut shape = Shape::new(0, then(square, under));
        shape.i = Some(number);
        shape
    };
    let mut coated = false;
    let mut marks = dress.marks.iter();
    let shapes = frame
        .shapes
        .iter()
        .filter_map(|listed| {
            let matrix = then(listed.matrix, root);
            match listed.kind.as_str() {
                "slice" => {
                    let outline = listed.outline.as_ref()?;
                    if listed.is_mark() {
                        if let Some(Some((number, r))) = marks.next() {
                            return Some(image(*number, [0.0, 0.0], *r, matrix));
                        }
                    } else if let Some((number, centre, r)) = dress.coat {
                        // The coat takes the place of the first of the body's
                        // slices, under the root's motion alone.
                        return (!std::mem::replace(&mut coated, true))
                            .then(|| image(number, centre, r, root));
                    }
                    let path = paths.name(
                        outline
                            .wpf
                            .get_or_init(|| geometry::wpf(&outline.d, outline.even_odd)),
                    );
                    let mut shape = Shape::new(path, matrix);
                    shape.fill = Some(body.to_owned());
                    Some(shape)
                }
                "eye" if dress.coat.is_none() => {
                    let mark = listed.mark.as_ref()?;
                    let path = match mark.shape.as_str() {
                        "pill" => {
                            geometry::pill(mark.x, mark.y, mark.width, mark.height, mark.radius)
                        }
                        "arc" | "path" => geometry::wpf(mark.d.as_deref()?, false),
                        _ => return None,
                    };
                    let mut shape = Shape::new(paths.name(&path), matrix);
                    if mark.shape == "arc" {
                        shape.stroke = Some(eyes.to_owned());
                        shape.width = Some(mark.stroke_width.unwrap_or(1.0));
                    } else {
                        shape.fill = Some(eyes.to_owned());
                    }
                    Some(shape)
                }
                "ribbon" => {
                    let gradient = listed.gradient.as_ref()?;
                    let stops: Vec<String> = gradient
                        .stops
                        .iter()
                        .filter_map(|stop| colour(stop))
                        .collect();
                    if stops.is_empty() {
                        return None;
                    }
                    let path = paths.name(&geometry::wpf(listed.d.as_deref()?, false));
                    let mut shape = Shape::new(path, matrix);
                    shape.stops = Some(stops);
                    shape.line = Some([gradient.x1, gradient.y1, gradient.x2, gradient.y2]);
                    Some(shape)
                }
                _ => None,
            }
        })
        .collect();
    Drawing {
        id,
        room,
        fresh: paths.fresh,
        paths: std::mem::take(&mut paths.new),
        images: Vec::new(),
        shapes,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const FRAME: &str = r##"{
        "root": [1, 0, 0, 1, 10, 20],
        "paths": [{"id": "s", "d": "M0 0h1v1z", "evenOdd": true}],
        "shapes": [
            {"kind": "slice", "path": "s", "matrix": [2, 0, 0, 2, 1, 1]},
            {"kind": "eye", "matrix": [1,0,0,1,0,0],
             "mark": {"shape": "arc", "d": "M0 0q1 1 2 0", "strokeWidth": 3}},
            {"kind": "eye", "matrix": [1,0,0,1,0,0],
             "mark": {"shape": "pill", "x": 0, "y": 0, "width": 2, "height": 4, "radius": 1}},
            {"kind": "ribbon", "matrix": [1,0,0,1,0,0], "d": "M0 0L1 1",
             "gradient": {"stops": ["#ff0000", "red"], "x2": 1}},
            {"kind": "slice", "path": "missing", "matrix": [1,0,0,1,0,0]}
        ]
    }"##;

    fn read_as<'a>(
        fit: (f64, f64),
        dress: &Dress,
        paths: &mut Paths,
    ) -> Result<Drawing<'a>, String> {
        let frame = Frame::parse(FRAME, &mut Outlines::default())?;
        paths.turn();
        Ok(read(
            "codex", &frame, dress, "#112233", "#151515", fit, paths,
        ))
    }

    #[test]
    fn a_coat_stands_for_the_body_and_its_eyes() {
        let mut paths = Paths::default();
        let dress = Dress {
            coat: Some((7, [50.0, 40.0], 10.0)),
            marks: Vec::new(),
        };
        let drawing = read_as((100.0, 100.0), &dress, &mut paths).unwrap();
        // The coat and the ribbon.
        assert_eq!(drawing.shapes.len(), 2);
        assert_eq!(drawing.shapes[0].i, Some(7));
        assert_eq!(drawing.shapes[0].m, [20.0, 0.0, 0.0, 20.0, 50.0, 50.0]);
        assert_eq!(drawing.shapes[1].i, None);
    }

    #[test]
    fn shapes_come_with_their_paint_and_the_root_applied() {
        let mut paths = Paths::default();
        let drawing = read_as((100.0, 100.0), &Dress::default(), &mut paths).unwrap();
        assert_eq!(drawing.shapes.len(), 4);
        assert_eq!(drawing.paths.len(), 4);
        assert_eq!(drawing.paths[0].1, "F0 M 0 0 L 1 0 L 1 1 Z");
        assert_eq!(drawing.shapes[0].m, [2.0, 0.0, 0.0, 2.0, 11.0, 21.0]);
        assert_eq!(drawing.shapes[0].fill.as_deref(), Some("#112233"));
        assert_eq!(drawing.shapes[1].stroke.as_deref(), Some("#151515"));
        assert_eq!(drawing.shapes[1].width, Some(3.0));
        assert_eq!(drawing.shapes[3].stops, Some(vec!["#ff0000".to_owned()]));
    }

    #[test]
    fn the_box_is_laid_over_the_middle_of_the_circle() {
        let mut paths = Paths::default();
        let drawing = read_as((50.0, 60.0), &Dress::default(), &mut paths).unwrap();
        // (2, 2) times a half, then 5 in from the edge.
        assert_eq!(drawing.shapes[0].m, [1.0, 0.0, 0.0, 1.0, 10.5, 15.5]);
    }

    #[test]
    fn a_path_is_sent_once() {
        let mut paths = Paths::default();
        read_as((100.0, 100.0), &Dress::default(), &mut paths).unwrap();
        let again = read_as((100.0, 100.0), &Dress::default(), &mut paths).unwrap();
        assert!(again.paths.is_empty() && !again.fresh);
        assert_eq!(again.shapes[0].p, 0);
    }
}
