//! Every tool whose records Token spend counts: Swift's `SpendAgent.swift`.
use crate::{Environment, inputs};
use pulse_model::ProviderId;
use pulse_platform::Env;
use std::{cmp::Ordering, path::PathBuf};

macro_rules! agents {
    ($($case:ident $id:literal $source:literal $name:literal $icon:literal;)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum SpendAgent {
            $($case),+
        }
        impl SpendAgent {
            /// In the Mac's order.
            pub const ALL: &'static [Self] = &[$(Self::$case),+];
            /// Swift's raw value: what is kept in files, and the order agents are added up in.
            pub const fn id(self) -> &'static str {
                match self { $(Self::$case => $id),+ }
            }
            /// The client's name to the readers.
            pub const fn source(self) -> &'static str {
                match self { $(Self::$case => $source),+ }
            }
            pub const fn name(self) -> &'static str {
                match self { $(Self::$case => $name),+ }
            }
            const fn mark(self) -> &'static str {
                match self { $(Self::$case => $icon),+ }
            }
        }
    };
}

// Why some names carry a qualifier is written down in the Swift file.
agents! {
    ClaudeCode "claudeCode" "claude" "Claude Code" "claude";
    Codex "codex" "codex" "Codex" "openai";
    OpenCode "openCode" "opencode" "OpenCode" "opencode";
    KiloCli "kiloCLI" "kilo" "Kilo CLI" "kilocode";
    Grok "grok" "grok" "Grok Build TUI" "grok";
    KimiCli "kimiCLI" "kimi" "Kimi CLI" "kimi";
    DevinCli "devinCLI" "devin-cli" "Devin" "devin";
    Pi "pi" "pi" "Pi" "pi";
    Omp "omp" "omp" "Oh My Pi" "";
    Senpi "senpi" "senpi" "OmO Native" "";
    Kimchi "kimchi" "kimchi" "Kimchi" "";
    PrimeAgent "primeAgent" "prime-agent" "Prime Agent" "";
    Gemini "gemini" "gemini" "Gemini CLI" "gemini";
    Qwen "qwen" "qwen" "Qwen Code" "qwen";
    Amp "amp" "amp" "Amp" "amp";
    Droid "droid" "droid" "Droid" "";
    OpenClaw "openClaw" "openclaw" "OpenClaw" "openclaw";
    RooCode "rooCode" "roocode" "Roo Code" "roocode";
    KiloCode "kiloCode" "kilocode" "Kilo Code" "kilocode";
    Cline "cline" "cline" "Cline" "cline";
    CodeBuddy "codeBuddy" "codebuddy" "CodeBuddy" "tencent";
    WorkBuddy "workBuddy" "workbuddy" "WorkBuddy" "tencent";
    CherryStudio "cherryStudio" "cherrystudio" "Cherry Studio" "cherrystudio";
    CommandCode "commandCode" "commandcode" "Command Code" "commandcode";
    OpenCodeReview "openCodeReview" "opencodereview" "OpenCodeReview" "opencode";
    ZCode "zcode" "zcode" "ZCode" "";
    Hermes "hermes" "hermes" "Hermes" "hermesagent";
    Goose "goose" "goose" "Goose" "goose";
    Zed "zed" "zed" "Zed" "";
    Kiro "kiro" "kiro" "Kiro" "kiro";
    Crush "crush" "crush" "Crush" "";
    Unsloth "unsloth" "unsloth" "Unsloth" "unsloth";
    AntigravityCli "antigravityCLI" "antigravity-cli" "Antigravity CLI" "antigravity";
    AntigravityIde "antigravityIDE" "antigravity-ide" "Antigravity IDE" "antigravity";
    MiCode "micode" "micode" "MiMo Code" "xiaomimimo";
    DevinDesktop "devinDesktop" "devin-desktop" "Devin Desktop" "devin";
    Mux "mux" "mux" "Mux" "";
    Codebuff "codebuff" "codebuff" "Codebuff" "";
    Freebuff "freebuff" "freebuff" "Freebuff" "";
    JCode "jcode" "jcode" "JCode" "";
    Augment "augment" "augment" "Augment" "";
    Gjc "gjc" "gjc" "Gajae Code" "";
    Junie "junie" "junie" "Junie" "junie";
    Dsh "dsh" "dsh" "DeepSeek Harness" "deepseek";
    Fx "fx" "fx" "FX" "";
    LmStudio "lmStudio" "lmstudio" "LM Studio" "lmstudio";
    Reasonix "reasonix" "reasonix" "Reasonix" "";
    Cursor "cursor" "cursor" "Grok Build" "cursor";
    Antigravity "antigravity" "antigravity" "Antigravity (export)" "antigravity";
    Trae "trae" "trae" "Trae" "trae";
    Warp "warp" "warp" "Warp" "";
    Hindsight "hindsight" "hindsight" "Hindsight" "";
    MCode "mcode" "mcode" "MiniMax Code" "minimax";
    Copilot "copilot" "copilot" "GitHub Copilot" "github";
}

impl Ord for SpendAgent {
    fn cmp(&self, other: &Self) -> Ordering {
        self.id().cmp(other.id())
    }
}
impl PartialOrd for SpendAgent {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl SpendAgent {
    pub fn with_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|agent| agent.id() == id)
    }

    /// None for an agent without a mark of its own in the icon set.
    pub fn icon(self) -> Option<&'static str> {
        Some(self.mark()).filter(|mark| !mark.is_empty())
    }

    /// The plan whose prices count before the maker's.
    pub fn price_vendor(self) -> Option<&'static str> {
        match self {
            Self::OpenCode | Self::OpenCodeReview => Some("opencode-go"),
            Self::KiloCli | Self::KiloCode => Some("kilo"),
            Self::Cline => Some("cline-pass"),
            Self::CommandCode => Some("commandcode"),
            _ => None,
        }
    }

    /// The two whose transcripts `UsageLedgerReader` reads.
    pub fn provider(self) -> Option<ProviderId> {
        match self {
            Self::ClaudeCode => Some(ProviderId::ClaudeCode),
            Self::Codex => Some(ProviderId::Codex),
            _ => None,
        }
    }

    /// Fed by an export or a capture rather than by the agent's own store.
    pub fn requires_usage_export(self) -> bool {
        matches!(
            self,
            Self::Cursor
                | Self::Antigravity
                | Self::Trae
                | Self::Warp
                | Self::Hindsight
                | Self::MCode
        )
    }

    pub fn reports_token_counts(self) -> bool {
        !matches!(self, Self::Crush | Self::Warp | Self::Freebuff)
    }

    pub fn reports_cache_reads(self) -> bool {
        !matches!(self, Self::Goose | Self::Kiro)
    }

    /// Everywhere this agent may keep records, whether or not it is there.
    pub fn inputs(self, env: &Env, vars: &Environment) -> Vec<PathBuf> {
        let home = env.paths.home();
        match self {
            // Moved with `CLAUDE_CONFIG_DIR` and `CODEX_HOME`, as the reader follows them.
            Self::ClaudeCode => vec![env.paths.tool_folder("claude", ".claude").join("projects")],
            Self::Codex => {
                let folder = env.paths.tool_folder("codex", ".codex");
                vec![folder.join("sessions"), folder.join("archived_sessions")]
            }
            Self::OpenCode => vec![home.join(".local/share/opencode/opencode.db")],
            Self::KiloCli => vec![home.join(".local/share/kilo/kilo.db")],
            // Moved with `GROK_HOME`, as the card follows it.
            Self::Grok => vec![env.paths.tool_folder("grok", ".grok").join("sessions")],
            // Kimi Code took over from the Kimi CLI and keeps its own store.
            Self::KimiCli => {
                let moved = vars
                    .get("KIMI_CODE_HOME")
                    .filter(|folder| !folder.trim().is_empty())
                    .map_or_else(|| home.join(".kimi-code"), PathBuf::from);
                vec![home.join(".kimi/sessions"), moved.join("sessions")]
            }
            Self::DevinCli => {
                let mut stores = vec![home.join(".local/share/devin/cli/sessions.db")];
                if let Some(roaming) = env.paths.roaming_data() {
                    stores.push(roaming.join("devin/cli/sessions.db"));
                }
                stores
            }
            _ => inputs(env, self.source(), vars),
        }
    }

    /// The inputs that are there. None for an agent this computer has no records of.
    pub fn stores(self, env: &Env, vars: &Environment) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = self
            .inputs(env, vars)
            .into_iter()
            .filter(|path| env.files.exists(path))
            .collect();
        // Devin Desktop also reads the CLI's database, which alone is no
        // evidence of Desktop. An `acp-events` folder is.
        if self == Self::DevinDesktop && !found.iter().any(|path| path.ends_with("acp-events")) {
            found.clear();
        }
        found
    }

    pub fn present(env: &Env, vars: &Environment) -> Vec<Self> {
        Self::ALL
            .iter()
            .copied()
            .filter(|agent| !agent.stores(env, vars).is_empty())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_has_its_own_id_and_name() {
        assert_eq!(SpendAgent::ALL.len(), 54);
        for (at, agent) in SpendAgent::ALL.iter().enumerate() {
            assert_eq!(SpendAgent::with_id(agent.id()), Some(*agent));
            for other in &SpendAgent::ALL[at + 1..] {
                assert_ne!(agent.id(), other.id());
                assert_ne!(agent.source(), other.source());
                assert_ne!(agent.name(), other.name());
            }
        }
    }

    #[test]
    fn every_agent_is_as_the_mac_names_it() {
        let swift =
            include_str!("../../../../Sources/Pulse/Usage/SpendAgent.swift").replace("\r\n", "\n");
        let after = |start: &str| swift.split_once(start).unwrap().1;
        let sources = after("var sourceID: String {")
            .split_once("var displayName")
            .unwrap()
            .0;
        let names = after("var displayName: String {")
            .split_once("var iconProvider")
            .unwrap()
            .0;
        for agent in SpendAgent::ALL {
            let id = agent.id();
            assert!(swift.contains(&format!("    case {id}\n")), "{id}");
            assert!(
                sources.contains(&format!("case .{id}: \"{}\"", agent.source())),
                "{id}"
            );
            assert!(
                names.contains(&format!("case .{id}: \"{}\"", agent.name())),
                "{id}"
            );
        }
        let cases = swift.lines().filter(|line| {
            line.strip_prefix("    case ")
                .is_some_and(|name| !name.starts_with('.'))
        });
        assert_eq!(cases.count(), SpendAgent::ALL.len());
    }

    #[test]
    fn every_mark_is_in_the_icon_file() {
        let icons = include_str!("../../../../windows/Pulse/icons.txt");
        for mark in SpendAgent::ALL.iter().filter_map(|agent| agent.icon()) {
            assert!(
                icons
                    .lines()
                    .any(|line| line.starts_with(&format!("{mark}|"))),
                "{mark}"
            );
        }
    }
}
