# rLine

App qui transforme le micro d'un iPhone en micro sans fil pour un PC Windows 10/11.

- `/ios` : app native SwiftUI (iOS 17+)
- `/windows` : app Rust + webview (Tauri ou wry/tao)
- `/docs` : protocole réseau, architecture, décisions techniques

## Règles de travail
- Carte blanche sur les choix techniques et de design, tant que le résultat final fonctionne de bout en bout et est magnifique.
- Si un point est impossible, propose la meilleure alternative et implémente-la sans me demander.
- Avance étape par étape sans t'arrêter avant que tout soit fonctionnel.
- Réponds en français, de façon courte et directe. Détaille seulement pour les tâches complexes (installation, build).
- Commence toujours par un court plan d'architecture avant de coder.
- Après chaque grosse étape, vérifie que ça build et donne les commandes exactes.

## Identité visuelle (à respecter strictement)
Nom : **rLine** (r minuscule, L majuscule), partout : app, bundle ID (ex. `com.rline.mic`), titre de fenêtre, tray, installeur, README.

- Couleurs : cerise `#E5202D` (accent), velvet `#A3141C` (accent sombre, dégradés), blanc `#FFFFFF`, dark blue `#0B0B10` (fonds)
- Police : Google Sans Code, Medium, letter-spacing -4 (≈ -0,04em). L'embarquer localement (bundle iOS, fichier local pour la webview, pas de CDN).
- Logo : mot "rLine" dans cette police ; version alternative avec le "r" en cerise.
- Icône : "r" blanc stylisé avec une petite barre rouge à droite. Versions light (fond blanc) et dark (dégradé noir vers velvet). SVG source, puis exports AppIcon iOS et `.ico` multi-résolutions.
- Ambiance : sombre par défaut, dégradés radiaux noir/velvet, coins très arrondis, cartes translucides, sobre et premium. Ton d'accroche : "voici rLine."

## Fonctionnement technique
- iPhone : capture du micro via `AVAudioEngine`, encodage Opus, envoi en streaming sur le réseau local.
- PC : réception, décodage Opus, jitter buffer adaptatif, sortie audio via WASAPI (`cpal` ou `windows-rs`) vers un périphérique d'entrée virtuel (câble audio virtuel type VB-Cable, installation détectée et guidée) pour être utilisable dans Discord, OBS, Teams, etc.
- Réseau : paquets de 10-20 ms, UDP chiffré (ou WebRTC/WebSocket si plus pertinent), reconnexion automatique.
- Latence cible : < 60 ms.
- Appairage : découverte mDNS/Bonjour ou QR code affiché sur le PC et scanné par l'iPhone ; la clé de chiffrement transite par le QR code. Pas de saisie d'IP manuelle sauf en secours.
- Option USB en plus du Wi-Fi si faisable.
- L'audio continue quand l'iPhone est verrouillé ou l'app en arrière-plan (background audio).

## App iOS (SwiftUI)
- Design ultra soigné style Apple : matériaux translucides / Liquid Glass, typo cohérente avec l'identité, animations fluides, haptique, clair/sombre.
- Écran principal : gros bouton d'activation animé, visualiseur d'onde/niveau en temps réel (Canvas/Metal), état de connexion, nom du PC, latence.
- Réglages : gain, réduction de bruit, choix du micro (bas/face/arrière), bitrate, mute rapide.
- Live Activity / Dynamic Island quand le micro est actif.
- Onboarding élégant pour les permissions (micro, réseau local).
- Architecture MVVM, Swift Concurrency (async/await).

## App Windows (Rust + webview)
- UI web (HTML/CSS/JS ou Svelte/React) très belle, cohérente avec l'app iOS : glassmorphism, animations, thème sombre.
- Fenêtre principale : état de connexion, QR code d'appairage, vumètre temps réel, choix de la sortie, latence, gain.
- Icône dans la zone de notification, lancement au démarrage optionnel, minimisation en tray.
- Backend Rust : réception réseau, Opus, jitter buffer, WASAPI, annonce mDNS.
- Compatible Windows 10 et 11 (WebView2). Installeur `.msi`/`.exe`.

## Qualité du code
- Code propre, commenté, structuré, gestion d'erreurs et logs.
- Tests unitaires sur le protocole et le jitter buffer.
- Pas de dépendance inutile ; documenter chaque choix important dans `/docs`.
- Le README doit expliquer le build et le lancement des deux apps.