//! What each robot shows: its mood, figure and colours (RobotMood, RobotCue,
//! RobotFigures, RobotAutomatic and RobotColour on the Mac).

/// Automatic's order: figures whose outline and eyes read at the size of a ring
/// come first, so a short rail gets the clearest ones.
pub const AUTOMATIC: [&str; 23] = [
    "mug",
    "ghost",
    "cat",
    "lightbulb",
    "chat",
    "cloud",
    "egg",
    "controller",
    "bunny",
    "star",
    "rocket",
    "book",
    "camera",
    "shield",
    "sprout",
    "brain",
    "bull",
    "palette",
    "magnifier",
    "witch-hat",
    "paint-brush",
    "barbell",
    "watering-can",
];

/// The figures' names, by the English keys of the Mac's strings.
pub const TITLES: [(&str, &str); 23] = [
    ("barbell", "Barbell"),
    ("book", "Book"),
    ("brain", "Brain"),
    ("bull", "Bull"),
    ("bunny", "Bunny"),
    ("camera", "Camera"),
    ("cat", "Cat"),
    ("cloud", "Cloud"),
    ("controller", "Controller"),
    ("egg", "Egg"),
    ("ghost", "Ghost"),
    ("lightbulb", "Lightbulb"),
    ("magnifier", "Magnifying glass"),
    ("mug", "Mug"),
    ("paint-brush", "Paintbrush"),
    ("palette", "Palette"),
    ("rocket", "Rocket"),
    ("shield", "Shield"),
    ("chat", "Speech bubble"),
    ("sprout", "Sprout"),
    ("star", "Star"),
    ("watering-can", "Watering can"),
    ("witch-hat", "Witch's hat"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Idle,
    Working,
    Refreshing,
    Spent,
    Asleep,
}

impl Mood {
    /// The one mood for a set of facts. The order is the rule: a refresh is the
    /// answer to a click, so it comes first; a tool that is working is working
    /// whatever the last reading said; and without a reading "spent" is only a
    /// memory. `activity` off (the ring animation switched off) withholds the
    /// first two, as it withholds the arcs they stand for.
    pub fn of(
        has_reading: bool,
        spent: bool,
        working: bool,
        refreshing: bool,
        activity: bool,
    ) -> Self {
        if activity && refreshing {
            Self::Refreshing
        } else if activity && working {
            Self::Working
        } else if !has_reading {
            Self::Asleep
        } else if spent {
            Self::Spent
        } else {
            Self::Idle
        }
    }

    /// The avatar's own state for it.
    pub fn state(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Refreshing => "thinking",
            Self::Spent => "blocked",
            Self::Asleep => "waiting",
        }
    }
}

/// Something that just happened, shown for a moment over the mood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// A limit turned over: a few turns inside its ribbons.
    Cheer,
    /// The tool finished a turn: its eyes turn to arcs.
    Nod,
}

impl Gesture {
    /// A reset outranks a finished turn: it is rarer and it is the better news.
    pub fn of(just_reset: bool, just_finished: bool) -> Option<Self> {
        match (just_reset, just_finished) {
            (true, _) => Some(Self::Cheer),
            (_, true) => Some(Self::Nod),
            _ => None,
        }
    }

    /// Seconds it shows before the mood is back.
    pub fn duration(self) -> f64 {
        match self {
            Self::Cheer => 4.5,
            Self::Nod => 3.0,
        }
    }
}

/// The same account always gets the same phase, up to a minute, so that robots
/// on one rail do not breathe and blink in step.
pub fn phase(account: &str) -> f64 {
    let sum = account
        .chars()
        .fold(7u32, |sum, c| sum.wrapping_mul(31).wrapping_add(c as u32));
    f64::from(sum % 600) / 10.0
}

/// A robot's colour in plain sRGB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
}

/// The least contrast a colour Pulse chose has against the rail.
const MINIMUM_CONTRAST: f64 = 3.0;

impl Ink {
    const fn new(red: f64, green: f64, blue: f64) -> Self {
        Self { red, green, blue }
    }

    pub fn rgb(rgb: u32) -> Self {
        let part = |shift: u32| f64::from((rgb >> shift) & 0xFF) / 255.0;
        Self::new(part(16), part(8), part(0))
    }

    pub fn from_hex(text: &str) -> Option<Self> {
        let text = text.trim();
        let digits = text.strip_prefix('#').unwrap_or(text);
        if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(digits, 16).ok().map(Self::rgb)
    }

    fn hsb(hue: f64, saturation: f64, brightness: f64) -> Self {
        let h = (hue - hue.floor()) * 6.0;
        let c = brightness * saturation;
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = brightness - c;
        Self::new(r + m, g + m, b + m)
    }

    pub fn hex(self) -> String {
        let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!(
            "#{:02x}{:02x}{:02x}",
            byte(self.red),
            byte(self.green),
            byte(self.blue)
        )
    }

    fn hue(self) -> f64 {
        let high = self.red.max(self.green).max(self.blue);
        let span = high - self.red.min(self.green).min(self.blue);
        if span <= 0.0 {
            return 0.0;
        }
        let sector = if high == self.red {
            ((self.green - self.blue) / span) % 6.0
        } else if high == self.green {
            (self.blue - self.red) / span + 2.0
        } else {
            (self.red - self.green) / span + 4.0
        };
        let hue = sector / 6.0;
        if hue < 0.0 { hue + 1.0 } else { hue }
    }

    /// Whether it has a hue worth keeping apart from. A grey has none.
    fn has_hue(self) -> bool {
        let high = self.red.max(self.green).max(self.blue);
        high > 0.0 && (high - self.red.min(self.green).min(self.blue)) / high >= 0.15
    }

    fn luminance(self) -> f64 {
        let linear = |c: f64| {
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(self.red) + 0.7152 * linear(self.green) + 0.0722 * linear(self.blue)
    }

    fn mixed(self, other: Self, t: f64) -> Self {
        Self::new(
            self.red + (other.red - self.red) * t,
            self.green + (other.green - self.green) * t,
            self.blue + (other.blue - self.blue) * t,
        )
    }

    /// The least change that makes it stand 3:1 off the rail: towards white on
    /// the dark one, towards black on the light one.
    pub fn legible(self, dark: bool) -> Self {
        let (target, panel) = if dark {
            (Self::new(1.0, 1.0, 1.0), 0.0)
        } else {
            (
                Self::new(0.0, 0.0, 0.0),
                Self::new(0.97, 0.97, 0.97).luminance(),
            )
        };
        let contrast = |ink: Self| {
            let (a, b) = (ink.luminance(), panel);
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        if contrast(self) >= MINIMUM_CONTRAST {
            return self;
        }
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..20 {
            let mid = (low + high) / 2.0;
            if contrast(self.mixed(target, mid)) < MINIMUM_CONTRAST {
                low = mid;
            } else {
                high = mid;
            }
        }
        self.mixed(target, high)
    }

    /// Near-black eyes, or near-white on a body too dark for them.
    pub fn eyes(self) -> &'static str {
        if self.luminance() < 0.18 {
            "#f0f0f0"
        } else {
            "#151515"
        }
    }
}

fn hue_distance(a: f64, b: f64) -> f64 {
    let d = (a - b).abs() % 1.0;
    d.min(1.0 - d)
}

/// Pulse's own colours for a robot whose product has none: hues a
/// twenty-fourth of the wheel apart, less those near the usage colours, which
/// say how much of a limit is gone.
fn wheel() -> Vec<Ink> {
    // Green, amber, red and spent on the dark rail, and how far to keep off each.
    let usage = [
        (Ink::new(0.00, 0.90, 0.55), 66.0),
        (Ink::new(1.00, 0.76, 0.15), 50.0),
        (Ink::new(1.00, 0.31, 0.26), 35.0),
        (Ink::new(0.85, 0.09, 0.13), 35.0),
    ];
    (0..24)
        .map(|step| f64::from(step) / 24.0)
        .filter(|hue| {
            usage
                .iter()
                .all(|(ink, clearance)| hue_distance(*hue, ink.hue()) >= clearance / 360.0)
        })
        .map(|hue| Ink::hsb(hue, 0.6, 0.95))
        .collect()
}

/// One colour a robot, in rail order. A colour somebody chose and then the
/// product's own are fixed; every other robot takes a wheel colour not yet on
/// the rail, as far in hue as it can get from its neighbours and from every
/// other, a neighbour counting double.
pub fn inks(fixed: &[Option<Ink>]) -> Vec<Ink> {
    let wheel = wheel();
    let mut result = fixed.to_vec();
    let mut used = vec![false; wheel.len()];
    let distance = |hue: f64, others: &[Option<Ink>]| {
        others
            .iter()
            .flatten()
            .filter(|ink| ink.has_hue())
            .map(|ink| hue_distance(hue, ink.hue()))
            .fold(None, |best: Option<f64>, d| {
                Some(best.map_or(d, |b| b.min(d)))
            })
            .unwrap_or(1.0)
    };
    for index in 0..result.len() {
        if result[index].is_some() {
            continue;
        }
        let neighbours = [
            index.checked_sub(1).and_then(|before| result[before]),
            result.get(index + 1).copied().flatten(),
        ];
        let all_used = used.iter().all(|used| *used);
        let mut best: Option<((f64, f64), usize)> = None;
        for (candidate, ink) in wheel.iter().enumerate() {
            if used[candidate] && !all_used {
                continue;
            }
            let near = distance(ink.hue(), &neighbours);
            let score = (near.min(distance(ink.hue(), &result) * 2.0), near);
            if best.is_none_or(|(kept, _)| score > kept) {
                best = Some((score, candidate));
            }
        }
        let chosen = best.map_or(0, |(_, candidate)| candidate);
        used[chosen] = true;
        result[index] = Some(wheel[chosen]);
    }
    result
        .into_iter()
        .map(|ink| ink.unwrap_or(wheel[0]))
        .collect()
}

/// One figure a robot, in rail order: the chosen one where there is one,
/// otherwise the next in turn that differs from both neighbours.
pub fn figures(chosen: &[Option<&'static str>]) -> Vec<&'static str> {
    let mut result: Vec<&'static str> = Vec::with_capacity(chosen.len());
    let count = AUTOMATIC.len();
    for (index, pick) in chosen.iter().enumerate() {
        let next = chosen.get(index + 1).copied().flatten();
        let previous = result.last().copied();
        let candidates = || (0..count).map(|step| AUTOMATIC[(index % count + step) % count]);
        let figure = pick.unwrap_or_else(|| {
            candidates()
                .find(|figure| Some(*figure) != previous && Some(*figure) != next)
                .or_else(|| candidates().find(|figure| Some(*figure) != previous))
                .unwrap_or(AUTOMATIC[0])
        });
        result.push(figure);
    }
    result
}

/// The figure a stored id names. One that is not offered is Automatic.
pub fn offered(id: &str) -> Option<&'static str> {
    AUTOMATIC.into_iter().find(|figure| *figure == id)
}

/// What Pulse knows about one account that has a robot.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub id: String,
    /// The product's own colour. None for a mark in black and white.
    pub brand: Option<u32>,
    /// The user's own, `#rrggbb`.
    pub colour: Option<String>,
    pub figure: Option<String>,
    pub has_reading: bool,
    pub spent: bool,
    pub working: bool,
    pub refreshing: bool,
    /// The ring may show activity.
    pub activity: bool,
    pub just_reset: bool,
    pub just_finished: bool,
    /// A second ring is inside the first, which leaves less room.
    pub second_ring: bool,
    pub dark: bool,
    /// The fluffy material, in place of the flat one.
    pub fluffy: bool,
}

/// What one robot shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Role {
    pub id: String,
    pub figure: &'static str,
    pub mood: Mood,
    pub gesture: Option<Gesture>,
    pub body: String,
    pub eyes: &'static str,
    /// The side of the figure's box: the icon's, and larger.
    pub size: f64,
    /// The circle it may be painted in: the whole inside of the ring, or of
    /// the second ring when that is drawn.
    pub room: f64,
    pub phase: f64,
    pub fluffy: bool,
}

/// The robots of a rail, in its order, so that neighbours differ.
pub fn cast(facts: &[Facts]) -> Vec<Role> {
    let chosen: Vec<Option<Ink>> = facts
        .iter()
        .map(|facts| facts.colour.as_deref().and_then(Ink::from_hex))
        .collect();
    let fixed: Vec<Option<Ink>> = facts
        .iter()
        .zip(&chosen)
        .map(|(facts, chosen)| chosen.or(facts.brand.map(Ink::rgb)))
        .collect();
    let picked: Vec<_> = facts
        .iter()
        .map(|facts| facts.figure.as_deref().and_then(offered))
        .collect();
    facts
        .iter()
        .zip(inks(&fixed))
        .zip(figures(&picked))
        .zip(chosen)
        .map(|(((facts, ink), figure), chosen)| {
            // A colour picked by hand is drawn exactly as picked.
            let body = if chosen.is_some() {
                ink
            } else {
                ink.legible(facts.dark)
            };
            Role {
                id: facts.id.clone(),
                figure,
                mood: Mood::of(
                    facts.has_reading,
                    facts.spent,
                    facts.working,
                    facts.refreshing,
                    facts.activity,
                ),
                gesture: Gesture::of(facts.just_reset, facts.just_finished),
                body: body.hex(),
                eyes: body.eyes(),
                // The icon's 20 points, or 16 inside a second ring.
                size: if facts.second_ring {
                    16.0 * 1.1
                } else {
                    20.0 * 1.35
                },
                room: if facts.second_ring { 18.0 } else { 28.0 },
                phase: phase(&facts.id),
                fluffy: facts.fluffy,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(id: &str) -> Facts {
        Facts {
            id: id.into(),
            has_reading: true,
            activity: true,
            dark: true,
            ..Facts::default()
        }
    }

    #[test]
    fn the_order_of_the_moods() {
        use Mood::*;
        assert_eq!(Mood::of(false, true, true, true, true), Refreshing);
        assert_eq!(Mood::of(false, true, true, false, true), Working);
        assert_eq!(Mood::of(false, true, false, false, true), Asleep);
        assert_eq!(Mood::of(true, true, false, false, true), Spent);
        assert_eq!(Mood::of(true, false, false, false, true), Idle);
        assert_eq!(Mood::of(true, false, true, true, false), Idle);
    }

    #[test]
    fn a_reset_outranks_a_finished_turn() {
        assert_eq!(Gesture::of(true, true), Some(Gesture::Cheer));
        assert_eq!(Gesture::of(false, true), Some(Gesture::Nod));
        assert_eq!(Gesture::of(false, false), None);
    }

    #[test]
    fn the_phase_is_the_macs() {
        // ((7 * 31 + 'a') % 600) / 10
        assert_eq!(phase("a"), 31.4);
        assert_eq!(phase("codex"), phase("codex"));
    }

    #[test]
    fn automatic_figures_differ_from_their_neighbours() {
        assert_eq!(figures(&[None, None, None]), ["mug", "ghost", "cat"]);
        assert_eq!(figures(&[None, Some("mug")]), ["ghost", "mug"]);
        assert_eq!(
            figures(&[Some("ghost"), None, Some("cat")]),
            ["ghost", "lightbulb", "cat"]
        );
        assert_eq!(offered("unicorn"), None);
    }

    #[test]
    fn the_wheel_keeps_off_the_usage_colours() {
        let wheel = wheel();
        assert!(!wheel.is_empty());
        for ink in wheel {
            // Nothing from red through green: what is left is blue to magenta.
            assert!(ink.hue() > 0.5 && ink.hue() < 0.95, "{}", ink.hex());
        }
    }

    #[test]
    fn colours_without_a_product_differ_and_fixed_ones_stay() {
        let claude = Ink::rgb(0xD97757);
        let inks = inks(&[None, Some(claude), None, None]);
        assert_eq!(inks[1], claude);
        assert!(inks[0] != inks[2] && inks[2] != inks[3] && inks[0] != inks[3]);
    }

    #[test]
    fn a_dark_brand_is_lightened_and_a_chosen_colour_is_not() {
        let dark = Ink::rgb(0x101040);
        assert!(dark.legible(true).luminance() >= 0.1);
        assert_eq!(dark.legible(false), dark);
        let mut own = facts("codex");
        own.colour = Some("#101040".into());
        let roles = cast(&[own]);
        assert_eq!(roles[0].body, "#101040");
        assert_eq!(roles[0].eyes, "#f0f0f0");
    }

    #[test]
    fn a_second_ring_makes_the_figure_smaller() {
        let mut inner = facts("claudeCode");
        inner.second_ring = true;
        let roles = cast(&[facts("codex"), inner]);
        assert_eq!((roles[0].size, roles[0].room), (27.0, 28.0));
        assert!((roles[1].size - 17.6).abs() < 1e-9);
        assert_ne!(roles[0].figure, roles[1].figure);
    }
}
