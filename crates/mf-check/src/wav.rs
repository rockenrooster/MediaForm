//! Reading the engine's PCM output and finding tones in it (the sound oracle).

pub struct Wav {
    pub rate: u32,
    pub channels: usize,
    /// Interleaved samples scaled to -1.0..1.0.
    pub samples: Vec<f32>,
}

impl Wav {
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1)
    }

    pub fn seconds(&self) -> f64 {
        self.frames() as f64 / self.rate.max(1) as f64
    }

    pub fn channel(&self, c: usize, from: usize, len: usize) -> Vec<f32> {
        let ch = self.channels.max(1);
        (from..(from + len).min(self.frames()))
            .map(|i| self.samples[i * ch + c.min(ch - 1)])
            .collect()
    }
}

fn u16le(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32le(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// Parses a RIFF/WAVE file with PCM (8, 16, 24, 32-bit) or IEEE float (32, 64-bit) samples. A data
/// chunk whose size was never written (0 or past the end) runs to the end of the file.
pub fn parse(bytes: &[u8]) -> Result<Wav, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a WAVE file".into());
    }
    let (mut fmt, mut data) = (None, None);
    let mut i = 12;
    while i + 8 <= bytes.len() {
        let id = &bytes[i..i + 4];
        let size = u32le(bytes, i + 4) as usize;
        let body = i + 8;
        if id == b"fmt " && body + 16 <= bytes.len() {
            fmt = Some(body);
        } else if id == b"data" {
            let end = if size == 0 || body + size > bytes.len() {
                bytes.len()
            } else {
                body + size
            };
            data = Some((body, end));
            break;
        }
        i = body + size + (size & 1);
    }
    let f = fmt.ok_or("no fmt chunk")?;
    let (d0, d1) = data.ok_or("no data chunk")?;
    let mut tag = u16le(bytes, f);
    let channels = u16le(bytes, f + 2) as usize;
    let rate = u32le(bytes, f + 4);
    let bits = u16le(bytes, f + 14) as usize;
    if tag == 0xFFFE && f + 26 <= bytes.len() {
        tag = u16le(bytes, f + 24); // the sub-format GUID starts with the format tag
    }
    if channels == 0 || bits == 0 {
        return Err("bad fmt chunk".into());
    }
    let step = bits / 8;
    let raw = &bytes[d0..d1];
    let n = raw.len() / step;
    let mut samples = Vec::with_capacity(n);
    for k in 0..n {
        let s = &raw[k * step..k * step + step];
        let v = match (tag, bits) {
            (1, 8) => (s[0] as f32 - 128.0) / 128.0,
            (1, 16) => i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0,
            (1, 24) => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0,
            (1, 32) => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0,
            (3, 32) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
            (3, 64) => f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]) as f32,
            _ => return Err(format!("unsupported sample format (tag {tag}, {bits} bits)")),
        };
        samples.push(v);
    }
    Ok(Wav {
        rate,
        channels,
        samples,
    })
}

/// Share of the signal's energy at `freq` (1.0 for a pure tone exactly on a bin), and the RMS level
/// in dBFS.
pub fn tone(x: &[f32], rate: u32, freq: f64) -> (f64, f64) {
    if x.is_empty() {
        return (0.0, -200.0);
    }
    let n = x.len() as f64;
    let coeff = 2.0 * (2.0 * std::f64::consts::PI * freq / rate as f64).cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    let mut energy = 0.0f64;
    for &v in x {
        let v = v as f64;
        energy += v * v;
        let s0 = v + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
    let mean_square = energy / n;
    let ratio = if mean_square > 0.0 {
        (2.0 * power / (n * n)) / mean_square
    } else {
        0.0
    };
    let db = if mean_square > 0.0 {
        10.0 * mean_square.log10()
    } else {
        -200.0
    };
    (ratio, db)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_tone() {
        let rate = 48000;
        let x: Vec<f32> = (0..rate / 2)
            .map(|i| (0.25 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / rate as f64).sin()) as f32)
            .collect();
        let (r, db) = tone(&x, rate, 440.0);
        assert!(r > 0.95, "{r}");
        assert!(db < -14.0 && db > -16.0, "{db}");
        let (r2, _) = tone(&x, rate, 660.0);
        assert!(r2 < 0.01, "{r2}");
    }
}
