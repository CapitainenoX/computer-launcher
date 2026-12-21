//! Sign-in: Microsoft (premium) or an offline name.
//! Default premium flow, as in open-source launchers (e.g. RaphiMC/MinecraftAuth): login.live.com with the public
//! client id of the official launcher, shown in a launcher window; no Azure registration needed.
//! With an own Azure app id (launcher.json \"msClientId\"), the browser + PKCE + loopback flow is used instead.
//! Premium chain: Microsoft OAuth -> Xbox Live -> XSTS -> Minecraft services -> profile.
use crate::net::client;
use crate::store::{self, Account, Secret};
use base64::Engine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const AUTHORIZE: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
const TOKEN: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const SCOPE: &str = "XboxLive.signin offline_access";
pub const LIVE_CLIENT: &str = "00000000402b5328";
pub const LIVE_REDIRECT: &str = "https://login.live.com/oauth20_desktop.srf";
const LIVE_SCOPE: &str = "service::user.auth.xboxlive.com::MBI_SSL";
const LIVE_TOKEN: &str = "https://login.live.com/oauth20_token.srf";

/// Sign-in page of the default flow.
pub fn live_url() -> String {
    let mut u = url::Url::parse("https://login.live.com/oauth20_authorize.srf").unwrap();
    u.query_pairs_mut()
        .append_pair("client_id", LIVE_CLIENT)
        .append_pair("response_type", "code")
        .append_pair("scope", LIVE_SCOPE)
        .append_pair("redirect_uri", LIVE_REDIRECT)
        .append_pair("prompt", "select_account");
    u.into()
}

/// Code (or error) carried by the redirect of the default flow.
pub fn live_code(u: &url::Url) -> Option<Result<String, String>> {
    if !u.as_str().starts_with(LIVE_REDIRECT) { return None; }
    let get = |k: &str| u.query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.to_string());
    Some(match get("code") {
        Some(c) => Ok(c),
        None => Err(get("error_description").unwrap_or_else(|| "Connexion annulée.".into())),
    })
}

/// Exchanges the code of the default flow and finishes the sign-in.
pub async fn live_login(code: &str) -> Result<Account, String> {
    let tok = token_request(LIVE_TOKEN, &[("client_id", LIVE_CLIENT), ("code", code), ("grant_type", "authorization_code"), ("redirect_uri", LIVE_REDIRECT), ("scope", LIVE_SCOPE)]).await?;
    finish(tok, true).await
}

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() }

/// Azure application id: `launcher.json` ("msClientId") next to the data, else the one built in.
pub fn client_id() -> Option<String> {
    let file = std::fs::read(crate::paths::root().join("launcher.json")).ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v["msClientId"].as_str().map(str::to_string))
        .filter(|s| !s.trim().is_empty());
    file.or_else(|| option_env!("CL_MS_CLIENT_ID").map(str::to_string)).filter(|s| !s.is_empty())
}

/// UUID v3 of "OfflinePlayer:<name>", exactly like a vanilla server in offline mode.
pub fn offline_uuid(name: &str) -> String {
    use md5::Digest as _;
    let mut b: [u8; 16] = md5::Md5::digest(format!("OfflinePlayer:{name}").as_bytes()).into();
    b[6] = (b[6] & 0x0f) | 0x30;
    b[8] = (b[8] & 0x3f) | 0x80;
    crate::net::hex(&b)
}

pub fn valid_name(name: &str) -> bool {
    (3..=16).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn add_offline(name: &str) -> Result<Account, String> {
    let name = name.trim();
    if !valid_name(name) {
        return Err("Pseudo invalide : 3 à 16 caractères, lettres, chiffres ou _.".into());
    }
    let uuid = offline_uuid(name);
    let acc = Account { id: format!("offline-{uuid}"), name: name.into(), uuid, kind: "offline".into(), skin: None };
    upsert(acc.clone())?;
    Ok(acc)
}

fn upsert(acc: Account) -> Result<(), String> {
    let mut list = store::accounts();
    list.retain(|a| a.id != acc.id);
    list.insert(0, acc.clone());
    store::save_accounts(&list)?;
    let mut s = store::settings();
    s.account = Some(acc.id);
    store::save_settings(&s)
}

pub fn remove(id: &str) -> Result<(), String> {
    let mut list = store::accounts();
    list.retain(|a| a.id != id);
    store::save_accounts(&list)?;
    let mut sec = store::secrets();
    if sec.remove(id).is_some() {
        store::save_secrets(&sec)?;
    }
    let mut s = store::settings();
    if s.account.as_deref() == Some(id) {
        s.account = list.first().map(|a| a.id.clone());
        store::save_settings(&s)?;
    }
    Ok(())
}

fn b64(b: &[u8]) -> String { base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b) }

/// Opens the browser, waits for the redirect on 127.0.0.1, and returns the signed-in account.
pub async fn microsoft_login(open: impl Fn(&str) -> Result<(), String>) -> Result<Account, String> {
    let cid = client_id().ok_or("Connexion premium pas encore configurée (identifiant d'application Microsoft manquant).")?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://localhost:{port}");
    let verifier = b64(&rand::random::<[u8; 32]>());
    let challenge = b64(&Sha256::digest(verifier.as_bytes()));
    let state = b64(&rand::random::<[u8; 16]>());
    let mut url = url::Url::parse(AUTHORIZE).unwrap();
    url.query_pairs_mut()
        .append_pair("client_id", &cid)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", &redirect)
        .append_pair("scope", SCOPE)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state)
        .append_pair("prompt", "select_account");
    open(url.as_str())?;

    let code = tokio::time::timeout(Duration::from_secs(300), async {
        loop {
            let (mut sock, _) = listener.accept().await.map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 8192];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
            let q = url::Url::parse(&format!("http://localhost{path}")).ok();
            let get = |k: &str| q.as_ref().and_then(|u| u.query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.to_string()));
            if get("code").is_none() && get("error").is_none() {
                let _ = sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").await;
                continue;
            }
            let ok = get("code").is_some() && get("state").as_deref() == Some(state.as_str());
            let page = page(ok);
            let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len()).as_bytes()).await;
            return if ok { Ok(get("code").unwrap()) } else { Err(get("error_description").unwrap_or_else(|| "Connexion annulée.".into())) };
        }
    })
    .await
    .map_err(|_| "Temps écoulé : la connexion Microsoft n'a pas été terminée.".to_string())??;

    let tok = token_request(TOKEN, &[("client_id", &cid), ("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", &redirect), ("code_verifier", &verifier), ("scope", SCOPE)]).await?;
    finish(tok, false).await
}

fn page(ok: bool) -> String {
    let (t, m) = if ok { ("Connecté", "Tu peux fermer cet onglet et revenir au launcher.") } else { ("Échec", "La connexion a été annulée. Reviens au launcher pour réessayer.") };
    format!("<!doctype html><meta charset=utf-8><title>Computer Launcher</title><body style=\"margin:0;height:100vh;display:grid;place-items:center;background:#080808;color:#fff;font:16px system-ui\"><div style=\"text-align:center\"><div style=\"font-size:28px;font-weight:800;color:#ffffff;letter-spacing:.08em\">{t}</div><p style=\"color:#8c8c8c\">{m}</p></div></body>")
}

async fn token_request(endpoint: &str, params: &[(&str, &str)]) -> Result<Value, String> {
    let r = client().post(endpoint).form(params).send().await.map_err(|e| e.to_string())?;
    let v: Value = r.json().await.map_err(|e| e.to_string())?;
    if v["access_token"].is_string() { Ok(v) } else { Err(format!("Microsoft : {}", v["error_description"].as_str().unwrap_or("refus"))) }
}

async fn post_json(url: &str, body: Value) -> Result<Value, String> {
    let r = client().post(url).header("Accept", "application/json").json(&body).send().await.map_err(|e| e.to_string())?;
    let status = r.status();
    let v: Value = r.json().await.unwrap_or(Value::Null);
    if status.is_success() { Ok(v) } else { Err(xbox_error(&v, status.as_u16())) }
}

fn xbox_error(v: &Value, status: u16) -> String {
    match v["XErr"].as_u64() {
        Some(2148916233) => "Ce compte Microsoft n'a pas de profil Xbox. Crée-le sur xbox.com puis réessaie.".into(),
        Some(2148916235) => "Xbox Live n'est pas disponible dans ton pays.".into(),
        Some(2148916236 | 2148916237) => "Ce compte doit être vérifié (âge) sur xbox.com.".into(),
        Some(2148916238) => "Compte enfant : un adulte doit l'ajouter à une famille Microsoft.".into(),
        _ if status == 403 => "Minecraft refuse cette application (autorisation Mojang manquante pour l'identifiant Azure).".into(),
        _ => format!("Erreur de connexion ({status})"),
    }
}

/// From a Microsoft token to a stored premium account.
async fn finish(ms: Value, live: bool) -> Result<Account, String> {
    let ms_access = ms["access_token"].as_str().unwrap_or_default();
    let refresh = ms["refresh_token"].as_str().unwrap_or_default().to_string();
    // "d=" is documented for Azure apps; title client ids (like the default flow) use "t=". Try the likely one first.
    let tickets = if live { [format!("t={ms_access}"), format!("d={ms_access}")] } else { [format!("d={ms_access}"), format!("t={ms_access}")] };
    let mut xbl = Err(String::new());
    for ticket in tickets {
        xbl = post_json("https://user.auth.xboxlive.com/user/authenticate", json!({
            "Properties": {"AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": ticket},
            "RelyingParty": "http://auth.xboxlive.com", "TokenType": "JWT"})).await;
        if xbl.is_ok() { break; }
    }
    let xbl = xbl?;
    let xsts = post_json("https://xsts.auth.xboxlive.com/xsts/authorize", json!({
        "Properties": {"SandboxId": "RETAIL", "UserTokens": [xbl["Token"]]},
        "RelyingParty": "rp://api.minecraftservices.com/", "TokenType": "JWT"})).await?;
    let uhs = xsts["DisplayClaims"]["xui"][0]["uhs"].as_str().unwrap_or_default();
    let mc = post_json("https://api.minecraftservices.com/authentication/login_with_xbox", json!({
        "identityToken": format!("XBL3.0 x={uhs};{}", xsts["Token"].as_str().unwrap_or_default())})).await?;
    let mc_token = mc["access_token"].as_str().ok_or("Minecraft n'a pas renvoyé de jeton.")?.to_string();
    let expires = now() + mc["expires_in"].as_u64().unwrap_or(3600);
    let r = client().get("https://api.minecraftservices.com/minecraft/profile").bearer_auth(&mc_token).send().await.map_err(|e| e.to_string())?;
    if r.status().as_u16() == 404 {
        return Err("Ce compte ne possède pas Minecraft Java. Utilise la connexion par pseudo.".into());
    }
    let p: Value = r.json().await.map_err(|e| e.to_string())?;
    let uuid = p["id"].as_str().ok_or("Profil Minecraft introuvable.")?.to_string();
    let skin = p["skins"].as_array().and_then(|s| s.iter().find(|x| x["state"] == "ACTIVE").or(s.first())).and_then(|s| s["url"].as_str()).map(|u| u.replacen("http://", "https://", 1));
    let acc = Account { id: format!("msa-{uuid}"), name: p["name"].as_str().unwrap_or("Joueur").into(), uuid, kind: "msa".into(), skin };
    let mut sec = store::secrets();
    sec.insert(acc.id.clone(), Secret { refresh_token: refresh, mc_token, mc_expires: expires, live });
    store::save_secrets(&sec)?;
    upsert(acc.clone())?;
    Ok(acc)
}

/// A valid Minecraft token for a premium account: the cached one, or a silent refresh (no browser).
pub async fn token_for(acc: &Account) -> Result<String, String> {
    if acc.kind != "msa" {
        return Ok("0".into());
    }
    let sec = store::secrets();
    let s = sec.get(&acc.id).cloned().ok_or("Session expirée : reconnecte ton compte Microsoft.")?;
    if s.mc_expires > now() + 600 && !s.mc_token.is_empty() {
        return Ok(s.mc_token);
    }
    let tok = if s.live {
        token_request(LIVE_TOKEN, &[("client_id", LIVE_CLIENT), ("grant_type", "refresh_token"), ("refresh_token", &s.refresh_token), ("redirect_uri", LIVE_REDIRECT), ("scope", LIVE_SCOPE)]).await
    } else {
        let cid = client_id().ok_or("Identifiant d'application Microsoft manquant.")?;
        token_request(TOKEN, &[("client_id", &cid), ("grant_type", "refresh_token"), ("refresh_token", &s.refresh_token), ("scope", SCOPE)]).await
    }
    .map_err(|_| "Session expirée : reconnecte ton compte Microsoft.".to_string())?;
    let acc2 = finish(tok, s.live).await?;
    Ok(store::secrets().get(&acc2.id).map(|s| s.mc_token.clone()).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    #[test]
    fn offline_uuid_matches_vanilla() {
        // Known value: UUID.nameUUIDFromBytes("OfflinePlayer:Notch") = b50ad385-829d-3141-a216-7e7d7539ba7f
        assert_eq!(super::offline_uuid("Notch"), "b50ad385829d3141a2167e7d7539ba7f");
    }
}
