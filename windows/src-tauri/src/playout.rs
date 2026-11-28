//! Playout : jitter buffer → décodage (Opus / PCM) → rééchantillonnage piloté.
//!
//! Le thread réseau appelle [`Playout::push`], le callback audio appelle
//! [`Playout::render`]. Les deux passent par un `parking_lot::Mutex` tenu
//! quelques microsecondes.

use std::collections::VecDeque;

use crate::jitter::{JitterBuffer, Pop};
use crate::protocol::SAMPLE_RATE;
use crate::resampler::Resampler;

/// Correction maximale de vitesse appliquée pour suivre la cible (±0,5 %).
const MAX_DRIFT: f64 = 0.005;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Opus,
    Pcm16,
}

impl Codec {
    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "opus" => Some(Self::Opus),
            "pcm16" => Some(Self::Pcm16),
            _ => None,
        }
    }
}

enum Decoder {
    Opus(opus::Decoder),
    Pcm16,
}

pub struct Playout {
    jitter: JitterBuffer,
    decoder: Option<Decoder>,
    frame_samples: usize,
    pcm: VecDeque<f32>,
    scratch: Vec<f32>,
    resampler: Resampler,
    out_rate: u32,
    /// Écart remplissage/cible lissé (ms).
    err_ms: f64,
    active: bool,
}

impl Default for Playout {
    fn default() -> Self {
        Self::new()
    }
}

impl Playout {
    pub fn new() -> Self {
        Self {
            jitter: JitterBuffer::new(480, SAMPLE_RATE),
            decoder: None,
            frame_samples: 480,
            pcm: VecDeque::with_capacity(8192),
            scratch: vec![0.0; 5760],
            resampler: Resampler::new(),
            out_rate: SAMPLE_RATE,
            err_ms: 0.0,
            active: false,
        }
    }

    /// Démarre une nouvelle session (nouveau HELLO).
    pub fn start(&mut self, codec: Codec, frame_samples: u32) -> anyhow::Result<()> {
        self.decoder = Some(match codec {
            Codec::Opus => Decoder::Opus(opus::Decoder::new(SAMPLE_RATE, opus::Channels::Mono)?),
            Codec::Pcm16 => Decoder::Pcm16,
        });
        self.frame_samples = frame_samples.clamp(120, 5760) as usize;
        self.jitter = JitterBuffer::new(self.frame_samples as u32, SAMPLE_RATE);
        self.pcm.clear();
        self.resampler.reset();
        self.err_ms = 0.0;
        self.active = true;
        Ok(())
    }

    pub fn stop(&mut self) {
        self.active = false;
        self.decoder = None;
        self.pcm.clear();
        self.jitter = JitterBuffer::new(self.frame_samples as u32, SAMPLE_RATE);
    }

    pub fn set_output_rate(&mut self, rate: u32) {
        self.out_rate = rate.max(8000);
        self.resampler.reset();
    }

    pub fn push(&mut self, ts: u32, payload: Vec<u8>, arrival_ms: f64) {
        if self.active {
            self.jitter.push(ts, payload, arrival_ms);
        }
    }

    pub fn buffered_ms(&self) -> f64 {
        self.jitter.buffered_ms() + self.pcm.len() as f64 * 1000.0 / SAMPLE_RATE as f64
    }

    pub fn target_ms(&self) -> f64 {
        self.jitter.target_ms()
    }

    pub fn jitter_ms(&self) -> f64 {
        self.jitter.jitter_ms()
    }

    pub fn loss_permille(&self) -> u16 {
        self.jitter.loss_permille()
    }

    pub fn stats(&self) -> crate::jitter::JitterStats {
        self.jitter.stats
    }

    /// Décode la trame suivante dans `pcm`. Renvoie `false` s'il n'y a rien à jouer.
    fn refill(&mut self) -> bool {
        let Some(dec) = self.decoder.as_mut() else { return false };
        let n = match (self.jitter.pop(), dec) {
            (Pop::Empty, _) => return false,
            (Pop::Packet(p), Decoder::Opus(d)) => d.decode_float(&p, &mut self.scratch, false).unwrap_or_else(|e| {
                log::debug!("trame Opus invalide: {e}");
                0
            }),
            (Pop::Lost, Decoder::Opus(d)) => {
                // Masquage de perte (PLC) : on demande une trame de durée connue.
                let fs = self.frame_samples;
                d.decode_float(&[], &mut self.scratch[..fs], false).unwrap_or(0)
            }
            (Pop::Packet(p), Decoder::Pcm16) => {
                let n = (p.len() / 2).min(self.scratch.len());
                for (i, c) in p.chunks_exact(2).take(n).enumerate() {
                    self.scratch[i] = i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0;
                }
                n
            }
            (Pop::Lost, Decoder::Pcm16) => {
                // Pas de PLC en PCM : on répète la fin de la trame précédente en l'atténuant.
                let fs = self.frame_samples;
                let last = self.pcm.back().copied().unwrap_or(0.0);
                for (i, s) in self.scratch[..fs].iter_mut().enumerate() {
                    *s = last * (1.0 - i as f32 / fs as f32);
                }
                fs
            }
        };
        self.pcm.extend(&self.scratch[..n]);
        n > 0 || self.jitter.is_playing()
    }

    /// Remplit `out` (mono, fréquence de sortie) ; renvoie le pic absolu (avant gain).
    pub fn render(&mut self, out: &mut [f32]) -> f32 {
        if !self.active {
            out.fill(0.0);
            return 0.0;
        }

        // Pilotage de la vitesse : on vise `target_ms` de remplissage.
        let err = self.buffered_ms() - self.jitter.target_ms();
        self.err_ms += (err - self.err_ms) * 0.02;
        let drift = (self.err_ms * 0.0002).clamp(-MAX_DRIFT, MAX_DRIFT);
        let step = SAMPLE_RATE as f64 / self.out_rate as f64 * (1.0 + drift);

        let mut starved = false;
        let mut peak = 0.0f32;
        // Emprunte les champs séparément pour la fermeture.
        let mut resampler = std::mem::take(&mut self.resampler);
        resampler.process(out, step, || {
            if self.pcm.is_empty() && !starved && !self.refill() {
                starved = true;
            }
            let s = self.pcm.pop_front().unwrap_or(0.0);
            peak = peak.max(s.abs());
            s
        });
        self.resampler = resampler;
        peak
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm_frame(value: i16, n: usize) -> Vec<u8> {
        (0..n).flat_map(|_| value.to_le_bytes()).collect()
    }

    #[test]
    fn pcm_playout_end_to_end() {
        let mut p = Playout::new();
        p.start(Codec::Pcm16, 480).unwrap();
        for i in 0..4u32 {
            p.push(i * 480, pcm_frame(16384, 480), i as f64 * 10.0);
        }
        let mut out = vec![0.0; 960];
        let peak = p.render(&mut out);
        assert!((peak - 0.5).abs() < 1e-3);
        assert!(out[10..900].iter().all(|s| (s - 0.5).abs() < 1e-3));
    }

    #[test]
    fn silent_when_inactive_or_empty() {
        let mut p = Playout::new();
        let mut out = vec![1.0; 64];
        assert_eq!(p.render(&mut out), 0.0);
        assert!(out.iter().all(|s| *s == 0.0));
        p.start(Codec::Pcm16, 480).unwrap();
        out.fill(1.0);
        p.render(&mut out);
        assert!(out.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn opus_decode_and_plc() {
        let mut enc = opus::Encoder::new(48_000, opus::Channels::Mono, opus::Application::Voip).unwrap();
        let mut p = Playout::new();
        p.start(Codec::Opus, 480).unwrap();
        let tone: Vec<f32> = (0..480).map(|i| 0.5 * (i as f32 * 0.13).sin()).collect();
        let mut buf = vec![0u8; 1500];
        for i in 0..10u32 {
            let n = enc.encode_float(&tone, &mut buf).unwrap();
            if i != 4 {
                p.push(i * 480, buf[..n].to_vec(), i as f64 * 10.0);
            }
        }
        let mut out = vec![0.0; 480 * 8];
        let peak = p.render(&mut out);
        assert!(peak > 0.1, "pic {peak}");
        assert_eq!(p.stats().lost, 1);
    }
}
