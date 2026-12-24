//! SVG path data as text that WPF's `Geometry.Parse` takes: absolute commands,
//! one a segment, every number apart. SVG allows `-.23.05` for two numbers and
//! arc flags run together as `11`, which WPF does not read (the same pitfalls
//! as in Scripts/windows-icons.py).
use std::fmt::Write;

/// How many numbers a command takes.
fn count(kind: u8) -> Option<usize> {
    Some(match kind {
        b'M' | b'L' | b'T' => 2,
        b'H' | b'V' => 1,
        b'C' => 6,
        b'S' | b'Q' => 4,
        b'A' => 7,
        b'Z' => 0,
        _ => return None,
    })
}

struct Scanner<'a> {
    text: &'a [u8],
    at: usize,
}

impl Scanner<'_> {
    fn skip(&mut self) {
        while matches!(
            self.text.get(self.at),
            Some(b' ' | b',' | b'\t' | b'\r' | b'\n')
        ) {
            self.at += 1;
        }
    }

    fn digits(&mut self) -> usize {
        let from = self.at;
        while self.text.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
        }
        self.at - from
    }

    fn take(&mut self, any: &[u8]) -> bool {
        let found = self
            .text
            .get(self.at)
            .is_some_and(|byte| any.contains(byte));
        if found {
            self.at += 1;
        }
        found
    }

    fn number(&mut self) -> Option<f64> {
        self.skip();
        let from = self.at;
        self.take(b"+-");
        let mut digits = self.digits();
        if self.take(b".") {
            digits += self.digits();
        }
        if digits == 0 {
            return None;
        }
        let before = self.at;
        if self.take(b"eE") {
            self.take(b"+-");
            if self.digits() == 0 {
                self.at = before;
            }
        }
        std::str::from_utf8(&self.text[from..self.at])
            .ok()?
            .parse()
            .ok()
            .filter(|value: &f64| value.is_finite())
    }

    fn flag(&mut self) -> Option<f64> {
        self.skip();
        let value = match self.text.get(self.at)? {
            b'0' => 0.0,
            b'1' => 1.0,
            _ => return None,
        };
        self.at += 1;
        Some(value)
    }
}

/// A number with at most three decimals. The figures are drawn in a box of 100.
pub(crate) fn push_number(out: &mut String, value: f64) {
    let rounded = (value * 1000.0).round() / 1000.0;
    // Not "-0".
    let _ = write!(out, "{}", if rounded == 0.0 { 0.0 } else { rounded });
}

/// The same path for WPF. Malformed data ends the path where it stops making
/// sense, as on the Mac: a half-drawn shape is better than none.
pub fn wpf(data: &str, even_odd: bool) -> String {
    // The fill rule comes first: WPF's own default is even-odd, SVG's is not.
    let mut out = String::from(if even_odd { "F0" } else { "F1" });
    let mut scan = Scanner {
        text: data.as_bytes(),
        at: 0,
    };
    let (mut x, mut y, mut start) = (0.0, 0.0, (0.0, 0.0));
    let mut command = 0u8;
    loop {
        scan.skip();
        let Some(&byte) = scan.text.get(scan.at) else {
            break;
        };
        if byte.is_ascii_alphabetic() {
            command = byte;
            scan.at += 1;
        } else if command == 0 || command.eq_ignore_ascii_case(&b'z') {
            break;
        }
        let relative = command.is_ascii_lowercase();
        let mut kind = command.to_ascii_uppercase();
        let Some(wanted) = count(kind) else {
            break;
        };
        let mut values = [0.0; 7];
        let complete = (0..wanted).all(|index| {
            let value = if kind == b'A' && (index == 3 || index == 4) {
                scan.flag()
            } else {
                scan.number()
            };
            value.map(|value| values[index] = value).is_some()
        });
        if !complete {
            break;
        }
        if kind == b'Z' {
            out.push_str(" Z");
            (x, y) = start;
            continue;
        }
        let mut length = wanted;
        match kind {
            b'H' => {
                values = [
                    values[0],
                    if relative { 0.0 } else { y },
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                ];
                (kind, length) = (b'L', 2);
            }
            b'V' => {
                values = [
                    if relative { 0.0 } else { x },
                    values[0],
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                ];
                (kind, length) = (b'L', 2);
            }
            _ => {}
        }
        if relative {
            let first = if kind == b'A' { 5 } else { 0 };
            for index in (first..length).step_by(2) {
                values[index] += x;
                values[index + 1] += y;
            }
        }
        (x, y) = (values[length - 2], values[length - 1]);
        if kind == b'M' {
            start = (x, y);
            // More pairs after a move are lines.
            command = if relative { b'l' } else { b'L' };
        }
        out.push(' ');
        out.push(kind as char);
        for value in &values[..length] {
            out.push(' ');
            push_number(&mut out, *value);
        }
    }
    out
}

/// A rectangle with round corners, which the eyes at rest are.
pub fn pill(x: f64, y: f64, width: f64, height: f64, radius: f64) -> String {
    let r = radius.min(width / 2.0).min(height / 2.0).max(0.0);
    let (right, bottom) = (x + width, y + height);
    let n = |value: f64| {
        let mut out = String::new();
        push_number(&mut out, value);
        out
    };
    let corner = |px: f64, py: f64| format!("A {} {} 0 0 1 {} {}", n(r), n(r), n(px), n(py));
    format!(
        "F1 M {} {} L {} {} {} L {} {} {} L {} {} {} L {} {} {} Z",
        n(x + r),
        n(y),
        n(right - r),
        n(y),
        corner(right, y + r),
        n(right),
        n(bottom - r),
        corner(right - r, bottom),
        n(x + r),
        n(bottom),
        corner(x, bottom - r),
        n(x),
        n(y + r),
        corner(x + r, y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_run_together_are_set_apart() {
        assert_eq!(wpf("M-.23.05L1-2", false), "F1 M -0.23 0.05 L 1 -2");
    }

    #[test]
    fn arc_flags_run_together_are_set_apart() {
        assert_eq!(wpf("M0 0a5 5 0 1110 0", false), "F1 M 0 0 A 5 5 0 1 1 10 0");
    }

    #[test]
    fn relative_and_short_commands_become_absolute() {
        assert_eq!(
            wpf("m10 10 5 0h5v-5c1 1 2 2 3 3z l1 1", true),
            "F0 M 10 10 L 15 10 L 20 10 L 20 5 C 21 6 22 7 23 8 Z L 11 11"
        );
    }

    #[test]
    fn broken_data_ends_the_path_where_it_stops_making_sense() {
        assert_eq!(wpf("M1 2 L3", false), "F1 M 1 2");
        assert_eq!(wpf("M1 2 X3 4", false), "F1 M 1 2");
        assert_eq!(wpf("5 5", false), "F1");
    }

    #[test]
    fn a_pill_is_closed_and_its_corners_fit() {
        let pill = pill(0.0, 0.0, 4.0, 10.0, 9.0);
        assert!(
            pill.starts_with("F1 M 2 0 ") && pill.ends_with(" Z"),
            "{pill}"
        );
        assert!(pill.contains("A 2 2 0 0 1 4 2"), "{pill}");
    }
}
