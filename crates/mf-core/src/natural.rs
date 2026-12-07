//! Natural order of paths, as Explorer and the engine sort them: case-insensitive, runs of digits compared
//! by value ("2" before "10").

use std::cmp::Ordering;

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

/// Compares two paths in natural order.
pub fn cmp(a: &str, b: &str) -> Ordering {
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

    #[test]
    fn folders_first_by_their_names() {
        assert_eq!(cmp(r"C:\m\2\b.mp4", r"C:\m\10\a.mp4"), Ordering::Less);
        assert_eq!(cmp(r"C:\m\a.mp4", r"C:\m\a.mp4"), Ordering::Equal);
    }
}
