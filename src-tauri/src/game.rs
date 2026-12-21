//! Installs Minecraft + Fabric + Java + the profile's mods, then builds the command line and starts the game.
use crate::net::{self, Dl, Progress};
use crate::paths;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const VERSION_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const JAVA_INDEX: &str = "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";
const RESOURCES: &str = "https://resources.download.minecraft.net";
const BUNDLED_MODPACK: &str = include_str!("../../modpack/modpack.json");
const TITLE_GAME: &[u8] = include_bytes!("../../packs/computer-title-game.zip");
const TITLE_SMP: &[u8] = include_bytes!("../../packs/computer-title-smp.zip");

pub const DEFAULT_MODPACK_URL: &str = "https://raw.githubusercontent.com/CapitainenoX/computer-launcher/main/modpack/modpack.json";

pub struct Server { pub name: &'static str, pub host: &'static str, pub port: u16 }
pub const GAME: Server = Server { name: "Computer Game", host: "play.bigambition.dev", port: 25565 };
pub const SMP: Server = Server { name: "Computer SMP", host: "smp.bigambition.dev", port: 25565 };

pub fn modpack_url() -> String { std::env::var("CL_MODPACK_URL").unwrap_or_else(|_| DEFAULT_MODPACK_URL.into()) }

fn os_arch() -> &'static str {
    if cfg!(target_arch = "aarch64") { "arm64" } else if cfg!(target_arch = "x86") { "x86" } else { "x86_64" }
}

pub fn allowed(rules: Option<&Value>, features: &HashMap<&str, bool>) -> bool {
    let Some(rules) = rules.and_then(Value::as_array) else { return true };
    let mut ok = false;
    for r in rules {
        let mut m = true;
        if let Some(os) = r.get("os") {
            if let Some(n) = os["name"].as_str() { if n != "windows" { m = false; } }
            if let Some(a) = os["arch"].as_str() { if a != os_arch() { m = false; } }
        }
        if let Some(f) = r.get("features").and_then(Value::as_object) {
            for (k, v) in f {
                if features.get(k.as_str()).copied().unwrap_or(false) != v.as_bool().unwrap_or(false) { m = false; }
            }
        }
        if m { ok = r["action"] == "allow"; }
    }
    ok
}

/// "group:artifact:version[:classifier]" -> relative jar path.
pub fn maven_path(name: &str) -> Option<String> {
    let p: Vec<&str> = name.split(':').collect();
    if p.len() < 3 { return None; }
    let (g, a, v) = (p[0].replace('.', "/"), p[1], p[2]);
    let c = p.get(3).map(|c| format!("-{c}")).unwrap_or_default();
    Some(format!("{g}/{a}/{v}/{a}-{v}{c}.jar"))
}

fn lib_key(name: &str) -> String {
    let p: Vec<&str> = name.split(':').collect();
    format!("{}:{}:{}", p.first().unwrap_or(&""), p.get(1).unwrap_or(&""), p.get(3).unwrap_or(&""))
}

/// Everything needed to start the game once files are in place.
pub struct Install {
    pub java: PathBuf,
    pub classpath: Vec<PathBuf>,
    pub main_class: String,
    pub jvm: Vec<Value>,
    pub game: Vec<Value>,
    pub logging: Option<String>,
    pub asset_index: String,
    pub version_name: String,
}

/// Mojang version + Fabric profile + libraries + assets + Java runtime.
pub async fn install(mc: &str, fabric: &str, progress: Arc<Progress>, stage: impl Fn(&str)) -> Result<Install, String> {
    stage("Préparation de Minecraft");
    let vdir = paths::versions().join(mc);
    let vjson_path = vdir.join(format!("{mc}.json"));
    let vanilla = match std::fs::read(&vjson_path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
        Some(v) => v,
        None => {
            let man = net::get_json(VERSION_MANIFEST).await?;
            let entry = man["versions"].as_array().and_then(|a| a.iter().find(|v| v["id"] == mc)).ok_or(format!("Version {mc} introuvable"))?;
            net::cached_json(entry["url"].as_str().unwrap_or_default(), &vjson_path, entry["sha1"].as_str()).await?
        }
    };
    let fid = format!("fabric-loader-{fabric}-{mc}");
    let fabric_json = net::cached_json(
        &format!("https://meta.fabricmc.net/v2/versions/loader/{mc}/{fabric}/profile/json"),
        &paths::versions().join(&fid).join(format!("{fid}.json")),
        None,
    ).await?;

    let features = HashMap::new();
    let mut libs: Vec<(String, Dl)> = Vec::new();
    for l in vanilla["libraries"].as_array().into_iter().flatten() {
        if !allowed(l.get("rules"), &features) { continue; }
        let name = l["name"].as_str().unwrap_or_default();
        if name.ends_with(":natives-windows-arm64") && os_arch() != "arm64" { continue; }
        if name.ends_with(":natives-windows") && os_arch() == "arm64" { continue; }
        let a = &l["downloads"]["artifact"];
        let Some(path) = a["path"].as_str() else { continue };
        libs.push((lib_key(name), Dl { url: a["url"].as_str().unwrap_or_default().into(), path: paths::libraries().join(path), sha1: a["sha1"].as_str().map(Into::into), size: a["size"].as_u64() }));
    }
    for l in fabric_json["libraries"].as_array().into_iter().flatten() {
        let name = l["name"].as_str().unwrap_or_default();
        let Some(path) = maven_path(name) else { continue };
        let base = l["url"].as_str().unwrap_or("https://maven.fabricmc.net/");
        let key = lib_key(name);
        libs.retain(|(k, _)| *k != key);
        libs.push((key, Dl { url: format!("{}/{path}", base.trim_end_matches('/')), path: paths::libraries().join(&path), sha1: l["sha1"].as_str().map(Into::into), size: l["size"].as_u64() }));
    }

    let client = &vanilla["downloads"]["client"];
    let client_jar = vdir.join(format!("{mc}.jar"));
    let mut files: Vec<Dl> = libs.iter().map(|(_, d)| d.clone()).collect();
    files.push(Dl { url: client["url"].as_str().unwrap_or_default().into(), path: client_jar.clone(), sha1: client["sha1"].as_str().map(Into::into), size: client["size"].as_u64() });

    let ai = &vanilla["assetIndex"];
    let index_id = ai["id"].as_str().unwrap_or("legacy").to_string();
    let index = net::cached_json(ai["url"].as_str().unwrap_or_default(), &paths::assets().join("indexes").join(format!("{index_id}.json")), ai["sha1"].as_str()).await?;
    for (_, o) in index["objects"].as_object().into_iter().flatten() {
        let h = o["hash"].as_str().unwrap_or_default();
        if h.len() < 2 { continue; }
        files.push(Dl { url: format!("{RESOURCES}/{}/{h}", &h[..2]), path: paths::assets().join("objects").join(&h[..2]).join(h), sha1: Some(h.into()), size: o["size"].as_u64() });
    }

    let mut logging = None;
    let lc = &vanilla["logging"]["client"];
    if let (Some(id), Some(url), Some(arg)) = (lc["file"]["id"].as_str(), lc["file"]["url"].as_str(), lc["argument"].as_str()) {
        let p = paths::assets().join("log_configs").join(id);
        files.push(Dl { url: url.into(), path: p.clone(), sha1: lc["file"]["sha1"].as_str().map(Into::into), size: lc["file"]["size"].as_u64() });
        logging = Some(arg.replace("${path}", &p.to_string_lossy()));
    }

    let component = vanilla["javaVersion"]["component"].as_str().unwrap_or("java-runtime-epsilon").to_string();
    let java_dir = paths::runtime().join(&component);
    let java = java_dir.join("bin").join("javaw.exe");
    let marker = java_dir.join(".complete");
    if !marker.exists() {
        let idx = net::get_json(JAVA_INDEX).await?;
        let plat = if os_arch() == "arm64" { "windows-arm64" } else if os_arch() == "x86" { "windows-x86" } else { "windows-x64" };
        let rt = idx[plat][&component].get(0).ok_or(format!("Java {component} indisponible pour {plat}"))?;
        let man = net::get_json(rt["manifest"]["url"].as_str().unwrap_or_default()).await?;
        for (path, f) in man["files"].as_object().into_iter().flatten() {
            if f["type"] == "file" {
                let raw = &f["downloads"]["raw"];
                files.push(Dl { url: raw["url"].as_str().unwrap_or_default().into(), path: java_dir.join(path), sha1: raw["sha1"].as_str().map(Into::into), size: raw["size"].as_u64() });
            }
        }
    }

    stage("Téléchargement du jeu");
    net::download_all(files, progress).await?;
    if !marker.exists() && java.exists() {
        let _ = std::fs::write(&marker, b"ok");
    }

    let mut classpath: Vec<PathBuf> = libs.into_iter().map(|(_, d)| d.path).collect();
    classpath.push(client_jar);
    let mut jvm: Vec<Value> = fabric_json["arguments"]["jvm"].as_array().cloned().unwrap_or_default();
    jvm.extend(vanilla["arguments"]["jvm"].as_array().cloned().unwrap_or_default());
    let mut game = vanilla["arguments"]["game"].as_array().cloned().unwrap_or_default();
    game.extend(fabric_json["arguments"]["game"].as_array().cloned().unwrap_or_default());
    Ok(Install {
        java,
        classpath,
        main_class: fabric_json["mainClass"].as_str().unwrap_or("net.fabricmc.loader.impl.launch.knot.KnotClient").into(),
        jvm,
        game,
        logging,
        asset_index: index_id,
        version_name: fid,
    })
}

// ---------- modpack ----------

/// The newest manifest among: remote (short timeout), last cached copy, the one built into the launcher.
pub async fn modpack() -> (Value, &'static str) {
    let bundled: Value = serde_json::from_str(BUNDLED_MODPACK).expect("bundled modpack");
    let cache_path = paths::root().join("modpack.json");
    let cached: Option<Value> = std::fs::read(&cache_path).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let remote = tokio::time::timeout(std::time::Duration::from_secs(5), net::get_json(&modpack_url())).await.ok().and_then(Result::ok)
        .filter(|v| v["format"] == 1 && v["profiles"].is_object());
    let ver = |v: &Value| v["version"].as_i64().unwrap_or(0);
    let mut best = (bundled, "intégré");
    if let Some(c) = cached { if ver(&c) > ver(&best.0) { best = (c, "cache"); } }
    if let Some(r) = remote {
        if ver(&r) >= ver(&best.0) {
            let _ = net::write_atomic(&cache_path, r.to_string().as_bytes());
            best = (r, "en ligne");
        }
    }
    best
}

fn quote(v: &str) -> String { v.to_string() }

/// Puts the profile's files in its game folder; removes the ones a previous version installed and no longer lists.
pub async fn sync_profile(pack: &Value, profile: &str, server: &str, smp_visible: bool, progress: Arc<Progress>) -> Result<PathBuf, String> {
    let p = &pack["profiles"][profile];
    if !p.is_object() { return Err(format!("Profil inconnu : {profile}")); }
    let dir = paths::instance(profile);
    let wanted: Vec<&str> = p["files"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut dls = Vec::new();
    let mut managed: Vec<String> = Vec::new();
    for f in pack["files"].as_array().into_iter().flatten() {
        let file = f["file"].as_str().unwrap_or_default();
        if !wanted.contains(&file) || file.contains("..") || file.contains('/') || file.contains('\\') { continue; }
        let sub = match f["kind"].as_str() { Some("mod") => "mods", Some("shader") => "shaderpacks", _ => "resourcepacks" };
        let rel = format!("{sub}/{file}");
        dls.push(Dl { url: f["url"].as_str().unwrap_or_default().into(), path: dir.join(&rel), sha1: f["sha1"].as_str().map(Into::into), size: f["size"].as_u64() });
        managed.push(rel);
    }
    net::download_all(dls, progress).await?;

    for (name, data) in [("computer-title-game.zip", TITLE_GAME), ("computer-title-smp.zip", TITLE_SMP)] {
        let path = dir.join("resourcepacks").join(name);
        if std::fs::read(&path).map(|b| b != data).unwrap_or(true) { net::write_atomic(&path, data)?; }
        managed.push(format!("resourcepacks/{name}"));
    }

    let state_path = dir.join(".managed.json");
    let old: Value = std::fs::read(&state_path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    for f in old["files"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !managed.iter().any(|m| m == f) && !f.contains("..") {
            let _ = std::fs::remove_file(dir.join(f));
        }
    }
    let pack_changed = old["version"] != pack["version"];

    for c in p["configs"].as_array().into_iter().flatten() {
        let rel = c["path"].as_str().unwrap_or_default();
        if !rel.starts_with("config/") || rel.contains("..") { continue; }
        let path = dir.join(rel);
        if c["force"] == true && pack_changed || !path.exists() {
            net::write_atomic(&path, c["content"].as_str().unwrap_or_default().as_bytes())?;
        }
    }

    let title = format!("file/computer-title-{}.zip", if server == "smp" { "smp" } else { "game" });
    let opts_path = dir.join("options.txt");
    let profile_packs: Vec<String> = p["resourcePacks"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
    let mut lines: Vec<String> = Vec::new();
    let mut packs: Vec<String> = profile_packs.clone();
    if let Ok(t) = std::fs::read_to_string(&opts_path) {
        for l in t.lines() {
            if let Some(v) = l.strip_prefix("resourcePacks:") {
                if !pack_changed { packs = serde_json::from_str(v).unwrap_or(profile_packs.clone()); }
            } else if !(pack_changed && p["options"].get(l.split(':').next().unwrap_or_default()).is_some() && is_profile_key(l)) {
                lines.push(l.to_string());
            }
        }
        if pack_changed {
            for k in ["renderDistance", "simulationDistance", "particles", "biomeBlendRadius", "entityShadows", "renderClouds", "mipmapLevels", "cutoutLeaves", "entityDistanceScaling", "weatherRadius", "menuBackgroundBlurriness", "improvedTransparency", "vignette"] {
                if let Some(v) = p["options"][k].as_str() { lines.push(format!("{k}:{}", quote(v))); }
            }
        }
    } else {
        for (k, v) in p["options"].as_object().into_iter().flatten() {
            if let Some(v) = v.as_str() { lines.push(format!("{k}:{v}")); }
        }
    }
    packs.retain(|x| !x.starts_with("file/computer-title-"));
    packs.push(title);
    lines.retain(|l| !l.starts_with("resourcePacks:") && !l.starts_with("incompatibleResourcePacks:"));
    lines.push(format!("resourcePacks:{}", serde_json::to_string(&packs).unwrap()));
    lines.push("incompatibleResourcePacks:[]".into());
    net::write_atomic(&opts_path, (lines.join("\n") + "\n").as_bytes())?;

    let mut ours = vec![(GAME.name, GAME.host)];
    if smp_visible { ours.insert(if server == "smp" { 0 } else { 1 }, (SMP.name, SMP.host)); }
    let drop: Vec<&str> = if smp_visible { vec![] } else { vec![SMP.host] };
    let dat = dir.join("servers.dat");
    let merged = crate::nbt::merge_servers(std::fs::read(&dat).ok().as_deref(), &ours, &drop);
    net::write_atomic(&dat, &merged)?;

    net::write_atomic(&state_path, serde_json::json!({"version": pack["version"], "files": managed}).to_string().as_bytes())?;
    Ok(dir)
}

fn is_profile_key(l: &str) -> bool {
    matches!(l.split(':').next().unwrap_or_default(), "renderDistance" | "simulationDistance" | "particles" | "biomeBlendRadius" | "entityShadows" | "renderClouds" | "mipmapLevels" | "cutoutLeaves" | "entityDistanceScaling" | "weatherRadius" | "menuBackgroundBlurriness" | "improvedTransparency" | "vignette")
}

// ---------- launch ----------

pub struct Who { pub name: String, pub uuid: String, pub token: String, pub premium: bool }

pub fn command(inst: &Install, game_dir: &Path, who: &Who, memory_mb: u64, join: Option<&str>) -> (PathBuf, Vec<String>) {
    let natives = game_dir.join("natives");
    let sep = ";";
    let cp = inst.classpath.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>().join(sep);
    let mut vars: HashMap<&str, String> = HashMap::new();
    vars.insert("auth_player_name", who.name.clone());
    vars.insert("version_name", inst.version_name.clone());
    vars.insert("game_directory", game_dir.to_string_lossy().into());
    vars.insert("assets_root", paths::assets().to_string_lossy().into());
    vars.insert("assets_index_name", inst.asset_index.clone());
    vars.insert("auth_uuid", who.uuid.clone());
    vars.insert("auth_access_token", who.token.clone());
    vars.insert("clientid", String::new());
    vars.insert("auth_xuid", "0".into());
    vars.insert("user_type", if who.premium { "msa".into() } else { "legacy".into() });
    vars.insert("version_type", "release".into());
    vars.insert("natives_directory", natives.to_string_lossy().into());
    vars.insert("launcher_name", "computer-launcher".into());
    vars.insert("launcher_version", env!("CARGO_PKG_VERSION").into());
    vars.insert("classpath", cp);
    vars.insert("quickPlayMultiplayer", join.unwrap_or_default().into());
    let mut features: HashMap<&str, bool> = HashMap::new();
    features.insert("is_quick_play_multiplayer", join.is_some());

    let subst = |s: &str| {
        let mut out = s.to_string();
        for (k, v) in &vars { out = out.replace(&format!("${{{k}}}"), v); }
        out
    };
    let expand = |list: &[Value], out: &mut Vec<String>| {
        for a in list {
            match a {
                Value::String(s) => out.push(subst(s)),
                Value::Object(o) => {
                    if !allowed(o.get("rules"), &features) { continue; }
                    match &o["value"] {
                        Value::String(s) => out.push(subst(s)),
                        Value::Array(v) => out.extend(v.iter().filter_map(Value::as_str).map(subst)),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    };
    let mut args = vec![
        format!("-Xmx{memory_mb}M"),
        format!("-Xms{}M", (memory_mb / 2).max(512)),
        "-XX:+UseG1GC".into(), "-XX:+UnlockExperimentalVMOptions".into(), "-XX:G1NewSizePercent=20".into(),
        "-XX:G1ReservePercent=20".into(), "-XX:MaxGCPauseMillis=50".into(), "-XX:G1HeapRegionSize=32M".into(),
    ];
    if let Some(l) = &inst.logging { args.push(l.clone()); }
    expand(&inst.jvm, &mut args);
    args.push(inst.main_class.clone());
    expand(&inst.game, &mut args);
    (inst.java.clone(), args)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maven() {
        assert_eq!(maven_path("net.fabricmc:fabric-loader:0.20.1").unwrap(), "net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar");
        assert_eq!(maven_path("org.lwjgl:lwjgl:3.4.3:natives-windows").unwrap(), "org/lwjgl/lwjgl/3.4.3/lwjgl-3.4.3-natives-windows.jar");
    }
    #[test]
    fn rules() {
        let f = HashMap::new();
        let osx: Value = serde_json::json!([{"action": "allow", "os": {"name": "osx"}}]);
        let win: Value = serde_json::json!([{"action": "allow", "os": {"name": "windows"}}]);
        assert!(!allowed(Some(&osx), &f));
        assert!(allowed(Some(&win), &f));
        let mut q = HashMap::new();
        q.insert("is_quick_play_multiplayer", true);
        let feat: Value = serde_json::json!([{"action": "allow", "features": {"is_quick_play_multiplayer": true}}]);
        assert!(allowed(Some(&feat), &q));
        assert!(!allowed(Some(&feat), &f));
    }
}

#[cfg(test)]
mod update_tests {
    /// Needs a local server with a modpack.json of version 2:
    /// CL_MODPACK_URL=http://127.0.0.1:8765/modpack.json CL_HOME=<temp> cargo test -- --ignored newer_remote
    #[tokio::test]
    #[ignore]
    async fn newer_remote_modpack_wins() {
        let (pack, source) = super::modpack().await;
        assert_eq!(pack["version"], 2);
        assert_eq!(source, "en ligne");
    }
}
