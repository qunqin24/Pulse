use super::*;
use std::fs;

fn png(width: u32, height: u32, animated: bool) -> Vec<u8> {
    let chunk = |kind: &[u8; 4], data: &[u8]| {
        let mut bytes = (data.len() as u32).to_be_bytes().to_vec();
        bytes.extend(kind);
        bytes.extend(data);
        // The sum is not looked at.
        bytes.extend([0; 4]);
        bytes
    };
    let mut header = width.to_be_bytes().to_vec();
    header.extend(height.to_be_bytes());
    header.extend([8, 6, 0, 0, 0]);
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend(chunk(b"IHDR", &header));
    if animated {
        bytes.extend(chunk(b"acTL", &[0; 8]));
    }
    bytes.extend(chunk(b"IDAT", &[1, 2, 3]));
    bytes.extend(chunk(b"IEND", &[]));
    bytes
}

fn program(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// A runnable name on either system.
const RUNS: &str = if cfg!(windows) { "run.cmd" } else { "run.sh" };

fn add(root: &Path, folder: &str, manifest: &str) -> PathBuf {
    let directory = root.join(folder);
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join(MANIFEST), manifest).unwrap();
    program(&directory.join(RUNS), "#!/bin/sh\necho '{}'\n");
    directory
}

fn usual(id: &str, more: &str) -> String {
    format!(
        r#"{{"schemaVersion": 1, "id": "{id}", "name": " Relay ", "executable": "{RUNS}"{more}}}"#
    )
}

fn reasons(scan: &Scan) -> Vec<(&str, &Reason)> {
    scan.problems
        .iter()
        .map(|p| (p.folder.as_str(), &p.reason))
        .collect()
}

#[test]
fn finds_them_in_name_order_and_keeps_the_first_of_an_id() {
    let root = tempfile::tempdir().unwrap();
    add(root.path(), "b10", &usual("ten", ""));
    add(
        root.path(),
        "B2",
        &usual("two", r#", "timeoutSeconds": 600"#),
    );
    add(root.path(), "c", &usual("two", ""));
    add(root.path(), ".hidden", &usual("hidden", ""));
    fs::write(root.path().join("note.txt"), "x").unwrap();
    let scan = scan(root.path());
    let ids: Vec<&str> = scan.extensions.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["two", "ten"]);
    assert_eq!(scan.extensions[0].name, "Relay");
    assert_eq!(scan.extensions[0].timeout, Duration::from_secs(60));
    assert_eq!(scan.extensions[1].timeout, Duration::from_secs(20));
    assert_eq!(reasons(&scan), [("c", &Reason::DuplicateId("two".into()))]);
    assert!(scan.listed);
}

#[test]
fn says_why_a_folder_cannot_be_used() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("1")).unwrap();
    add(root.path(), "2", "{");
    add(root.path(), "3", &usual("a", "").replace(": 1,", ": 2,"));
    add(root.path(), "4", &usual("Has#Hash", ""));
    add(root.path(), "5", &usual("a", "").replace(" Relay ", "  "));
    add(
        root.path(),
        "6",
        &usual("a", "").replace(RUNS, &format!("../2/{RUNS}")),
    );
    add(
        root.path(),
        "7",
        &usual("a", "").replace(RUNS, "../../nowhere"),
    );
    add(root.path(), "8", &usual("a", "").replace(RUNS, "gone.exe"));
    add(root.path(), "9", &usual("a", r#", "timeoutSeconds": "9""#));
    let scan = scan(root.path());
    assert!(scan.extensions.is_empty());
    let found: Vec<Reason> = scan.problems.iter().map(|p| p.reason.clone()).collect();
    assert_eq!(
        found,
        [
            Reason::NoManifest,
            Reason::UnreadableManifest,
            Reason::UnsupportedSchema(2),
            Reason::InvalidId,
            Reason::MissingName,
            Reason::ProgramOutside,
            Reason::ProgramOutside,
            Reason::ProgramMissing,
            Reason::UnreadableManifest,
        ]
    );
}

#[test]
fn a_folder_that_is_not_there_is_listed_as_empty() {
    let root = tempfile::tempdir().unwrap();
    let scan = scan(&root.path().join("none"));
    assert!(scan.listed && scan.extensions.is_empty());
}

#[test]
fn takes_only_a_small_still_png_from_its_own_folder() {
    let root = tempfile::tempdir().unwrap();
    let icon_of = |bytes: &[u8]| {
        let directory = add(root.path(), "a", &usual("a", r#", "icon": "i.png""#));
        fs::write(directory.join("i.png"), bytes).unwrap();
        scan(root.path()).extensions[0].icon.is_some()
    };
    assert!(icon_of(&png(64, 64, false)));
    assert!(!icon_of(&png(1025, 64, false)));
    assert!(!icon_of(&png(64, 0, false)));
    assert!(!icon_of(&png(64, 64, true)));
    assert!(!icon_of(b"GIF89a"));
    add(root.path(), "a", &usual("a", r#", "icon": 7"#));
    assert_eq!(scan(root.path()).extensions[0].icon, None);
}

#[test]
fn starts_each_kind_without_a_command_line() {
    let env = |name: &str| match name {
        "SYSTEMROOT" => Some(r"C:\Windows".to_owned()),
        "PATH" => {
            Some(r"tools;C:\Users\a\AppData\Local\Microsoft\WindowsApps;C:\Python".to_owned())
        }
        "PROGRAMFILES" => Some(r"C:\Program Files".to_owned()),
        _ => None,
    };
    let there = |file: &Path| {
        let file = file.to_string_lossy().to_ascii_lowercase();
        file.ends_with(r"c:\python\python.exe")
            || file.ends_with(r"windowsapps\python.exe")
            || file.ends_with(r"nodejs\node.exe")
    };
    let start = |name: &str| launcher(Path::new(name), &env, &there);
    assert_eq!(start("a.EXE"), Some(("a.EXE".into(), Vec::new())));
    assert_eq!(start("a b.cmd"), Some(("a b.cmd".into(), Vec::new())));
    let (shell, arguments) = start("a.ps1").unwrap();
    assert!(shell.to_string_lossy().ends_with(r"v1.0\powershell.exe"));
    assert_eq!(arguments.last().unwrap(), "a.ps1");
    assert!(arguments.iter().any(|a| a == "RemoteSigned"));
    assert_eq!(
        start("a.py"),
        Some((r"C:\Python\python.exe".into(), vec!["a.py".into()]))
    );
    assert_eq!(
        start("a.js").unwrap().0,
        PathBuf::from(r"C:\Program Files\nodejs\node.exe")
    );
    assert_eq!(start("a.sh"), None);
    assert_eq!(start("program"), None);
}

#[test]
fn passes_on_little_of_the_environment() {
    let inherited: HashMap<String, String> = [
        ("Path", "p"),
        ("https_proxy", "h"),
        ("OPENAI_API_KEY", "no"),
        ("GH_TOKEN", "no"),
        ("UserProfile", "u"),
    ]
    .map(|(a, b)| (a.to_owned(), b.to_owned()))
    .into();
    let given = environment(&inherited, "relay");
    assert_eq!(given["PULSE_EXTENSION_ID"], "relay");
    assert_eq!(given["PULSE_EXTENSION_SCHEMA"], "1");
    assert_eq!(given["Path"], "p");
    assert_eq!(given["https_proxy"], "h");
    assert!(!given.values().any(|value| value == "no"));
}

#[cfg(unix)]
#[tokio::test]
async fn reads_what_it_prints_and_names_what_went_wrong() {
    let root = tempfile::tempdir().unwrap();
    let directory = add(root.path(), "a", &usual("a", r#", "timeoutSeconds": 1"#));
    let found = scan(root.path()).extensions.remove(0);
    let inherited = HashMap::from([("PATH".to_owned(), "/bin:/usr/bin".to_owned())]);
    let file = directory.join(RUNS);

    program(
        &file,
        "#!/bin/sh\nprintf '\\357\\273\\277%s' \"$PULSE_EXTENSION_ID\"\n",
    );
    assert_eq!(run(&found, &inherited).await, Ok(b"a".to_vec()));
    program(&file, "#!/bin/sh\nexit 3\n");
    assert_eq!(run(&found, &inherited).await, Err(Failure::Exited));
    program(&file, "#!/bin/sh\nsleep 5\n");
    assert_eq!(run(&found, &inherited).await, Err(Failure::TimedOut));
    fs::remove_file(&file).unwrap();
    assert_eq!(run(&found, &inherited).await, Err(Failure::CouldNotStart));
}
