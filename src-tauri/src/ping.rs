//! Minecraft server-list ping (status protocol), used for live server cards and the SMP whitelist check.
//!
//! Whitelist check: there is no public API for a server whitelist. The Computer SMP proxy gets a small
//! plugin (`server/whitelist-ping`) that answers a status ping whose handshake host is `wl-<uuid>.check`
//! with the description `wl:1` or `wl:0`. Without the plugin the answer is the normal MOTD: unknown.
use serde::Serialize;
use serde_json::Value;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Serialize, Clone, Debug, Default)]
pub struct Status {
    pub online: bool,
    pub players: i64,
    pub max: i64,
    pub ping: u64,
    pub version: String,
    pub motd: String,
}

fn varint(mut v: i32, out: &mut Vec<u8>) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v = ((v as u32) >> 7) as i32;
        if v != 0 { b |= 0x80; }
        out.push(b);
        if v == 0 { break; }
    }
}

async fn read_varint(s: &mut TcpStream) -> Result<i32, String> {
    let mut v = 0i32;
    for i in 0..5 {
        let b = s.read_u8().await.map_err(|e| e.to_string())?;
        v |= ((b & 0x7f) as i32) << (7 * i);
        if b & 0x80 == 0 { return Ok(v); }
    }
    Err("varint".into())
}

/// Resolves the SRV record, connects, and asks for the status. `vhost` replaces the host sent in the handshake.
pub async fn status(host: &str, port: u16, vhost: Option<&str>) -> Result<Value, String> {
    let h = host.to_string();
    let (target, tport) = tokio::task::spawn_blocking(move || crate::sys::srv(&h)).await.ok().flatten().unwrap_or((host.to_string(), port));
    let fut = async {
        let mut s = TcpStream::connect((target.as_str(), tport)).await.map_err(|e| e.to_string())?;
        s.set_nodelay(true).ok();
        let name = vhost.unwrap_or(host);
        let mut hs = Vec::new();
        varint(0, &mut hs);
        varint(774, &mut hs); // any recent protocol number: the status reply does not depend on it
        varint(name.len() as i32, &mut hs);
        hs.extend_from_slice(name.as_bytes());
        hs.extend_from_slice(&tport.to_be_bytes());
        varint(1, &mut hs);
        let mut pkt = Vec::new();
        varint(hs.len() as i32, &mut pkt);
        pkt.extend(hs);
        pkt.extend_from_slice(&[1, 0]); // status request
        let t0 = Instant::now();
        s.write_all(&pkt).await.map_err(|e| e.to_string())?;
        let _len = read_varint(&mut s).await?;
        let _id = read_varint(&mut s).await?;
        let n = read_varint(&mut s).await? as usize;
        if n > 1 << 20 { return Err("réponse trop grande".into()); }
        let mut buf = vec![0u8; n];
        s.read_exact(&mut buf).await.map_err(|e| e.to_string())?;
        let ms = t0.elapsed().as_millis() as u64;
        let mut v: Value = serde_json::from_slice(&buf).map_err(|e| e.to_string())?;
        v["_ping"] = ms.into();
        Ok::<Value, String>(v)
    };
    tokio::time::timeout(Duration::from_secs(5), fut).await.map_err(|_| "délai dépassé".to_string())?
}

/// Plain text of a chat component (MOTD).
pub fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Object(_) => {
            let mut s = v["text"].as_str().unwrap_or_default().to_string();
            if let Some(a) = v["extra"].as_array() { for x in a { s.push_str(&text(x)); } }
            s
        }
        Value::Array(a) => a.iter().map(text).collect(),
        _ => String::new(),
    }
}

fn strip_codes(s: &str) -> String {
    let mut out = String::new();
    let mut skip = false;
    for c in s.chars() {
        if skip { skip = false; continue; }
        if c == '§' { skip = true; continue; }
        out.push(c);
    }
    out
}

pub async fn server(host: &str, port: u16) -> Status {
    match status(host, port, None).await {
        Ok(v) => Status {
            online: v["version"]["protocol"].as_i64().unwrap_or(0) >= 0,
            players: v["players"]["online"].as_i64().unwrap_or(0),
            max: v["players"]["max"].as_i64().unwrap_or(0),
            ping: v["_ping"].as_u64().unwrap_or(0),
            version: strip_codes(v["version"]["name"].as_str().unwrap_or_default()),
            motd: strip_codes(&text(&v["description"])).split_whitespace().collect::<Vec<_>>().join(" "),
        },
        Err(_) => Status::default(),
    }
}

/// Some(true/false) when the SMP proxy answered the whitelist question, None when it cannot say.
pub async fn whitelisted(host: &str, port: u16, uuid: &str) -> Option<bool> {
    let vhost = format!("wl-{}.check", uuid.replace('-', "").to_lowercase());
    let v = status(host, port, Some(&vhost)).await.ok()?;
    match text(&v["description"]).trim() {
        "wl:1" => Some(true),
        "wl:0" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    /// Needs a local Velocity with server/whitelist-ping: CL_TEST_PROXY=127.0.0.1:25599 cargo test -- --ignored
    #[tokio::test]
    #[ignore]
    async fn whitelist_against_local_proxy() {
        let addr = std::env::var("CL_TEST_PROXY").unwrap_or("127.0.0.1:25599".into());
        let (h, p) = addr.split_once(':').unwrap();
        let p: u16 = p.parse().unwrap();
        assert_eq!(super::whitelisted(h, p, "25690c92-b23e-47d2-97a3-d133148cdc1b").await, Some(true));
        assert_eq!(super::whitelisted(h, p, "00000000-0000-0000-0000-000000000001").await, Some(false));
        let s = super::server(h, p).await;
        assert!(s.online, "normal ping still works: {s:?}");
    }
}
