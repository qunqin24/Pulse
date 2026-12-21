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
            env.files = Arc::new(files);
            let roots: Vec<_> = input.roots.iter().map(|p| home.join(p)).collect();
            let read = pulse_spend::read(&env, &input.client, &roots);
            let result = serde_json::json!({"records":read.records,"readsOwnLog":read.reads_own_log,"noteCount":read.notes.len()});
            usage(&sample.expected, &result, &label)?;
        }
    }
    Ok(())
}
