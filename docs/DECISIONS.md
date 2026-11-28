# Décisions techniques

## Micro virtuel Windows : VB-Cable (détecté + installation guidée)
Un vrai périphérique d'entrée natif exige un pilote noyau (AVStream/PortCls ou APO) **signé par Microsoft** (signature attestation via un certificat EV + compte Partner Center). Impossible à livrer dans un projet open source sans ce compte. Solution retenue :
- rLine écrit dans **« CABLE Input »** (VB-Audio Virtual Cable, gratuit, signé) ; Discord/OBS/Teams choisissent **« CABLE Output »** comme micro.
- L'app détecte le câble au démarrage et toutes les 5 s. S'il manque, le bouton **installer VB-Cable** télécharge le pack depuis `download.vb-audio.com`, vérifie la signature Authenticode de VB-Audio et lance `VBCABLE_Setup_x64.exe -i -h` avec élévation (UAC). En attendant, l'audio part sur la sortie par défaut (mode écoute).
- Pourquoi ne pas l'embarquer dans l'exe : ce n'est pas un logiciel portable (c'est un pilote noyau, installé en admin), et la licence VB-Audio interdit de le redistribuer avec un autre logiciel sans accord commercial.
- Toute autre sortie (VoiceMeeter, Virtual Audio Cable…) est sélectionnable.

## Tauri v2 plutôt que wry/tao nus
Tray, single-instance, autostart, bundler NSIS/MSI et IPC typé fournis et maintenus. Le front est du HTML/CSS/JS **sans bundler** (zéro dépendance npm à l'exécution).

## UDP + ChaCha20-Poly1305 plutôt que WebRTC
WebRTC apporte ICE/DTLS/SRTP, inutile sur un LAN et lourd (libwebrtc). Un UDP chiffré AEAD donne la latence minimale, et CryptoKit (iOS) / RustCrypto (PC) implémentent ChaCha20-Poly1305 nativement. Pas de retransmission : une trame perdue est masquée par le PLC d'Opus.

## Opus 10 ms, 48 kHz mono, 64 kb/s par défaut
- iPhone : encodeur Opus **natif** d'AudioToolbox (`kAudioFormatOpus` via `AVAudioConverter`) → aucune lib C embarquée. Repli automatique 20 ms puis PCM 16 bits si l'encodeur refuse la config.
- PC : **libopus** officielle (crate `opus`, compilée statiquement) pour le décodage et le PLC.

## Jitter buffer adaptatif
Estimation de gigue RFC 3550 (lissage 1/16), cible = `trame + 3·gigue + 4 ms`, bornée [20, 120] ms. La dérive d'horloge iPhone/PC est absorbée par un rééchantillonneur Hermite dont le ratio est corrigé (±0,5 %) selon l'écart remplissage/cible — pas de clics de saut. Rattrapage dur si le tampon dépasse cible + 100 ms.

## USB : tunnel usbmuxd
Sous Windows, usbmuxd est fourni par *Apple Devices* / iTunes (« Apple Mobile Device Service »). rLine lui demande un tunnel TCP vers le port 47811 de l'iPhone (comme `iproxy`). Si le service est absent, l'option USB est simplement indisponible (affiché dans l'UI). Alternative documentée : Partage de connexion en USB (l'iPhone et le PC sont alors sur le même réseau 172.20.10.x et le mode Wi-Fi fonctionne tel quel).

## iOS : XcodeGen
Le `.xcodeproj` est généré depuis `ios/project.yml` (lisible, diffable, pas de conflits pbxproj).

## Liquid Glass
`glassEffect` sur iOS 26+, repli `ultraThinMaterial` sur iOS 17-25.
