//! Annonce Bonjour/mDNS `_rline._udp.local.` pour que l'iPhone retrouve le PC
//! appairé même si son adresse IP change.

use mdns_sd::{ServiceDaemon, ServiceInfo};

use crate::protocol::{MDNS_SERVICE, UDP_PORT};

pub struct Announcer {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Announcer {
    pub fn start(pc_id: &str, pc_name: &str) -> anyhow::Result<Self> {
        let daemon = ServiceDaemon::new()?;
        // Nom d'hôte mDNS unique et stable, dérivé de l'identifiant.
        let host = format!("rline-{pc_id}.local.");
        let props = [("id", pc_id), ("v", "1")];
        let info = ServiceInfo::new(MDNS_SERVICE, pc_name, &host, "", UDP_PORT, &props[..])?.enable_addr_auto();
        let fullname = info.get_fullname().to_string();
        daemon.register(info)?;
        log::info!("annonce mDNS: {fullname}");
        Ok(Self { daemon, fullname })
    }
}

impl Drop for Announcer {
    fn drop(&mut self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}
