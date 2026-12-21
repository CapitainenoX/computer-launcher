mod auth;
mod game;
mod nbt;
mod net;
mod paths;
mod ping;
mod store;
mod sys;

use net::Progress;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_updater::UpdaterExt;

#[derive(Default)]
struct AppState {
    running: AtomicBool,
}

fn selected_account() -> Option<store::Account> {
    let s = store::settings();
    let list = store::accounts();
    s.account.and_then(|id| list.iter().find(|a| a.id == id).cloned()).or_else(|| list.first().cloned())
}

#[tauri::command]
fn state() -> Value {
    let pack: Value = serde_json::from_str(include_str!("../../modpack/modpack.json")).unwrap_or_default();
    let total = sys::total_memory_mb();
    let profiles: Vec<Value> = ["gamer", "moyen", "faible"].iter().map(|id| {
        let p = &pack["profiles"][id];
        let files = p["files"].as_array().map(|a| a.len()).unwrap_or(0);
        let mods = pack["files"].as_array().into_iter().flatten()
            .filter(|f| f["kind"] == "mod" && p["files"].as_array().is_some_and(|a| a.contains(&f["file"]))).count();
        json!({"id": id, "label": p["label"], "tagline": p["tagline"], "memory": memory_for(p["memory"].as_u64().unwrap_or(4096), total),
               "mods": mods, "packs": files - mods - usize::from(has_shader(&pack, p)), "shaders": has_shader(&pack, p)})
    }).collect();
    let recommended = if total >= 15_000 { "gamer" } else if total >= 7_500 { "moyen" } else { "faible" };
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "settings": store::settings(),
        "accounts": store::accounts(),
        "account": selected_account(),
        "premiumReady": true,
        "profiles": profiles,
        "recommended": recommended,
        "totalMemory": total,
        "dataDir": paths::root(),
        "modpackVersion": pack["version"],
        "minecraft": pack["minecraft"],
    })
}

fn has_shader(pack: &Value, p: &Value) -> bool {
    pack["files"].as_array().into_iter().flatten().any(|f| f["kind"] == "shader" && p["files"].as_array().is_some_and(|a| a.contains(&f["file"])))
}

fn memory_for(want: u64, total: u64) -> u64 { want.min(total * 55 / 100).max(1536) / 256 * 256 }

#[tauri::command]
fn save_settings(settings: store::Settings) -> Result<(), String> { store::save_settings(&settings) }

#[tauri::command]
fn login_offline(name: String) -> Result<store::Account, String> { auth::add_offline(&name) }

#[tauri::command]
async fn login_microsoft(app: AppHandle) -> Result<store::Account, String> {
    if auth::client_id().is_some() {
        return auth::microsoft_login(|url| app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())).await;
    }
    // Default flow: Microsoft's own sign-in page in a launcher window (no IPC: the label is not in any capability).
    use tauri::{WebviewUrl, WebviewWindowBuilder};
    if let Some(w) = app.get_webview_window("msa") {
        let _ = w.set_focus();
        return Err("Une fenêtre de connexion est déjà ouverte.".into());
    }
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<String, String>>();
    let tx = Arc::new(std::sync::Mutex::new(Some(tx)));
    let url: tauri::Url = auth::live_url().parse().map_err(|e: url::ParseError| e.to_string())?;
    let (tx_nav, app_nav) = (tx.clone(), app.clone());
    let win = WebviewWindowBuilder::new(&app, "msa", WebviewUrl::External(url))
        .title("Connexion Microsoft")
        .inner_size(500.0, 640.0)
        .resizable(false)
        .center()
        .on_navigation(move |u| match auth::live_code(u) {
            Some(r) => {
                if let Some(t) = tx_nav.lock().unwrap().take() { let _ = t.send(r); }
                if let Some(w) = app_nav.get_webview_window("msa") { let _ = w.close(); }
                false
            }
            None => true,
        })
        .build()
        .map_err(|e| e.to_string())?;
    let tx_close = tx.clone();
    win.on_window_event(move |e| {
        if matches!(e, tauri::WindowEvent::Destroyed) {
            if let Some(t) = tx_close.lock().unwrap().take() { let _ = t.send(Err("Connexion annulée.".into())); }
        }
    });
    let code = match tokio::time::timeout(Duration::from_secs(300), rx).await {
        Ok(Ok(r)) => r,
        _ => {
            if let Some(w) = app.get_webview_window("msa") { let _ = w.close(); }
            Err("Connexion expirée, réessaie.".into())
        }
    }?;
    auth::live_login(&code).await
}

#[tauri::command]
fn select_account(id: String) -> Result<(), String> {
    let mut s = store::settings();
    s.account = Some(id);
    store::save_settings(&s)
}

#[tauri::command]
fn logout(id: String) -> Result<(), String> { auth::remove(&id) }

/// Live status of both servers, and whether this account may see Computer SMP.
#[tauri::command]
async fn servers() -> Value {
    let acc = selected_account();
    let (g, s) = tokio::join!(ping::server(game::GAME.host, game::GAME.port), ping::server(game::SMP.host, game::SMP.port));
    let wl = match &acc {
        Some(a) if a.kind == "msa" => ping::whitelisted(game::SMP.host, game::SMP.port, &a.uuid).await,
        _ => Some(false),
    };
    json!({"game": g, "smp": s, "smpVisible": wl == Some(true), "whitelist": wl})
}

fn emit(app: &AppHandle, stage: &str, p: &Progress) {
    let _ = app.emit("progress", json!({"stage": stage, "done": p.done.load(Ordering::Relaxed), "total": p.total.load(Ordering::Relaxed)}));
}

#[tauri::command]
async fn play(app: AppHandle, server: String, profile: String, join: bool) -> Result<(), String> {
    let st = app.state::<AppState>();
    if st.running.swap(true, Ordering::SeqCst) {
        return Err("Le jeu est déjà lancé.".into());
    }
    let r = play_inner(&app, &server, &profile, join).await;
    if r.is_err() {
        app.state::<AppState>().running.store(false, Ordering::SeqCst);
    }
    r
}

async fn play_inner(app: &AppHandle, server: &str, profile: &str, join: bool) -> Result<(), String> {
    let acc = selected_account().ok_or("Connecte-toi d'abord.")?;
    let progress = Arc::new(Progress::default());
    let stage = Arc::new(std::sync::Mutex::new(String::from("Connexion")));
    let ticker = {
        let (app, p, s) = (app.clone(), progress.clone(), stage.clone());
        tokio::spawn(async move {
            loop {
                let label = s.lock().unwrap().clone();
                emit(&app, &label, &p);
                tokio::time::sleep(Duration::from_millis(120)).await;
            }
        })
    };
    let set = |s: &str| *stage.lock().unwrap() = s.to_string();
    let result = async {
        set("Connexion au compte");
        let token = auth::token_for(&acc).await?;
        let smp_visible = acc.kind == "msa" && ping::whitelisted(game::SMP.host, game::SMP.port, &acc.uuid).await == Some(true);
        if server == "smp" && !smp_visible {
            return Err("Computer SMP est réservé aux joueurs de la liste blanche.".to_string());
        }
        set("Vérification des mises à jour");
        let (pack, _) = game::modpack().await;
        let mc = pack["minecraft"].as_str().unwrap_or("26.3").to_string();
        let fabric = pack["fabric"].as_str().unwrap_or("0.20.1").to_string();
        let inst = game::install(&mc, &fabric, progress.clone(), |s| set(s)).await?;
        set("Mods et packs du profil");
        let dir = game::sync_profile(&pack, profile, server, smp_visible, progress.clone()).await?;
        let s = store::settings();
        let want = pack["profiles"][profile]["memory"].as_u64().unwrap_or(4096);
        let mem = s.memory_override.unwrap_or_else(|| memory_for(want, sys::total_memory_mb()));
        let host = if server == "smp" { game::SMP.host } else { game::GAME.host };
        let who = game::Who { name: acc.name.clone(), uuid: acc.uuid.clone(), token, premium: acc.kind == "msa" };
        let (java, args) = game::command(&inst, &dir, &who, mem, join.then_some(host));
        Ok::<_, String>((java, args, dir))
    }.await;
    ticker.abort();
    let (java, args, dir) = result?;
    let _ = app.emit("progress", json!({"stage": "Lancement", "done": 1, "total": 1}));
    spawn_game(app, java, args, dir)
}

fn spawn_game(app: &AppHandle, java: std::path::PathBuf, args: Vec<String>, dir: std::path::PathBuf) -> Result<(), String> {
    let log_path = dir.join("logs").join("launcher-output.log");
    std::fs::create_dir_all(log_path.parent().unwrap()).map_err(|e| e.to_string())?;
    let log = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;
    let mut cmd = tokio::process::Command::new(&java);
    cmd.args(&args).current_dir(&dir).stdout(log.try_clone().map_err(|e| e.to_string())?).stderr(log).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = cmd.spawn().map_err(|e| format!("Java n'a pas pu démarrer : {e}"))?;
    let started = Instant::now();
    let _ = app.emit("game", json!({"state": "started"}));
    if store::settings().close_on_launch {
        if let Some(w) = app.get_webview_window("main") { let _ = w.hide(); }
    }
    let app = app.clone();
    tokio::spawn(async move {
        let code = child.wait().await.ok().and_then(|s| s.code()).unwrap_or(-1);
        app.state::<AppState>().running.store(false, Ordering::SeqCst);
        let tail = if code != 0 {
            std::fs::read_to_string(&log_path).ok().map(|t| t.lines().rev().take(14).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"))
        } else { None };
        if let Some(w) = app.get_webview_window("main") { let _ = w.show(); let _ = w.set_focus(); }
        let _ = app.emit("game", json!({"state": "exited", "code": code, "seconds": started.elapsed().as_secs(), "log": tail}));
    });
    Ok(())
}

#[tauri::command]
async fn modpack_status() -> Value {
    let (pack, source) = game::modpack().await;
    json!({"version": pack["version"], "source": source})
}

#[tauri::command]
async fn launcher_update(app: AppHandle) -> Result<Value, String> {
    let mut b = app.updater_builder();
    if let Ok(u) = std::env::var("CL_UPDATE_URL") {
        b = b.endpoints(vec![u.parse().map_err(|e: url::ParseError| e.to_string())?]).map_err(|e| e.to_string())?;
    }
    let up = b.build().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?;
    Ok(match up {
        Some(u) => json!({"available": true, "version": u.version, "notes": u.body}),
        None => json!({"available": false}),
    })
}

#[tauri::command]
async fn launcher_install(app: AppHandle) -> Result<(), String> {
    let mut b = app.updater_builder();
    if let Ok(u) = std::env::var("CL_UPDATE_URL") {
        b = b.endpoints(vec![u.parse().map_err(|e: url::ParseError| e.to_string())?]).map_err(|e| e.to_string())?;
    }
    let up = b.build().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?.ok_or("Déjà à jour.")?;
    up.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    app.restart();
}

#[tauri::command]
fn open_folder(app: AppHandle, profile: Option<String>) -> Result<(), String> {
    let p = profile.map(|p| paths::instance(&p)).unwrap_or_else(paths::root);
    std::fs::create_dir_all(&p).map_err(|e| e.to_string())?;
    app.opener().open_path(p.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

/// Headless check used for testing: `computer-launcher.exe --selftest <profile> [seconds]`.
/// Installs everything for the profile, starts the game in menu mode with an offline test name,
/// waits until Fabric has loaded the mods and the game window is up, then closes it.
/// Writes its report to <data>/selftest-<profile>.log. Nothing is saved in the accounts.
pub fn selftest(profile: &str, seconds: u64) -> i32 {
    let rt = tokio::runtime::Runtime::new().expect("runtime");
    let log_path = paths::root().join(format!("selftest-{profile}.log"));
    let out = std::sync::Mutex::new(String::new());
    let say = |s: String| { println!("{s}"); out.lock().unwrap().push_str(&(s + "\n")); };
    let code = rt.block_on(async {
        let t0 = Instant::now();
        let progress = Arc::new(Progress::default());
        let (pack, source) = game::modpack().await;
        say(format!("modpack v{} ({source})", pack["version"]));
        let mc = pack["minecraft"].as_str().unwrap_or("26.3").to_string();
        let fabric = pack["fabric"].as_str().unwrap_or("0.20.1").to_string();
        let inst = match game::install(&mc, &fabric, progress.clone(), |s| println!("{s}")).await { Ok(i) => i, Err(e) => { say(format!("INSTALL FAILED: {e}")); return 2; } };
        say(format!("install ok in {:.1}s, downloaded {} bytes", t0.elapsed().as_secs_f32(), progress.done.load(Ordering::Relaxed)));
        let dir = match game::sync_profile(&pack, profile, "game", false, progress.clone()).await { Ok(d) => d, Err(e) => { say(format!("SYNC FAILED: {e}")); return 3; } };
        let mods = std::fs::read_dir(dir.join("mods")).map(|r| r.count()).unwrap_or(0);
        let packs = std::fs::read_dir(dir.join("resourcepacks")).map(|r| r.count()).unwrap_or(0);
        say(format!("profile {profile}: {mods} mods, {packs} resource packs in {}", dir.display()));
        let who = game::Who { name: "LauncherTest".into(), uuid: auth::offline_uuid("LauncherTest"), token: "0".into(), premium: false };
        let want = pack["profiles"][profile]["memory"].as_u64().unwrap_or(4096);
        let (java, args) = game::command(&inst, &dir, &who, memory_for(want, sys::total_memory_mb()), None);
        let log = dir.join("logs").join("selftest-output.log");
        let _ = std::fs::create_dir_all(log.parent().unwrap());
        let f = std::fs::File::create(&log).unwrap();
        let mut cmd = std::process::Command::new(&java);
        cmd.args(&args).current_dir(&dir).stdout(f.try_clone().unwrap()).stderr(f);
        let mut child = match cmd.spawn() { Ok(c) => c, Err(e) => { say(format!("JAVA FAILED: {e}")); return 4; } };
        let start = Instant::now();
        let mut seen_mods = None;
        let mut ready = false;
        while start.elapsed().as_secs() < seconds {
            std::thread::sleep(Duration::from_secs(2));
            let text = std::fs::read_to_string(&log).unwrap_or_default();
            if seen_mods.is_none() {
                seen_mods = text.lines().find(|l| l.contains("Loading") && l.contains("mods:")).map(str::to_string);
            }
            if text.contains("Sound engine started") || text.contains("Created:") && text.contains("textures/atlas") { ready = true; }
            if let Ok(Some(st)) = child.try_wait() { say(format!("GAME EXITED EARLY: {st}")); break; }
            if ready && start.elapsed().as_secs() > 8 { break; }
        }
        say(format!("fabric: {}", seen_mods.unwrap_or_else(|| "no 'Loading N mods' line".into())));
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        for l in text.lines().filter(|l| l.contains("ERROR") || l.contains("Exception") || l.contains("Iris") && l.contains("shader")).take(12) { say(format!("  log: {l}")); }
        let _ = child.kill();
        say(format!("game ready: {ready} after {}s", start.elapsed().as_secs()));
        if ready { 0 } else { 5 }
    });
    let _ = std::fs::write(&log_path, out.into_inner().unwrap());
    code
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).map(String::as_str) == Some("--selftest") {
        let profile = a.get(2).cloned().unwrap_or_else(|| "gamer".into());
        let secs = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(240);
        std::process::exit(selftest(&profile, secs));
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            state, save_settings, login_offline, login_microsoft, select_account, logout, servers, play,
            modpack_status, launcher_update, launcher_install, open_folder
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
