//! Where the launcher keeps its files. One visible folder in the user's home, like `.minecraft`.
use std::path::PathBuf;

pub fn root() -> PathBuf {
    if let Ok(p) = std::env::var("CL_HOME") {
        return PathBuf::from(p);
    }
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".computerlauncher")
}

pub fn shared() -> PathBuf { root().join("shared") }
pub fn libraries() -> PathBuf { shared().join("libraries") }
pub fn assets() -> PathBuf { shared().join("assets") }
pub fn versions() -> PathBuf { shared().join("versions") }
pub fn runtime() -> PathBuf { shared().join("runtime") }
pub fn instance(profile: &str) -> PathBuf { root().join("instances").join(profile) }
