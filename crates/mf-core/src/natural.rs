//! Natural order of paths, as Explorer and the engine sort them: case-insensitive, runs of digits compared
//! by value ("2" before "10").

use std::cmp::Ordering;

/// The run of digits, or of anything else, that `s` begins with: whether it is digits, the run, and what follows it.
fn first_run(s: &str) -> Option<(bool, &str, &str)> {
    let digits = s.as_bytes().first()?.is_ascii_digit();
    let other = |b: u8| b.is_ascii_digit() != digits;
    let (run, rest) = s.split_at(s.bytes().position(other).unwrap_or(s.len()));
    Some((digits, run, rest))
}

/// Compares two texts in lower case, as `str::to_lowercase` makes it, but without making it: thousands of files are
/// sorted while the window waits.
fn cmp_lowercase(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        a.bytes()
            .map(|b| b.to_ascii_lowercase())
            .cmp(b.bytes().map(|b| b.to_ascii_lowercase()))
    } else if a.contains('Σ') || b.contains('Σ') {
        // This one letter's lower case depends on what is around it.
        a.to_lowercase().cmp(&b.to_lowercase())
    } else {
        a.chars()
            .flat_map(char::to_lowercase)
            .cmp(b.chars().flat_map(char::to_lowercase))
    }
}

/// Compares two paths in natural order.
pub fn cmp(a: &str, b: &str) -> Ordering {
    let (mut left, mut right) = (a, b);
    loop {
        let (Some((dx, x, after_x)), Some((dy, y, after_y))) = (first_run(left), first_run(right)) else {
            // One is the start of the other, and comes first.
            return (!left.is_empty()).cmp(&!right.is_empty()).then_with(|| a.cmp(b));
        };
        let order = if dx && dy {
            let (tx, ty) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
            tx.len()
                .cmp(&ty.len())
                .then_with(|| tx.cmp(ty))
                .then_with(|| x.len().cmp(&y.len()))
        } else {
            cmp_lowercase(x, y)
        };
        if order != Ordering::Equal {
            return order;
        }
        (left, right) = (after_x, after_y);
    }
}

/// Sorts paths in natural order and drops exact duplicates (ignoring case).
pub fn sort_unique(paths: &mut Vec<String>) {
    paths.sort_by(|a, b| cmp(a, b));
    paths.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_by_value_and_case_ignored() {
        let mut v: Vec<String> = ["ep10.mkv", "Ep2.mkv", "ep1.mkv", "ep02.mkv", "a.mkv", "EP1.mkv"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        sort_unique(&mut v);
        assert_eq!(v, ["a.mkv", "EP1.mkv", "Ep2.mkv", "ep02.mkv", "ep10.mkv"]);
    }

    /// The comparison as it was up to 0.1.0.13, which made every run anew in lower case.
    fn cmp_before(a: &str, b: &str) -> Ordering {
        fn chunks(s: &str) -> Vec<(bool, String)> {
            let mut out: Vec<(bool, String)> = Vec::new();
            for c in s.chars() {
                let digit = c.is_ascii_digit();
                match out.last_mut() {
                    Some((d, run)) if *d == digit => run.push(c),
                    _ => out.push((digit, c.to_string())),
                }
            }
            out
        }
        let (ca, cb) = (chunks(a), chunks(b));
        for (x, y) in ca.iter().zip(cb.iter()) {
            let o = match (x.0, y.0) {
                (true, true) => {
                    let (tx, ty) = (x.1.trim_start_matches('0'), y.1.trim_start_matches('0'));
                    tx.len()
                        .cmp(&ty.len())
                        .then_with(|| tx.cmp(ty))
                        .then_with(|| x.1.len().cmp(&y.1.len()))
                }
                _ => x.1.to_lowercase().cmp(&y.1.to_lowercase()),
            };
            if o != Ordering::Equal {
                return o;
            }
        }
        ca.len().cmp(&cb.len()).then_with(|| a.cmp(b))
    }

    #[test]
    fn the_order_is_what_it_always_was() {
        const PARTS: [&str; 34] = [
            "",
            "0",
            "00",
            "1",
            "01",
            "001",
            "2",
            "10",
            "12345678901234567890",
            "a",
            "A",
            "b",
            "Ep",
            "ep",
            "é",
            "É",
            "ß",
            "ẞ",
            "Σ",
            "σ",
            "ς",
            "ΑΣ",
            "İ",
            "i",
            "ı",
            "第",
            "話",
            "🎬",
            " ",
            "-",
            ".mkv",
            "\\",
            "１",
            "Ⅷ",
        ];
        // Names of up to five parts, always the same ones.
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 32) as usize % n
        };
        let names: Vec<String> = (0..700)
            .map(|_| (0..=next(5)).map(|_| PARTS[next(PARTS.len())]).collect())
            .collect();
        for a in &names {
            for b in &names {
                assert_eq!(cmp(a, b), cmp_before(a, b), "{a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn folders_first_by_their_names() {
        assert_eq!(cmp(r"C:\m\2\b.mp4", r"C:\m\10\a.mp4"), Ordering::Less);
        assert_eq!(cmp(r"C:\m\a.mp4", r"C:\m\a.mp4"), Ordering::Equal);
    }
}
