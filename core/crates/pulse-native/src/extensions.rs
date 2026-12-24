//! The user's extensions: a folder each, found without running anything, and
//! run on request. The rules are the Mac's (`PulseExtension.swift`), except
//! which files can be a program; see `Docs/extensions.md`.
use crate::processes;
use pulse_platform::ProcessError;
use std::{
    cmp::Ordering,
    collections::{BTreeSet, HashMap},
    ffi::{OsStr, OsString},
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
    time::Duration,
};

pub const MANIFEST: &str = "pulse-extension.json";
pub const SCHEMA: i64 = 1;
/// Past it the bytes are dropped and the report fails to parse.
pub const OUTPUT_CEILING: usize = 256 * 1024;
const DEFAULT_TIMEOUT: f64 = 20.;
/// A pass waits for every extension, so this bounds how late every other ring
/// can be.
const TIMEOUT_RANGE: (f64, f64) = (1., 60.);
/// A manifest is a few hundred bytes.
const MANIFEST_CEILING: u64 = 64 * 1024;
const ICON_CEILING: u64 = 256 * 1024;
const ICON_SIDE: u32 = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extension {
    /// Also the account's slot.
    pub id: String,
    pub name: String,
    /// Links resolved.
    pub folder: PathBuf,
    pub program: PathBuf,
    pub timeout: Duration,
    /// A PNG, held from the scan.
    pub icon: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    NoManifest,
    UnreadableManifest,
    UnsupportedSchema(i64),
    InvalidId,
    MissingName,
    ProgramOutside,
    ProgramMissing,
    DuplicateId(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub folder: String,
    pub reason: Reason,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    pub extensions: Vec<Extension>,
    pub problems: Vec<Problem>,
    /// False when the folder is there but could not be listed, so that nothing
    /// is concluded about what has gone.
    pub listed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    CouldNotStart,
    TimedOut,
    Exited,
}

/// Shows a folder in the file manager. Nothing but a folder: the same call
/// would start a program.
pub fn open_folder(folder: &Path) -> bool {
    if !folder.is_dir() {
        return false;
    }
    #[cfg(windows)]
    {
        folder.to_str().is_some_and(crate::win_open::open)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Hidden entries and plain files are skipped. Never runs anything.
pub fn scan(folder: &Path) -> Scan {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => {
            return Scan {
                listed: error.kind() == std::io::ErrorKind::NotFound,
                ..Scan::default()
            };
        }
    };
    let mut folders: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        // A link to a folder is not one.
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| !hidden(entry))
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, entry.path())
        })
        .collect();
    folders.sort_by(|a, b| natural(&a.0, &b.0));

    let mut scan = Scan {
        listed: true,
        ..Scan::default()
    };
    let mut taken = BTreeSet::new();
    for (name, directory) in folders {
        let found = load(&directory).and_then(|found| {
            // First in name order keeps it.
            if taken.insert(found.id.clone()) {
                Ok(found)
            } else {
                Err(Reason::DuplicateId(found.id))
            }
        });
        match found {
            Ok(found) => scan.extensions.push(found),
            Err(reason) => scan.problems.push(Problem {
                folder: name,
                reason,
            }),
        }
    }
    scan
}

fn hidden(entry: &fs::DirEntry) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN: u32 = 0x2;
        if entry
            .metadata()
            .is_ok_and(|meta| meta.file_attributes() & HIDDEN != 0)
        {
            return true;
        }
    }
    entry.file_name().to_string_lossy().starts_with('.')
}

/// Names in the order a file manager lists them: case aside, digits as numbers.
fn natural(a: &str, b: &str) -> Ordering {
    let lower = |text: &str| {
        text.chars()
            .flat_map(char::to_lowercase)
            .collect::<Vec<_>>()
    };
    let (x, y) = (lower(a), lower(b));
    let (mut i, mut j) = (0, 0);
    let digits = |text: &[char], from: &mut usize| {
        let start = *from;
        while text.get(*from).is_some_and(char::is_ascii_digit) {
            *from += 1;
        }
        let run: String = text[start..*from].iter().collect();
        run.trim_start_matches('0').to_owned()
    };
    while i < x.len() && j < y.len() {
        let order = if x[i].is_ascii_digit() && y[j].is_ascii_digit() {
            let (one, other) = (digits(&x, &mut i), digits(&y, &mut j));
            one.len().cmp(&other.len()).then_with(|| one.cmp(&other))
        } else {
            let order = x[i].cmp(&y[j]);
            i += 1;
            j += 1;
            order
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    (x.len() - i).cmp(&(y.len() - j)).then_with(|| a.cmp(b))
}

/// **Not a style rule**: the id becomes `extension#<id>`, and account ids split
/// on `#` and rail slots on `@`.
pub fn is_valid_id(id: &str) -> bool {
    let leading = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    (1..=64).contains(&id.len())
        && id.bytes().next().is_some_and(leading)
        && id.bytes().all(|c| leading(c) || b".-_".contains(&c))
}

struct Manifest {
    schema: i64,
    id: String,
    name: String,
    executable: String,
    timeout: Option<f64>,
    icon: Option<String>,
}

fn manifest(bytes: &[u8]) -> Option<Manifest> {
    let bytes = without_mark(bytes);
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let map = value.as_object()?;
    let text = |key: &str| map.get(key)?.as_str().map(str::to_owned);
    let schema = map.get("schemaVersion")?.as_f64()?;
    Some(Manifest {
        schema: (schema.fract() == 0.).then_some(schema as i64)?,
        id: text("id")?,
        name: text("name")?,
        executable: text("executable")?,
        timeout: match map.get("timeoutSeconds") {
            None | Some(serde_json::Value::Null) => None,
            Some(value) => Some(value.as_f64()?),
        },
        // Anything but a path is no icon.
        icon: text("icon"),
    })
}

/// Windows' editors and PowerShell like to start UTF-8 with a byte order mark.
fn without_mark(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)
}

fn read_up_to(path: &Path, ceiling: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(ceiling + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= ceiling).then_some(bytes)
}

/// Links resolved, without the `\\?\` that Windows puts in front, which script
/// hosts do not all take.
fn resolved(path: &Path) -> Option<PathBuf> {
    let full = fs::canonicalize(path).ok()?;
    if !cfg!(windows) {
        return Some(full);
    }
    let text = full.to_str()?;
    Some(match text.strip_prefix(r"\\?\UNC\") {
        Some(rest) => PathBuf::from(format!(r"\\{rest}")),
        None => PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(text)),
    })
}

/// A path the manifest names, or that it leaves the folder. Absolute paths are
/// refused; so is a colon, which on Windows means a drive or a hidden stream.
fn inside(root: &Path, relative: &str) -> Option<PathBuf> {
    if relative.starts_with(['/', '\\']) || (cfg!(windows) && relative.contains(':')) {
        return None;
    }
    let joined = root.join(relative);
    let full = resolved(&joined).unwrap_or_else(|| {
        // Nothing is there, so `..` is worked out from the text.
        let mut plain = PathBuf::new();
        for part in joined.components() {
            match part {
                Component::ParentDir => {
                    plain.pop();
                }
                Component::CurDir => {}
                part => plain.push(part),
            }
        }
        plain
    });
    (full != root && full.starts_with(root)).then_some(full)
}

fn load(directory: &Path) -> Result<Extension, Reason> {
    let file = directory.join(MANIFEST);
    if !file.exists() {
        return Err(Reason::NoManifest);
    }
    let found = read_up_to(&file, MANIFEST_CEILING)
        .and_then(|bytes| manifest(&bytes))
        .ok_or(Reason::UnreadableManifest)?;
    if found.schema != SCHEMA {
        return Err(Reason::UnsupportedSchema(found.schema));
    }
    if !is_valid_id(&found.id) {
        return Err(Reason::InvalidId);
    }
    let name = found.name.trim();
    if name.is_empty() {
        return Err(Reason::MissingName);
    }
    let root = resolved(directory).ok_or(Reason::UnreadableManifest)?;
    let program = inside(&root, &found.executable).ok_or(Reason::ProgramOutside)?;
    if !is_program(&program) {
        return Err(Reason::ProgramMissing);
    }
    let asked = found.timeout.unwrap_or(DEFAULT_TIMEOUT);
    Ok(Extension {
        id: found.id,
        name: name.chars().take(60).collect(),
        program,
        timeout: Duration::from_secs_f64(asked.clamp(TIMEOUT_RANGE.0, TIMEOUT_RANGE.1)),
        icon: found.icon.and_then(|path| icon(&root, &path)),
        folder: root,
    })
}

/// A still PNG of at most 256 KiB and 1024 pixels a side. A bad one leaves the
/// program as it is.
fn icon(root: &Path, path: &str) -> Option<Vec<u8>> {
    let file = inside(root, path).filter(|file| file.is_file())?;
    let bytes = read_up_to(&file, ICON_CEILING)?;
    is_still_png(&bytes).then_some(bytes)
}

fn is_still_png(bytes: &[u8]) -> bool {
    let Some(mut rest) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n") else {
        return false;
    };
    let (mut first, mut drawn) = (true, false);
    while rest.len() >= 12 {
        let length = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        let kind = [rest[4], rest[5], rest[6], rest[7]];
        let Some(data) = rest.get(8..8 + length) else {
            return false;
        };
        if first {
            let side = |at: usize| {
                data.get(at..at + 4)
                    .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
                    .is_some_and(|side| (1..=ICON_SIDE).contains(&side))
            };
            if &kind != b"IHDR" || length != 13 || !side(0) || !side(4) {
                return false;
            }
            first = false;
        }
        match &kind {
            b"acTL" => return false,
            b"IDAT" => drawn = true,
            b"IEND" => return drawn,
            _ => {}
        }
        let Some(next) = rest.get(12 + length..) else {
            return false;
        };
        rest = next;
    }
    false
}

/// The kinds of file Pulse starts on Windows, which has no executable bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Program,
    Batch,
    PowerShell,
    Python,
    Node,
}

pub fn kind(program: &Path) -> Option<FileKind> {
    let end = program.extension()?.to_str()?.to_ascii_lowercase();
    Some(match end.as_str() {
        "exe" | "com" => FileKind::Program,
        "cmd" | "bat" => FileKind::Batch,
        "ps1" => FileKind::PowerShell,
        "py" => FileKind::Python,
        "js" | "mjs" => FileKind::Node,
        _ => return None,
    })
}

#[cfg(windows)]
fn is_program(path: &Path) -> bool {
    path.is_file() && kind(path).is_some()
}

#[cfg(not(windows))]
fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// What starts a program, and the arguments before none of its own: there are
/// none. Never a command line put together from text. None when the script's
/// interpreter is not installed.
pub fn launcher(
    program: &Path,
    var: &dyn Fn(&str) -> Option<String>,
    is_file: &dyn Fn(&Path) -> bool,
) -> Option<(PathBuf, Vec<OsString>)> {
    let folders = || {
        var("PATH")
            .unwrap_or_default()
            .split(';')
            .map(|entry| entry.trim().trim_matches('"').to_owned())
            .collect::<Vec<_>>()
    };
    let under = |root: &str, rest: &str| {
        var(root).map(|root| format!(r"{}\{rest}", root.trim_end_matches('\\')))
    };
    let first = |listed: Vec<String>, name: &str| {
        listed
            .into_iter()
            // A relative entry would depend on the folder Pulse is in, and the
            // Store's stand-ins only open the Store.
            .filter(|folder| processes::windows_absolute(folder))
            .filter(|folder| !folder.to_ascii_lowercase().contains(r"\windowsapps"))
            .map(|folder| PathBuf::from(format!(r"{}\{name}", folder.trim_end_matches('\\'))))
            .find(|file| is_file(file))
    };
    let script = |switches: &[&str]| {
        let mut arguments: Vec<OsString> = switches.iter().map(OsString::from).collect();
        arguments.push(program.into());
        arguments
    };
    Some(match kind(program)? {
        // Rust's own handling of batch files quotes for `cmd.exe`.
        FileKind::Program | FileKind::Batch => (program.to_owned(), Vec::new()),
        FileKind::PowerShell => (
            PathBuf::from(under(
                "SYSTEMROOT",
                r"System32\WindowsPowerShell\v1.0\powershell.exe",
            )?),
            // For this process only; see Docs/extensions.md.
            script(&[
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "RemoteSigned",
                "-File",
            ]),
        ),
        FileKind::Python => {
            let launcher = var("SYSTEMROOT").into_iter().chain(folders()).collect();
            match first(launcher, "py.exe") {
                Some(py) => (py, script(&["-3"])),
                None => (first(folders(), "python.exe")?, script(&[])),
            }
        }
        FileKind::Node => {
            let mut listed = folders();
            listed.extend(under("PROGRAMFILES", "nodejs"));
            (first(listed, "node.exe")?, script(&[]))
        }
    })
}

/// The Mac's list, what Windows programs need to find themselves, and `PATH`.
const PASSED: [&str; 26] = [
    "HOME",
    "USER",
    "LOGNAME",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "SHELL",
    "APPDATA",
    "COMSPEC",
    "HOMEDRIVE",
    "HOMEPATH",
    "LOCALAPPDATA",
    "PATHEXT",
    "PROCESSOR_ARCHITECTURE",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "SYSTEMDRIVE",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "USERNAME",
    "USERPROFILE",
    "WINDIR",
    "PATH",
];
const PROXIES: [&str; 4] = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"];

/// Only what a program needs to run, and the proxy: not the tokens that other
/// tools are given in Pulse's own environment. `inherited` already carries the
/// proxy chosen in Pulse.
pub fn environment(inherited: &HashMap<String, String>, id: &str) -> HashMap<String, String> {
    let mut kept: HashMap<String, String> = inherited
        .iter()
        .filter(|(name, _)| {
            PASSED
                .iter()
                .chain(&PROXIES)
                .any(|passed| name.eq_ignore_ascii_case(passed))
        })
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    kept.insert("PULSE_EXTENSION_ID".into(), id.into());
    kept.insert("PULSE_EXTENSION_SCHEMA".into(), SCHEMA.to_string());
    // Python writes its console's code page into a pipe otherwise.
    if cfg!(windows) {
        kept.insert("PYTHONUTF8".into(), "1".into());
    }
    kept
}

/// Runs it with no arguments and nothing to read, in its own folder. At the
/// time limit it ends, on Windows with everything it started.
pub async fn run(
    extension: &Extension,
    inherited: &HashMap<String, String>,
) -> Result<Vec<u8>, Failure> {
    // The scan may be old.
    if !is_program(&extension.program) {
        return Err(Failure::CouldNotStart);
    }
    let environment = environment(inherited, &extension.id);
    let (program, arguments) = if cfg!(windows) {
        let var = |name: &str| {
            environment
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        };
        launcher(&extension.program, &var, &|file| file.is_file()).ok_or(Failure::CouldNotStart)?
    } else {
        (extension.program.clone(), Vec::new())
    };
    let mut command = tokio::process::Command::new(program);
    command
        .args(arguments.iter().map(OsStr::new))
        .env_clear()
        .envs(&environment)
        .current_dir(&extension.folder);
    let output = processes::collect(command, extension.timeout, OUTPUT_CEILING, false)
        .await
        .map_err(|error| match error {
            ProcessError::TimedOut => Failure::TimedOut,
            _ => Failure::CouldNotStart,
        })?;
    if output.exit_code != 0 {
        return Err(Failure::Exited);
    }
    Ok(without_mark(&output.stdout).to_vec())
}

#[cfg(test)]
#[path = "extensions_tests.rs"]
mod tests;
