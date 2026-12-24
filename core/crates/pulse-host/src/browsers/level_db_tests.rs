//! ChromiumLocalStorageTests. Every store here is written by hand.
use super::*;
use std::io::Cursor;

type Write<'a> = (Vec<u8>, Option<&'a [u8]>);

fn number(mut value: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    while value >= 0x80 {
        bytes.push((value & 0x7f) as u8 | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
    bytes
}

fn record(payload: &[u8], kind: u8) -> Vec<u8> {
    let mut bytes = vec![0; 4];
    bytes.extend((payload.len() as u16).to_le_bytes());
    bytes.push(kind);
    bytes.extend(payload);
    bytes
}

fn start(count: u32, sequence: u64) -> Vec<u8> {
    [&sequence.to_le_bytes()[..], &count.to_le_bytes()[..]].concat()
}

fn writes(sequence: u64, entries: &[Write]) -> Vec<u8> {
    let mut bytes = start(entries.len() as u32, sequence);
    for (key, value) in entries {
        bytes.push(value.is_some().into());
        bytes.extend(number(key.len() as u64));
        bytes.extend(key);
        if let Some(value) = value {
            bytes.extend(number(value.len() as u64));
            bytes.extend(*value);
        }
    }
    bytes
}

fn key(origin: &str, name: &str) -> Vec<u8> {
    format!("_{origin}\0\u{1}{name}").into_bytes()
}

/// A log holding these values of one origin.
pub(crate) fn log_of(origin: &str, values: &[(&str, &str)]) -> Vec<u8> {
    let texts: Vec<Vec<u8>> = values
        .iter()
        .map(|(_, value)| format!("\u{1}{value}").into_bytes())
        .collect();
    let entries: Vec<Write> = values
        .iter()
        .zip(&texts)
        .map(|((name, _), text)| (key(origin, name), Some(text.as_slice())))
        .collect();
    record(&writes(1, &entries), 1)
}

fn read(files: &[(&str, Vec<u8>)], origin: &str) -> Vec<(String, String)> {
    let folder = tempfile::tempdir().unwrap();
    for (name, bytes) in files {
        std::fs::write(folder.path().join(name), bytes).unwrap();
    }
    values(folder.path(), origin).unwrap().into_iter().collect()
}

fn read_log(bytes: Vec<u8>) -> Vec<(String, String)> {
    read(&[("000003.log", bytes)], A)
}

fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(name, value)| ((*name).into(), (*value).into()))
        .collect()
}

const A: &str = "https://a.test";

fn raw_block(entries: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut previous: &[u8] = &[];
    for (key, value) in entries {
        let shared = previous.iter().zip(key).take_while(|(a, b)| a == b).count();
        bytes.extend(number(shared as u64));
        bytes.extend(number((key.len() - shared) as u64));
        bytes.extend(number(value.len() as u64));
        bytes.extend(&key[shared..]);
        bytes.extend(value);
        previous = key;
    }
    bytes.extend([0, 0, 0, 0, 1, 0, 0, 0]);
    bytes
}

fn internal(mut key: Vec<u8>, sequence: u64, kind: u64) -> Vec<u8> {
    key.extend((sequence << 8 | kind).to_le_bytes());
    key
}

fn footer(offset: &[u8], size: &[u8]) -> Vec<u8> {
    let mut bytes = [&[0, 0], offset, size].concat();
    bytes.resize(40, 0);
    bytes.extend(MAGIC);
    bytes
}

/// Snappy that packs nothing: one literal.
fn packed(contents: &[u8]) -> Vec<u8> {
    let mut bytes = number(contents.len() as u64);
    bytes.push(61 << 2);
    bytes.extend(((contents.len() - 1) as u16).to_le_bytes());
    bytes.extend(contents);
    bytes
}

fn table_file(blocks: &[Vec<(Vec<u8>, Vec<u8>)>], snappy: bool) -> Vec<u8> {
    let mut file = Vec::new();
    let mut index = Vec::new();
    for block in blocks {
        let mut contents = raw_block(block);
        if snappy {
            contents = packed(&contents);
        }
        let handle = [number(file.len() as u64), number(contents.len() as u64)].concat();
        index.push((block.last().unwrap().0.clone(), handle));
        file.extend(contents);
        file.extend([u8::from(snappy), 0, 0, 0, 0]);
    }
    finish(file, &raw_block(&index))
}

fn finish(mut file: Vec<u8>, index: &[u8]) -> Vec<u8> {
    let at = file.len() as u64;
    file.extend(index);
    file.extend([0; 5]);
    file.extend(footer(&number(at), &number(index.len() as u64)));
    file
}

fn table_keys(file: Vec<u8>, prefix: &str) -> Vec<String> {
    table(&mut Cursor::new(file), prefix.as_bytes())
        .unwrap_or_default()
        .into_iter()
        .map(|entry| String::from_utf8(entry.key).unwrap())
        .collect()
}

#[test]
fn one_origin_s_entries_and_nobody_else_s() {
    let log = record(
        &writes(
            1,
            &[
                (key(A, "session"), Some(b"\x01made up")),
                (key("https://elsewhere.test", "session"), Some(b"\x01no")),
                (key("https://a.test.evil.test", "session"), Some(b"\x01no")),
                (b"META:https://a.test".to_vec(), Some(b"\x01no")),
            ],
        ),
        1,
    );
    assert_eq!(read_log(log), pairs(&[("session", "made up")]));
}

#[test]
fn the_later_write_wins_and_a_deletion_is_a_write() {
    let mut log = record(
        &writes(
            10,
            &[
                (key(A, "token"), Some(b"\x01old")),
                (key(A, "gone"), Some(b"\x01here")),
            ],
        ),
        1,
    );
    log.extend(record(
        &writes(
            20,
            &[(key(A, "token"), Some(b"\x01new")), (key(A, "gone"), None)],
        ),
        1,
    ));
    assert_eq!(read_log(log), pairs(&[("token", "new")]));
}

/// Whatever order the files are listed in.
#[test]
fn a_table_and_a_log_are_read_as_one_store() {
    let sorted = |snappy| {
        table_file(
            &[vec![
                (internal(key(A, "a"), 3, 1), b"\x01table".to_vec()),
                (internal(key(A, "b"), 9, 1), b"\x01newer".to_vec()),
                (internal(key(A, "c"), 9, 0), Vec::new()),
            ]],
            snappy,
        )
    };
    let log = || {
        record(
            &writes(
                4,
                &[
                    (key(A, "a"), Some(b"\x01log")),
                    (key(A, "b"), Some(b"\x01older")),
                    (key(A, "c"), Some(b"\x01deleted since")),
                ],
            ),
            1,
        )
    };
    for snappy in [false, true] {
        assert_eq!(
            read(
                &[
                    ("000005.ldb", sorted(snappy)),
                    ("000006.log", log()),
                    ("CURRENT", b"MANIFEST-000001\n".to_vec()),
                    ("LOCK", Vec::new()),
                ],
                A
            ),
            pairs(&[("a", "log"), ("b", "newer")])
        );
    }
}

#[test]
fn a_record_split_across_blocks_is_put_back_together() {
    let long = format!("\u{1}{}", "x".repeat(40_000)).into_bytes();
    let payload = writes(1, &[(key(A, "big"), Some(&long))]);
    let (first, rest) = payload.split_at(BLOCK - HEADER);
    let found = read_log([record(first, 2), record(rest, 4)].concat());
    assert_eq!(found[0].1.len(), 40_000);

    let payload = writes(1, &[(key(A, "split"), Some(b"\x01value"))]);
    let third = payload.len() / 3;
    let parts = [
        record(&payload[..third], 2),
        record(&payload[third..third * 2], 3),
        record(&payload[third * 2..], 4),
    ];
    assert_eq!(read_log(parts.concat()), pairs(&[("split", "value")]));
}

#[test]
fn padding_is_skipped_and_an_empty_first_part_begins_a_record() {
    let mut log = record(&writes(1, &[(key(A, "first"), Some(b"\x011"))]), 1);
    log.resize(BLOCK, 0);
    log.extend(record(&writes(2, &[(key(A, "second"), Some(b"\x012"))]), 1));
    assert_eq!(read_log(log), pairs(&[("first", "1"), ("second", "2")]));

    // Fills the block up to its last seven bytes.
    let mut fill = vec![1];
    let empty = record(&writes(1, &[(key(A, "pad"), Some(&fill))]), 1).len();
    // The value's own length takes two bytes more once it is this long.
    fill.resize(BLOCK - HEADER - empty - 1, b'x');
    let mut log = record(&writes(1, &[(key(A, "pad"), Some(&fill))]), 1);
    assert_eq!(log.len(), BLOCK - HEADER);
    log.extend(record(&[], 2));
    log.extend(record(
        &writes(2, &[(key(A, "token"), Some(b"\x01real"))]),
        4,
    ));
    assert_eq!(read_log(log)[1], ("token".into(), "real".into()));
}

#[test]
fn parts_without_a_beginning_or_an_end_are_not_a_record() {
    let payload = writes(1, &[(key(A, "token"), Some(b"\x01half"))]);
    assert!(read_log([record(&payload, 3), record(&payload, 4)].concat()).is_empty());
    assert!(read_log(record(&payload, 2)).is_empty());
    let whole = record(&writes(2, &[(key(A, "whole"), Some(b"\x01real"))]), 1);
    assert_eq!(
        read_log([record(&payload, 2), whole.clone()].concat()),
        pairs(&[("whole", "real")])
    );
    // A length that crosses the block, and one past the end of the file.
    let mut crossing = vec![0, 0, 0, 0, 0xfa, 0x7f, 1];
    crossing.resize(HEADER + 32_762, 0x41);
    assert!(read_log([crossing, whole].concat()).is_empty());
    let mut short = vec![0, 0, 0, 0, 100, 0, 1];
    short.resize(17, 0x41);
    assert!(read_log(short).is_empty());
}

#[test]
fn a_batch_counts_in_whole_or_not_at_all() {
    let two = writes(
        1,
        &[
            (key(A, "one"), Some(b"\x011")),
            (key(A, "two"), Some(b"\x012")),
        ],
    );
    for count in [1, 3] {
        let mut wrong = two.clone();
        wrong[8] = count;
        assert!(read_log(record(&wrong, 1)).is_empty());
    }
    let name = key(A, "token");
    let huge = [number(u64::MAX), number(i64::MAX as u64), vec![0xff; 11]];
    for length in &huge {
        let bad = [start(1, 1), vec![1], length.clone(), name.clone()].concat();
        assert!(read_log(record(&bad, 1)).is_empty());
        let named = [vec![1], number(name.len() as u64), name.clone()].concat();
        let bad = [start(1, 1), named, length.clone(), vec![0x41]].concat();
        assert!(read_log(record(&bad, 1)).is_empty());
    }
}

#[test]
fn one_byte_a_character_or_utf_16() {
    assert_eq!(text(b"\x01plain").as_deref(), Some("plain"));
    assert_eq!(
        text(&[0, 0x4b, 0x00, 0x7d, 0x59]).as_deref(),
        Some("K\u{597d}")
    );
    for refused in [&[0, 0x4b][..], &[], &[9, 0x41]] {
        assert_eq!(text(refused), None);
    }
}

#[test]
fn only_the_blocks_that_can_hold_the_prefix_are_read() {
    let key = |text: &str| internal(text.into(), 1, 1);
    let blocks = vec![
        vec![
            (key("_https://a.test\0bar"), b"one".to_vec()),
            (key("_https://a.test\0foo"), b"two".to_vec()),
        ],
        vec![(key("_https://m.test\0token"), b"three".to_vec())],
        vec![(key("_https://z.test\0token"), b"four".to_vec())],
    ];
    let file = table_file(&blocks, false);
    assert_eq!(
        table_keys(file.clone(), "_https://a.test\0"),
        ["_https://a.test\0bar", "_https://a.test\0foo"]
    );
    assert_eq!(
        table_keys(file.clone(), "_https://z.test\0"),
        ["_https://z.test\0token"]
    );
    // The first block no longer reads; what lies after it still does.
    let mut broken = file;
    broken[0] = 0xff;
    assert!(table_keys(broken.clone(), "_https://a.test\0").is_empty());
    assert_eq!(table_keys(broken, "_https://m.test\0").len(), 1);

    assert_eq!(after(b"ab"), Some(b"ac".to_vec()));
    assert_eq!(after(b"a\xff"), Some(b"b".to_vec()));
    assert_eq!(after(b"\xff\xff"), None);
}

#[test]
fn a_table_that_does_not_add_up_is_refused() {
    let endless = [vec![0xff; 10], vec![1]].concat();
    let far = number(i64::MAX as u64);
    let mut files = vec![
        Vec::new(),
        vec![0; 47],
        vec![0; 48],
        footer(&number(u64::MAX), &number(20)),
        footer(&number(0), &number(u64::MAX)),
        footer(&endless, &number(20)),
    ];
    let name = || internal(key(A, "z"), 1, 1);
    for handle in [
        [number(u64::MAX), number(4)].concat(),
        [number(0), number(u64::MAX)].concat(),
        [far.clone(), far.clone()].concat(),
    ] {
        files.push(finish(Vec::new(), &raw_block(&[(name(), handle)])));
    }
    let restarts = [0, 0, 0, 0, 1, 0, 0, 0];
    for data in [
        [number(0), number(u64::MAX)].concat(),
        [number(0), number(2), number(u64::MAX), b"ab".to_vec()].concat(),
        [far, number(2), number(1), b"ab".to_vec()].concat(),
        // Reaches into the restart array.
        [number(0), number(2), number(6), b"abXY".to_vec()].concat(),
    ] {
        let data = [data, restarts.to_vec()].concat();
        let handle = [number(0), number(data.len() as u64)].concat();
        files.push(finish(
            [data, vec![0; 5]].concat(),
            &raw_block(&[(name(), handle)]),
        ));
    }
    for file in files {
        assert!(table_keys(file, "").is_empty());
    }
}

#[test]
fn numbers_stop_even_when_the_bytes_do_not() {
    let mut rest: &[u8] = &[0xac, 0x02, 7];
    assert_eq!(varint(&mut rest), Some(300));
    assert_eq!(rest, [7]);
    assert_eq!(varint(&mut &[0xff; 32][..]), None);
    let nine = [0xff; 9];
    assert_eq!(varint(&mut &[&nine[..], &[0x7f]].concat()[..]), None);
    assert_eq!(
        varint(&mut &[&nine[..], &[0x01]].concat()[..]),
        Some(u64::MAX)
    );
}

#[test]
fn snappy_copies_repeats_and_refuses() {
    // One letter, then seven more from one back.
    assert_eq!(
        unpack(&[8, 0, b'a', 0x0d, 1]).as_deref(),
        Some(&b"aaaaaaaa"[..])
    );
    let text = "ab".repeat(40);
    let long = [&[80, 60 << 2, 79], text.as_bytes()].concat();
    assert_eq!(unpack(&long).as_deref(), Some(text.as_bytes()));
    // Four letters, then the same four by a two-byte and a four-byte distance.
    let copies = [
        &[12, 3 << 2][..],
        b"abcd",
        &[3 << 2 | 2, 4, 0],
        &[3 << 2 | 3, 8, 0, 0, 0],
    ];
    assert_eq!(
        unpack(&copies.concat()).as_deref(),
        Some(&b"abcdabcdabcd"[..])
    );
    for refused in [
        &[10, 0, b'a'][..],                          // Shorter than it says.
        &[4, 0x0d, 1],                               // From before the beginning.
        &[1, 4, b'a', b'b'],                         // Longer than it says.
        &[8, 0, b'a', 0x0d, 0],                      // From no distance.
        &[0xff, 0xff, 0xff, 0xff, 0xff, 1, 0, b'a'], // Too large.
        &[8, 63 << 2, 0xff, 0xff, 0xff, 0xff, b'a'],
    ] {
        assert_eq!(unpack(refused), None);
    }
}
