//! Where the providers look for files on Windows, seen by what they open.
#![allow(clippy::unwrap_used)]
use pulse_model::{AccountKey, Instant, ProviderId, UsageSource};
use pulse_platform::{
    Env, Files, Paths,
    replay::{FixedPaths, WindowsPaths, offline},
};
use pulse_providers::{FetchContext, ProviderSettings, registry};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// A home with a space and a name that is not English.
const HOME: &str = "/users/张 伟";

/// Holds nothing, and remembers what was asked for.
#[derive(Default)]
struct Asked(Mutex<BTreeSet<PathBuf>>);

impl Asked {
    fn note(&self, path: &Path) {
        self.0.lock().unwrap().insert(path.to_owned());
    }
}

impl Files for Asked {
    fn read(&self, path: &Path) -> Option<Vec<u8>> {
        self.note(path);
        None
    }
    fn list(&self, path: &Path) -> Vec<PathBuf> {
        self.note(path);
        Vec::new()
    }
    fn exists(&self, path: &Path) -> bool {
        self.note(path);
        false
    }
    fn modified(&self, path: &Path) -> Option<Instant> {
        self.note(path);
        None
    }
}

async fn opened(provider: ProviderId, paths: Arc<dyn Paths>) -> BTreeSet<PathBuf> {
    let files = Arc::new(Asked::default());
    let mut env: Env = offline(HOME.into(), Instant::UNIX_EPOCH);
    env.files = files.clone();
    env.paths = paths;
    let settings = ProviderSettings::default();
    let context = FetchContext {
        account: AccountKey::primary(provider),
        credential: None,
        server_address: None,
        site: None,
        source: UsageSource::Automatic,
        settings: &settings,
        env: &env,
    };
    registry::lookup(provider).unwrap().fetch(context).await;
    files.0.lock().unwrap().clone()
}

fn home(rest: &str) -> PathBuf {
    Path::new(HOME).join(rest)
}

fn moved() -> WindowsPaths {
    WindowsPaths::new(HOME, "/data")
        .moved("claude", "/d/claude")
        .moved("codex", "/d/codex")
        .moved("gemini", "/d/holder")
        .moved("grok", "/d/grok")
        .moved("huggingface", "/d/hf")
}

fn usual() -> FixedPaths {
    FixedPaths {
        home: HOME.into(),
        data: "/data".into(),
        configs: Default::default(),
    }
}

#[tokio::test]
async fn moved_folders_are_read_instead_of_the_usual_ones() {
    for (provider, there, here) in [
        (
            ProviderId::ClaudeCode,
            "/d/claude/.credentials.json",
            ".claude/.credentials.json",
        ),
        (ProviderId::Codex, "/d/codex/auth.json", ".codex/auth.json"),
        (ProviderId::Grok, "/d/grok/auth.json", ".grok/auth.json"),
        (
            ProviderId::Gemini,
            "/d/holder/.gemini/settings.json",
            ".gemini/settings.json",
        ),
        (
            ProviderId::HuggingFace,
            "/d/hf/token",
            ".cache/huggingface/token",
        ),
    ] {
        let asked = opened(provider, Arc::new(moved())).await;
        assert!(asked.contains(Path::new(there)), "{there}: {asked:?}");
        assert!(!asked.contains(&home(here)), "{here}");
        // With nothing set, as on the Mac.
        let asked = opened(provider, Arc::new(usual())).await;
        assert!(asked.contains(&home(here)), "{here}: {asked:?}");
    }
}

#[tokio::test]
async fn hugging_face_decides_in_its_own_order() {
    for (tool, to, file) in [
        ("huggingface-token", "/d/secret", "/d/secret"),
        ("xdg-cache", "/d/cache", "/d/cache/huggingface/token"),
    ] {
        let paths = WindowsPaths::new(HOME, "/data").moved(tool, to);
        let asked = opened(ProviderId::HuggingFace, Arc::new(paths)).await;
        assert!(asked.contains(Path::new(file)), "{asked:?}");
    }
}

#[tokio::test]
async fn hermes_and_jetbrains_are_looked_for_under_app_data() {
    let windows = || Arc::new(WindowsPaths::new(HOME, "/data"));
    let hermes = opened(ProviderId::NousPortal, windows()).await;
    assert!(hermes.contains(&home("AppData/Local/hermes/auth.json")));
    assert!(hermes.contains(&home(".hermes/auth.json")));
    let ides = opened(ProviderId::JetBrainsAI, windows()).await;
    assert!(
        ides.contains(&home("AppData/Roaming/JetBrains")),
        "{ides:?}"
    );
    assert!(ides.contains(&home("AppData/Roaming/Google")));

    // The names and what is under them are the Mac app's.
    let devin = opened(ProviderId::Devin, windows()).await;
    let store = "User/globalStorage/state.vscdb";
    assert!(
        devin
            .iter()
            .any(|path| path.starts_with(home("AppData/Roaming/Devin"))),
        "{devin:?}"
    );
    assert!(devin.iter().all(|path| !path.starts_with(home("Library"))));
    assert!(devin.contains(&home("AppData/Roaming/Windsurf").join(store)));

    for provider in [
        ProviderId::NousPortal,
        ProviderId::JetBrainsAI,
        ProviderId::Devin,
    ] {
        let asked = opened(provider, Arc::new(usual())).await;
        assert!(asked.iter().all(|path| !path.starts_with(home("AppData"))));
    }
}
