use super::*;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Sample {
    input: Records,
    expected: Value,
}
#[derive(Deserialize)]
struct Records {
    kind: String,
    client: String,
    now: pulse_model::Instant,
    roots: Vec<PathBuf>,
    #[serde(default)]
    ledger: bool,
    files: BTreeMap<PathBuf, Body>,
}

#[test]
fn reader_samples() -> Check<()> {
    let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = core.join("parity/samples");
    if !root.exists() {
        return Ok(());
    }
    let fixtures = core.join("../Tests/PulseTests/Fixtures");
    for package in entries(&root)? {
        if !package
            .file_name()
            .is_some_and(|s| s.to_string_lossy().starts_with("spend-"))
        {
            continue;
        }
        for file in entries(&package)? {
            let label = file
                .strip_prefix(&root)
                .map_err(|_| "path")?
                .display()
                .to_string();
            let sample: Sample = serde_json::from_slice(&fs::read(&file).map_err(|_| "sample")?)
                .map_err(|_| format!("{label}: schema"))?;
            let input = sample.input;
            if input.kind != "records"
                || !pulse_spend::readers::ALL.iter().any(|r| {
                    r.clients.contains(&input.client.as_str())
                        || (input.client == "mcode" && r.clients.contains(&"mcode-native"))
                })
            {
                return Err(format!("{label}: missing reader"));
            }
            let home = PathBuf::from("/home/user");
            let mut env = offline(home.clone(), input.now);
            let mut files = MemoryFiles::default();
            for (path, spec) in input.files {
                files
                    .0
                    .insert(home.join(path), (spec.bytes(&fixtures)?, input.now));
            }
            let files = Arc::new(files);
            env.files = files.clone();
            let roots: Vec<_> = input.roots.iter().map(|p| home.join(p)).collect();
            let scan = if input.ledger {
                pulse_spend::read_for_ledger
            } else {
                pulse_spend::read
            };
            for _ in 0..2 {
                let read = scan(&env, &input.client, &roots);
                let result = serde_json::json!({"records":read.records,"readsOwnLog":read.reads_own_log,"noteCount":read.notes.len()});
                usage(&sample.expected, &result, &label)?;
            }
            // Exercise every file shape, including SQLite and compressed streams.
            // These checks are additional robustness tests, not Swift expectations.
            for empty in [true, false] {
                let mut damaged = MemoryFiles(files.0.clone());
                for (bytes, _) in damaged.0.values_mut() {
                    bytes.truncate(if empty { 0 } else { bytes.len() / 2 });
                }
                env.files = Arc::new(damaged);
                let read = scan(&env, &input.client, &roots);
                if empty && !read.records.is_empty() {
                    return Err(format!("{label}: usage from empty files"));
                }
            }
        }
    }
    Ok(())
}
