//! Shared parsing rules. All bytes, including database images, come from Files.
use crate::{AgentUsageRecord, TokenTally};
use chrono::{DateTime, NaiveDateTime};
use pulse_engine::{Instant, swift_date};
use pulse_platform::Files;
use rusqlite::Connection;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

pub fn files(
    fs: &dyn Files,
    roots: &[PathBuf],
    extensions: &[&str],
    names: &[&str],
    exclude: &[&str],
) -> Vec<PathBuf> {
    let mut result = BTreeMap::new();
    for root in roots {
        let mut seen = HashSet::new();
        let mut stack = vec![root.clone()];
        while let Some(p) = stack.pop() {
            let canonical = fs.canonical(&p);
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or_default();
            if fs.is_file(&p) {
                if !name.ends_with("-shm")
                    && ((extensions.is_empty() && names.is_empty())
                        || names.contains(&name)
                        || p.extension()
                            .and_then(|s| s.to_str())
                            .is_some_and(|e| extensions.contains(&e)))
                {
                    result
                        .entry(canonical)
                        .and_modify(|old: &mut PathBuf| {
                            if p < *old {
                                old.clone_from(&p)
                            }
                        })
                        .or_insert(p);
                }
            } else if seen.insert(canonical)
                && !(p.parent() == Some(root) && exclude.contains(&name))
            {
                stack.extend(fs.list(&p));
            }
        }
    }
    result.into_values().collect()
}
pub fn subdirectories(fs: &dyn Files, dir: &Path) -> Vec<PathBuf> {
    let mut dirs = fs.list(dir);
    dirs.retain(|p| !fs.is_file(p) && fs.exists(p));
    dirs.sort();
    dirs
}
pub fn json(fs: &dyn Files, path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs.read(path)?).ok()
}
pub fn json_lines(data: &[u8]) -> impl Iterator<Item = Value> + '_ {
    data.split(|&b| b == b'\n').filter_map(|line| {
        serde_json::from_slice::<Value>(line)
            .ok()
            .filter(Value::is_object)
    })
}
pub fn brace_object(line: &str) -> Option<Value> {
    let start = line.find('{')?;
    serde_json::Deserializer::from_str(line.get(start..)?)
        .into_iter::<Value>()
        .next()?
        .ok()
        .filter(Value::is_object)
}
pub fn non_blank(s: &str) -> Option<&str> {
    let s = s.trim();
    (!s.is_empty()).then_some(s)
}
pub fn text(v: &Value) -> Option<&str> {
    non_blank(v.as_str()?)
}
pub fn model_id(s: &str) -> Option<&str> {
    let name = non_blank(s)?;
    Some(
        name.rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(name),
    )
}
pub fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| text(v)?.parse().ok())
        .filter(|n| n.is_finite())
}
pub fn count(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_i64() {
        return (n >= 0).then_some(n);
    }
    if let Some(s) = text(v) {
        return s.parse::<i64>().ok().filter(|n| *n >= 0);
    }
    let n = v.as_f64()?;
    (n >= 0. && n < i64::MAX as f64 && n.fract() == 0.).then_some(n as i64)
}
pub fn count_or_zero(v: Option<&Value>) -> Option<i64> {
    v.filter(|v| !v.is_null()).map_or(Some(0), count)
}
pub fn clamped_count(v: &Value) -> i64 {
    number(v)
        .filter(|n| *n > 0. && *n < i64::MAX as f64)
        .map_or(0, |n| n as i64)
}
pub fn first(v: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter().find_map(|k| count(v.get(k)?))
}
pub fn positive(v: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .find_map(|k| count(v.get(k)?).filter(|n| *n > 0))
}
pub fn first_count(v: &Value, keys: &[&str]) -> Option<i64> {
    positive(v, keys).or_else(|| first(v, keys))
}
pub fn merged(sources: &[&Value], keys: &[&str]) -> i64 {
    sources
        .iter()
        .find_map(|v| positive(v, keys))
        .unwrap_or_default()
}
pub fn timestamp(v: &Value, milliseconds: bool) -> Option<Instant> {
    if let Some(n) = number(v) {
        return swift_date::unix(if milliseconds { n / 1000. } else { n });
    }
    iso(text(v)?)
}
pub fn iso(s: &str) -> Option<Instant> {
    DateTime::parse_from_rfc3339(s.trim())
        .ok()
        .map(|t| t.to_utc())
}
pub fn iso_from_chat_id(s: &str) -> Option<Instant> {
    let (a, b) = s.split_once('T')?;
    iso(&format!("{a}T{}", b.replace('-', ":")))
}
pub fn event_time(v: &Value, ms: bool) -> Option<Instant> {
    timestamp(v, ms).filter(|t| *t > Instant::UNIX_EPOCH)
}
pub fn epoch(n: f64) -> Option<Instant> {
    if n <= 0. {
        return None;
    }
    swift_date::unix(if n < 1e12 { n } else { n / 1000. })
}
pub fn flexible(v: &Value) -> Option<Instant> {
    number(v).map_or_else(|| iso(text(v)?), epoch)
}
pub fn auto_epoch(v: i64) -> Option<Instant> {
    if v <= 0 {
        return None;
    }
    swift_date::unix(if v > 10_000_000_000 {
        v as f64 / 1000.
    } else {
        v as f64
    })
}
pub fn utc(s: &str, formats: &[&str]) -> Option<Instant> {
    iso(s).or_else(|| {
        formats.iter().find_map(|f| {
            NaiveDateTime::parse_from_str(s.trim(), f)
                .ok()
                .map(|t| t.and_utc())
        })
    })
}
pub fn naive_timestamp(s: &str) -> Option<NaiveDateTime> {
    let s = s.trim_start_matches([' ', '\t']);
    ["%Y/%m/%d", "%Y-%m-%d"].into_iter().find_map(|day| {
        [(23, ".%3f"), (19, "")]
            .into_iter()
            .find_map(|(len, frac)| {
                NaiveDateTime::parse_from_str(s.get(..len)?, &format!("{day} %H:%M:%S{frac}")).ok()
            })
    })
}
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn hash(bytes: &[u8]) -> String {
    let n = bytes.iter().fold(0xcbf29ce484222325u64, |n, &b| {
        (n ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    format!("{n:x}")
}
pub fn slug(s: &str) -> Option<String> {
    let s = s
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    (!s.is_empty()).then(|| s.to_ascii_lowercase())
}
pub fn structured(mut r: AgentUsageRecord) -> Option<AgentUsageRecord> {
    if r.timestamp <= Instant::UNIX_EPOCH || (r.tally.total() <= 0 && r.unclassified_tokens <= 0) {
        return None;
    }
    r.model = non_blank(&r.model)?.into();
    r.unclassified_tokens = r.unclassified_tokens.max(0);
    for field in [
        &mut r.session_id,
        &mut r.session_name,
        &mut r.title,
        &mut r.project,
        &mut r.deduplication_id,
    ] {
        *field = field.as_deref().and_then(non_blank).map(str::to_owned);
    }
    Some(r)
}
pub fn unclassified_remainder(total: Option<i64>, classified: i64) -> i64 {
    total
        .unwrap_or_default()
        .saturating_sub(classified.max(0))
        .max(0)
}
pub enum Reasoning {
    IncludedInOutput,
    Independent,
    Unknown,
}
pub fn output(reported: i64, reasoning: i64, relationship: Reasoning) -> i64 {
    let base = reported.max(0);
    if matches!(relationship, Reasoning::Independent) {
        base.saturating_add(reasoning.max(0))
    } else {
        base
    }
}
#[derive(Default)]
pub struct UsageParts {
    pub tally: TokenTally,
    pub unclassified: i64,
}
#[derive(Default)]
pub struct Counts {
    pub input: Option<i64>,
    pub output: Option<i64>,
    pub cache_read: Option<i64>,
    pub cache_write: Option<i64>,
    pub reasoning: Option<i64>,
    pub total: Option<i64>,
    pub exclusive_input: Option<i64>,
}
impl Counts {
    pub fn combine(self, input_may_include_cache: bool) -> UsageParts {
        let read = self.cache_read.unwrap_or_default();
        let write = self.cache_write.unwrap_or_default();
        let reasoning = self.reasoning.unwrap_or_default();
        let input = self.exclusive_input.or(self.input).unwrap_or_default();
        let output = self.output.unwrap_or_default();
        let disjoint = TokenTally::checked_sum(&[input, output, read, write, reasoning]);
        let inclusive = self.exclusive_input.is_none()
            && input_may_include_cache
            && self.total.is_some()
            && self.total == input.checked_add(output)
            && self.total != disjoint;
        UsageParts {
            tally: TokenTally {
                input: if inclusive {
                    input.saturating_sub(read).saturating_sub(write).max(0)
                } else {
                    input
                },
                cache_read: read,
                cache_write: write,
                output: if self.total.is_some() && self.total == disjoint {
                    output.saturating_add(reasoning)
                } else {
                    output
                },
                ..Default::default()
            },
            unclassified: unclassified_remainder(self.total, disjoint.unwrap_or(i64::MAX)),
        }
    }
}
pub fn reconcile<T: Clone>(files: &[Vec<T>], signature: impl Fn(&T) -> String) -> (Vec<T>, bool) {
    let mut representatives = Vec::new();
    let mut indices = BTreeMap::new();
    let mut overlap = false;
    for rows in files {
        let mut per_file = BTreeMap::new();
        for r in rows {
            let key = signature(r);
            let index = *indices.entry(key).or_insert_with(|| {
                representatives.push((r, 0usize));
                representatives.len() - 1
            });
            *per_file.entry(index).or_insert(0usize) += 1;
        }
        for (i, n) in per_file {
            if let Some((_, max)) = representatives.get_mut(i) {
                overlap |= *max > 0;
                *max = (*max).max(n);
            }
        }
    }
    (
        representatives
            .into_iter()
            .flat_map(|(r, n)| std::iter::repeat_n(r.clone(), n))
            .collect(),
        overlap,
    )
}
pub fn csv_rows(s: &str) -> Vec<Vec<String>> {
    let mut chars = s.strip_prefix('\u{feff}').unwrap_or(s).chars().peekable();
    let (mut rows, mut row, mut field) = (Vec::new(), Vec::new(), String::new());
    let mut quoted = false;
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.next_if_eq(&'"').is_some() => field.push('"'),
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\r' | '\n' if !quoted => {
                if c == '\r' {
                    chars.next_if_eq(&'\n');
                }
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}
pub fn database(fs: &dyn Files, path: &Path) -> Option<Connection> {
    let bytes = fs.read(path)?;
    if !bytes.starts_with(b"SQLite format 3\0") {
        return None;
    }
    let mut db = Connection::open_in_memory().ok()?;
    db.deserialize_read_exact("main", bytes.as_slice(), bytes.len(), true)
        .ok()?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; PRAGMA temp_store=MEMORY;")
        .ok()?;
    Some(db)
}
pub fn columns(db: &Connection, table: &str) -> HashSet<String> {
    let Ok(mut stmt) = db.prepare("SELECT name FROM pragma_table_info(?1)") else {
        return Default::default();
    };
    let Ok(rows) = stmt.query_map([table], |row| row.get(0)) else {
        return Default::default();
    };
    rows.flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    // AgentLogIOTests.countsRejectBooleansFractionsAndOverflow
    #[test]
    fn counts() {
        for v in [json!(42), json!("42")] {
            assert_eq!(count(&v), Some(42));
        }
        assert_eq!(count(&json!(2.0)), Some(2));
        for v in [
            json!(true),
            json!(2.5),
            json!(-1),
            json!(u64::MAX),
            json!(f64::MAX),
            json!("-1"),
            json!("2.5"),
            json!("nope"),
            Value::Null,
        ] {
            assert_eq!(count(&v), None);
        }
    }
    // AgentLogIOTests.timestamps
    #[test]
    fn timestamps() {
        for (v, ms, expected) in [
            (json!("1970-01-01T00:00:00Z"), false, 0),
            (json!("1970-01-01T00:00:00.500Z"), false, 500),
            (json!("1970-01-01T08:00:00+08:00"), false, 0),
            (json!(1000), false, 1000000),
            (json!(1000), true, 1000),
            (json!("1000"), false, 1000000),
        ] {
            assert_eq!(
                timestamp(&v, ms).map(|t| t.timestamp_millis()),
                Some(expected)
            );
        }
        for v in [json!(true), json!("not a date"), Value::Null] {
            assert!(timestamp(&v, false).is_none());
        }
    }
    // StructuredLogReadersTests.reasoningSubsetIsNotAdded, ambiguousRemainderNeedsATotal
    #[test]
    fn reasoning() {
        assert_eq!(output(100, 30, Reasoning::IncludedInOutput), 100);
        assert_eq!(output(100, 30, Reasoning::Independent), 130);
        assert_eq!(output(100, 30, Reasoning::Unknown), 100);
        assert_eq!(unclassified_remainder(Some(130), 100), 30);
        assert_eq!(unclassified_remainder(Some(100), 100), 0);
        assert_eq!(unclassified_remainder(None, 100), 0);
    }
    // StructuredLogReadersTests.environmentOverrides
    #[test]
    fn overrides() {
        let env = pulse_platform::replay::offline("/Users/nobody".into(), Instant::UNIX_EPOCH);
        let paths =
            |id, k: &str, v: &str| crate::inputs(&env, id, &[(k.to_owned(), v.to_owned())].into());
        assert_eq!(
            paths("codebuff", "CODEBUFF_DATA_DIR", "/tmp/custom-codebuff"),
            [PathBuf::from("/tmp/custom-codebuff")]
        );
        assert_eq!(paths("codebuff", "", "").len(), 3);
        assert_eq!(
            paths("jcode", "JCODE_HOME", "/tmp/jcode"),
            [PathBuf::from("/tmp/jcode/sessions")]
        );
        assert_eq!(
            paths("dsh", "DSH_HOME", "/tmp/dsh"),
            [PathBuf::from("/tmp/dsh/sessions")]
        );
        assert_eq!(
            paths("reasonix", "REASONIX_HOME", "/tmp/rx"),
            [PathBuf::from("/tmp/rx/stats")]
        );
        assert_eq!(
            paths("reasonix", "REASONIX_STATE_HOME", "/tmp/rx-state"),
            [PathBuf::from("/tmp/rx-state")]
        );
        assert!(
            paths("gjc", "XDG_DATA_HOME", "/tmp/xdg").contains(&"/tmp/xdg/gjc/sessions".into())
        );
        assert!(paths("gjc", "", "").contains(&"/Users/nobody/.local/share/gjc/sessions".into()));
    }
}
