//! Settings, accounts and secrets on disk. Tokens are encrypted with Windows DPAPI (current user only).
use crate::paths;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub profile: Option<String>,
    pub mode: String,
    pub server: String,
    pub account: Option<String>,
    pub memory_override: Option<u64>,
    pub close_on_launch: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { profile: None, mode: "join".into(), server: "game".into(), account: None, memory_override: None, close_on_launch: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub name: String,
    pub uuid: String,
    pub kind: String,
    pub skin: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Secret {
    pub refresh_token: String,
    pub mc_token: String,
    pub mc_expires: u64,
    #[serde(default)]
    pub live: bool,
}

fn read<T: for<'a> Deserialize<'a> + Default>(name: &str) -> T {
    std::fs::read(paths::root().join(name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn write<T: Serialize>(name: &str, v: &T) -> Result<(), String> {
    crate::net::write_atomic(&paths::root().join(name), &serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?)
}

pub fn settings() -> Settings { read("settings.json") }
pub fn save_settings(s: &Settings) -> Result<(), String> { write("settings.json", s) }
pub fn accounts() -> Vec<Account> { read("accounts.json") }
pub fn save_accounts(a: &[Account]) -> Result<(), String> { write("accounts.json", &a) }

pub fn secrets() -> HashMap<String, Secret> {
    std::fs::read(paths::root().join("secrets.bin"))
        .ok()
        .and_then(|b| unprotect(&b))
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
pub fn save_secrets(s: &HashMap<String, Secret>) -> Result<(), String> {
    let plain = serde_json::to_vec(s).map_err(|e| e.to_string())?;
    let enc = protect(&plain).ok_or("chiffrement impossible")?;
    crate::net::write_atomic(&paths::root().join("secrets.bin"), &enc)
}

#[cfg(windows)]
fn dpapi(data: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::*;
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        let ok = if encrypt {
            CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 { return None; }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Some(v)
    }
}
#[cfg(windows)]
fn protect(d: &[u8]) -> Option<Vec<u8>> { dpapi(d, true) }
#[cfg(windows)]
fn unprotect(d: &[u8]) -> Option<Vec<u8>> { dpapi(d, false) }
#[cfg(not(windows))]
fn protect(d: &[u8]) -> Option<Vec<u8>> { Some(d.to_vec()) }
#[cfg(not(windows))]
fn unprotect(d: &[u8]) -> Option<Vec<u8>> { Some(d.to_vec()) }
