# Protocole rLine v1

Toutes les valeurs multi-octets sont en **big-endian**.

## Transports

| Transport | Sens d'ouverture | Port | Trame |
|---|---|---|---|
| UDP (Wi-Fi) | iPhone → PC | PC `47810/udp` | 1 datagramme = 1 paquet |
| TCP (USB, via usbmuxd) | PC → iPhone | iPhone `47811/tcp` | `u16 longueur` + paquet |

En USB le PC se connecte à l'iPhone à travers le service *Apple Mobile Device* (usbmuxd, `127.0.0.1:27015`), puis le flux est identique à l'UDP (mêmes paquets, juste préfixés par leur longueur).

## Paquet

```
 0      2   3   4          8          12         16
 ┌──────┬───┬───┬──────────┬──────────┬──────────┬─────────────────────────┐
 │ "rL" │ v │ t │ session  │   seq    │timestamp │ ciphertext ‖ tag(16)    │
 └──────┴───┴───┴──────────┴──────────┴──────────┴─────────────────────────┘
   magic 0x72 0x4C, v = 1, t = type
```

- `session` (u32) : aléatoire, tiré par l'iPhone à chaque démarrage du flux.
- `seq` (u32) : compteur par session **et par sens**, incrémenté à chaque paquet (tous types).
- `timestamp` (u32) : audio → index d'échantillon (48 kHz) du premier échantillon ; sinon 0.
- Chiffrement : **ChaCha20-Poly1305** (RFC 8439), clé 256 bits de l'appairage.
  - AAD = les 16 octets d'en-tête.
  - Nonce (12) = `dir(1) ‖ 00 00 00 ‖ session(4) ‖ seq(4)` avec `dir = 0x01` iPhone→PC, `0x02` PC→iPhone.
  - Un paquet qui ne s'authentifie pas est ignoré silencieusement.

## Types

| t | Nom | Sens | Charge utile (en clair, avant chiffrement) |
|---|---|---|---|
| 0x01 | HELLO | iPhone→PC | JSON `{"device","codec":"opus"\|"pcm16","rate":48000,"frame":480,"channels":1,"app"}` |
| 0x02 | WELCOME | PC→iPhone | JSON `{"name","id","output"}` (`output` = nom de la sortie audio) |
| 0x03 | AUDIO | iPhone→PC | 1 trame codec (Opus brut RFC 6716, ou PCM s16le) |
| 0x04 | PING | iPhone→PC | `u64 t_us` (horloge iPhone) ‖ `u32 rtt_us` (dernier RTT mesuré) ‖ `u8 flags` (bit0 = muet) |
| 0x05 | PONG | PC→iPhone | `u64 t_us` (écho) ‖ `u16 buffer_ms` ‖ `u16 perte‰` ‖ `u8 flags` (bit0 = sortie OK) |
| 0x06 | BYE | les deux | vide |

## Machine à états (iPhone)

```
idle ──start──► searching ──HELLO toutes les 500 ms vers chaque candidat──► streaming
                     ▲                                                     │
                     └──── aucun PONG depuis 2,5 s (reconnexion auto) ◄────┘
```

Candidats : endpoint résolu par Bonjour (`_rline._udp`, TXT `id` = identifiant du PC appairé), adresses IP mémorisées du QR, tunnel USB s'il est ouvert (prioritaire). Le premier WELCOME valide gagne.

PING toutes les 500 ms → RTT. Latence affichée = `RTT/2 + trame + buffer_ms (PONG) + ~12 ms (sortie WASAPI)`.

## Côté PC

- Une seule session active. Un HELLO valide avec un `session` différent remplace la session courante (reconnexion, changement d'iPhone).
- Sans paquet depuis 3 s → état *déconnecté*, sortie en silence.

## Appairage

Le PC génère au premier lancement un identifiant (64 bits, hex) et une clé (256 bits), stockés dans `%APPDATA%\com.rline.mic\config.json`. Le QR code contient :

```
rline://pair?v=1&id=<hex16>&n=<nom PC urlencodé>&h=<ip1,ip2,...>&p=47810&k=<clé base64url sans padding>
```

L'iPhone stocke le PC dans le Trousseau (Keychain). La clé ne passe jamais sur le réseau. Bouton *Régénérer la clé* côté PC = révoque tous les iPhones appairés.

## mDNS

Service `_rline._udp.local.`, nom d'instance = nom du PC, port 47810, TXT : `id=<hex16>`, `v=1`.
