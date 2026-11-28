//! Jitter buffer adaptatif.
//!
//! - Les trames sont classées par **horodatage** (index d'échantillon à 48 kHz,
//!   étendu sur 64 bits pour survivre au rebouclage u32).
//! - La gigue réseau est estimée comme dans RFC 3550 (lissage 1/16) et la
//!   profondeur cible en découle : `trame + 3·gigue + marge`, bornée.
//! - La cible monte immédiatement et redescend lentement (évite le pompage).
//! - `pop()` renvoie la trame suivante, `Lost` si elle manque (→ PLC du
//!   décodeur) ou `Empty` pendant le pré-remplissage / après un sous-régime.

use std::collections::BTreeMap;

pub const MIN_TARGET_MS: f64 = 20.0;
pub const MAX_TARGET_MS: f64 = 120.0;
/// Au-delà de cible + ce seuil, on jette des trames pour rattraper la latence.
pub const OVERFLOW_SLACK_MS: f64 = 100.0;
const MARGIN_MS: f64 = 4.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pop {
    Packet(Vec<u8>),
    /// Trame attendue manquante : le décodeur doit masquer la perte.
    Lost,
    /// Rien à jouer (pré-remplissage ou tampon vide).
    Empty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Push {
    Accepted,
    Late,
    Duplicate,
}

#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
pub struct JitterStats {
    pub received: u64,
    pub lost: u64,
    pub late: u64,
    pub dropped: u64,
    pub underruns: u64,
}

pub struct JitterBuffer {
    packets: BTreeMap<u64, Vec<u8>>,
    frame_samples: u64,
    sample_rate: f64,
    /// Prochain horodatage à jouer (None = pas encore démarré).
    next_ts: Option<u64>,
    playing: bool,
    last_ext_ts: Option<u64>,
    last_transit_ms: Option<f64>,
    jitter_ms: f64,
    target_ms: f64,
    pub stats: JitterStats,
}

impl JitterBuffer {
    pub fn new(frame_samples: u32, sample_rate: u32) -> Self {
        let mut jb = Self {
            packets: BTreeMap::new(),
            frame_samples: frame_samples.max(1) as u64,
            sample_rate: sample_rate as f64,
            next_ts: None,
            playing: false,
            last_ext_ts: None,
            last_transit_ms: None,
            jitter_ms: 0.0,
            target_ms: MIN_TARGET_MS,
            stats: JitterStats::default(),
        };
        jb.target_ms = jb.floor_ms();
        jb
    }

    pub fn frame_ms(&self) -> f64 {
        self.frame_samples as f64 * 1000.0 / self.sample_rate
    }

    fn floor_ms(&self) -> f64 {
        (2.0 * self.frame_ms()).max(MIN_TARGET_MS)
    }

    pub fn target_ms(&self) -> f64 {
        self.target_ms
    }

    pub fn jitter_ms(&self) -> f64 {
        self.jitter_ms
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Durée couverte par le tampon, de la prochaine trame à jouer à la dernière reçue.
    pub fn buffered_ms(&self) -> f64 {
        let (Some(first), Some(last)) = (self.packets.keys().next(), self.packets.keys().next_back()) else {
            return 0.0;
        };
        let start = self.next_ts.unwrap_or(*first).min(*first);
        (last + self.frame_samples - start) as f64 * 1000.0 / self.sample_rate
    }

    /// Étend un horodatage u32 en u64 en choisissant la valeur la plus proche de la précédente.
    fn extend(&mut self, ts: u32) -> u64 {
        let ext = match self.last_ext_ts {
            None => ts as u64 + (1u64 << 32), // marge pour les trames légèrement antérieures
            Some(last) => {
                let base = last & !0xFFFF_FFFF;
                let cands = [base.wrapping_sub(1 << 32) | ts as u64, base | ts as u64, (base + (1 << 32)) | ts as u64];
                *cands.iter().min_by_key(|c| (**c as i128 - last as i128).unsigned_abs()).unwrap()
            }
        };
        if self.last_ext_ts.map_or(true, |l| ext > l) {
            self.last_ext_ts = Some(ext);
        }
        ext
    }

    /// Insère une trame. `arrival_ms` = horloge locale monotone, en millisecondes.
    pub fn push(&mut self, ts: u32, payload: Vec<u8>, arrival_ms: f64) -> Push {
        let ext = self.extend(ts);
        if let Some(next) = self.next_ts {
            if ext < next {
                self.stats.late += 1;
                return Push::Late;
            }
        }
        if self.packets.contains_key(&ext) {
            return Push::Duplicate;
        }
        self.stats.received += 1;

        // Estimation de gigue (RFC 3550 §6.4.1)
        let transit = arrival_ms - ext as f64 * 1000.0 / self.sample_rate;
        if let Some(prev) = self.last_transit_ms {
            let d = (transit - prev).abs();
            self.jitter_ms += (d - self.jitter_ms) / 16.0;
        }
        self.last_transit_ms = Some(transit);
        self.update_target();

        self.packets.insert(ext, payload);
        Push::Accepted
    }

    fn update_target(&mut self) {
        let wanted = (self.frame_ms() + 3.0 * self.jitter_ms + MARGIN_MS).clamp(self.floor_ms(), MAX_TARGET_MS);
        if wanted > self.target_ms {
            self.target_ms = wanted; // monte tout de suite
        } else {
            self.target_ms += (wanted - self.target_ms) * 0.01; // redescend doucement
        }
    }

    pub fn pop(&mut self) -> Pop {
        if !self.playing {
            if self.packets.is_empty() || self.buffered_ms() < self.target_ms {
                return Pop::Empty;
            }
            self.playing = true;
            let first = *self.packets.keys().next().unwrap();
            self.next_ts = Some(self.next_ts.map_or(first, |n| n.max(first)));
        }

        // Rattrapage dur si on accumule trop de retard.
        while self.buffered_ms() > self.target_ms + OVERFLOW_SLACK_MS && self.packets.len() > 1 {
            let (ts, _) = self.packets.pop_first().unwrap();
            self.next_ts = Some(ts + self.frame_samples);
            self.stats.dropped += 1;
        }

        let Some(next) = self.next_ts else { return Pop::Empty };
        // Jette ce qui serait derrière la tête de lecture.
        while let Some((&ts, _)) = self.packets.first_key_value() {
            if ts < next {
                self.packets.pop_first();
            } else {
                break;
            }
        }
        match self.packets.first_key_value() {
            None => {
                // Sous-régime : on repasse en pré-remplissage.
                self.playing = false;
                self.stats.underruns += 1;
                Pop::Empty
            }
            Some((&ts, _)) if ts == next => {
                let (_, p) = self.packets.pop_first().unwrap();
                self.next_ts = Some(next + self.frame_samples);
                Pop::Packet(p)
            }
            Some(_) => {
                self.next_ts = Some(next + self.frame_samples);
                self.stats.lost += 1;
                Pop::Lost
            }
        }
    }

    /// Taux de perte en pour mille depuis le début de la session.
    pub fn loss_permille(&self) -> u16 {
        let total = self.stats.received + self.stats.lost;
        if total == 0 {
            0
        } else {
            ((self.stats.lost * 1000) / total).min(1000) as u16
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: u32 = 480; // 10 ms à 48 kHz

    fn feed(jb: &mut JitterBuffer, frames: std::ops::Range<u32>, start_ms: f64) {
        for i in frames {
            jb.push(i * F, vec![i as u8], start_ms + i as f64 * 10.0);
        }
    }

    #[test]
    fn prebuffers_until_target() {
        let mut jb = JitterBuffer::new(F, 48_000);
        assert_eq!(jb.target_ms(), 20.0);
        jb.push(0, vec![0], 0.0);
        assert_eq!(jb.pop(), Pop::Empty, "10 ms < cible 20 ms");
        jb.push(F, vec![1], 10.0);
        assert_eq!(jb.pop(), Pop::Packet(vec![0]));
        assert_eq!(jb.pop(), Pop::Packet(vec![1]));
    }

    #[test]
    fn reorders_packets() {
        let mut jb = JitterBuffer::new(F, 48_000);
        for &i in &[1u32, 0, 3, 2] {
            jb.push(i * F, vec![i as u8], i as f64 * 10.0);
        }
        let out: Vec<_> = (0..4).map(|_| jb.pop()).collect();
        assert_eq!(out, vec![Pop::Packet(vec![0]), Pop::Packet(vec![1]), Pop::Packet(vec![2]), Pop::Packet(vec![3])]);
    }

    #[test]
    fn reports_loss_then_continues() {
        let mut jb = JitterBuffer::new(F, 48_000);
        jb.push(0, vec![0], 0.0);
        jb.push(F, vec![1], 10.0);
        jb.push(3 * F, vec![3], 30.0); // trame 2 perdue
        assert_eq!(jb.pop(), Pop::Packet(vec![0]));
        assert_eq!(jb.pop(), Pop::Packet(vec![1]));
        assert_eq!(jb.pop(), Pop::Lost);
        assert_eq!(jb.pop(), Pop::Packet(vec![3]));
        assert_eq!(jb.stats.lost, 1);
        assert_eq!(jb.loss_permille(), 250);
    }

    #[test]
    fn late_and_duplicate_are_rejected() {
        let mut jb = JitterBuffer::new(F, 48_000);
        feed(&mut jb, 0..3, 0.0);
        assert_eq!(jb.push(F, vec![9], 25.0), Push::Duplicate);
        jb.pop();
        jb.pop();
        assert_eq!(jb.push(0, vec![0], 40.0), Push::Late);
        assert_eq!(jb.stats.late, 1);
    }

    #[test]
    fn underrun_goes_back_to_buffering() {
        let mut jb = JitterBuffer::new(F, 48_000);
        feed(&mut jb, 0..2, 0.0);
        assert!(matches!(jb.pop(), Pop::Packet(_)));
        assert!(matches!(jb.pop(), Pop::Packet(_)));
        assert_eq!(jb.pop(), Pop::Empty);
        assert!(!jb.is_playing());
        assert_eq!(jb.stats.underruns, 1);
        // Une trame seule ne suffit pas à relancer.
        jb.push(2 * F, vec![2], 20.0);
        assert_eq!(jb.pop(), Pop::Empty);
        jb.push(3 * F, vec![3], 30.0);
        assert_eq!(jb.pop(), Pop::Packet(vec![2]));
    }

    #[test]
    fn target_grows_with_jitter_and_stays_bounded() {
        let mut jb = JitterBuffer::new(F, 48_000);
        // Arrivées très irrégulières : ±15 ms
        for i in 0..200u32 {
            let wobble = if i % 2 == 0 { 15.0 } else { -15.0 };
            jb.push(i * F, vec![], i as f64 * 10.0 + wobble);
        }
        assert!(jb.jitter_ms() > 15.0, "gigue estimée {}", jb.jitter_ms());
        assert!(jb.target_ms() > 50.0 && jb.target_ms() <= MAX_TARGET_MS);

        let mut calm = JitterBuffer::new(F, 48_000);
        feed(&mut calm, 0..200, 0.0);
        assert!(calm.jitter_ms() < 0.01);
        assert_eq!(calm.target_ms(), 20.0);
    }

    #[test]
    fn overflow_drops_oldest() {
        let mut jb = JitterBuffer::new(F, 48_000);
        feed(&mut jb, 0..30, 0.0); // 300 ms en tampon
        assert!(matches!(jb.pop(), Pop::Packet(_)));
        assert!(jb.buffered_ms() <= jb.target_ms() + OVERFLOW_SLACK_MS);
        assert!(jb.stats.dropped > 0);
    }

    #[test]
    fn timestamp_wraparound() {
        let mut jb = JitterBuffer::new(F, 48_000);
        let start = u32::MAX - F + 1; // dernière trame avant rebouclage
        jb.push(start, vec![1], 0.0);
        jb.push(start.wrapping_add(F), vec![2], 10.0); // = 0
        jb.push(start.wrapping_add(2 * F), vec![3], 20.0);
        assert_eq!(jb.pop(), Pop::Packet(vec![1]));
        assert_eq!(jb.pop(), Pop::Packet(vec![2]));
        assert_eq!(jb.pop(), Pop::Packet(vec![3]));
        assert_eq!(jb.stats.lost, 0);
    }
}
