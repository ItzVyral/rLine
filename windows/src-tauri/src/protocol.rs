//! Protocole réseau rLine v1 (voir `docs/PROTOCOL.md`).
//!
//! Un paquet = en-tête de 16 octets (en clair, authentifié en AAD) suivi de la
//! charge utile chiffrée ChaCha20-Poly1305 et de son tag de 16 octets.

use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    ChaCha20Poly1305, Key, Nonce,
};

pub const MAGIC: [u8; 2] = *b"rL";
pub const VERSION: u8 = 1;
pub const HEADER_LEN: usize = 16;
pub const TAG_LEN: usize = 16;
pub const UDP_PORT: u16 = 47810;
pub const USB_PORT: u16 = 47811;
pub const SAMPLE_RATE: u32 = 48_000;
pub const MDNS_SERVICE: &str = "_rline._udp.local.";
/// Taille max d'un paquet (une trame Opus fait au plus 1275 octets).
pub const MAX_PACKET: usize = 1500;

/// Sens de la communication, intégré au nonce pour qu'un même (session, seq)
/// ne soit jamais chiffré deux fois avec la même clé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    PhoneToPc = 1,
    PcToPhone = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PacketType {
    Hello = 0x01,
    Welcome = 0x02,
    Audio = 0x03,
    Ping = 0x04,
    Pong = 0x05,
    Bye = 0x06,
}

impl PacketType {
    fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            0x01 => Self::Hello,
            0x02 => Self::Welcome,
            0x03 => Self::Audio,
            0x04 => Self::Ping,
            0x05 => Self::Pong,
            0x06 => Self::Bye,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub kind: PacketType,
    pub session: u32,
    pub seq: u32,
    pub timestamp: u32,
}

impl Header {
    pub fn to_bytes(&self) -> [u8; HEADER_LEN] {
        let mut b = [0u8; HEADER_LEN];
        b[0..2].copy_from_slice(&MAGIC);
        b[2] = VERSION;
        b[3] = self.kind as u8;
        b[4..8].copy_from_slice(&self.session.to_be_bytes());
        b[8..12].copy_from_slice(&self.seq.to_be_bytes());
        b[12..16].copy_from_slice(&self.timestamp.to_be_bytes());
        b
    }

    pub fn parse(b: &[u8]) -> Result<Self, ProtocolError> {
        if b.len() < HEADER_LEN + TAG_LEN {
            return Err(ProtocolError::TooShort);
        }
        if b[0..2] != MAGIC {
            return Err(ProtocolError::BadMagic);
        }
        if b[2] != VERSION {
            return Err(ProtocolError::BadVersion(b[2]));
        }
        let kind = PacketType::from_u8(b[3]).ok_or(ProtocolError::UnknownType(b[3]))?;
        let u32_at = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        Ok(Self { kind, session: u32_at(4), seq: u32_at(8), timestamp: u32_at(12) })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ProtocolError {
    TooShort,
    BadMagic,
    BadVersion(u8),
    UnknownType(u8),
    Auth,
    BadPayload,
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooShort => write!(f, "paquet trop court"),
            Self::BadMagic => write!(f, "magic invalide"),
            Self::BadVersion(v) => write!(f, "version {v} non supportée"),
            Self::UnknownType(t) => write!(f, "type {t:#x} inconnu"),
            Self::Auth => write!(f, "authentification échouée (mauvaise clé ?)"),
            Self::BadPayload => write!(f, "charge utile invalide"),
        }
    }
}
impl std::error::Error for ProtocolError {}

fn nonce(dir: Direction, session: u32, seq: u32) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[0] = dir as u8;
    n[4..8].copy_from_slice(&session.to_be_bytes());
    n[8..12].copy_from_slice(&seq.to_be_bytes());
    n
}

/// Chiffre/déchiffre les paquets avec la clé d'appairage.
#[derive(Clone)]
pub struct Cipher {
    aead: ChaCha20Poly1305,
}

impl Cipher {
    pub fn new(key: &[u8; 32]) -> Self {
        Self { aead: ChaCha20Poly1305::new(Key::from_slice(key)) }
    }

    pub fn seal(&self, dir: Direction, header: Header, payload: &[u8]) -> Vec<u8> {
        let hb = header.to_bytes();
        let n = nonce(dir, header.session, header.seq);
        let ct = self
            .aead
            .encrypt(Nonce::from_slice(&n), Payload { msg: payload, aad: &hb })
            .expect("ChaCha20-Poly1305 ne peut pas échouer au chiffrement");
        let mut out = Vec::with_capacity(HEADER_LEN + ct.len());
        out.extend_from_slice(&hb);
        out.extend_from_slice(&ct);
        out
    }

    pub fn open(&self, dir: Direction, packet: &[u8]) -> Result<(Header, Vec<u8>), ProtocolError> {
        let header = Header::parse(packet)?;
        let n = nonce(dir, header.session, header.seq);
        let pt = self
            .aead
            .decrypt(Nonce::from_slice(&n), Payload { msg: &packet[HEADER_LEN..], aad: &packet[..HEADER_LEN] })
            .map_err(|_| ProtocolError::Auth)?;
        Ok((header, pt))
    }
}

/// Charge utile JSON du HELLO.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize, PartialEq)]
pub struct Hello {
    pub device: String,
    #[serde(default = "default_codec")]
    pub codec: String,
    #[serde(default = "default_rate")]
    pub rate: u32,
    #[serde(default = "default_frame")]
    pub frame: u32,
    #[serde(default = "default_channels")]
    pub channels: u8,
    #[serde(default)]
    pub app: String,
}
fn default_codec() -> String { "opus".into() }
fn default_rate() -> u32 { SAMPLE_RATE }
fn default_frame() -> u32 { 480 }
fn default_channels() -> u8 { 1 }

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Welcome {
    pub name: String,
    pub id: String,
    pub output: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ping {
    pub t_us: u64,
    pub rtt_us: u32,
    pub muted: bool,
}

impl Ping {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(13);
        v.extend_from_slice(&self.t_us.to_be_bytes());
        v.extend_from_slice(&self.rtt_us.to_be_bytes());
        v.push(self.muted as u8);
        v
    }
    pub fn parse(b: &[u8]) -> Result<Self, ProtocolError> {
        if b.len() < 13 {
            return Err(ProtocolError::BadPayload);
        }
        Ok(Self {
            t_us: u64::from_be_bytes(b[0..8].try_into().unwrap()),
            rtt_us: u32::from_be_bytes(b[8..12].try_into().unwrap()),
            muted: b[12] & 1 != 0,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pong {
    pub t_us: u64,
    pub buffer_ms: u16,
    pub loss_permille: u16,
    pub output_ok: bool,
}

impl Pong {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(13);
        v.extend_from_slice(&self.t_us.to_be_bytes());
        v.extend_from_slice(&self.buffer_ms.to_be_bytes());
        v.extend_from_slice(&self.loss_permille.to_be_bytes());
        v.push(self.output_ok as u8);
        v
    }
    pub fn parse(b: &[u8]) -> Result<Self, ProtocolError> {
        if b.len() < 13 {
            return Err(ProtocolError::BadPayload);
        }
        Ok(Self {
            t_us: u64::from_be_bytes(b[0..8].try_into().unwrap()),
            buffer_ms: u16::from_be_bytes([b[8], b[9]]),
            loss_permille: u16::from_be_bytes([b[10], b[11]]),
            output_ok: b[12] & 1 != 0,
        })
    }
}

/// Lien d'appairage encodé dans le QR code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingLink {
    pub id: String,
    pub name: String,
    pub hosts: Vec<String>,
    pub port: u16,
    pub key: [u8; 32],
}

impl PairingLink {
    pub fn to_uri(&self) -> String {
        use base64::Engine;
        let k = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(self.key);
        format!(
            "rline://pair?v=1&id={}&n={}&h={}&p={}&k={}",
            self.id,
            url_encode(&self.name),
            self.hosts.join(","),
            self.port,
            k
        )
    }

    pub fn parse(uri: &str) -> Option<Self> {
        use base64::Engine;
        let q = uri.strip_prefix("rline://pair?")?;
        let mut link = PairingLink { id: String::new(), name: String::new(), hosts: vec![], port: UDP_PORT, key: [0; 32] };
        let mut has_key = false;
        for kv in q.split('&') {
            let (k, v) = kv.split_once('=')?;
            match k {
                "id" => link.id = v.to_string(),
                "n" => link.name = url_decode(v)?,
                "h" => link.hosts = v.split(',').filter(|s| !s.is_empty()).map(String::from).collect(),
                "p" => link.port = v.parse().ok()?,
                "k" => {
                    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(v).ok()?;
                    link.key = bytes.try_into().ok()?;
                    has_key = true;
                }
                _ => {}
            }
        }
        (has_key && !link.id.is_empty()).then_some(link)
    }
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn url_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(h, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> [u8; 32] {
        let mut k = [0u8; 32];
        k.iter_mut().enumerate().for_each(|(i, b)| *b = i as u8);
        k
    }

    #[test]
    fn header_roundtrip() {
        let h = Header { kind: PacketType::Audio, session: 0xDEADBEEF, seq: 42, timestamp: 480 * 7 };
        let b = h.to_bytes();
        assert_eq!(&b[0..2], b"rL");
        let mut full = b.to_vec();
        full.extend_from_slice(&[0u8; TAG_LEN]);
        assert_eq!(Header::parse(&full).unwrap(), h);
    }

    #[test]
    fn seal_open_roundtrip() {
        let c = Cipher::new(&key());
        let h = Header { kind: PacketType::Audio, session: 7, seq: 1, timestamp: 960 };
        let pkt = c.seal(Direction::PhoneToPc, h, b"opus-frame");
        assert_eq!(pkt.len(), HEADER_LEN + 10 + TAG_LEN);
        let (h2, pt) = c.open(Direction::PhoneToPc, &pkt).unwrap();
        assert_eq!(h2, h);
        assert_eq!(pt, b"opus-frame");
    }

    #[test]
    fn wrong_direction_or_key_fails() {
        let c = Cipher::new(&key());
        let h = Header { kind: PacketType::Ping, session: 1, seq: 1, timestamp: 0 };
        let pkt = c.seal(Direction::PhoneToPc, h, b"x");
        assert_eq!(c.open(Direction::PcToPhone, &pkt).unwrap_err(), ProtocolError::Auth);
        let other = Cipher::new(&[9u8; 32]);
        assert_eq!(other.open(Direction::PhoneToPc, &pkt).unwrap_err(), ProtocolError::Auth);
    }

    #[test]
    fn tampered_header_fails() {
        let c = Cipher::new(&key());
        let h = Header { kind: PacketType::Audio, session: 1, seq: 5, timestamp: 0 };
        let mut pkt = c.seal(Direction::PhoneToPc, h, b"abc");
        pkt[15] ^= 1; // timestamp modifié → AAD invalide
        assert_eq!(c.open(Direction::PhoneToPc, &pkt).unwrap_err(), ProtocolError::Auth);
    }

    #[test]
    fn rejects_garbage() {
        let c = Cipher::new(&key());
        assert_eq!(c.open(Direction::PhoneToPc, b"short").unwrap_err(), ProtocolError::TooShort);
        let mut junk = vec![0u8; 40];
        assert_eq!(c.open(Direction::PhoneToPc, &junk).unwrap_err(), ProtocolError::BadMagic);
        junk[0..2].copy_from_slice(b"rL");
        junk[2] = 9;
        assert_eq!(c.open(Direction::PhoneToPc, &junk).unwrap_err(), ProtocolError::BadVersion(9));
    }

    #[test]
    fn ping_pong_roundtrip() {
        let p = Ping { t_us: 123_456_789, rtt_us: 4200, muted: true };
        assert_eq!(Ping::parse(&p.to_bytes()).unwrap(), p);
        let q = Pong { t_us: 99, buffer_ms: 30, loss_permille: 12, output_ok: true };
        assert_eq!(Pong::parse(&q.to_bytes()).unwrap(), q);
        assert!(Ping::parse(&[0; 4]).is_err());
    }

    /// Vecteurs de référence partagés avec les tests iOS (`ios/rLineTests`),
    /// calculés indépendamment (Python `cryptography`).
    #[test]
    fn golden_vectors_match_ios() {
        fn hex(s: &str) -> Vec<u8> {
            (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
        }
        let c = Cipher::new(&key());
        let phone = c.seal(
            Direction::PhoneToPc,
            Header { kind: PacketType::Audio, session: 0x0102_0304, seq: 7, timestamp: 960 },
            b"rLine",
        );
        assert_eq!(phone, hex("724c01030102030400000007000003c0547d7bb8c7a43ddfaf316dcc07e50f770e3d086905"));
        let pong = Pong { t_us: 1234, buffer_ms: 30, loss_permille: 12, output_ok: true };
        let pc = c.seal(
            Direction::PcToPhone,
            Header { kind: PacketType::Pong, session: 0x0102_0304, seq: 9, timestamp: 0 },
            &pong.to_bytes(),
        );
        assert_eq!(pc, hex("724c01050102030400000009000000008dad7d2629a654931927bdd3c3bb392fb9dc8c691503c3d21ac2e7e061"));
    }

    #[test]
    fn hello_json_defaults() {
        let h: Hello = serde_json::from_str(r#"{"device":"iPhone"}"#).unwrap();
        assert_eq!(h.codec, "opus");
        assert_eq!(h.frame, 480);
        assert_eq!(h.rate, 48_000);
    }

    #[test]
    fn pairing_link_roundtrip() {
        let l = PairingLink {
            id: "a1b2c3d4e5f60718".into(),
            name: "PC de Léa & co".into(),
            hosts: vec!["192.168.1.20".into(), "10.0.0.4".into()],
            port: UDP_PORT,
            key: key(),
        };
        let uri = l.to_uri();
        assert!(uri.starts_with("rline://pair?v=1&id=a1b2c3d4e5f60718"));
        assert!(!uri.contains(' '));
        assert_eq!(PairingLink::parse(&uri).unwrap(), l);
        assert!(PairingLink::parse("rline://pair?v=1&id=x").is_none());
        assert!(PairingLink::parse("https://example.com").is_none());
    }
}
