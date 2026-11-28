//! Transport USB via usbmuxd (« Apple Mobile Device Service », installé avec
//! Apple Devices / iTunes) : on ouvre un tunnel TCP vers le port 47811 de
//! l'iPhone, comme le ferait `iproxy`, puis on échange les mêmes paquets que
//! sur UDP, préfixés par leur longueur (u16 BE).
//!
//! Format usbmux : en-tête 16 octets little-endian
//! `[longueur totale, version=1, type=8 (plist), tag]` + plist XML.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::net::{Engine, Peer};
use crate::protocol::{MAX_PACKET, USB_PORT};

const USBMUXD: &str = "127.0.0.1:27015";
const PLIST_MSG: u32 = 8;

/// État exposé à l'UI.
#[derive(Default)]
pub struct UsbState {
    /// usbmuxd joignable (Apple Devices/iTunes installé).
    pub service: AtomicBool,
    /// Nombre d'iPhone branchés vus par usbmuxd.
    pub devices: AtomicU64,
    /// Tunnel ouvert vers l'app rLine de l'iPhone.
    pub tunnel: AtomicBool,
}

fn plist(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>{body}\
         <key>ClientVersionString</key><string>rLine</string><key>ProgName</key><string>rLine</string>\
         </dict></plist>"
    )
}

fn send_msg(s: &mut TcpStream, tag: u32, body: &str) -> std::io::Result<()> {
    let xml = plist(body);
    let len = 16 + xml.len() as u32;
    let mut buf = Vec::with_capacity(len as usize);
    for v in [len, 1, PLIST_MSG, tag] {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    buf.extend_from_slice(xml.as_bytes());
    s.write_all(&buf)
}

fn recv_msg(s: &mut TcpStream) -> std::io::Result<String> {
    let mut hdr = [0u8; 16];
    s.read_exact(&mut hdr)?;
    let len = u32::from_le_bytes(hdr[0..4].try_into().unwrap()) as usize;
    if !(16..=1 << 20).contains(&len) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "taille usbmux invalide"));
    }
    let mut body = vec![0u8; len - 16];
    s.read_exact(&mut body)?;
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Extrait les valeurs entières associées à `key` dans un plist XML (parcours simple).
fn plist_ints(xml: &str, key: &str) -> Vec<i64> {
    let needle = format!("<key>{key}</key>");
    let mut out = vec![];
    let mut rest = xml;
    while let Some(i) = rest.find(&needle) {
        rest = &rest[i + needle.len()..];
        let t = rest.trim_start();
        if let Some(v) = t.strip_prefix("<integer>").and_then(|v| v.split_once("</integer>")) {
            if let Ok(n) = v.0.trim().parse() {
                out.push(n);
            }
        }
    }
    out
}

/// Liste les DeviceID connectés en USB (les appareils « Network » sont ignorés).
pub fn parse_device_list(xml: &str) -> Vec<i64> {
    let mut ids = vec![];
    // Chaque appareil est un <dict> contenant ConnectionType et DeviceID dans Properties.
    for chunk in xml.split("<key>Properties</key>").skip(1) {
        let end = chunk.find("</dict>").unwrap_or(chunk.len());
        let props = &chunk[..end];
        let usb = props.contains("<string>USB</string>");
        if let Some(id) = plist_ints(props, "DeviceID").first() {
            if usb && !ids.contains(id) {
                ids.push(*id);
            }
        }
    }
    ids
}

fn list_devices() -> std::io::Result<Vec<i64>> {
    let mut s = connect_mux()?;
    send_msg(&mut s, 1, "<key>MessageType</key><string>ListDevices</string>")?;
    Ok(parse_device_list(&recv_msg(&mut s)?))
}

fn connect_mux() -> std::io::Result<TcpStream> {
    let addr: SocketAddr = USBMUXD.parse().unwrap();
    let s = TcpStream::connect_timeout(&addr, Duration::from_millis(300))?;
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    Ok(s)
}

/// Ouvre un tunnel TCP vers `port` sur l'appareil `device`.
fn connect_device(device: i64, port: u16) -> std::io::Result<TcpStream> {
    let mut s = connect_mux()?;
    // usbmuxd attend le port en ordre réseau, lu comme un entier little-endian.
    let port_be = port.swap_bytes();
    send_msg(
        &mut s,
        2,
        &format!(
            "<key>MessageType</key><string>Connect</string><key>DeviceID</key><integer>{device}</integer>\
             <key>PortNumber</key><integer>{port_be}</integer>"
        ),
    )?;
    let resp = recv_msg(&mut s)?;
    match plist_ints(&resp, "Number").first() {
        Some(0) => Ok(s),
        other => Err(std::io::Error::new(
            std::io::ErrorKind::ConnectionRefused,
            format!("usbmux Connect refusé ({other:?})"),
        )),
    }
}

/// Boucle de session sur un tunnel ouvert : lit des trames, répond par le même canal.
fn serve(engine: &Engine, mut s: TcpStream, conn_id: u64) -> std::io::Result<()> {
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_millis(500)))?;
    let mut len_buf = [0u8; 2];
    let mut buf = vec![0u8; MAX_PACKET * 2];
    loop {
        // Lecture de la longueur octet par octet pour ne jamais perdre la synchro sur un timeout.
        let mut filled = 0;
        while filled < 2 {
            match s.read(&mut len_buf[filled..]) {
                Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                Ok(k) => filled += k,
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                    engine.tick();
                }
                Err(e) => return Err(e),
            }
        }
        let n = u16::from_be_bytes(len_buf) as usize;
        if n == 0 || n > buf.len() {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "trame USB invalide"));
        }
        // Une fois la longueur lue, la trame suit immédiatement : on bloque jusqu'à l'avoir.
        s.set_read_timeout(Some(Duration::from_secs(2)))?;
        s.read_exact(&mut buf[..n])?;
        s.set_read_timeout(Some(Duration::from_millis(500)))?;
        if let Some(reply) = engine.handle(&buf[..n], Peer::Usb(conn_id)) {
            let mut out = Vec::with_capacity(reply.len() + 2);
            out.extend_from_slice(&(reply.len() as u16).to_be_bytes());
            out.extend_from_slice(&reply);
            s.write_all(&out)?;
        }
    }
}

/// Surveille usbmuxd et maintient un tunnel vers l'iPhone branché.
pub fn spawn(engine: Arc<Engine>, state: Arc<UsbState>) {
    static CONN: AtomicU64 = AtomicU64::new(1);
    std::thread::Builder::new()
        .name("rline-usb".into())
        .spawn(move || loop {
            match list_devices() {
                Ok(ids) => {
                    if !state.service.swap(true, Ordering::Relaxed) {
                        log::info!("usbmuxd disponible : transport USB actif");
                    }
                    state.devices.store(ids.len() as u64, Ordering::Relaxed);
                    for id in ids {
                        match connect_device(id, USB_PORT) {
                            Ok(sock) => {
                                let conn = CONN.fetch_add(1, Ordering::Relaxed);
                                log::info!("tunnel USB ouvert vers l'appareil {id}");
                                state.tunnel.store(true, Ordering::Relaxed);
                                if let Err(e) = serve(&engine, sock, conn) {
                                    log::info!("tunnel USB fermé: {e}");
                                }
                                state.tunnel.store(false, Ordering::Relaxed);
                            }
                            // Normal si l'app rLine n'est pas ouverte sur l'iPhone.
                            Err(e) => log::trace!("appareil {id}: {e}"),
                        }
                    }
                }
                Err(_) => {
                    state.service.store(false, Ordering::Relaxed);
                    state.devices.store(0, Ordering::Relaxed);
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        })
        .expect("thread USB");
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>DeviceList</key><array>
<dict><key>DeviceID</key><integer>3</integer><key>MessageType</key><string>Attached</string>
<key>Properties</key><dict><key>ConnectionSpeed</key><integer>480000000</integer>
<key>ConnectionType</key><string>USB</string><key>DeviceID</key><integer>3</integer>
<key>SerialNumber</key><string>00008110-000</string></dict></dict>
<dict><key>DeviceID</key><integer>7</integer><key>MessageType</key><string>Attached</string>
<key>Properties</key><dict><key>ConnectionType</key><string>Network</string>
<key>DeviceID</key><integer>7</integer></dict></dict>
</array></dict></plist>"#;

    #[test]
    fn parses_usb_devices_only() {
        assert_eq!(parse_device_list(LIST), vec![3]);
        assert!(parse_device_list("<plist><dict></dict></plist>").is_empty());
    }

    #[test]
    fn parses_result_number() {
        let ok = "<dict><key>MessageType</key><string>Result</string><key>Number</key><integer>0</integer></dict>";
        assert_eq!(plist_ints(ok, "Number"), vec![0]);
        let refused = "<key>Number</key>\n  <integer>3</integer>";
        assert_eq!(plist_ints(refused, "Number"), vec![3]);
    }

    #[test]
    fn port_is_network_order() {
        assert_eq!(USB_PORT.swap_bytes(), 0xC3BA);
    }

    #[test]
    fn plist_has_client_info() {
        let p = plist("<key>MessageType</key><string>ListDevices</string>");
        assert!(p.contains("<string>ListDevices</string>"));
        assert!(p.contains("<string>rLine</string>"));
    }
}
