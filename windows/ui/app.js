// rLine — logique de l'UI Windows (vanilla JS, aucune dépendance).
// Hors de Tauri (aperçu dans un navigateur), un backend simulé est utilisé.
"use strict";

const $ = (id) => document.getElementById(id);
const tauri = window.__TAURI__;
const invoke = tauri ? tauri.core.invoke : mockInvoke;
const listen = tauri ? tauri.event.listen : mockListen;

const state = { snap: null, live: null, level: 0, shownLevel: 0, history: new Array(160).fill(0), qrForced: false };

// ───────────── Rendu de l'instantané (config, sorties, QR) ─────────────
function applySnapshot(s) {
  state.snap = s;
  $("qr").innerHTML = s.qr_svg;
  $("pcName").textContent = s.pc_name;
  $("hostsLine").textContent = s.udp_ok
    ? `${s.hosts.join(" · ") || "aucune adresse réseau"} · UDP ${47810}`
    : `⚠ port UDP 47810 indisponible : ${s.udp_error || "erreur inconnue"}`;
  $("versionLine").textContent = `rLine ${s.version}`;

  const sel = $("outputSelect");
  sel.innerHTML = "";
  const auto = document.createElement("option");
  auto.value = "";
  auto.textContent = "Automatique";
  sel.appendChild(auto);
  for (const d of s.outputs) {
    const o = document.createElement("option");
    o.value = d.name;
    o.textContent = (d.is_vbcable ? "★ " : "") + d.name;
    sel.appendChild(o);
  }
  sel.value = s.output_pref || "";
  $("vbGuide").hidden = s.vbcable;
  $("useHint").hidden = !s.vbcable;

  setGainUi(s.gain_db);
  setSwitch($("autoSwitch"), s.autostart);
  setSwitch($("muteSwitch"), s.muted);
}

function setSwitch(el, on) { el.setAttribute("aria-checked", on ? "true" : "false"); }
function setGainUi(db) {
  const g = $("gain");
  g.value = db;
  const p = ((db - g.min) / (g.max - g.min)) * 100;
  g.style.setProperty("--p", p + "%");
  $("gainValue").textContent = (db > 0 ? "+" : "") + Number(db).toFixed(1).replace(".0", "") + " dB";
}

// ───────────── État temps réel (30 Hz) ─────────────
function applyLive(l) {
  const prev = state.live;
  state.live = l;
  state.level = l.level;
  const c = l.conn;
  document.body.classList.toggle("live", c.connected);

  const pill = $("statusPill");
  pill.classList.toggle("on", c.connected);
  $("statusPillText").textContent = c.connected ? (l.muted ? "connecté · muet" : "en direct") : "en attente";

  if (!prev || prev.conn.connected !== c.connected || prev.conn.device !== c.device) {
    $("heroEyebrow").textContent = c.connected ? "en direct" : "voici rLine.";
    $("heroTitle").textContent = c.connected ? c.device : "En attente de ton iPhone";
    $("heroSub").textContent = c.connected
      ? `Codec ${c.codec === "opus" ? "Opus" : "PCM"} · son envoyé vers ${l.output_name || "la sortie"}`
      : "Ouvre rLine sur l'iPhone et scanne le QR code.";
    $("pairCard").classList.toggle("paired", c.connected);
    $("toggleQr").hidden = !c.connected;
    $("qrZone").classList.toggle("collapsed", c.connected && !state.qrForced);
    $("disconnectBtn").hidden = !c.connected;
    if (prev) toast(c.connected ? `${c.device} connecté` : "iPhone déconnecté");
  }

  const chip = $("transportChip");
  chip.hidden = !c.connected;
  chip.textContent = c.transport === "usb" ? "USB" : "Wi-Fi";
  chip.classList.toggle("usb", c.transport === "usb");
  $("phoneMutedChip").hidden = !(c.connected && c.phone_muted);

  const fmt = (v, unit, d = 0) => (c.connected ? `${v.toFixed(d)}${unit}` : "—");
  setStat("statLatency", fmt(c.latency_ms, " ms"), c.connected && c.latency_ms > 80);
  setStat("statBuffer", fmt(c.buffer_ms, " ms"), false);
  setStat("statJitter", fmt(c.jitter_ms, " ms", 1), c.connected && c.jitter_ms > 15);
  setStat("statLoss", fmt(c.loss_pct, " %", 1), c.connected && c.loss_pct > 2);

  const badge = $("outBadge");
  badge.className = "badge " + (l.output_ok ? "ok" : "err");
  badge.textContent = l.output_ok ? "actif" : "sortie indisponible";

  setSwitch($("muteSwitch"), l.muted);
  const usb = l.usb;
  $("usbLed").className = "led " + (usb.tunnel ? "on" : usb.service ? "ready" : "");
  $("usbText").textContent = usb.tunnel
    ? "· tunnel ouvert"
    : usb.service
      ? usb.devices > 0 ? "· iPhone branché" : "· prêt"
      : "· installe Apple Devices";
}

function setStat(id, text, bad) {
  const el = $(id);
  el.textContent = text;
  el.classList.toggle("bad", !!bad);
}

// ───────────── Vumètre : orbe + forme d'onde (60 fps) ─────────────
const orb = $("orb").getContext("2d");
const wave = $("wave").getContext("2d");
let lastHist = 0;

function draw(t) {
  // Lissage visuel entre deux événements 30 Hz.
  state.shownLevel += (state.level - state.shownLevel) * 0.35;
  const lvl = Math.min(1, state.shownLevel);
  const connected = state.live && state.live.conn.connected;
  const muted = state.live && state.live.muted;

  // dB affiché
  const db = 20 * Math.log10(Math.max(lvl, 1e-5));
  $("dbReadout").textContent = connected ? (lvl < 0.0005 ? "silence" : `${db.toFixed(0)} dB`) : "–∞ dB";
  $(`orb`).nextElementSibling.querySelector(".orb-glyph").style.transform = `scale(${1 + lvl * 0.18})`;

  // Orbe
  const W = 560, C = W / 2;
  orb.clearRect(0, 0, W, W);
  const visual = Math.pow(lvl, 0.6); // perception plus « vivante » des niveaux faibles
  const base = 150;
  const r = base + visual * 70;
  const halo = orb.createRadialGradient(C, C, base * 0.4, C, C, r + 120);
  const a = connected ? (muted ? 0.15 : 0.35 + visual * 0.5) : 0.12;
  halo.addColorStop(0, `rgba(229,32,45,${a})`);
  halo.addColorStop(0.55, `rgba(163,20,28,${a * 0.45})`);
  halo.addColorStop(1, "rgba(163,20,28,0)");
  orb.fillStyle = halo;
  orb.beginPath(); orb.arc(C, C, r + 120, 0, Math.PI * 2); orb.fill();

  // Disque central verre
  const disc = orb.createLinearGradient(0, C - base, 0, C + base);
  disc.addColorStop(0, "rgba(255,255,255,0.10)");
  disc.addColorStop(1, "rgba(255,255,255,0.02)");
  orb.fillStyle = disc;
  orb.beginPath(); orb.arc(C, C, base, 0, Math.PI * 2); orb.fill();
  orb.strokeStyle = "rgba(255,255,255,0.10)";
  orb.lineWidth = 2;
  orb.stroke();

  // Anneau organique déformé par le niveau
  const time = t / 1000;
  orb.beginPath();
  const pts = 120;
  for (let i = 0; i <= pts; i++) {
    const ang = (i / pts) * Math.PI * 2;
    const n = Math.sin(ang * 3 + time * 1.7) * 0.5 + Math.sin(ang * 5 - time * 2.3) * 0.3 + Math.sin(ang * 7 + time) * 0.2;
    const rr = base + 18 + visual * (34 + n * 26) + (connected ? Math.sin(time * 2) * 2 : 0);
    const x = C + Math.cos(ang) * rr, y = C + Math.sin(ang) * rr;
    i ? orb.lineTo(x, y) : orb.moveTo(x, y);
  }
  const ring = orb.createLinearGradient(0, 0, W, W);
  ring.addColorStop(0, connected && !muted ? "#E5202D" : "rgba(255,255,255,0.25)");
  ring.addColorStop(1, connected && !muted ? "#A3141C" : "rgba(255,255,255,0.08)");
  orb.strokeStyle = ring;
  orb.lineWidth = 4;
  orb.shadowColor = connected && !muted ? "rgba(229,32,45,0.8)" : "transparent";
  orb.shadowBlur = 24;
  orb.stroke();
  orb.shadowBlur = 0;

  // Historique de forme d'onde (barres symétriques)
  if (t - lastHist > 33) {
    lastHist = t;
    state.history.push(connected ? visual : 0);
    state.history.shift();
  }
  const WW = 1200, H = 120, n = state.history.length, step = WW / n;
  wave.clearRect(0, 0, WW, H);
  for (let i = 0; i < n; i++) {
    const v = state.history[i];
    const h = Math.max(3, v * (H - 10));
    const alpha = 0.15 + (i / n) * 0.85;
    wave.fillStyle = connected && !muted ? `rgba(229,32,45,${alpha})` : `rgba(255,255,255,${alpha * 0.25})`;
    roundRect(wave, i * step + 1.5, (H - h) / 2, step - 3, h, 3);
  }
  requestAnimationFrame(draw);
}

function roundRect(ctx, x, y, w, h, r) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.arcTo(x + w, y, x + w, y + h, r);
  ctx.arcTo(x + w, y + h, x, y + h, r);
  ctx.arcTo(x, y + h, x, y, r);
  ctx.arcTo(x, y, x + w, y, r);
  ctx.fill();
}

// ───────────── Interactions ─────────────
function toast(msg) {
  const t = $("toast");
  t.textContent = msg;
  t.classList.add("show");
  clearTimeout(toast._t);
  toast._t = setTimeout(() => t.classList.remove("show"), 2200);
}

document.querySelectorAll("[data-win]").forEach((b) =>
  b.addEventListener("click", () => invoke("window_action", { action: b.dataset.win })));

$("outputSelect").addEventListener("change", (e) => {
  invoke("set_output", { name: e.target.value || null });
  toast("Sortie : " + (e.target.value || "automatique"));
});

let gainTimer = null;
$("gain").addEventListener("input", (e) => {
  const db = parseFloat(e.target.value);
  setGainUi(db);
  clearTimeout(gainTimer);
  invoke("set_gain", { db, persist: false });
  gainTimer = setTimeout(() => invoke("set_gain", { db, persist: true }), 400);
});
$("gain").addEventListener("dblclick", () => { setGainUi(0); invoke("set_gain", { db: 0, persist: true }); });

$("muteSwitch").addEventListener("click", () => {
  const on = $("muteSwitch").getAttribute("aria-checked") !== "true";
  setSwitch($("muteSwitch"), on);
  invoke("set_muted", { muted: on });
});

$("autoSwitch").addEventListener("click", async () => {
  const want = $("autoSwitch").getAttribute("aria-checked") !== "true";
  try {
    const got = await invoke("set_autostart", { enabled: want });
    setSwitch($("autoSwitch"), got);
    toast(got ? "rLine se lancera avec Windows" : "Lancement automatique désactivé");
  } catch (e) { toast("Impossible : " + e); }
});

$("copyLink").addEventListener("click", async () => {
  try { await navigator.clipboard.writeText(state.snap.pairing_uri); toast("Lien d'appairage copié"); }
  catch { toast("Copie impossible"); }
});

let regenArmed = false;
$("regenKey").addEventListener("click", async () => {
  if (!regenArmed) {
    regenArmed = true;
    $("regenKey").textContent = "confirmer ?";
    setTimeout(() => { regenArmed = false; $("regenKey").textContent = "nouvelle clé"; }, 3000);
    return;
  }
  regenArmed = false;
  $("regenKey").textContent = "nouvelle clé";
  applySnapshot(await invoke("regenerate_key"));
  toast("Nouvelle clé : réappaire ton iPhone");
});

$("toggleQr").addEventListener("click", () => {
  state.qrForced = !state.qrForced;
  $("qrZone").classList.toggle("collapsed", !state.qrForced);
  $("toggleQr").textContent = state.qrForced ? "masquer le QR" : "afficher le QR";
});

$("openVb").addEventListener("click", () => invoke("open_vbcable"));
$("installVb").addEventListener("click", async () => {
  const b = $("installVb");
  b.disabled = true;
  b.textContent = "installation…";
  try {
    applySnapshot(await invoke("install_vbcable"));
    toast("VB-Cable installé : choisis « CABLE Output » comme micro dans tes apps");
  } catch (e) {
    toast("VB-Cable : " + e);
  } finally {
    b.disabled = false;
    b.textContent = "installer VB-Cable";
  }
});
$("openSound").addEventListener("click", () => invoke("open_sound_panel"));
$("disconnectBtn").addEventListener("click", () => invoke("disconnect"));

// Rafraîchit la liste des sorties quand la fenêtre reprend le focus (VB-Cable fraîchement installé…).
window.addEventListener("focus", async () => applySnapshot(await invoke("get_snapshot")));
setInterval(async () => { if (state.snap && !state.snap.vbcable) applySnapshot(await invoke("get_snapshot")); }, 5000);

// ───────────── Démarrage ─────────────
(async function init() {
  applySnapshot(await invoke("get_snapshot"));
  await listen("rline://status", (e) => applyLive(e.payload));
  await listen("rline://muted", (e) => setSwitch($("muteSwitch"), e.payload));
  requestAnimationFrame(draw);
})();

// ───────────── Backend simulé (aperçu navigateur uniquement) ─────────────
function mockInvoke(cmd, args) {
  const qr = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 21 21"><rect width="21" height="21" fill="#fff"/>' +
    Array.from({ length: 140 }, (_, i) => `<rect x="${(i * 7) % 21}" y="${(i * 3) % 21}" width="1" height="1" fill="#0B0B10"/>`).join("") + "</svg>";
  mockInvoke.s = mockInvoke.s || {
    version: "1.0.0", pc_name: "DESKTOP-RLINE", pc_id: "a1b2c3d4e5f60718",
    pairing_uri: "rline://pair?v=1&id=a1b2c3d4e5f60718", qr_svg: qr, hosts: ["192.168.1.20"],
    outputs: [{ name: "CABLE Input (VB-Audio Virtual Cable)", is_vbcable: true, is_virtual: true, is_default: false },
      { name: "Haut-parleurs (Realtek)", is_vbcable: false, is_virtual: false, is_default: true }],
    output_pref: null, vbcable: !location.hash.includes("novb"), gain_db: 0, autostart: false, muted: false, udp_ok: true,
  };
  const s = mockInvoke.s;
  if (cmd === "install_vbcable") { s.vbcable = true; return new Promise((r) => setTimeout(() => r(s), 1500)); }
  if (cmd === "set_autostart") return Promise.resolve(args.enabled);
  if (cmd === "set_muted") s.muted = args.muted;
  return Promise.resolve(s);
}
function mockListen(name, cb) {
  if (name === "rline://status") {
    let t = 0;
    setInterval(() => {
      t += 0.033;
      const on = !location.hash.includes("idle") && t > 1.5;
      const lvl = on ? Math.abs(Math.sin(t * 3.1) * Math.sin(t * 0.7)) * 0.6 + Math.random() * 0.08 : 0;
      cb({ payload: {
        conn: { connected: on, device: "iPhone de Léa", transport: location.hash.includes("usb") ? "usb" : "wifi", codec: "opus",
          latency_ms: 46 + Math.sin(t) * 3, rtt_ms: 6, buffer_ms: 22 + Math.sin(t) * 2, jitter_ms: 2.4, loss_pct: 0.1, phone_muted: false, since_s: t | 0 },
        level: lvl, muted: mockInvoke.s ? mockInvoke.s.muted : false, output_ok: true,
        output_name: "CABLE Input (VB-Audio Virtual Cable)", usb: { service: true, devices: 1, tunnel: false } } });
    }, 33);
  }
  return Promise.resolve(() => {});
}
