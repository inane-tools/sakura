//! Changes a song's sample rate to the sound device's with a windowed-sinc filter.

const TAPS: usize = 32;
const PHASES: usize = 256;

pub struct Resampler {
    /// Input frames per output frame.
    step: f64,
    /// The next output frame's place in `held`.
    at: f64,
    held: Vec<[f32; 2]>,
    /// `PHASES + 1` filters of `TAPS` each; empty when the rates are equal.
    table: Vec<f32>,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let step = f64::from(from) / f64::from(to);
        // Going down in rate, the filter also removes what the new rate can't carry.
        let cutoff = (1. / step).min(1.) * 0.96;
        let half = TAPS as f64 / 2.;
        let mut table = vec![];
        if from != to {
            for phase in 0..=PHASES {
                let shift = phase as f64 / PHASES as f64;
                let tap = |i: usize| {
                    let x = i as f64 - (half - 1.) - shift;
                    let sinc = if x.abs() < 1e-9 { 1. } else { (std::f64::consts::PI * x * cutoff).sin() / (std::f64::consts::PI * x * cutoff) };
                    let w = (x / half).clamp(-1., 1.) * std::f64::consts::PI;
                    sinc * (0.42 + 0.5 * w.cos() + 0.08 * (2. * w).cos())
                };
                let sum: f64 = (0..TAPS).map(tap).sum();
                table.extend((0..TAPS).map(|i| (tap(i) / sum) as f32));
            }
        }
        // Silence in front, so the first frame comes out first.
        let held = if from == to { vec![] } else { vec![[0.; 2]; TAPS / 2 - 1] };
        Resampler { step, at: 0., held, table }
    }

    pub fn push(&mut self, input: impl Iterator<Item = [f32; 2]>, out: &mut Vec<[f32; 2]>) {
        if self.table.is_empty() {
            return out.extend(input);
        }
        self.held.extend(input);
        while self.at as usize + TAPS <= self.held.len() {
            let first = self.at as usize;
            let phase = (self.at - first as f64) * PHASES as f64;
            let (row, blend) = (phase as usize * TAPS, phase.fract() as f32);
            let (a, b) = (&self.table[row..row + TAPS], &self.table[row + TAPS..row + 2 * TAPS]);
            let mut sum = [0f32; 2];
            for ((s, a), b) in self.held[first..first + TAPS].iter().zip(a).zip(b) {
                let k = a + (b - a) * blend;
                sum[0] += s[0] * k;
                sum[1] += s[1] * k;
            }
            out.push(sum);
            self.at += self.step;
        }
        let used = (self.at as usize).min(self.held.len());
        self.held.drain(..used);
        self.at -= used as f64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, rate: u32, n: usize) -> Vec<[f32; 2]> {
        (0..n).map(|i| (hz * std::f64::consts::TAU * i as f64 / f64::from(rate)).sin() as f32).map(|s| [s, -s]).collect()
    }

    #[test]
    fn a_tone_survives_in_uneven_pieces() {
        for (from, to) in [(44_100, 48_000), (48_000, 44_100), (44_100, 96_000)] {
            let input = tone(1000., from, 20_000);
            let (mut r, mut out) = (Resampler::new(from, to), vec![]);
            for piece in input.chunks(777) {
                r.push(piece.iter().copied(), &mut out);
            }
            let want = tone(1000., to, out.len());
            let worst = out.iter().zip(&want).skip(100).map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs())).fold(0., f32::max);
            assert!(worst < 0.002, "{from} → {to}: off by {worst}");
            let length = 20_000. * f64::from(to) / f64::from(from);
            assert!((out.len() as f64 - length).abs() < 80., "{} for {length}", out.len());
        }
    }
    #[test]
    fn equal_rates_pass_through() {
        let (input, mut out) = (tone(300., 48_000, 100), vec![]);
        Resampler::new(48_000, 48_000).push(input.iter().copied(), &mut out);
        assert_eq!(out, input);
    }
}
