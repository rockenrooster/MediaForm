//! Text formats shown in the interface.

/// `m:ss` under an hour, `h:mm:ss` otherwise. `long` forces the hour form so that two labels
/// next to each other use the same form.
pub fn time(seconds: f64, long: bool) -> String {
    let s = if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    };
    let total = s.floor() as u64;
    let (h, m, sec) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 || long {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

/// "1×", "1.25×", "0.5×".
pub fn speed(speed: f64) -> String {
    let s = format!("{speed:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s}×")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(time(0.0, false), "0:00");
        assert_eq!(time(75.9, false), "1:15");
        assert_eq!(time(3725.0, false), "1:02:05");
        assert_eq!(time(75.0, true), "0:01:15");
        assert_eq!(time(f64::NAN, false), "0:00");
    }

    #[test]
    fn speeds() {
        assert_eq!(speed(1.0), "1×");
        assert_eq!(speed(1.25), "1.25×");
        assert_eq!(speed(0.5), "0.5×");
    }
}
