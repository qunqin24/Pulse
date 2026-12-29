//! The utilities on the rail: figures about this PC, after the services' rings.
//! The rules are the Mac's (`Sources/Pulse/Usage/SystemTools.swift`,
//! `Panel/SystemToolViews.swift`, `Docs/ui/utilities.md`), over the raw figures
//! of `pulse_native::machine`. Nothing is kept or sent anywhere.
pub mod monitor;
pub mod rules;
pub mod views;

use pulse_native::{machine::Available, settings::Settings};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Tool {
    Battery,
    Cpu,
    Gpu,
    Memory,
    Network,
}

impl Tool {
    /// In the rail's order.
    pub const ALL: [Self; 5] = [
        Self::Battery,
        Self::Cpu,
        Self::Gpu,
        Self::Memory,
        Self::Network,
    ];

    /// As the Mac saves it, and as the window names it.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Battery => "battery",
            Self::Cpu => "cpu",
            Self::Gpu => "gpu",
            Self::Memory => "memory",
            Self::Network => "network",
        }
    }

    pub fn read(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.id() == id)
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Battery => "Battery",
            Self::Cpu => "CPU",
            Self::Gpu => "GPU",
            Self::Memory => "Memory",
            Self::Network => "Network speed",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Battery => "line-battery",
            Self::Cpu => "line-cpu",
            Self::Gpu => "line-circuit-board",
            Self::Memory => "line-memory-stick",
            Self::Network => "line-arrow-up-down",
        }
    }

    /// Under its switch in the settings.
    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::Battery => {
                "The charge that is left, with that of connected Bluetooth devices on its card. Turns red at 20% while on battery."
            }
            Self::Cpu => "How much of the processor is in use. Turns red at 90%.",
            Self::Gpu => "How much of the graphics processor is in use. Turns red at 90%.",
            // Not the Mac's, whose colour follows memory pressure.
            Self::Memory => {
                "How much memory is in use. It turns red when Windows reports that memory is low."
            }
            Self::Network => {
                "The current download and upload speed over Wi-Fi and cable, the local network included."
            }
        }
    }

    /// A PC without a battery is offered no battery ring, and one without GPU
    /// counters no GPU ring.
    pub const fn is_available(self, available: Available) -> bool {
        match self {
            Self::Battery => available.battery,
            Self::Gpu => available.gpu,
            Self::Cpu | Self::Memory | Self::Network => true,
        }
    }
}

/// How often the figures are read, in seconds.
pub const INTERVALS: [u64; 5] = [1, 2, 3, 5, 10];
pub const USUAL_INTERVAL: u64 = 3;

pub fn interval(settings: &Settings) -> u64 {
    if INTERVALS.contains(&settings.system_tool_interval) {
        settings.system_tool_interval
    } else {
        USUAL_INTERVAL
    }
}

pub fn is_chosen(settings: &Settings, tool: Tool) -> bool {
    settings.system_tools.iter().any(|id| id == tool.id())
}

/// Those switched on that this PC can supply, in the rail's order.
pub fn shown(settings: &Settings, available: Available) -> Vec<Tool> {
    Tool::ALL
        .into_iter()
        .filter(|tool| is_chosen(settings, *tool) && tool.is_available(available))
        .collect()
}

/// Switches one on or off. Names a newer version saved are left in place.
pub fn choose(settings: &mut Settings, tool: Tool, on: bool) {
    settings.system_tools.retain(|id| id != tool.id());
    if on {
        settings.system_tools.push(tool.id().to_owned());
        settings.system_tools.sort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_off_and_every_three_seconds_until_chosen() {
        let old: Settings = serde_json::from_str("{}").unwrap();
        let all = Available {
            battery: true,
            gpu: true,
        };
        assert!(shown(&old, all).is_empty());
        assert_eq!(interval(&old), 3);
    }

    #[test]
    fn choices_are_saved_and_read_back() {
        let mut settings = Settings::default();
        choose(&mut settings, Tool::Network, true);
        choose(&mut settings, Tool::Battery, true);
        choose(&mut settings, Tool::Battery, true);
        settings.system_tools.push("fan".into());
        settings.system_tool_interval = 10;
        let text = serde_json::to_string(&settings).unwrap();
        assert!(text.contains(r#""systemTools":["battery","network","fan"]"#));
        assert!(text.contains(r#""systemToolInterval":10"#));
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(interval(&back), 10);
        let all = Available {
            battery: true,
            gpu: true,
        };
        // The rail's order, not the saved one.
        assert_eq!(shown(&back, all), [Tool::Battery, Tool::Network]);
    }

    #[test]
    fn a_tool_the_pc_cannot_supply_is_not_offered() {
        let mut settings = Settings::default();
        for tool in Tool::ALL {
            choose(&mut settings, tool, true);
        }
        assert_eq!(
            shown(&settings, Available::default()),
            [Tool::Cpu, Tool::Memory, Tool::Network]
        );
        choose(&mut settings, Tool::Cpu, false);
        assert!(!is_chosen(&settings, Tool::Cpu));
    }
}
