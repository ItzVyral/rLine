<p align="center"><img src="assets/preview/icon-dark.png" width="120" alt="rLine"></p>

<h1 align="center">voici rLine.</h1>
<p align="center">Le micro de ton iPhone, sur ton PC Windows. Sans fil, chiffré, ≈ 50 ms.</p>

---

rLine capte ta voix avec l'iPhone (AVAudioEngine → Opus 10 ms), l'envoie en UDP chiffré (ChaCha20-Poly1305) sur ton réseau local ou en USB, et le PC la rejoue dans un câble audio virtuel : dans Discord, OBS, Teams… tu choisis **CABLE Output** comme micro.

| Dossier | Contenu |
|---|---|
| `windows/` | App Windows : Rust + Tauri v2 (backend audio/réseau), UI HTML/CSS/JS |
| `ios/` | App iOS 17+ SwiftUI + extension widgets (Live Activity, Dynamic Island, Centre de contrôle) |
| `docs/` | [Architecture](docs/ARCHITECTURE.md) · [Protocole](docs/PROTOCOL.md) · [Décisions](docs/DECISIONS.md) |
| `assets/` | Identité : SVG (icônes light/dark, logos), polices Google Sans Code |
| `tools/` | `brand_svgs.py` (SVG depuis la planche design) et `icongen` (PNG iOS + `.ico`) |

## Démarrage rapide

1. **PC** : installe `rLine_1.0.0_x64-setup.exe`. S'il manque VB-Cable, clique **installer VB-Cable** dans rLine (téléchargement officiel, signature vérifiée, une autorisation admin).
2. **iPhone** : installe l'app depuis un Mac avec Xcode ([guide pas à pas](#ios--compiler-sur-mac-et-installer-sur-ton-iphone)), autorise micro + réseau local.
3. Scanne le QR code affiché par rLine sur le PC. Touche le gros bouton. C'est tout.
4. Dans tes apps, micro = **CABLE Output (VB-Audio Virtual Cable)**.

USB (optionnel, latence encore plus basse) : installe **Apple Devices** (Microsoft Store) ou iTunes sur le PC, branche l'iPhone, ouvre rLine sur les deux : le lien bascule tout seul en USB.

---

## Windows — build

### Prérequis
- Windows 10/11 x64, [Rust](https://rustup.rs) (stable, toolchain MSVC)
- Visual Studio Build Tools 2022, charge de travail *C++* **+ Windows SDK**
- [Node.js](https://nodejs.org) 18+ (uniquement pour la CLI Tauri)
- CMake (compile libopus) : `pip install cmake` ou `winget install Kitware.CMake`
- WebView2 : présent sur Windows 11 ; l'installeur l'ajoute sur Windows 10

### Commandes
```powershell
cd windows
npm install
npm run dev        # lancement en développement (console + rechargement)
npm run build      # exe + installeurs NSIS et MSI
```
Sorties :
- `windows/src-tauri/target/release/rLine.exe`
- `windows/src-tauri/target/release/bundle/nsis/rLine_1.0.0_x64-setup.exe`
- `windows/src-tauri/target/release/bundle/msi/rLine_1.0.0_x64_fr-FR.msi`

Tests (protocole, jitter buffer, rééchantillonneur, playout Opus, usbmux, sessions) :
```powershell
cd windows/src-tauri
cargo test
```

### Notes
- Port **UDP 47810** entrant : l'installeur NSIS ajoute la règle de pare-feu (réseaux privés). En `npm run dev`, accepte l'invite du pare-feu Windows.
- Journaux : `%LOCALAPPDATA%\com.rline.mic\logs\rline.log` · config : `%APPDATA%\com.rline.mic\config.json`.
- Fermer la fenêtre la réduit dans la zone de notification ; *Quitter* depuis l'icône du tray.

## iOS — compiler sur Mac et installer sur ton iPhone

Apple n'autorise la compilation d'une app iOS que sur un Mac. Aucun abonnement n'est nécessaire : un identifiant Apple gratuit suffit.

| | Compte Apple **gratuit** | **Apple Developer Program** (99 €/an) |
|---|---|---|
| Installer sur ton iPhone | ✅ par câble ou Wi-Fi depuis Xcode | ✅ |
| Durée de validité | **7 jours**, puis on relance depuis Xcode (tes réglages et tes appairages sont conservés) | 1 an |
| Live Activity, Dynamic Island, contrôle | ✅ | ✅ |
| TestFlight / App Store | ❌ | ✅ |

### 1. Préparer le Mac (une seule fois)
1. Installe **Xcode 26** depuis l'App Store. Ouvre-le une fois : accepte la licence et installe la plateforme **iOS** quand il la propose.
2. Installe [Homebrew](https://brew.sh), puis XcodeGen :
   ```bash
   brew install xcodegen
   ```
3. Dans Xcode, ouvre **Réglages › Comptes**, clique **+ › Apple ID** et connecte-toi : une *Personal Team* est créée.

### 2. Récupérer le projet sur le Mac
Copie le dossier `rLine` sur le Mac (clé USB, AirDrop, `git clone`…). Seul le dossier `ios/` est utile, mais il doit rester à côté de `assets/`.

### 3. Générer et ouvrir le projet Xcode
```bash
cd rLine/ios
xcodegen generate
open rLine.xcodeproj
```
> Le `.xcodeproj` est généré : relance `xcodegen generate` après chaque modification de `project.yml` ou ajout de fichier.

### 4. Signer l'app
1. Dans `ios/project.yml`, remplace `RLINE_BUNDLE_ID: com.rline.mic` par un identifiant unique, par exemple `com.rline.mic.tonprenom`. Avec un compte gratuit, `com.rline.mic` peut être refusé (*« is not available »*). Relance ensuite `xcodegen generate`.
2. Dans Xcode, clique sur le projet **rLine** (barre de gauche) › cible **rLine** › onglet **Signing & Capabilities**. Coche *Automatically manage signing* et choisis **Team : ton nom (Personal Team)**.
3. Fais de même pour la cible **rLineWidgets**, avec la **même** équipe.

### 5. Préparer l'iPhone (une seule fois)
1. Branche l'iPhone au Mac en USB, déverrouille-le et touche **Se fier à cet ordinateur**.
2. Active le **mode développeur** : **Réglages › Confidentialité et sécurité › Mode développeur**. L'iPhone redémarre, puis confirme **Activer**. Le menu apparaît une fois l'iPhone branché à Xcode.

### 6. Installer et lancer
1. En haut de Xcode, choisis ton **iPhone** comme destination (pas un simulateur).
2. Appuie sur **⌘R** (ou ▶). Xcode compile, installe et lance rLine.
3. Au premier lancement avec un compte gratuit, iOS affiche *« Développeur non approuvé »*. Va dans **Réglages › Général › VPN et gestion de l'appareil**, touche ton identifiant Apple puis **Approuver**. Relance rLine.
4. Dans l'app, autorise le **micro** et le **réseau local**, puis scanne le QR code affiché par rLine sur le PC.

Sans câble ensuite : dans **Xcode › Window › Devices and Simulators**, sélectionne l'iPhone et coche **Connect via network**. Les prochains ⌘R passeront par le Wi-Fi.

Compte gratuit : au bout de 7 jours, l'app ne s'ouvre plus. Rebranche l'iPhone et refais ⌘R, rien n'est perdu.

### En ligne de commande (optionnel)
```bash
cd ios && xcodegen generate
# Compiler et signer pour un iPhone (Team ID visible dans Xcode › Réglages › Comptes)
xcodebuild -project rLine.xcodeproj -scheme rLine -destination 'generic/platform=iOS' \
  -allowProvisioningUpdates DEVELOPMENT_TEAM=XXXXXXXXXX RLINE_BUNDLE_ID=com.rline.mic.tonprenom build
# Tests de protocole (simulateur)
xcodebuild -project rLine.xcodeproj -scheme rLine -destination 'platform=iOS Simulator,name=iPhone 17' test
```

### Problèmes fréquents
| Symptôme | Solution |
|---|---|
| *No account for team* / *Signing requires a development team* | Étape 4 : choisis ta Personal Team sur **les deux** cibles. |
| *App ID … is not available* | Change `RLINE_BUNDLE_ID` (étape 4.1), puis `xcodegen generate`. |
| *Developer Mode disabled* | Étape 5.2, puis rebranche l'iPhone. |
| *Could not launch … Untrusted developer* | Étape 6.3. |
| L'iPhone ne trouve pas le PC | Même Wi-Fi des deux côtés. **Réglages › rLine › Réseau local** doit être activé. Le pare-feu Windows doit autoriser rLine (réseau privé). Au besoin, saisis l'IP du PC dans **Réglages › Connexion manuelle**. |
| Pas de Live Activity | **Réglages › rLine › Activités en direct** doit être activé. |

### Pas de Mac ? Installe l'IPA de GitHub Actions depuis Windows
La CI compile l'app iOS sur un Mac de GitHub et produit `rLine-unsigned.ipa`. Il suffit ensuite de la signer avec ton identifiant Apple depuis ton PC :
1. Télécharge l'IPA : onglet **Actions** du dépôt › dernier run **iOS** réussi › artefact **rLine-ios-unsigned** (un zip qui contient l'IPA). Sur une release `v*`, elle est aussi jointe à la release.
2. Installe **Apple Devices** (Microsoft Store) ou iTunes, pour que Windows reconnaisse l'iPhone en USB.
3. Installe [Sideloadly](https://sideloadly.io), branche l'iPhone et fais-lui confiance. Glisse l'IPA dans Sideloadly, entre ton identifiant Apple, puis clique **Start**.
4. Sur l'iPhone, active **Mode développeur** (Réglages › Confidentialité et sécurité), puis approuve le profil dans **Réglages › Général › VPN et gestion de l'appareil**.

Avec un compte gratuit, la signature dure 7 jours : relance l'étape 3 pour la renouveler, tes appairages sont conservés.

### Ce que fait l'app
- Écran principal : gros bouton animé, onde temps réel (Canvas), nom du PC, latence, Wi-Fi/USB, muet rapide.
- Réglages : gain, réduction de bruit (traitement voix Apple), micro bas/face/arrière, débit Opus, apparence, PC appairés, IP manuelle de secours.
- Live Activity + Dynamic Island (muet / arrêter), contrôle pour le Centre de contrôle (iOS 18).
- Continue écran verrouillé (mode arrière-plan *audio*).

## Intégration continue (GitHub Actions)

| Workflow | Runner | Étapes | Artefact |
|---|---|---|---|
| [`Windows`](.github/workflows/windows.yml) | `windows-latest` | `cargo test` + `tauri build` | `rLine-windows` : `rLine.exe`, installeurs NSIS `.exe` et `.msi` |
| [`iOS`](.github/workflows/ios.yml) | `macos-26` (Xcode 26) | XcodeGen, tests sur simulateur, build appareil non signé | `rLine-ios-unsigned` : `rLine-unsigned.ipa` |

Les workflows se lancent à chaque push sur `main` (si le code concerné change), sur les pull requests, et à la main (**Actions › Run workflow**). Pousser un tag `v*` crée une **release GitHub** avec les installeurs Windows et l'IPA :
```powershell
git tag v1.0.0
git push origin v1.0.0
```

## Identité
Cerise `#E5202D` · velvet `#A3141C` · blanc · dark blue `#0B0B10` · Google Sans Code Medium, −0,04 em. Régénérer les visuels :
```powershell
python tools/brand_svgs.py
cargo run --release --manifest-path tools/icongen/Cargo.toml
```

Polices : Google Sans Code © Google, licence SIL OFL 1.1 (`assets/fonts/OFL.txt`).
