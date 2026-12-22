use crate::readers::antigravity_folders;
use crate::support;
use pulse_engine::{AgentUsageRecord, Instant, TokenTally};
use pulse_platform::{Env, Files};
use regex::Regex;
use rusqlite::Connection;
use rusqlite::types::ValueRef;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
};
use url::Url;

pub const READER: crate::Reader = crate::Reader {
    clients: &["antigravity-cli", "antigravity-ide"],
    inputs: Some(inputs),
    read: read_roots,
};

fn inputs(env: &Env, client: &str, vars: &crate::Environment) -> Vec<PathBuf> {
    antigravity_folders::inputs(env, client, env.paths.home(), vars)
}

fn read_roots(env: &Env, _client: &str, roots: &[PathBuf]) -> crate::Read {
    records(env.files.as_ref(), roots).into()
}

#[derive(Clone, Default)]
struct Conversations {
    titles: BTreeMap<String, String>,
    parents: BTreeMap<String, String>,
}

impl Conversations {
    fn merge(&mut self, other: Conversations) {
        for (id, title) in other.titles {
            self.titles.entry(id).or_insert(title);
        }
        for (id, parent) in other.parents {
            self.parents.entry(id).or_insert(parent);
        }
    }
    fn session(&self, id: &str) -> String {
        self.parents
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.to_owned())
    }
}

fn read(
    env_files: &dyn Files,
    file: &Path,
    conversations: &Conversations,
) -> Vec<AgentUsageRecord> {
    let Some(database) = support::database(env_files, file) else {
        return Vec::new();
    };
    let session = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_owned();
    let conversation = conversations.session(&session);
    let anchor = trajectory(&database);
    let steps = step_timestamps(&database);
    let generations = generations(&database);

    let mut labels: HashMap<String, HashSet<String>> = HashMap::new();
    let mut models: HashSet<String> = HashSet::new();
    for generation in &generations {
        let Some(model) = generation.model.as_ref() else {
            continue;
        };
        if routing_labels().contains(&model.as_str()) {
            continue;
        }
        models.insert(model.clone());
        if let Some(label) = &generation.label {
            labels
                .entry(label.clone())
                .or_default()
                .insert(model.clone());
        }
    }
    let sole_model = (models.len() == 1)
        .then(|| models.iter().next().cloned())
        .flatten();

    let mut seen = HashSet::new();
    let mut records = Vec::new();
    for generation in &generations {
        let Some(usage) = generation.usage.as_ref() else {
            continue;
        };
        if usage.counted() <= 0 {
            continue;
        }
        if let Some(response) = &usage.response_id {
            if !seen.insert(response.clone()) {
                continue;
            }
        }
        let event = generation
            .explicit_timestamp
            .or_else(|| {
                usage
                    .response_id
                    .as_ref()
                    .and_then(|r| steps.by_response.get(r).copied())
            })
            .or_else(|| steps.by_index.get(&generation.index).copied());
        let Some(timestamp) = event.or(anchor.created_at) else {
            continue;
        };
        let model = resolved_model(generation, &labels, sole_model.as_deref());
        records.push(AgentUsageRecord {
            timestamp,
            model,
            tally: TokenTally {
                input: usage.fresh,
                cache_read: usage.cache_read,
                output: usage.output.saturating_add(usage.reasoning),
                ..Default::default()
            },
            session_id: Some(conversation.clone()),
            title: conversations.titles.get(&conversation).cloned(),
            project: anchor.workspace.clone(),
            deduplication_id: Some(match &usage.response_id {
                Some(response) => format!("antigravity:{session}:{response}"),
                None => format!("antigravity:{session}:{}", generation.index),
            }),
            unclassified_tokens: 0,
            is_aggregate: event.is_none(),
            is_partial: true,
            ..Default::default()
        });
    }
    records
}

fn records(fs: &dyn Files, roots: &[PathBuf]) -> Vec<AgentUsageRecord> {
    let folders: Vec<PathBuf> = roots
        .iter()
        .filter(|p| p.file_name().and_then(|s| s.to_str()) == Some("conversations"))
        .cloned()
        .collect();
    let mut conversations = Conversations::default();
    for root in &folders {
        conversations.merge(conversations_beside(fs, root));
    }
    support::files(fs, &folders, &["db"], &[], &[])
        .into_iter()
        .flat_map(|file| read(fs, &file, &conversations))
        .collect()
}

fn clean(text: Option<&str>) -> Option<String> {
    let trimmed = text?.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn conversations_beside(fs: &dyn Files, conversations: &Path) -> Conversations {
    let Some(root) = conversations.parent() else {
        return Conversations::default();
    };
    struct Summary {
        title: String,
        parent: String,
    }
    let mut summaries: BTreeMap<String, Summary> = BTreeMap::new();
    if let Some(database) = support::database(fs, &root.join("conversation_summaries.db")) {
        if let Ok(mut statement) = database.prepare(
            "SELECT conversation_id, title, parent_conversation_id, agent_name FROM conversation_summaries",
        ) {
            if let Ok(mut rows) = statement.query([]) {
                while let Ok(Some(row)) = rows.next() {
                    let id = option_text(row.get_ref(0).ok());
                    let Some(id) = id.filter(|id| !id.is_empty()) else {
                        continue;
                    };
                    summaries.insert(
                        id,
                        Summary {
                            title: option_text(row.get_ref(1).ok()).unwrap_or_default(),
                            parent: option_text(row.get_ref(2).ok()).unwrap_or_default(),
                        },
                    );
                }
            }
        }
    }

    let own = |id: &str| -> Option<String> {
        if let Some(title) = clean(summaries.get(id).map(|s| s.title.as_str())) {
            return Some(title);
        }
        let data = fs.read(&root.join(format!("annotations/{id}.pbtxt")))?;
        let text = String::from_utf8(data).ok()?;
        annotation_title(&text).and_then(|t| clean(Some(&t)))
    };

    let mut titles = BTreeMap::new();
    let mut parents = BTreeMap::new();
    for id in summaries.keys() {
        if let Some(title) = own(id) {
            titles.insert(id.clone(), title);
        }
        let mut top = id.clone();
        let mut visited: BTreeSet<String> = [id.clone()].into();
        while let Some(parent) = summaries.get(&top).map(|s| s.parent.as_str()) {
            if parent.is_empty() || !summaries.contains_key(parent) {
                break;
            }
            if !visited.insert(parent.to_owned()) {
                break;
            }
            top = parent.to_owned();
        }
        if top != *id {
            parents.insert(id.clone(), top);
        }
    }

    let annotations = root.join("annotations");
    let mut files: Vec<PathBuf> = fs
        .list(&annotations)
        .into_iter()
        .filter(|f| f.extension().and_then(|s| s.to_str()) == Some("pbtxt"))
        .collect();
    files.sort();
    for file in files {
        let Some(id) = file.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !titles.contains_key(id) {
            if let Some(title) = own(id) {
                titles.insert(id.to_owned(), title);
            }
        }
    }
    Conversations { titles, parents }
}

pub fn annotation_title(text: &str) -> Option<String> {
    let pattern = Regex::new(r#"title:\s*""#).ok()?;
    let start = pattern.find(text)?.end();
    let bytes = text.as_bytes();
    let mut result: Vec<u8> = Vec::new();
    let mut index = start;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'"' {
            return Some(String::from_utf8_lossy(&result).into_owned());
        }
        if byte != b'\\' || index + 1 >= bytes.len() {
            result.push(byte);
            index += 1;
            continue;
        }
        let next = bytes[index + 1];
        let octal: Vec<u8> = bytes[index + 1..]
            .iter()
            .take(3)
            .take_while(|b| (b'0'..=b'7').contains(*b))
            .copied()
            .collect();
        if octal.len() == 3 {
            if let Some(value) = std::str::from_utf8(&octal)
                .ok()
                .and_then(|s| u8::from_str_radix(s, 8).ok())
            {
                result.push(value);
                index += 4;
                continue;
            }
        }
        match next {
            b'n' | b't' | b'r' => result.push(b' '),
            other => result.push(other),
        }
        index += 2;
    }
    None
}

#[allow(dead_code)]
#[derive(Clone)]
enum Value {
    Varint(u64),
    Fixed64(u64),
    Length(Vec<u8>),
    Fixed32(u32),
}

impl Value {
    fn varint(&self) -> Option<u64> {
        match self {
            Value::Varint(v) => Some(*v),
            _ => None,
        }
    }
    fn bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Length(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Clone, Default)]
struct Message {
    fields: BTreeMap<u64, Vec<Value>>,
}

impl Message {
    fn first(&self, number: u64) -> Option<&Value> {
        self.fields.get(&number)?.first()
    }
    fn string(&self, number: u64) -> Option<String> {
        let bytes = self.first(number)?.bytes()?;
        let text = String::from_utf8(bytes.to_vec()).ok()?;
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }
}

fn nested(message: Option<&Message>, number: u64) -> Option<Message> {
    let bytes = message?.first(number)?.bytes()?;
    decode(bytes)
}

fn decode(bytes: &[u8]) -> Option<Message> {
    let mut reader = ByteReader { bytes, index: 0 };
    let mut message = Message::default();
    while !reader.at_end() {
        let (number, value) = reader.next()?;
        message.fields.entry(number).or_default().push(value);
    }
    Some(message)
}

struct ByteReader<'a> {
    bytes: &'a [u8],
    index: usize,
}

impl ByteReader<'_> {
    fn at_end(&self) -> bool {
        self.index >= self.bytes.len()
    }
    fn next(&mut self) -> Option<(u64, Value)> {
        let tag = self.varint()?;
        let number = tag >> 3;
        if number == 0 {
            return None;
        }
        match tag & 7 {
            0 => Some((number, Value::Varint(self.varint()?))),
            1 => Some((number, Value::Fixed64(self.fixed64()?))),
            2 => {
                let length = self.varint()?;
                let remaining = (self.bytes.len() - self.index) as u64;
                if length > remaining {
                    return None;
                }
                let end = self.index + length as usize;
                let value = self.bytes[self.index..end].to_vec();
                self.index = end;
                Some((number, Value::Length(value)))
            }
            5 => Some((number, Value::Fixed32(self.fixed32()?))),
            _ => None,
        }
    }
    fn varint(&mut self) -> Option<u64> {
        let mut result: u64 = 0;
        let mut shift: u32 = 0;
        for _ in 0..10 {
            let byte = *self.bytes.get(self.index)?;
            self.index += 1;
            if shift == 63 && byte > 1 {
                return None;
            }
            result |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(result);
            }
            shift += 7;
        }
        None
    }
    fn fixed64(&mut self) -> Option<u64> {
        if self.bytes.len() - self.index < 8 {
            return None;
        }
        let mut value = 0u64;
        for offset in 0..8 {
            value |= u64::from(self.bytes[self.index + offset]) << (8 * offset);
        }
        self.index += 8;
        Some(value)
    }
    fn fixed32(&mut self) -> Option<u32> {
        if self.bytes.len() - self.index < 4 {
            return None;
        }
        let mut value = 0u32;
        for offset in 0..4 {
            value |= u32::from(self.bytes[self.index + offset]) << (8 * offset);
        }
        self.index += 4;
        Some(value)
    }
}

struct Anchor {
    created_at: Option<Instant>,
    workspace: Option<String>,
}

struct Steps {
    by_response: HashMap<String, Instant>,
    by_index: HashMap<i64, Instant>,
}

struct Usage {
    fresh: i64,
    cache_read: i64,
    output: i64,
    reasoning: i64,
    response_id: Option<String>,
}

impl Usage {
    fn counted(&self) -> i64 {
        self.fresh
            .saturating_add(self.cache_read)
            .saturating_add(self.output)
            .saturating_add(self.reasoning)
    }
}

struct Generation {
    index: i64,
    model: Option<String>,
    label: Option<String>,
    usage: Option<Usage>,
    explicit_timestamp: Option<Instant>,
}

fn routing_labels() -> [&'static str; 2] {
    ["gemini-default", "gemini-pro-default"]
}

fn timestamp(message: Option<&Message>) -> Option<Instant> {
    let seconds = message?.first(1)?.varint()?;
    if !(1..1_000_000_000_000).contains(&seconds) {
        return None;
    }
    let nanos = message
        .and_then(|m| m.first(2))
        .and_then(Value::varint)
        .unwrap_or(0);
    pulse_engine::swift_date::unix(seconds as f64 + nanos as f64 / 1_000_000_000.)
}

fn path_from_uri(uri: &str) -> String {
    if let Ok(url) = Url::parse(uri) {
        if url.scheme() == "file" {
            if let Ok(path) = url.to_file_path() {
                return path.to_string_lossy().into_owned();
            }
        }
    }
    uri.to_owned()
}

fn blob(row: &rusqlite::Row<'_>, column: usize) -> Option<Vec<u8>> {
    match row.get_ref(column).ok()? {
        ValueRef::Blob(bytes) => Some(bytes.to_vec()),
        ValueRef::Text(bytes) => Some(bytes.to_vec()),
        ValueRef::Null => None,
        _ => None,
    }
}

fn option_text(value: Option<ValueRef<'_>>) -> Option<String> {
    match value? {
        ValueRef::Text(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Integer(value) => Some(value.to_string()),
        ValueRef::Real(value) => Some(value.to_string()),
        _ => None,
    }
}

fn int_column(row: &rusqlite::Row<'_>, column: usize) -> Option<i64> {
    match row.get_ref(column).ok()? {
        ValueRef::Integer(value) => (value >= 0).then_some(value),
        ValueRef::Real(value) if value >= 0. => Some(value as i64),
        ValueRef::Text(bytes) => std::str::from_utf8(bytes)
            .ok()?
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|v| *v >= 0),
        _ => None,
    }
}

fn clamped_varint(message: &Message, number: u64) -> i64 {
    message
        .first(number)
        .and_then(Value::varint)
        .map_or(0, |v| i64::try_from(v).unwrap_or(i64::MAX))
}

fn trajectory(database: &Connection) -> Anchor {
    let mut anchor = Anchor {
        created_at: None,
        workspace: None,
    };
    let Ok(mut statement) = database.prepare("SELECT data FROM trajectory_metadata_blob LIMIT 1")
    else {
        return anchor;
    };
    let Ok(mut rows) = statement.query([]) else {
        return anchor;
    };
    if let Ok(Some(row)) = rows.next() {
        let Some(bytes) = blob(row, 0) else {
            return anchor;
        };
        let Some(message) = decode(&bytes) else {
            return anchor;
        };
        anchor.created_at = timestamp(nested(Some(&message), 2).as_ref());
        if let Some(folder) = nested(Some(&message), 1) {
            if let Some(uri) = folder.string(1) {
                anchor.workspace = Some(path_from_uri(&uri));
            }
        }
    }
    anchor
}

fn step_timestamps(database: &Connection) -> Steps {
    let mut steps = Steps {
        by_response: HashMap::new(),
        by_index: HashMap::new(),
    };
    let Ok(mut statement) = database.prepare("SELECT metadata FROM steps WHERE step_type = 15")
    else {
        return steps;
    };
    let Ok(mut rows) = statement.query([]) else {
        return steps;
    };
    while let Ok(Some(row)) = rows.next() {
        let Some(bytes) = blob(row, 0) else {
            continue;
        };
        let Some(message) = decode(&bytes) else {
            continue;
        };
        let Some(timestamp) = timestamp(nested(Some(&message), 1).as_ref()) else {
            continue;
        };
        if let Some(response) = nested(Some(&message), 9).and_then(|m| m.string(11)) {
            steps.by_response.insert(response, timestamp);
        }
        if let Some(index) = nested(Some(&message), 20)
            .and_then(|m| m.first(3).and_then(Value::varint))
            .and_then(|v| i64::try_from(v).ok())
        {
            steps.by_index.insert(index, timestamp);
        }
    }
    steps
}

fn generations(database: &Connection) -> Vec<Generation> {
    let mut generations = Vec::new();
    let Ok(mut statement) = database.prepare("SELECT idx, data FROM gen_metadata ORDER BY idx")
    else {
        return generations;
    };
    let Ok(mut rows) = statement.query([]) else {
        return generations;
    };
    while let Ok(Some(row)) = rows.next() {
        let Some(index) = int_column(row, 0) else {
            continue;
        };
        let Some(bytes) = blob(row, 1) else {
            continue;
        };
        let Some(message) = decode(&bytes) else {
            continue;
        };
        let Some(chat) = nested(Some(&message), 1) else {
            continue;
        };
        let mut generation = Generation {
            index,
            model: chat.string(19),
            label: chat.string(21),
            usage: None,
            explicit_timestamp: timestamp(nested(nested(Some(&chat), 9).as_ref(), 4).as_ref()),
        };
        if let Some(usage) = nested(Some(&chat), 4) {
            generation.usage = Some(Usage {
                fresh: clamped_varint(&usage, 2),
                cache_read: clamped_varint(&usage, 5),
                output: clamped_varint(&usage, 9),
                reasoning: clamped_varint(&usage, 10),
                response_id: usage.string(11),
            });
        }
        generations.push(generation);
    }
    generations
}

fn label_table(label: &str) -> Option<&'static str> {
    match label {
        "Gemini 3.5 Flash (Low)" => Some("gemini-3.5-flash-extra-low"),
        "Gemini 3.5 Flash (Medium)" => Some("gemini-3.5-flash-medium"),
        "Gemini 3.5 Flash (High)" => Some("gemini-3.5-flash-high"),
        "Gemini 3.1 Pro (High)" => Some("gemini-3.1-pro-preview-high"),
        _ => None,
    }
}

fn resolved_model(
    generation: &Generation,
    labels: &HashMap<String, HashSet<String>>,
    sole: Option<&str>,
) -> String {
    if let Some(model) = generation.model.as_ref() {
        if !routing_labels().contains(&model.as_str()) {
            return model.clone();
        }
    }
    if let Some(label) = generation.label.as_ref() {
        if let Some(models) = labels.get(label) {
            if models.len() == 1 {
                if let Some(only) = models.iter().next() {
                    return only.clone();
                }
            }
        }
    }
    if let Some(label) = generation.label.as_ref() {
        if let Some(mapped) = label_table(label) {
            return mapped.to_owned();
        }
    }
    if let Some(sole) = sole {
        return sole.to_owned();
    }
    generation
        .model
        .clone()
        .unwrap_or_else(|| "unknown".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    // AntigravityTitleTests.nothingBeside, AntigravityTitleTests.titles
    #[test]
    fn annotation_titles() {
        assert_eq!(annotation_title("seconds:1"), None);
        assert_eq!(annotation_title(r#"title:"unterminated"#), None);
        assert_eq!(
            annotation_title(r#"title: "Spaced"  x:{}"#).as_deref(),
            Some("Spaced")
        );
        assert_eq!(
            annotation_title(r#"title:"From \"notes\""  last_user_view_time:{seconds:1}"#)
                .as_deref(),
            Some(r#"From "notes""#)
        );
        assert_eq!(
            annotation_title(
                r#"title:"\346\225\264\347\220\206"  last_user_view_time:{seconds:1}"#
            )
            .as_deref(),
            Some("整理")
        );
    }

    fn varint_bytes(mut value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let mut byte = (value & 0x7f) as u8;
            value >>= 7;
            if value != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if value == 0 {
                break;
            }
        }
        out
    }
    fn tag_bytes(field: u64, wire: u64) -> Vec<u8> {
        varint_bytes((field << 3) | wire)
    }
    fn field_varint(field: u64, value: u64) -> Vec<u8> {
        let mut out = tag_bytes(field, 0);
        out.extend(varint_bytes(value));
        out
    }
    fn field_length(field: u64, bytes: &[u8]) -> Vec<u8> {
        let mut out = tag_bytes(field, 2);
        out.extend(varint_bytes(bytes.len() as u64));
        out.extend_from_slice(bytes);
        out
    }
    fn field_string(field: u64, text: &str) -> Vec<u8> {
        field_length(field, text.as_bytes())
    }
    fn field_fixed64(field: u64, value: u64) -> Vec<u8> {
        let mut out = tag_bytes(field, 1);
        out.extend((0..8).map(|i| (value >> (8 * i)) as u8));
        out
    }

    // DatabaseLogReadersTests.wireDecoderBoundaries
    #[test]
    fn wire_boundaries() {
        let mut valid = field_varint(1, 5);
        valid.extend(field_string(2, "hi"));
        valid.extend(field_fixed64(3, 0x0102_0304_0506_0708));
        let message = decode(&valid).expect("valid");
        assert_eq!(message.first(1).and_then(Value::varint), Some(5));
        assert_eq!(message.string(2).as_deref(), Some("hi"));
        assert!(matches!(
            message.first(3),
            Some(Value::Fixed64(0x0102_0304_0506_0708))
        ));
        assert!(decode(&[0x08, 0x80]).is_none());
        let mut overlong = vec![0x08];
        overlong.extend(std::iter::repeat_n(0x80, 11));
        overlong.push(0x01);
        assert!(decode(&overlong).is_none());
        let mut past = tag_bytes(1, 2);
        past.extend([0x0A, 0x01]);
        assert!(decode(&past).is_none());
        assert!(decode(&tag_bytes(1, 3)).is_none());
        assert!(decode(&[0x00]).is_none());
        assert_eq!(
            decode(&field_varint(500, 9)).and_then(|m| m.first(500).and_then(Value::varint)),
            Some(9)
        );
    }
}
