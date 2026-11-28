# rLine — architecture

> voici rLine. Le micro de ton iPhone, sur ton PC, sans fil.

```
┌──────────────────────── iPhone (SwiftUI) ────────────────────────┐
│ AVAudioEngine ─► gain/NR ─► resample 48 kHz mono ─► Opus 10 ms  │
│      (tap)                     (AVAudioConverter)   (AudioToolbox)│
│                                          │                        │
│                     ChaCha20-Poly1305 (CryptoKit, clé du QR)      │
│                                          │                        │
│      Wi-Fi : NWConnection UDP ──────────►│◄── USB : NWListener TCP│
│      découverte : NWBrowser _rline._udp  │      (via usbmuxd)     │
└──────────────────────────────────────────┼────────────────────────┘
                                           ▼
┌──────────────────────── PC Windows (Rust + Tauri) ───────────────┐
│ net.rs   UDP :47810  ◄── + usb.rs (usbmuxd :27015 → iPhone :47811)│
│   │  déchiffrement, sessions, PING/PONG, reconnexion              │
│   ▼                                                               │
│ jitter.rs  tampon adaptatif (gigue RFC 3550, cible 20-120 ms)     │
│   ▼                                                               │
│ playout.rs décodage Opus (libopus) + PLC + rééchantillonneur      │
│            Hermite à ratio piloté (compense la dérive d'horloge)  │
│   ▼                                                               │
│ audio.rs  cpal / WASAPI ─► « CABLE Input » (VB-Cable)             │
│                              └─► « CABLE Output » = micro Windows │
│ mdns.rs   annonce _rline._udp.local (mdns-sd)                     │
│ pairing   clé 256 bits + QR `rline://pair?...`                    │
│ UI        webview (HTML/CSS/JS vanilla) ◄─ événements Tauri 30 Hz │
│ tray, autostart, single-instance, installeur NSIS/MSI             │
└───────────────────────────────────────────────────────────────────┘
```

## Budget de latence (Wi-Fi 5 GHz typique)

| Étape | ms |
|---|---|
| Buffer IO iPhone (5 ms demandé) | 5–10 |
| Trame Opus | 10 |
| Encodage + réseau | 2–8 |
| Jitter buffer (adaptatif, min 20) | 20–40 |
| WASAPI partagé + VB-Cable | 10–15 |
| **Total** | **≈ 45–75** |

En USB, la gigue réseau quasi nulle fait descendre le jitter buffer au plancher (≈ 45 ms de bout en bout).

## Dossiers

- `assets/` — sources de l'identité (SVG icônes/logos, polices Google Sans Code statiques).
- `tools/icongen` — petit outil Rust (resvg) qui exporte PNG iOS et `.ico` Windows depuis les SVG.
- `windows/` — app Tauri v2 (`src-tauri/` = backend Rust, `ui/` = front statique).
- `ios/` — app SwiftUI + extension widgets (Live Activity, Control), projet XcodeGen.
- `docs/` — ce dossier.

Voir [PROTOCOL.md](PROTOCOL.md) et [DECISIONS.md](DECISIONS.md).
