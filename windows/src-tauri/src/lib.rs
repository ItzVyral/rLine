//! rLine pour Windows — point d'entrée Tauri : état, commandes IPC, tray.

pub mod audio;
pub mod config;
pub mod jitter;
pub mod mdns;
pub mod net;
pub mod playout;
pub mod protocol;
pub mod resampler;
pub mod usb;
pub mod vbcable;

use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde::Serialize;
use tauri::{
    image::Image,
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt as _;

use audio::{AudioOutput, AudioShared, OutputDevice};
use config::Config;
use net::{ConnStatus, Engine};
use usb::UsbState;

const TRAY_ID: &str = "rline-tray";
const VBCABLE_URL: &str = "https://vb-audio.com/Cable/";

pub struct AppState {
    cfg: Mutex<Config>,
    cfg_path: PathBuf,
    audio: Arc<AudioShared>,
    output: AudioOutput,
    engine: Arc<Engine>,
    udp: Option<Arc<UdpSocket>>,
    udp_error: Option<String>,
    usb: Arc<UsbState>,
    _mdns: Option<mdns::Announcer>,
}

impl AppState {
    fn save(&self) {
        if let Err(e) = self.cfg.lock().save(&self.cfg_path) {
            log::error!("sauvegarde de la config impossible: {e:#}");
        }
    }
}

#[derive(Serialize)]
struct Snapshot {
    version: &'static str,
    pc_name: String,
    pc_id: String,
    pairing_uri: String,
    qr_svg: String,
    hosts: Vec<String>,
    outputs: Vec<OutputDevice>,
    /// Sortie choisie explicitement (None = automatique).
    output_pref: Option<String>,
    vbcable: bool,
    gain_db: f32,
    autostart: bool,
    muted: bool,
    udp_ok: bool,
    udp_error: Option<String>,
}

#[derive(Serialize, Clone)]
struct UsbStatus {
    service: bool,
    devices: u64,
    tunnel: bool,
}

#[derive(Serialize, Clone)]
struct LiveStatus {
    conn: ConnStatus,
    level: f32,
    muted: bool,
    output_ok: bool,
    output_name: String,
    usb: UsbStatus,
}

fn snapshot(app: &AppHandle, st: &AppState) -> Snapshot {
    let cfg = st.cfg.lock().clone();
    let link = cfg.pairing_link();
    let uri = link.to_uri();
    let outputs = audio::list_outputs();
    Snapshot {
        version: env!("CARGO_PKG_VERSION"),
        pc_name: link.name.clone(),
        pc_id: cfg.pc_id.clone(),
        qr_svg: config::qr_svg(&uri),
        pairing_uri: uri,
        hosts: link.hosts,
        vbcable: outputs.iter().any(|d| d.is_vbcable),
        outputs,
        output_pref: cfg.output.clone(),
        gain_db: cfg.gain_db,
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        muted: st.audio.muted.load(Ordering::Relaxed),
        udp_ok: st.udp.is_some(),
        udp_error: st.udp_error.clone(),
    }
}

// ───────────────────────────── Commandes IPC ─────────────────────────────

#[tauri::command]
fn get_snapshot(app: AppHandle, st: State<'_, AppState>) -> Snapshot {
    snapshot(&app, &st)
}

#[tauri::command]
fn set_output(st: State<'_, AppState>, name: Option<String>) {
    log::info!("sortie choisie: {name:?}");
    st.cfg.lock().output = name.clone();
    st.save();
    st.output.set_device(name);
}

#[tauri::command]
fn set_gain(st: State<'_, AppState>, db: f32, persist: bool) {
    st.audio.set_gain_db(db);
    st.cfg.lock().gain_db = db.clamp(-24.0, 24.0);
    if persist {
        st.save();
    }
}

#[tauri::command]
fn set_muted(app: AppHandle, st: State<'_, AppState>, muted: bool) {
    st.audio.muted.store(muted, Ordering::Relaxed);
    let _ = app.emit("rline://muted", muted);
}

#[tauri::command]
fn regenerate_key(app: AppHandle, st: State<'_, AppState>) -> Snapshot {
    let key = {
        let mut c = st.cfg.lock();
        c.regenerate_key();
        c.key_bytes().expect("clé neuve")
    };
    st.save();
    st.engine.set_key(key);
    log::info!("clé d'appairage régénérée");
    snapshot(&app, &st)
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let al = app.autolaunch();
    let r = if enabled { al.enable() } else { al.disable() };
    r.map_err(|e| e.to_string())?;
    Ok(al.is_enabled().unwrap_or(false))
}

#[tauri::command]
fn disconnect(st: State<'_, AppState>) {
    if let Some((peer, pkt)) = st.engine.kick() {
        if let (net::Peer::Udp(addr), Some(sock)) = (peer, st.udp.as_ref()) {
            let _ = sock.send_to(&pkt, addr);
        }
    }
}

#[tauri::command]
fn open_vbcable(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener().open_url(VBCABLE_URL, None::<&str>).map_err(|e| e.to_string())
}

/// Télécharge (site officiel), vérifie et installe VB-Cable ; la sortie bascule toute seule dessus.
#[tauri::command]
async fn install_vbcable(app: AppHandle) -> Result<Snapshot, String> {
    tauri::async_runtime::spawn_blocking(vbcable::install).await.map_err(|e| e.to_string())??;
    let st = app.state::<AppState>();
    // Le thread audio re-scanne les périphériques toutes les 2 s ; on force la sélection automatique.
    if st.cfg.lock().output.is_none() {
        st.output.set_device(None);
    }
    Ok(snapshot(&app, &st))
}

/// Ouvre le panneau Son de Windows sur l'onglet Enregistrement.
#[tauri::command]
fn open_sound_panel() -> Result<(), String> {
    std::process::Command::new("control").arg("mmsys.cpl,,1").spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
fn window_action(app: AppHandle, action: String) {
    let Some(w) = app.get_webview_window("main") else { return };
    match action.as_str() {
        "minimize" => {
            let _ = w.minimize();
        }
        "hide" => {
            let _ = w.hide();
        }
        "quit" => app.exit(0),
        _ => {}
    }
}

// ───────────────────────────── Tray ─────────────────────────────

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Ouvrir rLine", true, None::<&str>)?;
    let mute = CheckMenuItem::with_id(app, "mute", "Couper le micro", true, false, None::<&str>)?;
    let auto = CheckMenuItem::with_id(
        app,
        "autostart",
        "Lancer au démarrage",
        true,
        app.autolaunch().is_enabled().unwrap_or(false),
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Quitter rLine", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &mute, &auto, &sep, &quit])?;

    let mute_item = mute.clone();
    let auto_item = auto.clone();
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(Image::from_bytes(include_bytes!("../icons/tray-idle.png"))?)
        .tooltip("rLine — en attente de l'iPhone")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, ev| match ev.id().as_ref() {
            "open" => show_main(app),
            "mute" => {
                let st = app.state::<AppState>();
                let m = !st.audio.muted.load(Ordering::Relaxed);
                st.audio.muted.store(m, Ordering::Relaxed);
                let _ = mute_item.set_checked(m);
                let _ = app.emit("rline://muted", m);
            }
            "autostart" => {
                let al = app.autolaunch();
                let on = !al.is_enabled().unwrap_or(false);
                let _ = if on { al.enable() } else { al.disable() };
                let _ = auto_item.set_checked(al.is_enabled().unwrap_or(false));
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

/// Diffuse l'état vers l'UI (30 Hz) et met à jour le tray quand la connexion change.
fn spawn_status_loop(app: AppHandle) {
    std::thread::Builder::new()
        .name("rline-status".into())
        .spawn(move || {
            let idle = Image::from_bytes(include_bytes!("../icons/tray-idle.png")).ok();
            let active = Image::from_bytes(include_bytes!("../icons/tray-active.png")).ok();
            let mut was_connected = false;
            let mut level = 0.0f32;
            loop {
                std::thread::sleep(Duration::from_millis(33));
                let st = app.state::<AppState>();
                let conn = st.engine.status();
                // Vumètre : attaque instantanée, retombée douce.
                let peak = st.audio.take_peak();
                level = if peak > level { peak } else { level * 0.86 + peak * 0.14 };

                if conn.connected != was_connected {
                    was_connected = conn.connected;
                    if let Some(tray) = app.tray_by_id(TRAY_ID) {
                        let _ = tray.set_icon(if conn.connected { active.clone() } else { idle.clone() });
                        let tip = if conn.connected {
                            format!("rLine — {} ({})", conn.device, if conn.transport == "usb" { "USB" } else { "Wi-Fi" })
                        } else {
                            "rLine — en attente de l'iPhone".to_string()
                        };
                        let _ = tray.set_tooltip(Some(tip));
                    }
                }

                let live = LiveStatus {
                    conn,
                    level,
                    muted: st.audio.muted.load(Ordering::Relaxed),
                    output_ok: st.audio.output_ok.load(Ordering::Relaxed),
                    output_name: st.audio.output_name.lock().clone(),
                    usb: UsbStatus {
                        service: st.usb.service.load(Ordering::Relaxed),
                        devices: st.usb.devices.load(Ordering::Relaxed),
                        tunnel: st.usb.tunnel.load(Ordering::Relaxed),
                    },
                };
                let _ = app.emit("rline://status", live);
            }
        })
        .expect("thread status");
}

// ───────────────────────────── Démarrage ─────────────────────────────

fn init_state(app: &AppHandle) -> anyhow::Result<AppState> {
    let dir = app.path().app_config_dir()?;
    let cfg_path = dir.join("config.json");
    let cfg = Config::load(&cfg_path);
    log::info!("config: {}", cfg_path.display());

    let audio = AudioShared::new(cfg.gain_db);
    let output = AudioOutput::spawn(audio.clone(), cfg.output.clone());
    let name = config::pc_name();
    let engine = Engine::new(cfg.key_bytes().expect("clé"), cfg.pc_id.clone(), name.clone(), audio.clone());

    let (udp, udp_error) = match net::spawn_udp(engine.clone()) {
        Ok(s) => (Some(s), None),
        Err(e) => {
            log::error!("port UDP {} indisponible: {e:#}", protocol::UDP_PORT);
            (None, Some(e.to_string()))
        }
    };
    let usb = Arc::new(UsbState::default());
    usb::spawn(engine.clone(), usb.clone());
    let mdns = mdns::Announcer::start(&cfg.pc_id, &name).map_err(|e| log::error!("mDNS indisponible: {e:#}")).ok();

    Ok(AppState { cfg: Mutex::new(cfg), cfg_path, audio, output, engine, udp, udp_error, usb, _mdns: mdns })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let start_hidden = std::env::args().any(|a| a == "--minimized");

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(
            tauri_plugin_log::Builder::new()
                .clear_targets()
                .level(log::LevelFilter::Info)
                .level_for("mdns_sd", log::LevelFilter::Warn)
                .target(tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::LogDir {
                    file_name: Some("rline".into()),
                }))
                .target(tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout))
                .max_file_size(2_000_000)
                .build(),
        )
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            let handle = app.handle().clone();
            let state = init_state(&handle).map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            app.manage(state);
            build_tray(&handle)?;
            spawn_status_loop(handle.clone());
            if !start_hidden {
                show_main(&handle);
            }
            log::info!("rLine {} prêt", env!("CARGO_PKG_VERSION"));
            Ok(())
        })
        .on_window_event(|window, event| {
            // Fermer la fenêtre = réduire dans la zone de notification.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            set_output,
            set_gain,
            set_muted,
            regenerate_key,
            set_autostart,
            disconnect,
            open_vbcable,
            install_vbcable,
            open_sound_panel,
            window_action
        ])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de rLine");
}
