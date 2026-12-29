//! Where the rail and its card stand, and the measures of everything on the
//! rail. A port of the Mac's `DockLayout` and `PanelPlacement`; the window asks
//! at every step of a drag, so nothing here waits, reads or keeps anything.
//!
//! Screens and windows are in Windows' pixels, y downwards. What is drawn on the
//! rail is in units: a pixel is one of them at 100% and the usual size.
use crate::view::RailView;
use serde::{Deserialize, Serialize};

const RING: f64 = 36.;
const THICK: f64 = 64.;
/// The room for a figure: "100%" is the longest percentage.
const FIGURE_TALL: f64 = 16.;
const FIGURE_WIDE: f64 = 38.;
/// How much taller than its room a figure's box is, so that nothing is cut.
const SPARE: f64 = 1.;
const LEAST_GAP: f64 = 8.;
/// The least room between the last account and the first utility, which the
/// line between them stands in.
const DIVIDER: f64 = 28.;
/// How near an edge a rail has to come before it goes to it, in units that do
/// not grow with the size of the rail.
const NEAR: f64 = 32.;
/// Between the card and the end of the usable area.
const MARGIN: f64 = 8.;
/// Pixels left free at an edge where a taskbar hides itself, which comes out
/// only when the pointer reaches the edge.
const BAR_STRIP: i32 = 2;

/// Against an edge, or free: lying across, or upright. In the Mac's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Dock {
    Left,
    Top,
    Bottom,
    Across,
    Upright,
    Right,
}

impl Dock {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Across => "across",
            Self::Upright => "upright",
            Self::Right => "right",
        }
    }

    pub const ALL: [Self; 6] = [
        Self::Left,
        Self::Top,
        Self::Bottom,
        Self::Across,
        Self::Upright,
        Self::Right,
    ];

    pub fn read(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|dock| dock.id() == id)
    }

    const fn lies(self) -> bool {
        matches!(self, Self::Top | Self::Bottom | Self::Across)
    }

    pub(crate) const fn is_docked(self) -> bool {
        !matches!(self, Self::Across | Self::Upright)
    }

    const fn free(lies: bool) -> Self {
        if lies { Self::Across } else { Self::Upright }
    }

    /// The side the rail has its back to: the card opens away from it. Free, it
    /// is that of the half of the screen the rail is in.
    pub(crate) fn edge(self, across: f64, down: f64) -> Self {
        match self {
            Self::Across if down < 0.5 => Self::Top,
            Self::Across => Self::Bottom,
            Self::Upright if across < 0.5 => Self::Left,
            Self::Upright => Self::Right,
            docked => docked,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    const fn right(self) -> i32 {
        self.x + self.width
    }
    const fn bottom(self) -> i32 {
        self.y + self.height
    }
    const fn holds(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Box {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Screen {
    pub name: String,
    pub primary: bool,
    pub bounds: Area,
    /// Without the taskbar, unless that hides itself.
    pub work: Area,
    /// Pixels to a unit at the usual size.
    pub scale: f64,
    /// The edge where a taskbar hides itself.
    pub bar: Option<Dock>,
}

impl Screen {
    /// Where a rail may stand that keeps to the usable area.
    fn usable(&self) -> Area {
        let mut area = self.work;
        match self.bar {
            Some(Dock::Left) if area.x == self.bounds.x => {
                area.x += BAR_STRIP;
                area.width -= BAR_STRIP;
            }
            Some(Dock::Top) if area.y == self.bounds.y => {
                area.y += BAR_STRIP;
                area.height -= BAR_STRIP;
            }
            Some(Dock::Right) if area.right() == self.bounds.right() => area.width -= BAR_STRIP,
            Some(Dock::Bottom) if area.bottom() == self.bounds.bottom() => {
                area.height -= BAR_STRIP;
            }
            _ => {}
        }
        area
    }
}

/// A rail in the hand: the pointer, and where on the rail it took hold, in units.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hold {
    pub x: i32,
    pub y: i32,
    pub grip: Spot,
}

#[derive(Deserialize)]
#[serde(tag = "what", rename_all = "camelCase")]
pub enum Ask {
    Rail {
        rail: RailView,
        /// How many accounts there are to show.
        count: usize,
        screens: Vec<Screen>,
        hold: Option<Hold>,
    },
    Card(CardAsk),
}

#[derive(PartialEq, Serialize)]
#[serde(untagged)]
// One is made for each question and written out at once.
#[allow(clippy::large_enum_variant)]
pub enum Answer {
    Rail(Laid),
    Card(CardPlace),
}

/// None without a screen to stand on.
pub fn answer(ask: &Ask) -> Option<Answer> {
    match ask {
        Ask::Rail {
            rail,
            count,
            screens,
            hold,
        } => match hold {
            Some(hold) => carry(rail, *count, screens, *hold),
            None => {
                let screen = screens
                    .iter()
                    .find(|screen| rail.screen.as_ref() == Some(&screen.name))
                    .or_else(|| screens.iter().find(|screen| screen.primary))
                    .or_else(|| screens.first())?;
                Some(stand(rail, *count, screen, rail.dock, |_| {
                    (rail.across, rail.down)
                }))
            }
        }
        .map(Answer::Rail),
        Ask::Card(card) => Some(Answer::Card(card.place())),
    }
}

/// Everything there is to know for drawing the rail and putting it in place.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Laid {
    pub screen: String,
    pub dock: Dock,
    pub across: f64,
    pub down: f64,
    /// The side the card opens away from.
    pub edge: Dock,
    pub docked: bool,
    pub lies: bool,
    /// The rail's window.
    pub place: Area,
    /// What the card may cover.
    pub area: Area,
    /// Pixels to a unit.
    pub scale: f64,
    /// How many of the accounts there is room for. The utilities' places
    /// follow theirs.
    pub count: usize,
    /// How many of the utilities there is room for.
    pub tools: usize,
    /// The middle of the line between the accounts and the utilities.
    pub divider: Option<Spot>,
    pub width: f64,
    pub height: f64,
    /// The middle of each ring.
    pub rings: Vec<Spot>,
    /// Where each figure goes, if there are any.
    pub figures: Vec<Box>,
    /// The figures begin at their ring instead of being centred on it.
    pub beside: bool,
    /// The middle of each account's part of the rail, along it, and how far on
    /// the next one is.
    pub middles: Vec<f64>,
    pub step: f64,
    /// How far from its middle a ring can be clicked.
    pub click: Spot,
    /// The outline: its corners, and how it grows out of the edge.
    pub corner: f64,
    pub flare: f64,
    pub reach: f64,
    /// Where the pointer holds it, when it is held.
    pub grip: Option<Spot>,
}

/// The measures that the settings and the way it stands decide.
struct Measures {
    lies: bool,
    /// An account's length along the rail, and the usual gap to the next.
    item: f64,
    gap: f64,
    /// Before the first one.
    end: f64,
    thick: f64,
    /// The ring's middle, along its own part and across the rail.
    ring: (f64, f64),
    /// The figure, in the same way.
    figure: Option<Box>,
    beside: bool,
    corner: f64,
    flare: f64,
    reach: f64,
    click: Spot,
}

impl Measures {
    fn of(rail: &RailView, dock: Dock) -> Self {
        let (lies, docked) = (dock.lies(), dock.is_docked());
        let figures = if lies {
            rail.figures_across
        } else {
            rail.figures
        };
        let beside = lies && !docked && figures && rail.figures_beside;
        let stacked = figures && !beside;
        let free_stacked = stacked && lies && !docked;
        let above = stacked && rail.label_above;
        // The arc for the time until the reset stands out by five.
        let apart = 6. + if rail.clock { 5. } else { 0. };
        let tall = RING + apart + FIGURE_TALL;

        // Half the rail, so that each end is a half circle, or softened corners.
        let (corner, flare, reach) = if rail.round {
            (THICK / 2., THICK / 2., THICK / 2.)
        } else {
            (26., 24., 38.)
        };
        let docked_end = if rail.round {
            flare + corner - RING / 2. + 8.
        } else {
            46.
        };

        let pad = if free_stacked { 14. } else { 10. };
        // The arc must not come near the rail's own edge.
        let extra = if rail.clock { 10. } else { 0. };
        let lead = if above { pad } else { pad + extra };
        let into = if above { FIGURE_TALL + apart } else { 0. };
        let figure_at = if above { 0. } else { RING + apart };
        let middle = THICK / 2.;

        let (item, thick, ring, figure) = if lies && stacked {
            let ring = (FIGURE_WIDE / 2., lead + into + RING / 2.);
            let figure = Box {
                x: 0.,
                y: lead + figure_at - SPARE,
                width: FIGURE_WIDE,
                height: FIGURE_TALL + 2. * SPARE,
            };
            (FIGURE_WIDE, tall + 2. * pad + extra, ring, Some(figure))
        } else if beside {
            let figure = Box {
                x: RING + apart,
                y: middle - FIGURE_TALL / 2. - SPARE,
                width: FIGURE_WIDE,
                height: FIGURE_TALL + 2. * SPARE,
            };
            let item = RING + apart + FIGURE_WIDE;
            (item, THICK, (RING / 2., middle), Some(figure))
        } else if stacked {
            let figure = Box {
                x: 4.,
                y: figure_at - SPARE,
                width: THICK - 8.,
                height: FIGURE_TALL + 2. * SPARE,
            };
            (tall, THICK, (into + RING / 2., middle), Some(figure))
        } else {
            (RING, THICK, (RING / 2., middle), None)
        };
        let half = RING / 2.;
        Self {
            lies,
            item,
            gap: rail.spacing
                * if beside {
                    18.
                } else if free_stacked {
                    20.
                } else {
                    30.
                },
            // Free, there is no flare to keep clear of.
            end: if docked {
                docked_end
            } else {
                docked_end - flare
            },
            thick,
            ring,
            figure,
            beside,
            corner: if docked { corner } else { thick / 2. },
            flare: if docked { flare } else { 0. },
            reach: if docked { reach } else { 0. },
            // The whole breadth of the rail, but not the figure.
            click: match (lies, stacked) {
                (false, _) => Spot { x: middle, y: half },
                (true, true) => Spot { x: half, y: half },
                (true, false) => Spot { x: half, y: middle },
            },
        }
    }

    /// How many fit in `room`, and the gap between them: closer together before
    /// any is left out.
    fn fit(&self, count: usize, room: f64) -> (usize, f64) {
        let most = ((room - 2. * self.end + LEAST_GAP) / (self.item + LEAST_GAP)).max(1.) as usize;
        let count = count.min(most).max(1);
        let between = (count - 1).max(1) as f64;
        let gap = (room - 2. * self.end - count as f64 * self.item) / between;
        (count, gap.min(self.gap).max(LEAST_GAP))
    }

    /// What the line adds to the gap it stands in.
    fn divider_room(gap: f64) -> f64 {
        (DIVIDER - gap).max(0.)
    }

    /// How far before the first utility's place the line is, so that the room
    /// on both sides of it looks the same: a figure reaches further to the edge
    /// of its place than a ring does (the Mac's `dividerLead`).
    fn divider_lead(&self, rail: &RailView, gap: f64) -> f64 {
        let half = (gap + Self::divider_room(gap)) / 2.;
        if self.beside {
            return half + 4.;
        }
        // Into the gap: past a figure's room, or short of a ring's stroke.
        let (digits, ring) = (2.5, -2.);
        let labelled = !self.lies && self.figure.is_some();
        let clock = if rail.clock { 5. } else { 0. };
        let before = if labelled && !rail.label_above {
            digits
        } else {
            ring - clock
        };
        let after = if labelled && rail.label_above {
            digits
        } else {
            ring
        };
        half + (before - after) / 2.
    }

    fn length(&self, count: usize, gap: f64) -> f64 {
        2. * self.end + count as f64 * self.item + (count.max(1) - 1) as f64 * gap
    }

    const fn turned(&self, along: f64, across: f64) -> (f64, f64) {
        if self.lies {
            (along, across)
        } else {
            (across, along)
        }
    }
}

fn pixels(units: f64, scale: f64) -> i32 {
    (units * scale).round() as i32
}

/// `at`, kept between the two, the first of which wins.
fn within(at: i32, least: i32, most: i32) -> i32 {
    at.min(most).max(least)
}

/// How much of the room to move in is before `at`.
fn share(at: i32, room: i32) -> f64 {
    if room > 0 {
        (f64::from(at) / f64::from(room)).clamp(0., 1.)
    } else {
        0.5
    }
}

fn unit(ratio: f64, usual: f64) -> f64 {
    if ratio.is_finite() {
        ratio.clamp(0., 1.)
    } else {
        usual
    }
}

/// Where the rail stands on `screen`. `spot` says how far across and down the
/// room it is, given the size of the rail and that room.
fn stand(
    rail: &RailView,
    count: usize,
    screen: &Screen,
    dock: Dock,
    spot: impl Fn((i32, i32, Area)) -> (f64, f64),
) -> Laid {
    let measures = Measures::of(rail, dock);
    let scale = screen.scale * rail.size;
    // Free and not held to the edges, it goes wherever it is put, over the
    // taskbar as well.
    let room = if rail.snaps || dock.is_docked() {
        screen.usable()
    } else {
        screen.bounds
    };
    let run = f64::from(if measures.lies {
        room.width
    } else {
        room.height
    });
    // The utilities come after the accounts, and are kept when some of the
    // accounts have to be left out.
    let slots = count + rail.tools;
    let parted = count > 0 && rail.tools > 0;
    let (mut fitted, mut gap) = measures.fit(slots, run / scale);
    if parted && measures.length(fitted, gap) + Measures::divider_room(gap) > run / scale {
        (fitted, gap) = measures.fit(slots, run / scale - Measures::divider_room(LEAST_GAP));
    }
    let (accounts, tools) = if rail.tools == 0 {
        (fitted, 0)
    } else {
        let tools = rail.tools.min(fitted);
        (count.min(fitted - tools), tools)
    };
    let parted = accounts > 0 && tools > 0;
    let room_for_line = if parted {
        Measures::divider_room(gap)
    } else {
        0.
    };
    let count = fitted;
    let length = measures.length(count, gap) + room_for_line;
    let (width, height) = measures.turned(length, measures.thick);
    let (wide, tall) = (pixels(width, scale), pixels(height, scale));

    let (across, down) = spot((wide, tall, room));
    let (across, down) = (unit(across, 1.), unit(down, 0.5));
    let (free_x, free_y) = ((room.width - wide).max(0), (room.height - tall).max(0));
    let mut x = room.x + (across * f64::from(free_x)).round() as i32;
    let mut y = room.y + (down * f64::from(free_y)).round() as i32;
    match dock {
        Dock::Left => x = room.x,
        Dock::Right => x = room.x + free_x,
        Dock::Top => y = room.y,
        Dock::Bottom => y = room.y + free_y,
        // An upright rail flush with a side would look docked without being so.
        Dock::Upright if rail.snaps => {
            let kept = pixels(NEAR, screen.scale);
            x = within(x, room.x + kept, room.x + free_x - kept);
        }
        Dock::Upright | Dock::Across => {}
    }
    let step = measures.item + gap;
    let start = |index: usize| {
        let past = if index >= accounts { room_for_line } else { 0. };
        measures.end + index as f64 * step + past
    };
    let divider = parted.then(|| {
        let along = start(accounts) - measures.divider_lead(rail, gap);
        let (x, y) = measures.turned(along, measures.thick / 2.);
        Spot { x, y }
    });
    Laid {
        screen: screen.name.clone(),
        dock,
        across,
        down,
        edge: dock.edge(across, down),
        docked: dock.is_docked(),
        lies: measures.lies,
        place: Area {
            x,
            y,
            width: wide,
            height: tall,
        },
        area: screen.work,
        scale,
        count: accounts,
        tools,
        divider,
        width,
        height,
        rings: (0..count)
            .map(|index| {
                let (along, across) = measures.ring;
                let (x, y) = measures.turned(start(index) + along, across);
                Spot { x, y }
            })
            .collect(),
        figures: measures
            .figure
            .iter()
            .flat_map(|figure| {
                (0..count).map(move |index| Box {
                    x: figure.x + if measures.lies { start(index) } else { 0. },
                    y: figure.y + if measures.lies { 0. } else { start(index) },
                    ..*figure
                })
            })
            .collect(),
        beside: measures.beside,
        middles: (0..count)
            .map(|index| start(index) + measures.item / 2.)
            .collect(),
        step,
        click: measures.click,
        corner: measures.corner,
        flare: measures.flare,
        reach: measures.reach,
        grip: None,
    }
}

/// Where a rail being carried lands at this step of the drag. It goes to an edge
/// during the drag: waiting for the button to come up would make it jump away
/// from the pointer.
///
/// The top and the bottom go by the pointer, since an upright rail is most of
/// the screen tall, and so do the sides for a rail lying across. An upright rail
/// goes to a side by its own edge. Away from every edge it stands the way it
/// already does.
///
/// A rail at the top or the bottom is held further from the edge than that, so
/// there its own distance counts, or it would let go at the first movement. The
/// Mac needs this at the bottom only: its menu bar gives the same slack.
fn landing((x, y): (i32, i32), rail: Area, room: Area, now: Dock, snaps: bool, near: i32) -> Dock {
    let lies = now.lies();
    if !snaps {
        return Dock::free(lies);
    }
    let (left, right) = if lies { (x, x) } else { (rail.x, rail.right()) };
    if y - room.y <= near || (now == Dock::Top && rail.y - room.y <= near) {
        Dock::Top
    } else if room.bottom() - y <= near
        || (now == Dock::Bottom && room.bottom() - rail.bottom() <= near)
    {
        Dock::Bottom
    } else if left - room.x <= near {
        Dock::Left
    } else if room.right() - right <= near {
        Dock::Right
    } else {
        Dock::free(lies)
    }
}

fn carry(rail: &RailView, count: usize, screens: &[Screen], hold: Hold) -> Option<Laid> {
    // The screen the pointer is on, or the one it is nearest to.
    let away = |screen: &Screen| {
        let bounds = screen.bounds;
        let off = |at: i32, from: i32, to: i32| i64::from((from - at).max(at - to + 1).max(0));
        off(hold.x, bounds.x, bounds.right()).pow(2) + off(hold.y, bounds.y, bounds.bottom()).pow(2)
    };
    let screen = screens
        .iter()
        .find(|screen| screen.bounds.holds(hold.x, hold.y))
        .or_else(|| screens.iter().min_by_key(|screen| away(screen)))?;
    let scale = screen.scale * rail.size;

    // As it was, but on this screen, whose scale may be another.
    let before = stand(rail, count, screen, rail.dock, |_| (rail.across, rail.down));
    let held = Area {
        x: hold.x - pixels(hold.grip.x, scale),
        y: hold.y - pixels(hold.grip.y, scale),
        ..before.place
    };
    let dock = landing(
        (hold.x, hold.y),
        held,
        screen.usable(),
        rail.dock,
        rail.snaps,
        pixels(NEAR, screen.scale),
    );
    let after = stand(rail, count, screen, dock, |_| (rail.across, rail.down));
    let grip = if after.lies != before.lies {
        // Under the pointer by its middle: the old hold means nothing now.
        Spot {
            x: after.width / 2.,
            y: after.height / 2.,
        }
    } else {
        // Its ends are shorter off an edge. Half of that at each, so that the
        // rings stay where they are.
        Spot {
            x: hold.grip.x - (before.width - after.width) / 2.,
            y: hold.grip.y - (before.height - after.height) / 2.,
        }
    };
    let mut laid = stand(rail, count, screen, dock, |(wide, tall, room)| {
        (
            share(hold.x - pixels(grip.x, scale) - room.x, room.width - wide),
            share(hold.y - pixels(grip.y, scale) - room.y, room.height - tall),
        )
    });
    // Set free later from the settings, it stays near the edge it was at.
    match dock {
        Dock::Left => laid.across = 0.,
        Dock::Right => laid.across = 1.,
        Dock::Top => laid.down = 0.,
        Dock::Bottom => laid.down = 1.,
        Dock::Across | Dock::Upright => {}
    }
    laid.grip = Some(grip);
    Some(laid)
}

/// The card beside a ring. Its lengths are in units, its places in pixels.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardAsk {
    pub edge: Dock,
    pub rail: Area,
    pub area: Area,
    pub scale: f64,
    /// The middle of the ring, along the rail.
    pub ring: i32,
    /// The card without its tail, as tall as it would like to be.
    pub width: f64,
    pub height: f64,
    pub tail: f64,
    pub gap: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardPlace {
    /// The window. It has room for the card at every ring, so that going from
    /// one to the next moves the drawing and never the window.
    pub window: Area,
    /// The card and the gap to the rail: the pointer may be anywhere in it.
    pub reach: Area,
    /// The card without its tail, within the window, in units.
    pub x: f64,
    pub y: f64,
    pub height: f64,
    /// Where the tail points, along the rail, within the window.
    pub tip: f64,
}

impl CardAsk {
    fn place(&self) -> CardPlace {
        let (rail, area, scale) = (self.rail, self.area, self.scale);
        let px = |units: f64| pixels(units, scale);
        let (gap, tail, margin, wide) = (px(self.gap), px(self.tail), px(MARGIN), px(self.width));
        let units = |pixels: i32| f64::from(pixels) / scale;
        if self.edge.lies() {
            let opens_down = self.edge == Dock::Top;
            let room = if opens_down {
                area.bottom() - rail.bottom()
            } else {
                rail.y - area.y
            } - gap;
            let height = self.height.min(units(room - tail - margin)).max(0.);
            let left = within(
                self.ring - wide / 2,
                area.x + margin,
                area.right() - margin - wide,
            );
            // Wide enough for the card at the first ring and at the last.
            let from = (rail.x - wide / 2)
                .min(area.right() - 2 * margin - wide)
                .max(area.x);
            let to = (rail.right() + wide / 2)
                .max(area.x + 2 * margin + wide)
                .min(area.right().max(from + wide));
            let window = Area {
                x: from,
                y: if opens_down {
                    rail.bottom() + gap
                } else {
                    area.y
                },
                width: to - from,
                height: room.max(1),
            };
            let all = tail + px(height);
            return CardPlace {
                window,
                reach: Area {
                    x: left,
                    y: if opens_down {
                        rail.bottom()
                    } else {
                        rail.y - gap - all
                    },
                    width: wide,
                    height: all + gap,
                },
                x: units(left - from),
                y: if opens_down {
                    self.tail
                } else {
                    units(window.height) - self.tail - height
                },
                height,
                tip: units(self.ring - from),
            };
        }
        let on_left = self.edge == Dock::Left;
        let height = self.height.min(units(area.height) - 2. * MARGIN).max(0.);
        let tall = px(height);
        let all = px(self.width + self.tail);
        let top = within(
            self.ring - tall / 2,
            area.y + margin,
            area.bottom() - margin - tall,
        );
        CardPlace {
            window: Area {
                x: if on_left {
                    rail.right() + gap
                } else {
                    rail.x - gap - all
                },
                y: area.y,
                width: all,
                height: area.height,
            },
            reach: Area {
                x: if on_left {
                    rail.right()
                } else {
                    rail.x - gap - all
                },
                y: top,
                width: all + gap,
                height: tall,
            },
            x: if on_left { self.tail } else { 0. },
            y: units(top - area.y),
            height,
            tip: units(self.ring - area.y),
        }
    }
}

/// One of each answer, to compare its fields with those the window reads.
#[cfg(test)]
pub fn samples() -> (serde_json::Value, serde_json::Value) {
    tests::samples()
}

#[cfg(test)]
mod tests;
