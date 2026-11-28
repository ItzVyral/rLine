//! Rééchantillonneur « pull » à interpolation Hermite cubique (4 points).
//!
//! Le ratio peut varier à chaque appel : c'est ce qui permet au playout de
//! compenser en douceur la dérive entre l'horloge de l'iPhone et celle de la
//! carte son (quelques dizaines de ppm), sans saut audible.

pub struct Resampler {
    /// Historique x[-1], x[0], x[1], x[2] ; on interpole entre x[0] et x[1].
    hist: [f32; 4],
    /// Position fractionnaire entre hist[1] et hist[2], dans [0, 1).
    frac: f64,
    primed: bool,
}

impl Default for Resampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Resampler {
    pub fn new() -> Self {
        Self { hist: [0.0; 4], frac: 0.0, primed: false }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    #[inline]
    fn hermite(x: &[f32; 4], t: f32) -> f32 {
        let c0 = x[1];
        let c1 = 0.5 * (x[2] - x[0]);
        let c2 = x[0] - 2.5 * x[1] + 2.0 * x[2] - 0.5 * x[3];
        let c3 = 0.5 * (x[3] - x[0]) + 1.5 * (x[1] - x[2]);
        ((c3 * t + c2) * t + c1) * t + c0
    }

    /// Produit `out.len()` échantillons. `step` = échantillons d'entrée consommés
    /// par échantillon de sortie (`in_rate / out_rate`, corrigé de la dérive).
    /// `next` fournit l'échantillon d'entrée suivant.
    pub fn process(&mut self, out: &mut [f32], step: f64, mut next: impl FnMut() -> f32) {
        if !self.primed {
            for _ in 0..3 {
                self.push(next());
            }
            self.primed = true;
        }
        for o in out.iter_mut() {
            while self.frac >= 1.0 {
                self.push(next());
                self.frac -= 1.0;
            }
            *o = Self::hermite(&self.hist, self.frac as f32);
            self.frac += step;
        }
    }

    #[inline]
    fn push(&mut self, s: f32) {
        self.hist = [self.hist[1], self.hist[2], self.hist[3], s];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unity_ratio_is_transparent() {
        let input: Vec<f32> = (0..100).map(|i| (i as f32 * 0.1).sin()).collect();
        let mut it = input.iter().copied();
        let mut r = Resampler::new();
        let mut out = vec![0.0; 90];
        r.process(&mut out, 1.0, || it.next().unwrap_or(0.0));
        for i in 0..80 {
            assert!((out[i] - input[i]).abs() < 1e-6, "i={i}");
        }
    }

    #[test]
    fn consumes_according_to_ratio() {
        let mut consumed = 0usize;
        let mut r = Resampler::new();
        let mut out = vec![0.0; 44_100];
        r.process(&mut out, 48_000.0 / 44_100.0, || {
            consumed += 1;
            0.0
        });
        assert!((consumed as i64 - 48_000).abs() <= 4, "consommé {consumed}");
    }

    #[test]
    fn sine_survives_resampling() {
        // 1 kHz à 48 kHz → 44,1 kHz : l'amplitude doit rester ≈ 1
        let mut n = 0u32;
        let mut r = Resampler::new();
        let mut out = vec![0.0; 4410];
        r.process(&mut out, 48_000.0 / 44_100.0, || {
            n += 1;
            (2.0 * std::f32::consts::PI * 1000.0 * n as f32 / 48_000.0).sin()
        });
        let peak = out[100..].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.97 && peak < 1.03, "pic {peak}");
    }
}
