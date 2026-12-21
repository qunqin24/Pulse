use crate::{paths, pi};
use crate::AgentUsageRecord;
use crate::Read;
use pulse_platform::Env;
use std::path::PathBuf;

pub const READER: crate::Reader = crate::Reader {
    clients: &["pi", "omp", "senpi", "kimchi"],
    inputs: None,
    read,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dedup {
    CrossSession,
    SessionScoped,
}

struct Configuration {
    dedup: Dedup,
    discovers_project_children: bool,
    session_info_name_is_title: bool,
    provider_fallback: Option<&'static str>,
}

fn configuration(client: &str) -> Option<Configuration> {
    Some(match client {
        "pi" => Configuration {
            dedup: Dedup::CrossSession,
            discovers_project_children: false,
            session_info_name_is_title: false,
            provider_fallback: None,
        },
        "omp" => Configuration {
            dedup: Dedup::CrossSession,
            discovers_project_children: false,
            session_info_name_is_title: false,
            provider_fallback: Some("omp"),
        },
        "senpi" => Configuration {
            dedup: Dedup::CrossSession,
            discovers_project_children: true,
            session_info_name_is_title: true,
            provider_fallback: None,
        },
        "kimchi" => Configuration {
            dedup: Dedup::SessionScoped,
            discovers_project_children: false,
            session_info_name_is_title: false,
            provider_fallback: None,
        },
        _ => return None,
    })
}

fn read(env: &Env, client: &str, roots: &[PathBuf]) -> Read {
    let Some(config) = configuration(client) else {
        return Read::default();
    };
    let fs = env.files.as_ref();
    let mut files: Vec<pi::Transcript> = crate::support::files(fs, roots, &["jsonl"], &[], &[])
        .into_iter()
        .map(|path| pi::parse(fs, &path))
        .collect();

    if config.discovers_project_children {
        let known: std::collections::HashSet<PathBuf> =
            files.iter().map(|file| file.path.clone()).collect();
        let child_roots: Vec<PathBuf> = paths::cwd_values(env, roots)
            .into_iter()
            .map(|cwd| cwd.join(".omo/senpi-task/children"))
            .collect();
        for path in crate::support::files(fs, &child_roots, &["jsonl"], &[], &[]) {
            if !known.contains(&path) {
                files.push(pi::parse(fs, &path));
            }
        }
    }

    let mut records = Vec::new();
    let mut incomplete = false;
    for file in files {
        let session_id = file.id.clone();
        for message in file.messages {
            if message.tally.total() <= 0 && message.unclassified <= 0 {
                continue;
            }
            let (Some(session_id), Some(timestamp), Some(model)) = (
                session_id.clone(),
                message.timestamp,
                message.model.clone(),
            ) else {
                incomplete = true;
                continue;
            };
            let deduplication_id =
                deduplication_id(client, &config, &session_id, &message);
            records.push(AgentUsageRecord {
                timestamp,
                model,
                tally: message.tally.clone(),
                session_id: Some(session_id),
                title: config
                    .session_info_name_is_title
                    .then(|| file.session_info_name.clone())
                    .flatten(),
                project: file.cwd.clone(),
                deduplication_id,
                provider: message
                    .provider
                    .clone()
                    .or_else(|| config.provider_fallback.map(str::to_owned)),
                unclassified_tokens: message.unclassified,
                ..Default::default()
            });
        }
    }
    let records = if incomplete {
        records
            .into_iter()
            .map(|mut record| {
                record.is_partial = true;
                record
            })
            .collect()
    } else {
        records
    };
    Read::from(records)
}

fn milliseconds(timestamp: pulse_engine::Instant) -> i64 {
    (timestamp.timestamp() as f64 * 1000. + f64::from(timestamp.timestamp_subsec_nanos()) / 1e6)
        .round() as i64
}

fn deduplication_id(
    client: &str,
    config: &Configuration,
    session_id: &str,
    message: &pi::Message,
) -> Option<String> {
    match config.dedup {
        Dedup::SessionScoped => {
            let id = message.id.as_deref()?;
            Some(format!("{client}:{session_id}:{id}"))
        }
        Dedup::CrossSession => {
            if let Some(response_id) = message.response_id.as_deref() {
                return Some(format!("{client}:response:{response_id}"));
            }
            let timestamp = message.timestamp?;
            let ms = milliseconds(timestamp);
            let provider = message
                .provider
                .as_deref()
                .or(config.provider_fallback)
                .unwrap_or("");
            let model = message.model.as_deref().unwrap_or("");
            let tally = &message.tally;
            Some(format!(
                "{client}:message:{}:{ms}:{provider}:{model}:{}:{}:{}:{}",
                message.id.as_deref().unwrap_or(""),
                tally.input,
                tally.output,
                tally.cache_read,
                tally.cache_write
            ))
        }
    }
}
