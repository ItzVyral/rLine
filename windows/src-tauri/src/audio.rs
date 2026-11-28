//! Sortie audio WASAPI (via cpal) vers le périphérique choisi — en pratique
//! « CABLE Input (VB-Audio Virtual Cable) », dont la sortie « CABLE Output »
//! apparaît comme un micro dans Windows.
//!
//! Le `cpal::Stream` n'est pas `Send` : il vit dans un thread dédié piloté par
//! messages, qui le recrée si le périphérique disparaît puis réapparaît.

use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc, Arc,
};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use serde::Serialize;

use crate::playout::Playout;

#[derive(Debug, Clone, Serialize)]
pub struct OutputDevice {
    pub name: String,
    /// Câble virtuel (VB-Cable, VoiceMeeter, VAC…) : utilisable comme micro.
    pub is_virtual: bool,
    pub is_vbcable: bool,
    pub is_default: bool,
}

/// Valeurs partagées entre le callback audio, le réseau et l'UI (sans verrou).
pub struct AudioShared {
    pub playout: Mutex<Playout>,
    /// Gain linéaire (bits d'un f32).
    gain: AtomicU32,
    /// Crête du dernier bloc (bits f32, après gain), pour le vumètre.
    peak: AtomicU32,
    pub muted: AtomicBool,
    pub output_ok: AtomicBool,
    pub output_name: Mutex<String>,
}

impl AudioShared {
    pub fn new(gain_db: f32) -> Arc<Self> {
        let s = Arc::new(Self {
            playout: Mutex::new(Playout::new()),
            gain: AtomicU32::new(1.0f32.to_bits()),
            peak: AtomicU32::new(0),
            muted: AtomicBool::new(false),
            output_ok: AtomicBool::new(false),
            output_name: Mutex::new(String::new()),
        });
        s.set_gain_db(gain_db);
        s
    }

    pub fn set_gain_db(&self, db: f32) {
        let g = 10f32.powf(db.clamp(-24.0, 24.0) / 20.0);
        self.gain.store(g.to_bits(), Ordering::Relaxed);
    }

    fn gain(&self) -> f32 {
        f32::from_bits(self.gain.load(Ordering::Relaxed))
    }

    /// Lit et décroît la crête (appelé par l'UI à ~30 Hz).
    pub fn take_peak(&self) -> f32 {
        f32::from_bits(self.peak.swap(0, Ordering::Relaxed))
    }
}

const VIRTUAL_HINTS: &[&str] = &["cable", "voicemeeter", "virtual", "vac", "blackhole"];

pub fn list_outputs() -> Vec<OutputDevice> {
    let host = cpal::default_host();
    let default = host.default_output_device().and_then(|d| d.name().ok());
    let mut out: Vec<OutputDevice> = host
        .output_devices()
        .map(|it| {
            it.filter_map(|d| d.name().ok())
                .map(|name| {
                    let lower = name.to_lowercase();
                    OutputDevice {
                        is_vbcable: lower.contains("cable input"),
                        is_virtual: VIRTUAL_HINTS.iter().any(|h| lower.contains(h)),
                        is_default: Some(&name) == default.as_ref(),
                        name,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    // Les câbles virtuels d'abord, puis l'ordre alphabétique.
    out.sort_by(|a, b| b.is_vbcable.cmp(&a.is_vbcable).then(b.is_virtual.cmp(&a.is_virtual)).then(a.name.cmp(&b.name)));
    out.dedup_by(|a, b| a.name == b.name);
    out
}

/// Choisit la sortie : préférence utilisateur si présente, sinon VB-Cable, sinon défaut.
pub fn pick_output(preferred: Option<&str>, devices: &[OutputDevice]) -> Option<String> {
    if let Some(p) = preferred {
        if devices.iter().any(|d| d.name == p) {
            return Some(p.to_string());
        }
    }
    devices
        .iter()
        .find(|d| d.is_vbcable)
        .or_else(|| devices.iter().find(|d| d.is_default))
        .or(devices.first())
        .map(|d| d.name.clone())
}

enum Cmd {
    SetDevice(Option<String>),
}

#[derive(Clone)]
pub struct AudioOutput {
    tx: mpsc::Sender<Cmd>,
}

impl AudioOutput {
    /// Lance le thread de sortie. `device` = nom du périphérique (None = auto).
    pub fn spawn(shared: Arc<AudioShared>, device: Option<String>) -> Self {
        let (tx, rx) = mpsc::channel::<Cmd>();
        std::thread::Builder::new()
            .name("rline-audio-out".into())
            .spawn(move || run(shared, device, rx))
            .expect("thread audio");
        Self { tx }
    }

    pub fn set_device(&self, name: Option<String>) {
        let _ = self.tx.send(Cmd::SetDevice(name));
    }
}

fn run(shared: Arc<AudioShared>, mut wanted: Option<String>, rx: mpsc::Receiver<Cmd>) {
    let failed = Arc::new(AtomicBool::new(false));
    let mut stream: Option<cpal::Stream> = None;
    let mut current: Option<String> = None;

    loop {
        // (Re)création si besoin : pas de flux, échec signalé, ou périphérique changé.
        let target = pick_output(wanted.as_deref(), &list_outputs());
        let need = stream.is_none() || failed.load(Ordering::Relaxed) || target != current;
        if need {
            stream = None;
            failed.store(false, Ordering::Relaxed);
            shared.output_ok.store(false, Ordering::Relaxed);
            match target.as_deref().map(|n| open_stream(n, &shared, &failed)) {
                Some(Ok(s)) => {
                    log::info!("sortie audio ouverte: {}", target.as_deref().unwrap_or("?"));
                    *shared.output_name.lock() = target.clone().unwrap_or_default();
                    shared.output_ok.store(true, Ordering::Relaxed);
                    stream = Some(s);
                }
                Some(Err(e)) => log::warn!("ouverture de la sortie {target:?} impossible: {e:#}"),
                None => log::warn!("aucune sortie audio disponible"),
            }
            current = target;
        }

        // Attend une commande ; toutes les 2 s on revérifie les périphériques
        // (branchement/débranchement, installation de VB-Cable…).
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Cmd::SetDevice(n)) => {
                wanted = n;
                current = None; // force la réouverture
                stream = None;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn open_stream(name: &str, shared: &Arc<AudioShared>, failed: &Arc<AtomicBool>) -> anyhow::Result<cpal::Stream> {
    let host = cpal::default_host();
    let device = host
        .output_devices()?
        .find(|d| d.name().map(|n| n == name).unwrap_or(false))
        .ok_or_else(|| anyhow::anyhow!("périphérique introuvable"))?;
    let supported = device.default_output_config()?;
    let format = supported.sample_format();
    let mut config: cpal::StreamConfig = supported.into();
    // Petit tampon si le pilote l'accepte (WASAPI partagé : période ~10 ms).
    config.buffer_size = cpal::BufferSize::Default;
    let channels = config.channels as usize;
    shared.playout.lock().set_output_rate(config.sample_rate.0);
    log::info!("format de sortie: {} Hz, {} canaux, {:?}", config.sample_rate.0, channels, format);

    let err_flag = failed.clone();
    let on_err = move |e: cpal::StreamError| {
        log::warn!("erreur du flux audio: {e}");
        err_flag.store(true, Ordering::Relaxed);
    };

    macro_rules! build {
        ($t:ty, $conv:expr) => {{
            let sh = shared.clone();
            let mut mono: Vec<f32> = Vec::new();
            device.build_output_stream(
                &config,
                move |data: &mut [$t], _| {
                    let frames = data.len() / channels;
                    mono.resize(frames, 0.0);
                    sh.playout.lock().render(&mut mono);
                    let g = if sh.muted.load(Ordering::Relaxed) { 0.0 } else { sh.gain() };
                    let mut peak = 0.0f32;
                    for (frame, &s) in data.chunks_exact_mut(channels).zip(mono.iter()) {
                        // Limiteur doux pour que le gain ne sature jamais en dur.
                        let v = soft_clip(s * g);
                        peak = peak.max(v.abs());
                        let conv: fn(f32) -> $t = $conv;
                        frame.fill(conv(v));
                    }
                    let prev = f32::from_bits(sh.peak.load(Ordering::Relaxed));
                    if peak > prev {
                        sh.peak.store(peak.to_bits(), Ordering::Relaxed);
                    }
                },
                on_err,
                None,
            )?
        }};
    }

    let stream = match format {
        cpal::SampleFormat::F32 => build!(f32, |v| v),
        cpal::SampleFormat::I16 => build!(i16, |v| (v * i16::MAX as f32) as i16),
        cpal::SampleFormat::U16 => build!(u16, |v| ((v * 0.5 + 0.5) * u16::MAX as f32) as u16),
        cpal::SampleFormat::I32 => build!(i32, |v| (v as f64 * i32::MAX as f64) as i32),
        other => anyhow::bail!("format d'échantillon non géré: {other:?}"),
    };
    stream.play()?;
    Ok(stream)
}

/// Saturation douce (tanh approchée) au-delà de 0,9.
#[inline]
fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.9 {
        x
    } else {
        let over = (a - 0.9) / 0.1;
        x.signum() * (0.9 + 0.1 * (over / (1.0 + over)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(name: &str, vb: bool, def: bool) -> OutputDevice {
        OutputDevice { name: name.into(), is_virtual: vb, is_vbcable: vb, is_default: def }
    }

    #[test]
    fn pick_prefers_user_then_vbcable_then_default() {
        let d = vec![dev("CABLE Input (VB-Audio Virtual Cable)", true, false), dev("Speakers", false, true)];
        assert_eq!(pick_output(Some("Speakers"), &d).unwrap(), "Speakers");
        assert_eq!(pick_output(Some("Absent"), &d).unwrap(), "CABLE Input (VB-Audio Virtual Cable)");
        assert_eq!(pick_output(None, &d[1..]).unwrap(), "Speakers");
        assert!(pick_output(None, &[]).is_none());
    }

    #[test]
    fn soft_clip_is_bounded_and_transparent() {
        assert_eq!(soft_clip(0.5), 0.5);
        assert!(soft_clip(10.0) < 1.0);
        assert!(soft_clip(-10.0) > -1.0);
    }
}
