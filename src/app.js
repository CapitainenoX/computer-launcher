// Computer Launcher UI. Plain JS: no framework, so it starts instantly.
const T = window.__TAURI__;
const invoke = T.core.invoke;
const listen = T.event.listen;
const win = T.window.getCurrentWindow();
const $ = (s) => document.querySelector(s);
const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;

// ---------- native feel ----------
// The whole interface is drawn for 1180x720 and scaled to the window: it always fits, nothing ever scrolls.
const BASE_W = 1180, BASE_H = 720;
function fit() {
  const z = Math.max(0.7, Math.min(1.8, Math.min(innerWidth / BASE_W, innerHeight / BASE_H)));
  document.documentElement.style.zoom = z.toFixed(4);
}
addEventListener("resize", fit);
fit();
// No browser behaviour: context menu, reload, find, print, zoom, devtools, page scroll, image drag.
addEventListener("contextmenu", (e) => { if (!(e.target instanceof HTMLInputElement)) e.preventDefault(); });
addEventListener("keydown", (e) => {
  const k = e.key.toLowerCase();
  const ctrl = e.ctrlKey || e.metaKey;
  if (["f3", "f5", "f7", "f12", "browserback", "browserforward"].includes(k)) e.preventDefault();
  if (ctrl && ["r", "f", "g", "p", "u", "j", "s", "o", "n", "h", "+", "-", "=", "0", "i"].includes(k)) e.preventDefault();
  if (e.altKey && (k === "arrowleft" || k === "arrowright")) e.preventDefault();
}, true);
addEventListener("wheel", (e) => { if (e.ctrlKey) e.preventDefault(); }, { passive: false });
addEventListener("dragstart", (e) => e.preventDefault());
addEventListener("scroll", () => { if (scrollX || scrollY) scrollTo(0, 0); }, true);
addEventListener("selectstart", (e) => { if (!(e.target instanceof HTMLInputElement)) e.preventDefault(); });

const SERVERS = {
  game: { name: "Computer Game", host: "play.bigambition.dev", art: "assets/logo-game.png", banner: "assets/banner-game.png", icon: "assets/icons/sword.png" },
  smp: { name: "Computer SMP", host: "smp.bigambition.dev", art: "assets/logo-smp.png", banner: "assets/banner-smp.png", icon: "assets/icons/hat.png" },
};
const BARS = { gamer: "bars3", moyen: "bars2", faible: "bars1" };

let S = null;          // state from the backend
let status = null;     // last servers() answer
let busy = false;

// ---------- helpers ----------
function toast(msg, kind = "", detail = "") {
  const t = document.createElement("div");
  t.className = `toast ${kind}`;
  t.textContent = msg;
  if (detail) { const p = document.createElement("pre"); p.textContent = detail; t.append(p); }
  $("#toasts").append(t);
  setTimeout(() => { t.classList.add("out"); setTimeout(() => t.remove(), 320); }, detail ? 12000 : 4200);
}
function show(id) {
  const go = () => {
    document.querySelectorAll(".screen").forEach((s) => s.classList.toggle("on", s.id === id));
    numberReveals(`#${id}`);
  };
  if (document.startViewTransition && !reduce) document.startViewTransition(go); else go();
}
function numberReveals(scope) {
  // Restart the entrance animation of each element of the screen.
  document.querySelectorAll(`${scope} .reveal`).forEach((el) => { el.style.animation = "none"; el.offsetHeight; el.style.animation = ""; });
}
function bytes(n) { return n > 1e9 ? (n / 1e9).toFixed(2) + " Go" : n > 1e6 ? (n / 1e6).toFixed(1) + " Mo" : Math.round(n / 1e3) + " Ko"; }
function gb(mb) { return (mb / 1024).toFixed(mb % 1024 ? 1 : 0) + " Go"; }
async function save() { try { await invoke("save_settings", { settings: S.settings }); } catch (e) { toast(String(e), "err"); } }

/** Draws a player head: the skin's face + hat layer, or the offline pixel head. */
function drawHead(canvas, acc) {
  const c = canvas.getContext("2d");
  c.imageSmoothingEnabled = false;
  c.clearRect(0, 0, canvas.width, canvas.height);
  const img = new Image();
  if (acc && acc.skin) {
    img.crossOrigin = "anonymous";
    img.onload = () => { const w = canvas.width; c.drawImage(img, 8, 8, 8, 8, 0, 0, w, w); c.drawImage(img, 40, 8, 8, 8, 0, 0, w, w); };
    img.onerror = () => { img.onerror = null; img.src = "assets/icons/head1.png"; img.onload = () => c.drawImage(img, 0, 0, canvas.width, canvas.height); };
    img.src = acc.skin.replace(/^http:\/\//, "https://"); // accounts saved before the https fix
  } else {
    img.onload = () => { c.imageSmoothingEnabled = true; c.drawImage(img, 0, 0, canvas.width, canvas.height); };
    img.src = "assets/icons/head1.png";
  }
}

// ---------- background: drifting pixels ----------
(function field() {
  const cv = $("#field"), cx = cv.getContext("2d");
  let W, H, px = [], mx = 0, my = 0, raf = 0;
  const resize = () => {
    W = cv.width = innerWidth; H = cv.height = innerHeight;
    px = Array.from({ length: Math.round(W * H / 9000) }, () => ({ x: Math.random() * W, y: Math.random() * H, s: [2, 3, 4][Math.random() * 3 | 0], v: .08 + Math.random() * .3, z: .3 + Math.random() * .9, a: Math.random() }));
  };
  addEventListener("resize", resize); resize();
  addEventListener("pointermove", (e) => { mx = e.clientX / W - .5; my = e.clientY / H - .5; });
  const draw = () => {
    cx.clearRect(0, 0, W, H);
    // grid
    cx.fillStyle = "rgba(255,255,255,.022)";
    for (let x = 0; x < W; x += 40) cx.fillRect(x, 0, 1, H);
    for (let y = 0; y < H; y += 40) cx.fillRect(0, y, W, 1);
    for (const p of px) {
      p.y -= p.v * p.z; p.a += .006;
      if (p.y < -6) { p.y = H + 6; p.x = Math.random() * W; }
      const tw = .35 + .65 * Math.abs(Math.sin(p.a));
      cx.fillStyle = p.s === 4 ? `rgba(255,255,255,${.3 * tw * p.z})` : `rgba(200,200,200,${.14 * tw * p.z})`;
      cx.fillRect(Math.round(p.x - mx * 30 * p.z), Math.round(p.y - my * 20 * p.z), p.s, p.s);
    }
    raf = requestAnimationFrame(draw);
  };
  if (!reduce) draw(); else { draw(); cancelAnimationFrame(raf); }
  document.addEventListener("visibilitychange", () => { cancelAnimationFrame(raf); if (!document.hidden && !reduce) draw(); });
})();

// ---------- window controls ----------
$("#w-min").onclick = () => win.minimize();
$("#w-close").onclick = () => win.close();

// ---------- boot ----------
async function boot() {
  const text = "> computer_launcher --start";
  const el = $("#boot-text");
  const typing = (async () => {
    for (let i = 1; i <= text.length && !reduce; i++) { el.textContent = text.slice(0, i); await new Promise((r) => setTimeout(r, 16)); }
    el.textContent = text;
  })();
  const [state] = await Promise.all([invoke("state"), typing, new Promise((r) => setTimeout(r, reduce ? 0 : 650))]);
  S = state;
  $("#boot").classList.add("out");
  await new Promise((r) => setTimeout(r, reduce ? 0 : 380));
  $("#boot").classList.remove("on", "out");
  if (S.account) enterHome(); else enterLogin();
}

// ---------- login ----------
function enterLogin() {
  const ms = $("#ms");
  ms.disabled = !S.premiumReady;
  $("#ms-note").textContent = S.premiumReady ? "" : "Pas encore disponible : l'application Microsoft du launcher n'est pas configurée.";
  const known = $("#known");
  known.innerHTML = "";
  for (const a of S.accounts) {
    const b = document.createElement("button");
    b.className = "chip";
    const cv = document.createElement("canvas"); cv.width = cv.height = 24; drawHead(cv, a);
    const t = document.createElement("span"); t.textContent = a.name;
    b.append(cv, t);
    b.onclick = async () => { await invoke("select_account", { id: a.id }); S = await invoke("state"); enterHome(); };
    known.append(b);
  }
  $("#login-back").hidden = !S.account;
  show("login");
  setTimeout(() => $("#off-name").focus(), 400);
}
$("#login-back").onclick = () => enterHome();
$("#ms").onclick = async () => {
  const ms = $("#ms");
  ms.disabled = true;
  $("#ms-note").textContent = "Connecte-toi dans la fenêtre Microsoft…";
  try {
    await invoke("login_microsoft");
    S = await invoke("state");
    toast(`Connecté : ${S.account.name}`, "ok");
    enterHome();
  } catch (e) { $("#ms-note").textContent = String(e); }
  ms.disabled = !S.premiumReady;
};
$("#off").onsubmit = async (e) => {
  e.preventDefault();
  const inp = $("#off-name");
  try {
    await invoke("login_offline", { name: inp.value });
    S = await invoke("state");
    enterHome();
  } catch (err) {
    inp.classList.remove("bad"); inp.offsetHeight; inp.classList.add("bad");
    toast(String(err), "err");
  }
};
$("#off-name").addEventListener("input", (e) => { e.target.value = e.target.value.replace(/[^A-Za-z0-9_]/g, ""); });

// ---------- home ----------
function enterHome() {
  const a = S.account;
  $("#me-name").textContent = a.name;
  const k = $("#me-kind");
  k.textContent = a.kind === "msa" ? "Premium · Microsoft" : "Pseudo · hors ligne";
  k.className = a.kind === "msa" ? "premium" : "";
  drawHead($("#me-head"), a);
  $("#ver").textContent = `v${S.version} · MC ${S.minecraft}`;
  if (!S.settings.profile) S.settings.profile = S.recommended;
  renderProfiles();
  setMode(S.settings.mode || "join", false);
  renderTabs();
  selectServer(S.settings.server === "smp" ? "smp" : "game", false);
  show("home");
  refreshServers();
}
$("#me").onclick = () => enterLogin();

function renderProfiles() {
  const box = $("#profiles");
  box.innerHTML = "";
  for (const p of S.profiles) {
    const b = document.createElement("button");
    b.className = "prof reveal";
    b.setAttribute("role", "radio");
    b.setAttribute("aria-label", `${p.label}, ${gb(p.memory)}`);
    b.dataset.id = p.id;
    const detail = `${p.mods} mods · ${p.packs} packs${p.shaders ? " · shaders" : ""}`;
    b.innerHTML = `<img src="assets/icons/${BARS[p.id]}.png" alt=""><b></b><span class="ram mono"></span><small></small>`;
    b.querySelector("b").textContent = p.label;
    b.querySelector(".ram").textContent = gb(p.memory);
    b.querySelector("small").textContent = `${p.tagline} ${detail}`;
    if (p.id === S.recommended) { const t = document.createElement("span"); t.className = "tag pix"; t.textContent = "conseillé"; b.append(t); }
    b.onclick = () => { S.settings.profile = p.id; markProfile(); save(); updateRam(); };
    box.append(b);
  }
  markProfile();
}
function markProfile() {
  document.querySelectorAll(".prof").forEach((b) => b.setAttribute("aria-checked", String(b.dataset.id === S.settings.profile)));
}

function setMode(m, persist = true) {
  S.settings.mode = m;
  $(".seg").dataset.v = m;
  document.querySelectorAll(".seg button").forEach((b) => b.setAttribute("aria-checked", String(b.dataset.mode === m)));
  $("#play-sub").textContent = m === "join" ? "Le jeu se connecte directement au serveur." : "Le jeu s'ouvre sur le menu, serveurs déjà ajoutés.";
  if (persist) save();
}
document.querySelectorAll(".seg button").forEach((b) => (b.onclick = () => setMode(b.dataset.mode)));

function smpVisible() { return !!(status && status.smpVisible); }
function renderTabs() {
  const nav = $("#tabs");
  const had = nav.querySelector('[data-id="smp"]');
  nav.innerHTML = "";
  for (const id of ["game", "smp"]) {
    if (id === "smp" && !smpVisible()) continue;
    const s = SERVERS[id];
    const t = document.createElement("button");
    t.className = "tab" + (id === "smp" && !had ? " new" : "");
    t.dataset.id = id;
    t.setAttribute("role", "tab");
    t.innerHTML = `<img src="${s.icon}" alt=""><span class="pix"></span>`;
    t.querySelector("span").textContent = s.name;
    t.onclick = () => selectServer(id);
    nav.append(t);
  }
  if (S.settings.server === "smp" && !smpVisible()) selectServer("game", false);
  markTab();
}
function markTab() { document.querySelectorAll(".tab").forEach((t) => t.setAttribute("aria-selected", String(t.dataset.id === S.settings.server))); }

function selectServer(id, persist = true) {
  const changed = S.settings.server !== id;
  S.settings.server = id;
  const s = SERVERS[id];
  const art = $("#art"), banner = $("#banner");
  art.src = s.art; banner.src = s.banner; banner.alt = s.name;
  if (changed && !reduce) { for (const el of [art, banner]) { el.classList.remove("swap"); el.offsetHeight; el.classList.add("swap"); } }
  $("#st-host").textContent = s.host;
  markTab();
  paintStatus();
  if (persist) save();
}

function paintStatus() {
  const st = status && status[S.settings.server];
  const dot = $("#dot");
  if (!st) { $("#st-state").textContent = "…"; dot.className = "dot"; return; }
  dot.className = "dot " + (st.online ? "ok" : "off");
  $("#st-state").textContent = st.online ? "En ligne" : (st.version || "Hors ligne");
  $("#st-players").textContent = st.online ? `${st.players} / ${st.max}` : "–";
  $("#st-ping").textContent = st.online ? `${st.ping} ms` : "–";
  $("#st-bars").src = `assets/icons/${st.ping < 80 ? "bars3" : st.ping < 180 ? "bars2" : "bars1"}.png`;
  $("#motd").textContent = st.motd || (st.online ? "" : "Le serveur ne répond pas pour le moment.");
}

async function refreshServers() {
  try {
    status = await invoke("servers");
    renderTabs();
    paintStatus();
  } catch (e) { /* offline: keep last */ }
}
setInterval(() => { if (!document.hidden && $("#home").classList.contains("on") && !busy) refreshServers(); }, 20000);

// Logo tilt that follows the pointer.
$(".stage").addEventListener("pointermove", (e) => {
  if (reduce) return;
  const r = $(".art-wrap").getBoundingClientRect();
  const x = (e.clientX - r.left) / r.width - .5, y = (e.clientY - r.top) / r.height - .5;
  $("#art").style.transform = `rotateY(${x * 14}deg) rotateX(${-y * 12}deg) translateZ(10px)`;
});
$(".stage").addEventListener("pointerleave", () => { $("#art").style.transform = ""; });

// ---------- play ----------
function setBusy(on, label = "Jouer") {
  busy = on;
  const p = $("#play");
  p.disabled = on;
  p.classList.toggle("busy", on);
  $("#play-txt").textContent = label;
  $("#progress").classList.toggle("on", on);
}
listen("progress", (e) => {
  const { stage, done, total } = e.payload;
  $("#pg-stage").textContent = stage;
  const fill = $("#pg-fill");
  if (total > 0 && done < total) {
    fill.classList.remove("indet");
    fill.style.width = Math.min(100, (done / total) * 100).toFixed(1) + "%";
    $("#pg-num").textContent = `${bytes(done)} / ${bytes(total)}`;
  } else if (total > 0) {
    fill.classList.remove("indet"); fill.style.width = "100%"; $("#pg-num").textContent = "";
  } else {
    fill.classList.add("indet"); $("#pg-num").textContent = "";
  }
});
listen("game", (e) => {
  const g = e.payload;
  if (g.state === "started") {
    setBusy(true, "En jeu");
    $("#pg-stage").textContent = "Minecraft est lancé";
  } else if (g.state === "exited") {
    setBusy(false);
    if (g.code !== 0 && g.seconds < 60) toast("Minecraft s'est arrêté au démarrage.", "err", g.log || "");
    refreshServers();
  }
});
$("#play").onclick = async () => {
  if (busy) return;
  setBusy(true, "Lancement");
  $("#pg-fill").classList.add("indet");
  $("#pg-stage").textContent = "Préparation";
  try {
    await invoke("play", { server: S.settings.server, profile: S.settings.profile, join: S.settings.mode === "join" });
  } catch (e) {
    setBusy(false);
    toast(String(e), "err");
  }
};

// ---------- settings ----------
function openSettings(on) {
  $("#settings").classList.toggle("on", on);
  $("#scrim").classList.toggle("on", on);
  $("#settings").setAttribute("aria-hidden", String(!on));
  if (on) {
    updateRam();
    $("#close-launch").checked = S.settings.closeOnLaunch;
    $("#data-dir").textContent = S.dataDir;
  }
}
function profileMemory() { return (S.profiles.find((p) => p.id === S.settings.profile) || S.profiles[0]).memory; }
function updateRam() {
  const r = $("#ram");
  r.max = Math.max(2048, Math.floor(S.totalMemory * 0.75 / 256) * 256);
  const v = S.settings.memoryOverride || profileMemory();
  r.value = v;
  $("#ram-val").textContent = gb(v) + (S.settings.memoryOverride ? "" : " · auto");
}
$("#open-settings").onclick = () => openSettings(true);
$("#close-settings").onclick = $("#scrim").onclick = () => openSettings(false);
addEventListener("keydown", (e) => { if (e.key === "Escape") openSettings(false); });
$("#ram").oninput = (e) => { S.settings.memoryOverride = +e.target.value; $("#ram-val").textContent = gb(+e.target.value); };
$("#ram").onchange = save;
$("#ram-auto").onclick = () => { S.settings.memoryOverride = null; updateRam(); save(); };
$("#close-launch").onchange = (e) => { S.settings.closeOnLaunch = e.target.checked; save(); };
$("#open-dir").onclick = () => invoke("open_folder", { profile: S.settings.profile }).catch((e) => toast(String(e), "err"));
$("#logout").onclick = async () => {
  await invoke("logout", { id: S.account.id });
  S = await invoke("state");
  openSettings(false);
  status = null;
  if (S.account) enterHome(); else enterLogin();
};
async function checkUpdates(silent) {
  const txt = $("#up-txt");
  if (!silent) txt.textContent = "Vérification…";
  const [launcher, pack] = await Promise.allSettled([invoke("launcher_update"), invoke("modpack_status")]);
  const parts = [];
  if (launcher.status === "fulfilled") {
    const l = launcher.value;
    parts.push(l.available ? `Launcher : version ${l.version} disponible.` : "Launcher à jour.");
    $("#install-up").hidden = !l.available;
    if (l.available && silent) toast(`Nouvelle version du launcher : ${l.version}. Réglages → Installer.`, "ok");
  } else parts.push(`Launcher : vérification impossible (${launcher.reason}).`);
  if (pack.status === "fulfilled") parts.push(`Mods : version ${pack.value.version} (${pack.value.source}). Appliquée au prochain lancement.`);
  txt.textContent = parts.join(" ");
}
$("#check-up").onclick = () => checkUpdates(false);
$("#install-up").onclick = async () => {
  $("#up-txt").textContent = "Téléchargement de la mise à jour…";
  try { await invoke("launcher_install"); } catch (e) { $("#up-txt").textContent = String(e); }
};

boot().then(() => setTimeout(() => checkUpdates(true), 2500)).catch((e) => toast(String(e), "err"));
