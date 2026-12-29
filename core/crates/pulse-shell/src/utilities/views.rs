//! What the window is told about each tool: the figure on the rail, and what
//! its card holds. Everything is in words already.
use super::{
    Tool,
    rules::{self, Device, Load, Speed},
};
use crate::{history, words::Words};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BatteryNow {
    pub charge: Option<f64>,
    pub plugged_in: bool,
    pub charging: bool,
    pub seconds_left: Option<u64>,
}

impl BatteryNow {
    /// Red on battery alone.
    pub fn is_low(self) -> bool {
        !self.plugged_in
            && self
                .charge
                .is_some_and(|charge| charge <= rules::LOW_BATTERY)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemoryNow {
    pub used: u64,
    pub total: u64,
    pub low: Option<bool>,
}

/// The figures as they stand. None for one that has not been read, or could
/// not be.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub battery: Option<BatteryNow>,
    pub devices: Vec<Device>,
    pub cpu: Option<f64>,
    pub gpu: Option<(f64, Option<u64>)>,
    pub memory: Option<MemoryNow>,
    /// The last minute, newest last.
    pub speeds: Vec<Speed>,
    /// How many samples a minute holds.
    pub slots: usize,
    /// None until the first list is in.
    pub cpu_apps: Option<Vec<Load>>,
    pub gpu_apps: Option<Vec<Load>>,
    pub memory_apps: Option<Vec<Load>>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Message {
    pub tools: Readings,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Readings {
    pub readings: Vec<Reading>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub id: Tool,
    pub icon: &'static str,
    /// Under the ring, "—" without a reading.
    pub figure: String,
    /// None draws an empty ring. The network has no ring at all.
    pub fraction: Option<f64>,
    /// Red. Otherwise the panel's own ink: green is for a service's limit.
    pub warning: bool,
    pub has_reading: bool,
    /// The network's two figures, in place of a ring.
    pub speeds: Option<Speeds>,
    /// Said for the ring.
    pub spoken: String,
    pub card: Card,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Speeds {
    pub up: String,
    pub down: String,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Card {
    pub title: String,
    /// Beside the title. The network has none.
    pub figure: Option<String>,
    pub curve: Option<Curve>,
    pub rows: Vec<Row>,
    pub apps: Option<Apps>,
    pub devices: Option<Devices>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Row {
    pub label: String,
    pub value: String,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Curve {
    /// Points across and up, 0 to 1. New ones come in at the right.
    pub down: Vec<[f64; 2]>,
    pub up: Vec<[f64; 2]>,
    pub caption: String,
    pub highest: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Apps {
    pub title: String,
    /// The room kept from the start, so the card does not grow under the
    /// pointer.
    pub room: usize,
    pub rows: Vec<App>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct App {
    pub name: String,
    pub value: String,
    /// Its program, for the icon.
    pub path: Option<String>,
    /// The icon where there is no program to take it from.
    pub mark: &'static str,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Devices {
    pub title: String,
    pub rows: Vec<DeviceRow>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct DeviceRow {
    pub name: String,
    pub figure: String,
    pub fraction: f64,
    pub low: bool,
}

/// An idle line lies flat instead of being blown up to the top.
const LEAST_TOP: f64 = 10_000.;

impl State {
    pub fn message(&self, words: &Words, tools: &[Tool]) -> Message {
        Message {
            tools: Readings {
                readings: tools
                    .iter()
                    .map(|tool| self.reading(words, *tool))
                    .collect(),
            },
        }
    }

    fn full(words: &Words, speed: f64) -> String {
        words.fill("%@/s", &[&rules::network_bytes(words.language, speed)])
    }

    fn reading(&self, words: &Words, tool: Tool) -> Reading {
        let battery = self.battery.unwrap_or_default();
        let (fraction, warning) = match tool {
            Tool::Battery => (battery.charge, battery.is_low()),
            Tool::Cpu => (self.cpu, self.cpu.is_some_and(|share| share >= rules::BUSY)),
            Tool::Gpu => {
                let busy = self.gpu.map(|(busy, _)| busy);
                (busy, busy.is_some_and(|share| share >= rules::BUSY))
            }
            // Never by its share: Windows keeps memory in use on purpose.
            Tool::Memory => (
                self.memory
                    .filter(|memory| memory.total > 0)
                    .map(|memory| (memory.used as f64 / memory.total as f64).min(1.)),
                self.memory.is_some_and(|memory| memory.low == Some(true)),
            ),
            // A speed is a share of nothing.
            Tool::Network => (None, false),
        };
        let now = self.speeds.last().copied();
        let figure = fraction.map_or_else(|| "—".to_owned(), rules::percent);
        let has_reading = match tool {
            Tool::Network => now.is_some(),
            _ => fraction.is_some(),
        };
        let spoken = match (tool, now) {
            (Tool::Network, Some((down, up))) => words.fill(
                "Download %@, upload %@",
                &[&Self::full(words, down), &Self::full(words, up)],
            ),
            _ if has_reading => figure.clone(),
            _ => words.say("No reading"),
        };
        let speeds = (tool == Tool::Network).then(|| {
            let short = |speed: Option<f64>| {
                speed.map_or_else(
                    || "—".to_owned(),
                    |speed| rules::short_speed(words.language, speed),
                )
            };
            Speeds {
                up: short(now.map(|(_, up)| up)),
                down: short(now.map(|(down, _)| down)),
            }
        });
        let icon = match tool {
            Tool::Battery if battery.plugged_in => "line-battery-charging",
            _ => tool.icon(),
        };
        Reading {
            id: tool,
            icon,
            card: self.card(words, tool, &figure),
            figure,
            fraction,
            warning,
            has_reading,
            speeds,
            spoken,
        }
    }

    fn card(&self, words: &Words, tool: Tool, figure: &str) -> Card {
        let apps = |list: &Option<Vec<Load>>, amount: &dyn Fn(f64) -> String| Apps {
            title: words.say("Using the most"),
            room: rules::SHOWN_APPS,
            rows: list
                .iter()
                .flatten()
                .map(|load| App {
                    name: load.name.clone(),
                    value: amount(load.amount),
                    path: load.path.clone(),
                    // The window manager draws every app's windows.
                    mark: if load.name.eq_ignore_ascii_case("dwm") {
                        "line-monitor"
                    } else {
                        "line-terminal"
                    },
                })
                .collect(),
        };
        Card {
            title: words.say(tool.title()),
            figure: (tool != Tool::Network).then(|| figure.to_owned()),
            curve: (tool == Tool::Network).then(|| self.curve(words)),
            rows: self.rows(words, tool),
            apps: match tool {
                Tool::Cpu => Some(apps(&self.cpu_apps, &rules::percent)),
                Tool::Gpu => Some(apps(&self.gpu_apps, &rules::percent)),
                Tool::Memory => Some(apps(&self.memory_apps, &|bytes| {
                    rules::memory_bytes(words.language, bytes as u64)
                })),
                Tool::Battery | Tool::Network => None,
            },
            devices: (tool == Tool::Battery && !self.devices.is_empty()).then(|| Devices {
                title: words.say("Connected devices"),
                rows: self
                    .devices
                    .iter()
                    .map(|device| DeviceRow {
                        name: device.name.clone(),
                        figure: rules::percent(device.charge),
                        fraction: device.charge,
                        low: device.charge <= rules::LOW_BATTERY,
                    })
                    .collect(),
            }),
        }
    }

    fn rows(&self, words: &Words, tool: Tool) -> Vec<Row> {
        let row = |label: &str, value: String| Row {
            label: words.say(label),
            value,
        };
        match tool {
            Tool::Battery => {
                let Some(battery) = self.battery else {
                    return vec![row("Power", words.say("No reading"))];
                };
                let power = if !battery.plugged_in {
                    "On battery"
                } else if battery.charging {
                    "Charging"
                } else if battery.charge.is_some_and(|charge| charge >= 1.) {
                    "Fully charged"
                } else {
                    "Plugged in, not charging"
                };
                let mut rows = vec![row("Power", words.say(power))];
                // Windows gives no time until full.
                if let Some(left) = battery
                    .seconds_left
                    .filter(|left| !battery.plugged_in && *left > 0)
                {
                    let left = i64::try_from(left).unwrap_or(i64::MAX / 2);
                    rows.push(row("Time remaining", history::length(words, left)));
                }
                rows
            }
            Tool::Cpu => Vec::new(),
            Tool::Gpu => self
                .gpu
                .and_then(|(_, memory)| memory)
                .map(|bytes| row("Memory in use", rules::memory_bytes(words.language, bytes)))
                .into_iter()
                .collect(),
            Tool::Memory => {
                let Some(memory) = self.memory else {
                    return Vec::new();
                };
                let mut rows = vec![row(
                    "In use",
                    format!(
                        "{} / {}",
                        rules::memory_bytes(words.language, memory.used),
                        rules::memory_bytes(words.language, memory.total)
                    ),
                )];
                if let Some(low) = memory.low {
                    let pressure = if low { "Critical" } else { "Normal" };
                    rows.push(row("Memory pressure", words.say(pressure)));
                }
                rows
            }
            Tool::Network => {
                let now = self.speeds.last();
                let said = |speed: Option<f64>| {
                    speed.map_or_else(|| "—".to_owned(), |speed| Self::full(words, speed))
                };
                vec![
                    row("Download", said(now.map(|speed| speed.0))),
                    row("Upload", said(now.map(|speed| speed.1))),
                ]
            }
        }
    }

    fn curve(&self, words: &Words) -> Curve {
        let highest = self
            .speeds
            .iter()
            .fold(0f64, |most, (down, up)| most.max(*down).max(*up));
        let top = highest.max(LEAST_TOP);
        let steps = self.slots.saturating_sub(1).max(1) as f64;
        let count = self.speeds.len();
        let line = |value: fn(&Speed) -> f64| -> Vec<[f64; 2]> {
            if count < 2 {
                return Vec::new();
            }
            self.speeds
                .iter()
                .enumerate()
                .map(|(index, speed)| {
                    let across = 1. - (count - 1 - index) as f64 / steps;
                    [across.max(0.), (value(speed) / top).clamp(0., 1.)]
                })
                .collect()
        };
        Curve {
            down: line(|speed| speed.0),
            up: line(|speed| speed.1),
            caption: words.say("Last minute"),
            highest: (count > 0).then(|| words.fill("Highest %@", &[&Self::full(words, highest)])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words() -> Words {
        Words::new("en")
    }

    fn reading(state: &State, tool: Tool) -> Reading {
        state.reading(&words(), tool)
    }

    #[test]
    fn what_was_not_read_is_shown_as_missing_and_not_as_nothing() {
        let state = State::default();
        for tool in Tool::ALL {
            let shown = reading(&state, tool);
            assert_eq!(shown.fraction, None, "{tool:?}");
            assert!(!shown.has_reading && !shown.warning);
            assert_eq!(shown.spoken, "No reading");
            assert_eq!(shown.figure, "—");
        }
        let network = reading(&state, Tool::Network);
        assert_eq!(network.card.figure, None);
        assert_eq!(network.speeds.unwrap().down, "—");
        assert_eq!(network.card.rows[0].value, "—");
        assert_eq!(network.card.curve.unwrap().highest, None);
        let battery = reading(&state, Tool::Battery);
        assert_eq!(battery.card.rows[0].value, "No reading");
        // The room for the list is there before the list is.
        let apps = reading(&state, Tool::Cpu).card.apps.unwrap();
        assert_eq!((apps.room, apps.rows.len()), (4, 0));
    }

    fn battery(charge: f64, plugged_in: bool) -> State {
        State {
            battery: Some(BatteryNow {
                charge: Some(charge),
                plugged_in,
                charging: false,
                seconds_left: Some(5400),
            }),
            ..State::default()
        }
    }

    #[test]
    fn a_battery_is_red_when_low_and_on_battery_alone() {
        assert!(reading(&battery(0.2, false), Tool::Battery).warning);
        assert!(!reading(&battery(0.21, false), Tool::Battery).warning);
        let charging = reading(&battery(0.05, true), Tool::Battery);
        assert!(!charging.warning);
        assert_eq!(charging.icon, "line-battery-charging");
        assert_eq!(charging.card.rows[0].value, "Plugged in, not charging");
        // Windows gives no time until full.
        assert_eq!(charging.card.rows.len(), 1);
        let out = reading(&battery(0.5, false), Tool::Battery);
        assert_eq!(out.card.rows[0].value, "On battery");
        assert_eq!(out.card.rows[1].label, "Time remaining");
        let full = reading(&battery(1., true), Tool::Battery);
        assert_eq!(full.card.rows[0].value, "Fully charged");
    }

    #[test]
    fn processors_turn_red_at_ninety_and_memory_only_on_windows_word() {
        let mut state = State {
            cpu: Some(0.9),
            gpu: Some((0.89, None)),
            memory: Some(MemoryNow {
                used: 99,
                total: 100,
                low: Some(false),
            }),
            ..State::default()
        };
        assert!(reading(&state, Tool::Cpu).warning);
        assert!(!reading(&state, Tool::Gpu).warning);
        assert!(reading(&state, Tool::Gpu).card.rows.is_empty());
        let full = reading(&state, Tool::Memory);
        assert!(!full.warning);
        assert_eq!(full.card.rows[1].value, "Normal");
        state.memory = Some(MemoryNow {
            used: 10,
            total: 100,
            low: Some(true),
        });
        assert!(reading(&state, Tool::Memory).warning);
        // Not asked, so nothing is said of it.
        state.memory = Some(MemoryNow {
            used: 10,
            total: 100,
            low: None,
        });
        assert_eq!(reading(&state, Tool::Memory).card.rows.len(), 1);
    }

    #[test]
    fn the_network_is_never_coloured_and_its_curve_ends_at_the_right() {
        let state = State {
            speeds: vec![(0., 0.), (2_000., 1_000.), (4_000., 500.)],
            slots: 5,
            ..State::default()
        };
        let network = reading(&state, Tool::Network);
        assert!(!network.warning && network.has_reading);
        assert_eq!(network.spoken, "Download 4 kB/s, upload 0 kB/s");
        let curve = network.card.curve.unwrap();
        // A quiet line lies flat: the top is at least 10 kB a second.
        assert_eq!(curve.down, [[0.5, 0.], [0.75, 0.2], [1., 0.4]]);
        assert_eq!(curve.highest.as_deref(), Some("Highest 4 kB/s"));
    }
}
