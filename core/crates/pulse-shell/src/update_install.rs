//! Downloads a new version's installer, checks it and runs it. The installer
//! carries no Windows signature, so the only thing trusted is an Ed25519
//! signature by the key the Mac app's updates are signed with, over a short
//! statement that names the version (Docs/windows-packaging.md).
use crate::{
    backend::Read,
    updates::{Files, Version, setup_name},
};
use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
use pulse_host::Host;
use pulse_native::download::{Failed, hold};
use pulse_platform::path_text;
use ring::{digest, signature};
use std::{
    fs::{self, File},
    io::{self, Read as _, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
};
use url::Url;

/// The public half of the key, as the Mac app carries it.
const PUBLIC_KEY: &str = include_str!("../../../../Scripts/sparkle-public-key.txt");
/// The installer is about 75 MB.
pub const LARGEST: u64 = 300 * 1024 * 1024;
/// 88 characters of base64 and a line ending.
const SIGNATURE_LARGEST: u64 = 256;
const FOLDER: &str = "Updates";
/// The installer's own window stays away; it starts Pulse again when it is done.
const QUIETLY: [&str; 4] = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"];
/// The only addresses a download starts at.
pub const DOWNLOADS: &str = "https://github.com/qunqin24/Pulse/releases/download/";
/// Where GitHub sends a download on to.
const STORES: [&str; 2] = [
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Network,
    /// Not the size, or not the signature, that it should have.
    Check,
    Disk,
    Start,
}

impl From<Failed> for Failure {
    fn from(failed: Failed) -> Self {
        match failed {
            Failed::Refused | Failed::Unreachable => Self::Network,
            Failed::TooLarge => Self::Check,
            Failed::Sink => Self::Disk,
        }
    }
}

/// Told how far a download is, in percent.
pub type Progress = Box<dyn Fn(u8) + Send + Sync>;

/// What can be done with a newer version.
pub trait Updater: Send + Sync {
    /// False for a portable copy or a development build, which the installer
    /// cannot update.
    fn installs(&self) -> bool;
    /// Whether it may download and install without being asked.
    fn automatic(&self) -> bool {
        self.installs()
    }
    /// Fetches and checks. Dropping the future cancels and leaves nothing.
    fn download(
        self: Arc<Self>,
        version: String,
        files: Files,
        progress: Progress,
    ) -> Read<Result<(), Failure>>;
    /// Checks once more and starts the installer, which ends this Pulse.
    fn run(&self, version: &str, files: &Files) -> Result<(), Failure>;
    /// Removes what earlier downloads left behind.
    fn sweep(&self);
}

/// A copy that is not installed: there is only the release's page.
pub struct PageOnly;

impl Updater for PageOnly {
    fn installs(&self) -> bool {
        false
    }
    fn download(self: Arc<Self>, _: String, _: Files, _: Progress) -> Read<Result<(), Failure>> {
        Box::pin(async { Err(Failure::Network) })
    }
    fn run(&self, _: &str, _: &Files) -> Result<(), Failure> {
        Err(Failure::Start)
    }
    fn sweep(&self) {}
}

/// Takes each part of a download. False stops it.
pub type Sink<'a> = dyn FnMut(&[u8]) -> bool + Send + 'a;

#[async_trait]
pub trait Fetch: Send + Sync {
    async fn fetch(&self, address: &str, ceiling: u64, sink: &mut Sink) -> Result<(), Failed>;
}

#[async_trait]
impl Fetch for Arc<Host> {
    async fn fetch(&self, address: &str, ceiling: u64, sink: &mut Sink) -> Result<(), Failed> {
        self.http()
            .download(address, &allowed, ceiling, &mut |part, _| sink(part))
            .await
    }
}

/// HTTPS, and only where GitHub serves a release of this repository.
pub fn allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|host| {
            STORES.contains(&host) || (host == "github.com" && url.as_str().starts_with(DOWNLOADS))
        })
}

/// Whether this copy is the one the installer made, which alone it can update.
pub fn installed(exe: &Path, local_data: Option<&Path>, exists: impl Fn(&Path) -> bool) -> bool {
    let (Some(folder), Some(local)) = (exe.parent(), local_data) else {
        return false;
    };
    let usual = local.join("Programs").join("Pulse");
    path_text(folder).eq_ignore_ascii_case(&path_text(&usual))
        && exists(&folder.join("unins000.exe"))
}

/// What is signed: the version, so that no other release can be offered under
/// its name, and the file's length and SHA-256. The first line keeps it apart
/// from the Mac's signatures, which are over the archive's bytes.
pub fn statement(version: &str, size: u64, sha256: &[u8]) -> String {
    let digest: String = sha256.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "Pulse for Windows update\nversion {version}\nfile {}\nsize {size}\nsha256 {digest}\n",
        setup_name(version)
    )
}

/// Whether `signed`, the contents of the `.ed25519` file, is the signature of
/// this file as this version.
pub fn verify(key: &[u8], signed: &[u8], version: &str, size: u64, sha256: &[u8]) -> bool {
    let Ok(signed) = STANDARD.decode(signed.trim_ascii()) else {
        return false;
    };
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(statement(version, size, sha256).as_bytes(), &signed)
        .is_ok()
}

/// The length and SHA-256 of what an open file holds.
fn measure(file: &mut File) -> io::Result<(u64, digest::Digest)> {
    let mut context = digest::Context::new(&digest::SHA256);
    let mut buffer = vec![0; 64 * 1024];
    let mut size = 0;
    loop {
        let read = file.read(&mut buffer)?;
        let Some(part) = buffer.get(..read).filter(|part| !part.is_empty()) else {
            return Ok((size, context.finish()));
        };
        context.update(part);
        size += read as u64;
    }
}

pub struct Setup<F> {
    fetch: F,
    folder: PathBuf,
    key: Vec<u8>,
    current: &'static str,
    installs: bool,
    start: fn(&Path) -> io::Result<()>,
}

/// Held by the caller, so nothing can change the file between the check and here.
fn start(installer: &Path) -> io::Result<()> {
    Command::new(installer)
        .args(QUIETLY)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

impl<F: Fetch + 'static> Setup<F> {
    pub fn new(fetch: F, data: &Path, current: &'static str, installs: bool) -> Self {
        Self {
            fetch,
            folder: data.join(FOLDER),
            key: STANDARD.decode(PUBLIC_KEY.trim()).unwrap_or_default(),
            current,
            installs,
            start,
        }
    }

    fn installer(&self, version: &str) -> PathBuf {
        self.folder.join(setup_name(version))
    }

    fn signature_file(&self, version: &str) -> PathBuf {
        self.folder.join(format!("{}.ed25519", setup_name(version)))
    }

    /// Newer than this build, and named so that it stays in the folder.
    fn wanted(&self, version: &str) -> bool {
        matches!(
            (Version::parse(version), Version::parse(self.current)),
            (Some(found), Some(current)) if found.follows(&current)
        )
    }

    /// The installer, held open against changes, if it is what was signed.
    fn checked(&self, file: &Path, signed: &[u8], version: &str) -> Result<File, Failure> {
        let mut held = hold(file).map_err(|_| Failure::Disk)?;
        let (size, sha256) = measure(&mut held).map_err(|_| Failure::Disk)?;
        if verify(&self.key, signed, version, size, sha256.as_ref()) {
            Ok(held)
        } else {
            Err(Failure::Check)
        }
    }

    async fn get(&self, version: &str, files: &Files, progress: Progress) -> Result<(), Failure> {
        if !self.installs || !self.wanted(version) {
            return Err(Failure::Check);
        }
        if files.size == 0 || files.size > LARGEST {
            return Err(Failure::Check);
        }
        self.sweep();
        fs::create_dir_all(&self.folder).map_err(|_| Failure::Disk)?;

        let mut signed = Vec::new();
        self.fetch
            .fetch(&files.signature, SIGNATURE_LARGEST, &mut |part| {
                signed.extend_from_slice(part);
                true
            })
            .await?;

        // Removed by itself when the download is dropped or fails.
        let mut part = tempfile::Builder::new()
            .suffix(".part")
            .tempfile_in(&self.folder)
            .map_err(|_| Failure::Disk)?;
        let (mut taken, mut said) = (0_u64, 0);
        self.fetch
            .fetch(&files.setup, files.size, &mut |bytes| {
                taken += bytes.len() as u64;
                let percent = (taken.min(files.size) * 100 / files.size) as u8;
                if percent != said {
                    said = percent;
                    progress(percent);
                }
                part.write_all(bytes).is_ok()
            })
            .await?;
        if taken != files.size {
            return Err(Failure::Check);
        }
        part.as_file().sync_all().map_err(|_| Failure::Disk)?;
        let part = part.into_temp_path();
        drop(self.checked(&part, &signed, version)?);
        fs::write(self.signature_file(version), &signed).map_err(|_| Failure::Disk)?;
        part.persist(self.installer(version))
            .map_err(|_| Failure::Disk)
    }
}

impl<F: Fetch + 'static> Updater for Setup<F> {
    fn installs(&self) -> bool {
        self.installs
    }

    fn download(
        self: Arc<Self>,
        version: String,
        files: Files,
        progress: Progress,
    ) -> Read<Result<(), Failure>> {
        Box::pin(async move { self.get(&version, &files, progress).await })
    }

    fn run(&self, version: &str, _: &Files) -> Result<(), Failure> {
        if !self.installs || !self.wanted(version) {
            return Err(Failure::Check);
        }
        let installer = self.installer(version);
        let signed = fs::read(self.signature_file(version)).map_err(|_| Failure::Disk)?;
        let held = self.checked(&installer, &signed, version)?;
        let started = (self.start)(&installer).map_err(|_| Failure::Start);
        drop(held);
        started
    }

    fn sweep(&self) {
        let Ok(entries) = fs::read_dir(&self.folder) else {
            return;
        };
        for entry in entries.flatten() {
            // A running installer cannot be removed; the next start does it.
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
