//! Configuration persistante (`%APPDATA%\com.rline.mic\config.json`) et appairage.

use std::{net::Ipv4Addr, path::PathBuf};

use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};

use crate::protocol::{PairingLink, UDP_PORT};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Identifiant stable du PC (64 bits hex), publié en mDNS et dans le QR.
    pub pc_id: String,
    /// Clé ChaCha20-Poly1305 (base64url) — ne quitte le PC que via le QR code.
    pub key: String,
    /// Sortie audio choisie (None = automatique : VB-Cable sinon défaut).
    pub output: Option<String>,
    pub gain_db: f32,
    /// Masquer la fenêtre au démarrage automatique.
    pub start_hidden: bool,
}

impl Default for Config {
    fn default() -> Self {
        let mut id = [0u8; 8];
        rand::thread_rng().fill_bytes(&mut id);
        Self {
            pc_id: id.iter().map(|b| format!("{b:02x}")).collect(),
            key: new_key(),
            output: None,
            gain_db: 0.0,
            start_hidden: true,
        }
    }
}

fn new_key() -> String {
    let mut k = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut k);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(k)
}

impl Config {
    pub fn load(path: &PathBuf) -> Self {
        let cfg = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Config>(&s).map_err(|e| log::warn!("config illisible: {e}")).ok());
        let mut cfg = cfg.unwrap_or_default();
        if cfg.key_bytes().is_none() {
            log::warn!("clé absente ou invalide : génération d'une nouvelle clé");
            cfg.key = new_key();
        }
        if let Err(e) = cfg.save(path) {
            log::error!("écriture de la config impossible: {e:#}");
        }
        cfg
    }

    pub fn save(&self, path: &PathBuf) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn key_bytes(&self) -> Option<[u8; 32]> {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&self.key).ok()?.try_into().ok()
    }

    pub fn regenerate_key(&mut self) {
        self.key = new_key();
    }

    pub fn pairing_link(&self) -> PairingLink {
        PairingLink {
            id: self.pc_id.clone(),
            name: pc_name(),
            hosts: local_ipv4s().iter().take(4).map(|ip| ip.to_string()).collect(),
            port: UDP_PORT,
            key: self.key_bytes().expect("clé valide"),
        }
    }
}

/// Nom affiché du PC.
pub fn pc_name() -> String {
    std::env::var("COMPUTERNAME").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "PC".into())
}

/// Adresses IPv4 locales utiles, les plus probables en premier
/// (réseaux domestiques, puis partage de connexion iPhone 172.20.10.x).
pub fn local_ipv4s() -> Vec<Ipv4Addr> {
    let mut ips: Vec<(u8, Ipv4Addr)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback())
        .filter_map(|i| match i.ip() {
            std::net::IpAddr::V4(v4) if !v4.is_link_local() && !v4.is_unspecified() => {
                let name = i.name.to_lowercase();
                // Les cartes virtuelles (Hyper-V, WSL, VPN…) passent en dernier.
                let virt = ["vethernet", "virtual", "vmware", "vbox", "wsl", "hyper-v", "loopback", "tailscale", "zerotier"]
                    .iter()
                    .any(|h| name.contains(h));
                let o = v4.octets();
                let rank = match (virt, o[0], o[1]) {
                    (false, 192, 168) => 0,
                    (false, 172, 20) if o[2] == 10 => 1,
                    (false, 10, _) => 2,
                    (false, 172, 16..=31) => 3,
                    (false, _, _) => 4,
                    (true, _, _) => 9,
                };
                Some((rank, v4))
            }
            _ => None,
        })
        .collect();
    ips.sort();
    ips.dedup_by_key(|(_, ip)| *ip);
    ips.into_iter().map(|(_, ip)| ip).collect()
}

/// QR code du lien d'appairage, en SVG (couleurs de la charte).
pub fn qr_svg(data: &str) -> String {
    use qrcode::{render::svg, EcLevel, QrCode};
    let code = QrCode::with_error_correction_level(data.as_bytes(), EcLevel::M).expect("QR");
    code.render::<svg::Color>()
        .min_dimensions(240, 240)
        .quiet_zone(false)
        .dark_color(svg::Color("#0B0B10"))
        .light_color(svg::Color("#FFFFFF"))
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid() {
        let c = Config::default();
        assert_eq!(c.pc_id.len(), 16);
        assert!(c.key_bytes().is_some());
        let link = c.pairing_link();
        let parsed = PairingLink::parse(&link.to_uri()).unwrap();
        assert_eq!(parsed.key, c.key_bytes().unwrap());
    }

    #[test]
    fn save_and_reload() {
        let dir = std::env::temp_dir().join(format!("rline-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let mut c = Config::default();
        c.gain_db = 6.0;
        c.output = Some("CABLE Input".into());
        c.save(&path).unwrap();
        let r = Config::load(&path);
        assert_eq!(r.key, c.key);
        assert_eq!(r.gain_db, 6.0);
        assert_eq!(r.output.as_deref(), Some("CABLE Input"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn qr_is_svg() {
        assert!(qr_svg("rline://pair?v=1").starts_with("<?xml"));
    }
}
