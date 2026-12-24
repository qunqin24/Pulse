//! What has been said about a provider's outage, and the rules for saying the
//! next thing. Mirrors Swift's `OutageMemory` and the notification-matching
//! half of `StatusPage`.
use pulse_model::ProviderId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ServiceState {
    Operational,
    Degraded,
    PartialOutage,
    FullOutage,
    Maintenance,
    Unrecognised,
}

impl ServiceState {
    pub fn is_outage(self) -> bool {
        matches!(
            self,
            Self::Degraded | Self::PartialOutage | Self::FullOutage
        )
    }
    pub fn severity(self) -> i32 {
        match self {
            Self::Operational => 0,
            Self::Maintenance => 1,
            Self::Unrecognised => 2,
            Self::Degraded => 3,
            Self::PartialOutage => 4,
            Self::FullOutage => 5,
        }
    }
    pub fn from_feed_value(value: &str) -> Self {
        let word: String = value
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphabetic())
            .collect();
        match word.as_str() {
            "operational" => Self::Operational,
            "degradedperformance" | "degraded" => Self::Degraded,
            "partialoutage" => Self::PartialOutage,
            "fulloutage" | "majoroutage" | "outage" => Self::FullOutage,
            "undermaintenance" | "maintenance" => Self::Maintenance,
            _ => Self::Unrecognised,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Component {
    pub id: String,
    pub name: String,
    pub state: ServiceState,
    pub group: Option<String>,
}

impl Component {
    pub fn new(id: impl Into<String>, name: impl Into<String>, state: ServiceState) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            state,
            group: None,
        }
    }
    pub fn with_group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComponentRule {
    All,
    Ids(BTreeSet<String>),
    Groups(BTreeSet<String>),
    NameContains(Vec<String>),
    Except(Box<ComponentRule>),
}

impl ComponentRule {
    fn ids<const N: usize>(values: [&str; N]) -> Self {
        Self::Ids(values.into_iter().map(str::to_owned).collect())
    }
    fn groups<const N: usize>(values: [&str; N]) -> Self {
        Self::Groups(values.into_iter().map(str::to_owned).collect())
    }
    fn except(rule: Self) -> Self {
        Self::Except(Box::new(rule))
    }
    pub fn matches(&self, component: &Component) -> bool {
        match self {
            Self::All => true,
            Self::Ids(ids) => ids.contains(&component.id),
            Self::Groups(groups) => component
                .group
                .as_ref()
                .is_some_and(|group| groups.contains(group)),
            Self::NameContains(parts) => parts
                .iter()
                .any(|part| component.name.contains(part.as_str())),
            Self::Except(rule) => !rule.matches(component),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusPage {
    pub provider: ProviderId,
    pub shows: ComponentRule,
    pub notifies: ComponentRule,
}

impl StatusPage {
    pub fn notifies_about(&self, component: &Component) -> bool {
        self.shows.matches(component) && self.notifies.matches(component)
    }

    pub fn of(provider: ProviderId) -> Option<Self> {
        use ComponentRule as R;
        let page = |shows, notifies| {
            Some(Self {
                provider,
                shows,
                notifies,
            })
        };
        match provider {
            ProviderId::ClaudeCode => page(R::All, R::ids(["yyzkbfz2thpt", "k8w3r06qmzrp"])),
            ProviderId::Cursor => page(
                R::except(R::ids(["sm5wkcnqkvr9"])),
                R::ids(["rflc60xp5jp2", "vsny1qv7v86c", "mwv1g9sc7kdh"]),
            ),
            ProviderId::GrokBot => page(R::ids(["sm5wkcnqkvr9"]), R::All),
            ProviderId::Copilot => page(R::ids(["pjmpxvq2cmr2", "cnnb39dkkk82"]), R::All),
            ProviderId::Devin => page(
                R::except(R::groups(["92j5h0ttqxfb", "9ydbk2b55pk1"])),
                R::ids(["q72cy1kjpk4r", "d87cp5jknh1c"]),
            ),
            ProviderId::Windsurf => page(R::ids(["r5wf1ykd7y1m", "8q19cygxvshj"]), R::All),
            ProviderId::Augment => page(
                R::groups(["ggls38hvvftj"]),
                R::ids(["dbqzygsqp7pk", "0tc36flbwnq0", "76ldw6gg3hfn"]),
            ),
            ProviderId::Factory => page(
                R::except(R::groups(["c9sjq8nsz2kq"])),
                R::ids(["kfqc4mfdkrqx", "jfcmwr3grbyc", "z1frly8fm1l5"]),
            ),
            ProviderId::KiloCode => page(
                R::except(R::groups(["frgc645htq00"])),
                R::ids(["kdk5t7ljzmm1", "rkvq7kvz2zlh"]),
            ),
            ProviderId::Minimax => page(R::All, R::ids(["01M88QVHPTV6AG92S22V16WPHZ"])),
            ProviderId::KimiCode => page(R::groups(["cyrtlddz0q8c"]), R::All),
            ProviderId::Moonshot => page(
                R::groups(["87jpctq5cp71"]),
                R::ids(["8psr5dfdld0s", "pjrph68g94yr"]),
            ),
            ProviderId::Warp => page(
                R::All,
                R::ids(["z7hlxwbqx7ry", "z90zfbttkx9f", "7z5yq9wznb4f"]),
            ),
            ProviderId::Manus => page(R::All, R::All),
            ProviderId::Venice => page(R::All, R::ids(["6knqw5vybqzk"])),
            ProviderId::ZoomMate => page(R::ids(["n1llzwc1cxtr"]), R::All),
            ProviderId::Replicate => page(R::ids(["fvgfcmy66tdr"]), R::All),
            ProviderId::Codex => page(R::groups(["Codex"]), R::All),
            ProviderId::OpenAIPlatform => page(R::groups(["APIs"]), R::All),
            ProviderId::JetBrainsAI => page(
                R::except(R::groups(["AI Providers"])),
                R::ids(["01KX3EN535A0SKSZK3S84949V1"]),
            ),
            ProviderId::Amp => page(
                R::ids(["01KBQ3ZK9NMBWKR7DY9H7NQ17D", "01M0WN9KPF89TDEHSPQ918XHTH"]),
                R::All,
            ),
            ProviderId::Aixy => page(R::All, R::ids(["0ef6e20b-16d2-49cd-aebc-9b0c7502d56e"])),
            ProviderId::ElevenLabs => page(R::groups(["ElevenAPI"]), R::All),
            ProviderId::NotionAI => page(R::groups(["Notion AI"]), R::All),
            ProviderId::Perplexity => page(R::All, R::ids(["01M2R6E5FPASTEW3A3V8TSYHJ0"])),
            ProviderId::Poe => page(R::All, R::All),
            ProviderId::V0 => page(
                R::All,
                R::ids(["01KHYYTCKK0NS8FN857PCJB63W", "01J5EED92VTMVYNWYKYS9B1G1F"]),
            ),
            ProviderId::DeepSeek => page(R::All, R::NameContains(vec!["API".into()])),
            ProviderId::HuggingFace => page(R::All, R::ids(["306621", "84641"])),
            ProviderId::Chutes => page(R::All, R::ids(["8599285"])),
            ProviderId::Synthetic => page(
                R::All,
                R::groups(["Synthetic - API (Synthetic hosted Models)"]),
            ),
            ProviderId::DevPass => page(R::All, R::ids(["8768001"])),
            ProviderId::RaycastAI => page(R::All, R::ids(["5341215"])),
            ProviderId::TypeSafe => page(R::All, R::ids(["8735312"])),
            ProviderId::Zed => page(
                R::except(R::groups(["Delta"])),
                R::ids(["cmaw974wo0001xh7v9vfihlul", "cm75bq8t9000rsdcb9bfls8wt"]),
            ),
            ProviderId::GitKraken => page(
                R::All,
                R::ids(["clvkz1ojq2917bgo9peyj3bha", "clvkz1ok12924bgo956mkaa0r"]),
            ),
            ProviderId::AtlasCloud => page(R::All, R::All),
            ProviderId::CommandCode => page(R::All, R::All),
            ProviderId::ClinePass => page(R::All, R::All),
            ProviderId::Hyper => page(R::ids(["803945156"]), R::All),
            ProviderId::OpenCodeGo => page(R::All, R::ids(["go"])),
            ProviderId::DeepInfra => page(R::All, R::ids(["api"])),
            ProviderId::IbmBob => page(R::All, R::ids(["Chat/Code Completion", "Login/SSO"])),
            ProviderId::Gemini => page(R::All, R::All),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutageMemory {
    #[serde(default)]
    pub announced: BTreeMap<String, BTreeMap<String, ServiceState>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub worse: Vec<Component>,
    pub recovered: Vec<Component>,
}

impl Change {
    pub fn is_empty(&self) -> bool {
        self.worse.is_empty() && self.recovered.is_empty()
    }
}

impl OutageMemory {
    pub fn changes(&mut self, components: &[Component], page: ProviderId) -> Change {
        let key = page.raw().to_owned();
        let said = self.announced.get(&key).cloned().unwrap_or_default();
        let mut now: BTreeMap<String, ServiceState> = BTreeMap::new();
        let mut change = Change::default();
        for component in components {
            let before = said.get(&component.id).copied();
            if component.state.is_outage() {
                if before.is_none_or(|b| component.state.severity() > b.severity()) {
                    change.worse.push(component.clone());
                }
                now.insert(component.id.clone(), component.state);
            } else if component.state == ServiceState::Operational {
                if before.is_some() {
                    change.recovered.push(component.clone());
                }
            } else if let Some(before) = before {
                now.insert(component.id.clone(), before);
            }
        }
        if now.is_empty() {
            self.announced.remove(&key);
        } else {
            self.announced.insert(key, now);
        }
        change
    }

    pub fn keep_only(&mut self, pages: &[ProviderId]) {
        let watched: BTreeSet<&str> = pages.iter().map(|p| p.raw()).collect();
        self.announced
            .retain(|key, _| watched.contains(key.as_str()));
    }

    pub fn to_bytes(&self) -> Option<Vec<u8>> {
        serde_json::to_vec(self).ok()
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(bytes).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn component(id: &str, state: ServiceState) -> Component {
        Component::new(id, id, state)
    }

    // OutageMemoryTests.firstSighting
    #[test]
    fn first_sighting() {
        let mut memory = OutageMemory::default();
        let first = memory.changes(
            &[
                component("cli", ServiceState::PartialOutage),
                component("web", ServiceState::Operational),
            ],
            ProviderId::Codex,
        );
        assert_eq!(
            first
                .worse
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            ["cli"]
        );
        assert!(first.recovered.is_empty());
        assert!(
            memory
                .changes(
                    &[component("cli", ServiceState::PartialOutage)],
                    ProviderId::Codex
                )
                .is_empty()
        );
    }

    // OutageMemoryTests.worseAndBetter
    #[test]
    fn worse_and_better() {
        let mut memory = OutageMemory::default();
        let _ = memory.changes(
            &[component("cli", ServiceState::Degraded)],
            ProviderId::Codex,
        );
        assert_eq!(
            memory
                .changes(
                    &[component("cli", ServiceState::FullOutage)],
                    ProviderId::Codex
                )
                .worse
                .iter()
                .map(|c| c.state)
                .collect::<Vec<_>>(),
            [ServiceState::FullOutage]
        );
        assert!(
            memory
                .changes(
                    &[component("cli", ServiceState::Degraded)],
                    ProviderId::Codex
                )
                .is_empty()
        );
        assert_eq!(
            memory
                .changes(
                    &[component("cli", ServiceState::FullOutage)],
                    ProviderId::Codex
                )
                .worse
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            ["cli"]
        );
    }

    // OutageMemoryTests.recovery
    #[test]
    fn recovery() {
        let mut memory = OutageMemory::default();
        assert!(
            memory
                .changes(
                    &[component("cli", ServiceState::Operational)],
                    ProviderId::Codex
                )
                .is_empty()
        );
        let _ = memory.changes(
            &[component("cli", ServiceState::PartialOutage)],
            ProviderId::Codex,
        );
        assert_eq!(
            memory
                .changes(
                    &[component("cli", ServiceState::Operational)],
                    ProviderId::Codex
                )
                .recovered
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            ["cli"]
        );
        assert!(memory.announced.is_empty());
        assert!(
            memory
                .changes(
                    &[component("cli", ServiceState::Operational)],
                    ProviderId::Codex
                )
                .is_empty()
        );
    }

    // OutageMemoryTests.neither
    #[test]
    fn neither() {
        let mut memory = OutageMemory::default();
        assert!(
            memory
                .changes(
                    &[
                        component("cli", ServiceState::Maintenance),
                        component("web", ServiceState::Unrecognised),
                    ],
                    ProviderId::Codex
                )
                .is_empty()
        );
        assert!(memory.announced.is_empty());
        let _ = memory.changes(
            &[component("cli", ServiceState::FullOutage)],
            ProviderId::Codex,
        );
        assert!(
            memory
                .changes(
                    &[component("cli", ServiceState::Maintenance)],
                    ProviderId::Codex
                )
                .is_empty()
        );
        assert!(
            memory
                .changes(
                    &[component("cli", ServiceState::Unrecognised)],
                    ProviderId::Codex
                )
                .is_empty()
        );
        assert_eq!(
            memory
                .announced
                .get("codex")
                .and_then(|components| components.get("cli")),
            Some(&ServiceState::FullOutage)
        );
    }

    // OutageMemoryTests.vanished
    #[test]
    fn vanished() {
        let mut memory = OutageMemory::default();
        let _ = memory.changes(
            &[component("quiet", ServiceState::Degraded)],
            ProviderId::ClaudeCode,
        );
        assert!(memory.changes(&[], ProviderId::ClaudeCode).is_empty());
        assert!(memory.announced.is_empty());
        assert_eq!(
            memory
                .changes(
                    &[component("quiet", ServiceState::Degraded)],
                    ProviderId::ClaudeCode
                )
                .worse
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            ["quiet"]
        );
    }

    // OutageMemoryTests.pagesApart
    #[test]
    fn pages_apart() {
        let mut memory = OutageMemory::default();
        let _ = memory.changes(
            &[component("cli", ServiceState::Degraded)],
            ProviderId::Codex,
        );
        let _ = memory.changes(
            &[component("api", ServiceState::Operational)],
            ProviderId::ClaudeCode,
        );
        assert_eq!(
            memory
                .announced
                .get("codex")
                .and_then(|components| components.get("cli")),
            Some(&ServiceState::Degraded)
        );
    }

    // OutageMemoryTests.unwatched
    #[test]
    fn unwatched() {
        let mut memory = OutageMemory::default();
        let _ = memory.changes(
            &[component("cli", ServiceState::Degraded)],
            ProviderId::Codex,
        );
        let _ = memory.changes(
            &[component("api", ServiceState::Degraded)],
            ProviderId::DeepSeek,
        );
        memory.keep_only(&[ProviderId::DeepSeek]);
        assert_eq!(
            memory.announced.keys().cloned().collect::<Vec<_>>(),
            ["deepSeek"]
        );
        memory.keep_only(&[]);
        assert!(
            memory
                .changes(
                    &[component("cli", ServiceState::Operational)],
                    ProviderId::Codex
                )
                .is_empty()
        );
    }

    // OutageMemoryTests.persisted
    #[test]
    fn persisted() {
        let mut memory = OutageMemory::default();
        let _ = memory.changes(
            &[component("cli", ServiceState::Degraded)],
            ProviderId::Codex,
        );
        let bytes = memory.to_bytes().expect("encode");
        let decoded = OutageMemory::from_bytes(&bytes).expect("decode");
        assert_eq!(decoded, memory);
    }

    // OutageMemoryTests.notifiesAbout
    #[test]
    fn notifies_about() {
        let claude: Vec<String> = [
            "rwppv331jlwc",
            "0qbwn08sd68x",
            "k8w3r06qmzrp",
            "yyzkbfz2thpt",
            "bpp5gb3hpjcl",
            "0scnb50nvy53",
        ]
        .into_iter()
        .filter(|id| {
            StatusPage::of(ProviderId::ClaudeCode)
                .is_some_and(|page| page.notifies_about(&component(id, ServiceState::FullOutage)))
        })
        .map(str::to_owned)
        .collect();
        assert_eq!(claude, ["k8w3r06qmzrp", "yyzkbfz2thpt"]);
        let codex =
            component("anything in the Codex group", ServiceState::FullOutage).with_group("Codex");
        assert!(StatusPage::of(ProviderId::Codex).is_some_and(|page| page.notifies_about(&codex)));
        let api = component("Responses", ServiceState::FullOutage).with_group("APIs");
        assert!(!StatusPage::of(ProviderId::Codex).is_some_and(|page| page.notifies_about(&api)));
        assert!(
            StatusPage::of(ProviderId::OpenAIPlatform)
                .is_some_and(|page| page.notifies_about(&api))
        );
    }
}
