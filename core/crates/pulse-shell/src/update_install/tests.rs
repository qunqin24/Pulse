use super::*;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

const BYTES: &[u8] = b"an invented installer, long enough to arrive in two parts";
const VERSION: &str = "2.0.0";

/// A key made for the test.
fn key() -> Ed25519KeyPair {
    let document = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(document.as_ref()).unwrap()
}

fn sign(key: &Ed25519KeyPair, version: &str, bytes: &[u8]) -> Vec<u8> {
    let sha256 = digest::digest(&digest::SHA256, bytes);
    let text = statement(version, bytes.len() as u64, sha256.as_ref());
    let mut signed = STANDARD.encode(key.sign(text.as_bytes())).into_bytes();
    signed.push(b'\n');
    signed
}

/// Serves the signature and then the installer.
struct Served {
    signature: Vec<u8>,
    setup: Vec<u8>,
    failing: Option<Failed>,
    hangs: bool,
    asked: AtomicUsize,
}

#[async_trait]
impl Fetch for Arc<Served> {
    async fn fetch(&self, address: &str, ceiling: u64, sink: &mut Sink) -> Result<(), Failed> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let signature = address.ends_with(".ed25519");
        let body = if signature {
            &self.signature
        } else {
            &self.setup
        };
        if body.len() as u64 > ceiling {
            return Err(Failed::TooLarge);
        }
        for part in body.chunks(body.len().div_ceil(2).max(1)) {
            if !sink(part) {
                return Err(Failed::Sink);
            }
            if self.hangs && !signature {
                std::future::pending::<()>().await;
            }
        }
        match &self.failing {
            Some(Failed::Refused) => Err(Failed::Refused),
            Some(_) if !signature => Err(Failed::Unreachable),
            _ => Ok(()),
        }
    }
}

struct Desk {
    data: tempfile::TempDir,
    served: Arc<Served>,
    setup: Arc<Setup<Arc<Served>>>,
    files: Files,
}

type Change = Box<dyn FnOnce(&mut Served, &Ed25519KeyPair)>;

static STARTED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn started(installer: &Path) -> io::Result<()> {
    STARTED.lock().unwrap().push(installer.to_owned());
    Ok(())
}

fn desk_with(change: impl FnOnce(&mut Served, &Ed25519KeyPair)) -> Desk {
    let key = key();
    let mut served = Served {
        signature: sign(&key, VERSION, BYTES),
        setup: BYTES.to_vec(),
        failing: None,
        hangs: false,
        asked: AtomicUsize::new(0),
    };
    change(&mut served, &key);
    let served = Arc::new(served);
    let data = tempfile::tempdir().unwrap();
    let mut setup = Setup::new(served.clone(), data.path(), "1.0.0", true);
    setup.key = key.public_key().as_ref().to_vec();
    setup.start = started;
    let file = setup_name(VERSION);
    Desk {
        data,
        served,
        setup: Arc::new(setup),
        files: Files {
            setup: format!("{DOWNLOADS}v{VERSION}/{file}"),
            signature: format!("{DOWNLOADS}v{VERSION}/{file}.ed25519"),
            size: BYTES.len() as u64,
        },
    }
}

fn desk() -> Desk {
    desk_with(|_, _| {})
}

impl Desk {
    async fn download(&self, version: &str) -> Result<(), Failure> {
        let setup = self.setup.clone();
        setup
            .download(version.into(), self.files.clone(), Box::new(|_| {}))
            .await
    }
    fn left(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.data.path().join(FOLDER))
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
    fn starts(&self) -> usize {
        let folder = self.data.path();
        let all = STARTED.lock().unwrap();
        all.iter().filter(|path| path.starts_with(folder)).count()
    }
}

#[tokio::test]
async fn a_signed_installer_is_downloaded_and_run() {
    let desk = desk();
    let said = Arc::new(Mutex::new(Vec::new()));
    let heard = said.clone();
    let progress: Progress = Box::new(move |percent| heard.lock().unwrap().push(percent));
    let done = desk
        .setup
        .clone()
        .download(VERSION.into(), desk.files.clone(), progress);
    assert_eq!(done.await, Ok(()));
    assert_eq!(said.lock().unwrap().last(), Some(&100));
    let name = setup_name(VERSION);
    assert_eq!(desk.left(), [name.clone(), format!("{name}.ed25519")]);
    assert_eq!(desk.starts(), 0, "nothing runs without being asked");
    assert_eq!(desk.setup.run(VERSION, &desk.files), Ok(()));
    assert_eq!(desk.starts(), 1);
    desk.setup.sweep();
    assert!(desk.left().is_empty());
}

#[tokio::test]
async fn what_was_not_signed_is_deleted() {
    let other = key();
    let wrong_key = sign(&other, VERSION, BYTES);
    let cases: [(&str, Change); 5] = [
        (
            "another key",
            Box::new(|served, _| served.signature = wrong_key),
        ),
        (
            "an older release's signature",
            Box::new(|served, key| served.signature = sign(key, "1.9.0", BYTES)),
        ),
        (
            "other bytes of the same length",
            Box::new(|served, _| served.setup[0] ^= 1),
        ),
        (
            "cut short",
            Box::new(|served, _| served.setup.truncate(served.setup.len() - 1)),
        ),
        (
            "no signature at all",
            Box::new(|served, _| served.signature = b"<html>".to_vec()),
        ),
    ];
    for (case, change) in cases {
        let desk = desk_with(change);
        assert_eq!(desk.download(VERSION).await, Err(Failure::Check), "{case}");
        assert!(desk.left().is_empty(), "{case}");
        assert!(desk.setup.run(VERSION, &desk.files).is_err(), "{case}");
        assert_eq!(desk.starts(), 0, "{case}");
    }
}

#[tokio::test]
async fn too_large_or_cut_off_leaves_nothing() {
    let longer = desk_with(|served, _| served.setup.push(0));
    assert_eq!(longer.download(VERSION).await, Err(Failure::Check));
    assert!(longer.left().is_empty());

    let mut huge = desk();
    huge.files.size = LARGEST + 1;
    assert_eq!(huge.download(VERSION).await, Err(Failure::Check));
    assert_eq!(huge.served.asked.load(Ordering::SeqCst), 0);

    let long = desk_with(|served, _| served.signature = vec![b'a'; 300]);
    assert_eq!(long.download(VERSION).await, Err(Failure::Check));

    let cut = desk_with(|served, _| served.failing = Some(Failed::Unreachable));
    assert_eq!(cut.download(VERSION).await, Err(Failure::Network));
    assert!(cut.left().is_empty());

    let refused = desk_with(|served, _| served.failing = Some(Failed::Refused));
    assert_eq!(refused.download(VERSION).await, Err(Failure::Network));
    assert!(refused.left().is_empty());
}

#[tokio::test]
async fn a_cancelled_download_leaves_nothing() {
    let desk = desk_with(|served, _| served.hangs = true);
    let task = tokio::spawn(desk.setup.clone().download(
        VERSION.into(),
        desk.files.clone(),
        Box::new(|_| {}),
    ));
    while desk.left().is_empty() {
        tokio::task::yield_now().await;
    }
    task.abort();
    assert!(task.await.is_err());
    assert!(desk.left().is_empty());
}

#[tokio::test]
async fn a_file_changed_after_the_check_is_not_run() {
    let desk = desk();
    assert_eq!(desk.download(VERSION).await, Ok(()));
    fs::write(desk.setup.installer(VERSION), b"something else").unwrap();
    assert_eq!(desk.setup.run(VERSION, &desk.files), Err(Failure::Check));
    assert_eq!(desk.starts(), 0);
}

#[tokio::test]
async fn no_older_version_and_no_portable_copy() {
    let desk = desk();
    for version in ["1.0.0", "0.9.0", "..", "2.0.0/../x"] {
        assert_eq!(
            desk.download(version).await,
            Err(Failure::Check),
            "{version}"
        );
        assert_eq!(desk.setup.run(version, &desk.files), Err(Failure::Check));
    }
    let portable = Arc::new(Setup::new(
        desk.served.clone(),
        desk.data.path(),
        "1.0.0",
        false,
    ));
    let done = portable
        .clone()
        .download(VERSION.into(), desk.files.clone(), Box::new(|_| {}));
    assert_eq!(done.await, Err(Failure::Check));
    assert_eq!(portable.run(VERSION, &desk.files), Err(Failure::Check));
    assert_eq!(desk.served.asked.load(Ordering::SeqCst), 0);
}

#[test]
fn only_the_installed_folder_can_be_updated() {
    let local = Path::new("C:/Users/a/AppData/Local");
    let usual = Path::new("c:/users/a/appdata/local/Programs/Pulse/Pulse.exe");
    assert!(installed(usual, Some(local), |_| true));
    assert!(!installed(usual, Some(local), |_| false), "no uninstaller");
    assert!(!installed(usual, None, |_| true));
    for elsewhere in [
        "D:/Portable/Pulse/Pulse.exe",
        "C:/Users/a/AppData/Local/Programs/Pulse2/Pulse.exe",
        "C:/Users/a/AppData/Local/Programs/Pulse/Settings/PulseSettings.exe",
    ] {
        assert!(!installed(Path::new(elsewhere), Some(local), |_| true));
    }
}

#[test]
fn only_githubs_release_addresses_are_followed() {
    let allowed = |text: &str| allowed(&Url::parse(text).unwrap());
    assert!(allowed(&format!("{DOWNLOADS}v2.0.0/Pulse.exe")));
    assert!(allowed(
        "https://release-assets.githubusercontent.com/x?sig=1"
    ));
    assert!(allowed("https://objects.githubusercontent.com/x"));
    for refused in [
        "http://release-assets.githubusercontent.com/x",
        "https://github.com/someone/Pulse/releases/download/v1/x",
        "https://github.com/qunqin24/Pulse/releases/download/../../../../evil",
        "https://raw.githubusercontent.com/x",
        "https://release-assets.githubusercontent.com.example/x",
        "https://release-assets.githubusercontent.com:8443/x",
        "https://name@objects.githubusercontent.com/x",
        "file:///C:/Windows/System32/calc.exe",
    ] {
        assert!(!allowed(refused), "{refused}");
    }
}

#[test]
fn the_compiled_key_is_an_ed25519_key() {
    assert_eq!(STANDARD.decode(PUBLIC_KEY.trim()).unwrap().len(), 32);
}

/// The script that signs in CI and this file agree on what is signed.
#[cfg(unix)]
#[test]
fn what_the_script_signs_is_accepted() {
    use std::process::Command;
    let folder = tempfile::tempdir().unwrap();
    let seed = [7_u8; 32];
    let key = Ed25519KeyPair::from_seed_unchecked(&seed).unwrap();
    let public = folder.path().join("public.txt");
    fs::write(&public, STANDARD.encode(key.public_key())).unwrap();
    let setup = folder.path().join(setup_name(VERSION));
    fs::write(&setup, BYTES).unwrap();
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../Scripts/windows-update-sign.py"
    );
    let status = Command::new("python3")
        .args(["-I", script, VERSION])
        .arg(&setup)
        .arg("--public-key")
        .arg(&public)
        .env("SPARKLE_PRIVATE_KEY", STANDARD.encode(seed))
        .status()
        .unwrap();
    assert!(status.success());
    let signed = fs::read(
        folder
            .path()
            .join(format!("{}.ed25519", setup_name(VERSION))),
    )
    .unwrap();
    assert_eq!(signed, sign(&key, VERSION, BYTES));
    let sha256 = digest::digest(&digest::SHA256, BYTES);
    assert!(verify(
        key.public_key().as_ref(),
        &signed,
        VERSION,
        BYTES.len() as u64,
        sha256.as_ref()
    ));
}
