//! Moteur de session + serveur UDP.
//!
//! [`Engine::handle`] est indépendant du transport : le serveur UDP et le
//! tunnel USB lui passent les paquets reçus et renvoient sa réponse au pair.

use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use serde::Serialize;

use crate::audio::AudioShared;
use crate::playout::Codec;
use crate::protocol::{
    Cipher, Direction, Header, Hello, PacketType, Ping, Pong, Welcome, MAX_PACKET, SAMPLE_RATE, UDP_PORT,
};

/// Sans paquet pendant ce délai, la session est considérée terminée.
pub const SESSION_TIMEOUT: Duration = Duration::from_secs(3);
/// Latence estimée de la sortie WASAPI partagée + câble virtuel.
const OUTPUT_LATENCY_MS: f64 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Peer {
    Udp(SocketAddr),
    Usb(u64),
}

impl Peer {
    fn transport(&self) -> &'static str {
        match self {
            Peer::Udp(_) => "wifi",
            Peer::Usb(_) => "usb",
        }
    }
}

struct Session {
    id: u32,
    device: String,
    codec: String,
    frame_ms: f64,
    peer: Peer,
    tx_seq: u32,
    last_seen: Instant,
    started: Instant,
    rtt_us: u32,
    phone_muted: bool,
    packets: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ConnStatus {
    pub connected: bool,
    pub device: String,
    pub transport: String,
    pub codec: String,
    pub latency_ms: f64,
    pub rtt_ms: f64,
    pub buffer_ms: f64,
    pub jitter_ms: f64,
    pub loss_pct: f64,
    pub phone_muted: bool,
    pub since_s: u64,
    pub packets: u64,
}

pub struct Engine {
    cipher: RwLock<Cipher>,
    audio: Arc<AudioShared>,
    session: Mutex<Option<Session>>,
    pc_id: String,
    pc_name: String,
    clock: Instant,
}

impl Engine {
    pub fn new(key: [u8; 32], pc_id: String, pc_name: String, audio: Arc<AudioShared>) -> Arc<Self> {
        Arc::new(Self {
            cipher: RwLock::new(Cipher::new(&key)),
            audio,
            session: Mutex::new(None),
            pc_id,
            pc_name,
            clock: Instant::now(),
        })
    }

    /// Change la clé (régénération) : la session en cours est coupée.
    pub fn set_key(&self, key: [u8; 32]) {
        *self.cipher.write() = Cipher::new(&key);
        self.end_session("clé régénérée");
    }

    fn now_ms(&self) -> f64 {
        self.clock.elapsed().as_secs_f64() * 1000.0
    }

    fn reply(&self, s: &mut Session, kind: PacketType, payload: &[u8]) -> Vec<u8> {
        s.tx_seq = s.tx_seq.wrapping_add(1);
        let h = Header { kind, session: s.id, seq: s.tx_seq, timestamp: 0 };
        self.cipher.read().seal(Direction::PcToPhone, h, payload)
    }

    /// Traite un paquet entrant ; renvoie éventuellement la réponse à envoyer au même pair.
    pub fn handle(&self, data: &[u8], from: Peer) -> Option<Vec<u8>> {
        let (h, payload) = match self.cipher.read().open(Direction::PhoneToPc, data) {
            Ok(v) => v,
            Err(e) => {
                log::trace!("paquet rejeté de {from:?}: {e}");
                return None;
            }
        };
        let mut guard = self.session.lock();

        if h.kind == PacketType::Hello {
            let hello: Hello = serde_json::from_slice(&payload).ok()?;
            let same = guard.as_ref().is_some_and(|s| s.id == h.session);
            if !same {
                let codec = Codec::from_name(&hello.codec)?;
                if hello.rate != SAMPLE_RATE || hello.channels != 1 {
                    log::warn!("format non supporté: {} Hz, {} canaux", hello.rate, hello.channels);
                    return None;
                }
                if let Err(e) = self.audio.playout.lock().start(codec, hello.frame) {
                    log::error!("décodeur indisponible: {e:#}");
                    return None;
                }
                log::info!(
                    "session {:08x} ouverte: « {} » via {} ({} / {} échantillons)",
                    h.session,
                    hello.device,
                    from.transport(),
                    hello.codec,
                    hello.frame
                );
                *guard = Some(Session {
                    id: h.session,
                    device: hello.device.clone(),
                    codec: hello.codec.clone(),
                    frame_ms: hello.frame as f64 * 1000.0 / SAMPLE_RATE as f64,
                    peer: from,
                    tx_seq: 0,
                    last_seen: Instant::now(),
                    started: Instant::now(),
                    rtt_us: 0,
                    phone_muted: false,
                    packets: 0,
                });
            }
            let s = guard.as_mut().unwrap();
            s.peer = from; // l'adresse peut changer (Wi-Fi → USB, DHCP…)
            s.last_seen = Instant::now();
            let welcome = Welcome {
                name: self.pc_name.clone(),
                id: self.pc_id.clone(),
                output: self.audio.output_name.lock().clone(),
            };
            let body = serde_json::to_vec(&welcome).ok()?;
            return Some(self.reply(s, PacketType::Welcome, &body));
        }

        // Les autres types exigent la session courante.
        let s = guard.as_mut().filter(|s| s.id == h.session)?;
        s.last_seen = Instant::now();
        s.peer = from;
        match h.kind {
            PacketType::Audio => {
                s.packets += 1;
                let now = self.now_ms();
                self.audio.playout.lock().push(h.timestamp, payload, now);
                None
            }
            PacketType::Ping => {
                let ping = Ping::parse(&payload).ok()?;
                s.rtt_us = ping.rtt_us;
                s.phone_muted = ping.muted;
                let (buffer_ms, loss) = {
                    let p = self.audio.playout.lock();
                    (p.buffered_ms(), p.loss_permille())
                };
                let pong = Pong {
                    t_us: ping.t_us,
                    buffer_ms: buffer_ms.round().clamp(0.0, u16::MAX as f64) as u16,
                    loss_permille: loss,
                    output_ok: self.audio.output_ok.load(std::sync::atomic::Ordering::Relaxed),
                };
                Some(self.reply(s, PacketType::Pong, &pong.to_bytes()))
            }
            PacketType::Bye => {
                drop(guard);
                self.end_session("BYE reçu");
                None
            }
            _ => None,
        }
    }

    /// À appeler régulièrement : ferme la session inactive.
    pub fn tick(&self) {
        let expired = self.session.lock().as_ref().is_some_and(|s| s.last_seen.elapsed() > SESSION_TIMEOUT);
        if expired {
            self.end_session("délai dépassé");
        }
    }

    pub fn end_session(&self, why: &str) {
        if let Some(s) = self.session.lock().take() {
            log::info!("session {:08x} fermée ({why})", s.id);
            self.audio.playout.lock().stop();
        }
    }

    /// Construit un BYE pour le pair courant et ferme la session (bouton « Déconnecter »).
    pub fn kick(&self) -> Option<(Peer, Vec<u8>)> {
        let out = {
            let mut g = self.session.lock();
            let s = g.as_mut()?;
            let pkt = self.reply(s, PacketType::Bye, &[]);
            (s.peer, pkt)
        };
        self.end_session("déconnexion demandée");
        Some(out)
    }

    pub fn status(&self) -> ConnStatus {
        let g = self.session.lock();
        let Some(s) = g.as_ref() else { return ConnStatus::default() };
        let p = self.audio.playout.lock();
        let rtt_ms = s.rtt_us as f64 / 1000.0;
        let buffer_ms = p.buffered_ms();
        ConnStatus {
            connected: true,
            device: s.device.clone(),
            transport: s.peer.transport().into(),
            codec: s.codec.clone(),
            latency_ms: rtt_ms / 2.0 + s.frame_ms + buffer_ms + OUTPUT_LATENCY_MS,
            rtt_ms,
            buffer_ms,
            jitter_ms: p.jitter_ms(),
            loss_pct: p.loss_permille() as f64 / 10.0,
            phone_muted: s.phone_muted,
            since_s: s.started.elapsed().as_secs(),
            packets: s.packets,
        }
    }
}

/// Serveur UDP (thread dédié). Renvoie le socket pour pouvoir émettre un BYE.
pub fn spawn_udp(engine: Arc<Engine>) -> anyhow::Result<Arc<UdpSocket>> {
    let sock = UdpSocket::bind(("0.0.0.0", UDP_PORT))?;
    sock.set_read_timeout(Some(Duration::from_millis(250)))?;
    let sock = Arc::new(sock);
    let rx = sock.clone();
    log::info!("écoute UDP sur le port {UDP_PORT}");
    std::thread::Builder::new().name("rline-udp".into()).spawn(move || {
        let mut buf = [0u8; MAX_PACKET];
        loop {
            match rx.recv_from(&mut buf) {
                Ok((n, addr)) => {
                    if let Some(reply) = engine.handle(&buf[..n], Peer::Udp(addr)) {
                        if let Err(e) = rx.send_to(&reply, addr) {
                            log::debug!("envoi vers {addr} impossible: {e}");
                        }
                    }
                }
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                // Windows renvoie ConnectionReset quand un ICMP « port injoignable » revient : sans gravité.
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
                Err(e) => {
                    log::error!("erreur UDP: {e}");
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            engine.tick();
        }
    })?;
    Ok(sock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Pong;

    fn setup() -> (Arc<Engine>, Cipher) {
        let key = [7u8; 32];
        let audio = AudioShared::new(0.0);
        (Engine::new(key, "00".into(), "PC".into(), audio), Cipher::new(&key))
    }

    fn phone(c: &Cipher, kind: PacketType, session: u32, seq: u32, ts: u32, payload: &[u8]) -> Vec<u8> {
        c.seal(Direction::PhoneToPc, Header { kind, session, seq, timestamp: ts }, payload)
    }

    #[test]
    fn hello_welcome_ping_pong() {
        let (e, c) = setup();
        let peer = Peer::Udp("192.168.1.5:5000".parse().unwrap());
        let hello = br#"{"device":"iPhone de test","codec":"pcm16","frame":480}"#;
        let w = e.handle(&phone(&c, PacketType::Hello, 42, 1, 0, hello), peer).expect("WELCOME");
        let (h, body) = c.open(Direction::PcToPhone, &w).unwrap();
        assert_eq!(h.kind, PacketType::Welcome);
        let welcome: Welcome = serde_json::from_slice(&body).unwrap();
        assert_eq!(welcome.name, "PC");
        assert!(e.status().connected);
        assert_eq!(e.status().device, "iPhone de test");

        let ping = Ping { t_us: 1234, rtt_us: 8000, muted: false };
        let r = e.handle(&phone(&c, PacketType::Ping, 42, 2, 0, &ping.to_bytes()), peer).unwrap();
        let (h, body) = c.open(Direction::PcToPhone, &r).unwrap();
        assert_eq!(h.kind, PacketType::Pong);
        assert_eq!(Pong::parse(&body).unwrap().t_us, 1234);
        assert_eq!(e.status().rtt_ms, 8.0);

        // Audio accepté
        assert!(e.handle(&phone(&c, PacketType::Audio, 42, 3, 0, &[0u8; 960]), peer).is_none());
        assert_eq!(e.status().packets, 1);
    }

    #[test]
    fn rejects_unknown_session_and_bad_key() {
        let (e, c) = setup();
        let peer = Peer::Usb(1);
        let ping = Ping { t_us: 1, rtt_us: 0, muted: false }.to_bytes();
        assert!(e.handle(&phone(&c, PacketType::Ping, 9, 1, 0, &ping), peer).is_none());
        let evil = Cipher::new(&[1u8; 32]);
        let hello = br#"{"device":"x"}"#;
        assert!(e.handle(&phone(&evil, PacketType::Hello, 9, 1, 0, hello), peer).is_none());
        assert!(!e.status().connected);
    }

    #[test]
    fn new_hello_replaces_session_and_bye_ends_it() {
        let (e, c) = setup();
        let peer = Peer::Usb(1);
        let hello = br#"{"device":"A","codec":"pcm16"}"#;
        e.handle(&phone(&c, PacketType::Hello, 1, 1, 0, hello), peer).unwrap();
        let hello_b = br#"{"device":"B","codec":"opus"}"#;
        e.handle(&phone(&c, PacketType::Hello, 2, 1, 0, hello_b), peer).unwrap();
        assert_eq!(e.status().device, "B");
        assert_eq!(e.status().transport, "usb");
        e.handle(&phone(&c, PacketType::Bye, 2, 2, 0, &[]), peer);
        assert!(!e.status().connected);
    }

    #[test]
    fn kick_sends_bye() {
        let (e, c) = setup();
        let peer = Peer::Usb(3);
        e.handle(&phone(&c, PacketType::Hello, 5, 1, 0, br#"{"device":"A","codec":"pcm16"}"#), peer).unwrap();
        let (p, pkt) = e.kick().unwrap();
        assert_eq!(p, peer);
        assert_eq!(c.open(Direction::PcToPhone, &pkt).unwrap().0.kind, PacketType::Bye);
        assert!(!e.status().connected);
    }
}
