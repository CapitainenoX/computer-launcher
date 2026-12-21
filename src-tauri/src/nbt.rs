//! Just enough uncompressed NBT to keep the player's own entries in servers.dat while adding ours.
use std::io::{Cursor, Read};

#[derive(Clone, Debug, PartialEq)]
pub enum Tag {
    Byte(i8), Short(i16), Int(i32), Long(i64), Float(f32), Double(f64),
    ByteArray(Vec<i8>), String(String), List(u8, Vec<Tag>), Compound(Vec<(String, Tag)>),
    IntArray(Vec<i32>), LongArray(Vec<i64>),
}

impl Tag {
    fn id(&self) -> u8 {
        match self {
            Tag::Byte(_) => 1, Tag::Short(_) => 2, Tag::Int(_) => 3, Tag::Long(_) => 4, Tag::Float(_) => 5,
            Tag::Double(_) => 6, Tag::ByteArray(_) => 7, Tag::String(_) => 8, Tag::List(..) => 9,
            Tag::Compound(_) => 10, Tag::IntArray(_) => 11, Tag::LongArray(_) => 12,
        }
    }
    pub fn get(&self, k: &str) -> Option<&Tag> {
        if let Tag::Compound(v) = self { v.iter().find(|(n, _)| n == k).map(|(_, t)| t) } else { None }
    }
    pub fn str(&self, k: &str) -> Option<&str> {
        if let Some(Tag::String(s)) = self.get(k) { Some(s) } else { None }
    }
}

type R<T> = Result<T, String>;
fn rd<const N: usize>(c: &mut Cursor<&[u8]>) -> R<[u8; N]> {
    let mut b = [0u8; N];
    c.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(b)
}
fn rstr(c: &mut Cursor<&[u8]>) -> R<String> {
    let n = u16::from_be_bytes(rd(c)?) as usize;
    let mut b = vec![0u8; n];
    c.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&b).into())
}
fn rlen(c: &mut Cursor<&[u8]>) -> R<usize> {
    let n = i32::from_be_bytes(rd(c)?);
    if !(0..=1 << 24).contains(&n) { return Err("bad length".into()); }
    Ok(n as usize)
}
fn payload(id: u8, c: &mut Cursor<&[u8]>, depth: u32) -> R<Tag> {
    if depth > 64 { return Err("too deep".into()); }
    Ok(match id {
        1 => Tag::Byte(i8::from_be_bytes(rd(c)?)),
        2 => Tag::Short(i16::from_be_bytes(rd(c)?)),
        3 => Tag::Int(i32::from_be_bytes(rd(c)?)),
        4 => Tag::Long(i64::from_be_bytes(rd(c)?)),
        5 => Tag::Float(f32::from_be_bytes(rd(c)?)),
        6 => Tag::Double(f64::from_be_bytes(rd(c)?)),
        7 => { let n = rlen(c)?; Tag::ByteArray((0..n).map(|_| rd::<1>(c).map(|b| b[0] as i8)).collect::<R<_>>()?) }
        8 => Tag::String(rstr(c)?),
        9 => {
            let t = rd::<1>(c)?[0];
            let n = rlen(c)?;
            Tag::List(t, (0..n).map(|_| payload(t, c, depth + 1)).collect::<R<_>>()?)
        }
        10 => {
            let mut v = Vec::new();
            loop {
                let t = rd::<1>(c)?[0];
                if t == 0 { break; }
                let name = rstr(c)?;
                v.push((name, payload(t, c, depth + 1)?));
            }
            Tag::Compound(v)
        }
        11 => { let n = rlen(c)?; Tag::IntArray((0..n).map(|_| rd(c).map(i32::from_be_bytes)).collect::<R<_>>()?) }
        12 => { let n = rlen(c)?; Tag::LongArray((0..n).map(|_| rd(c).map(i64::from_be_bytes)).collect::<R<_>>()?) }
        _ => return Err(format!("tag {id}")),
    })
}

pub fn read(b: &[u8]) -> R<Tag> {
    let mut c = Cursor::new(b);
    let id = rd::<1>(&mut c)?[0];
    if id != 10 { return Err("root".into()); }
    rstr(&mut c)?;
    payload(10, &mut c, 0)
}

fn wstr(o: &mut Vec<u8>, s: &str) {
    o.extend_from_slice(&(s.len() as u16).to_be_bytes());
    o.extend_from_slice(s.as_bytes());
}
fn wpay(o: &mut Vec<u8>, t: &Tag) {
    match t {
        Tag::Byte(v) => o.push(*v as u8),
        Tag::Short(v) => o.extend_from_slice(&v.to_be_bytes()),
        Tag::Int(v) => o.extend_from_slice(&v.to_be_bytes()),
        Tag::Long(v) => o.extend_from_slice(&v.to_be_bytes()),
        Tag::Float(v) => o.extend_from_slice(&v.to_be_bytes()),
        Tag::Double(v) => o.extend_from_slice(&v.to_be_bytes()),
        Tag::ByteArray(v) => { o.extend_from_slice(&(v.len() as i32).to_be_bytes()); o.extend(v.iter().map(|b| *b as u8)); }
        Tag::String(s) => wstr(o, s),
        Tag::List(id, v) => {
            o.push(if v.is_empty() { *id } else { v[0].id() });
            o.extend_from_slice(&(v.len() as i32).to_be_bytes());
            for x in v { wpay(o, x); }
        }
        Tag::Compound(v) => {
            for (n, x) in v { o.push(x.id()); wstr(o, n); wpay(o, x); }
            o.push(0);
        }
        Tag::IntArray(v) => { o.extend_from_slice(&(v.len() as i32).to_be_bytes()); for x in v { o.extend_from_slice(&x.to_be_bytes()); } }
        Tag::LongArray(v) => { o.extend_from_slice(&(v.len() as i32).to_be_bytes()); for x in v { o.extend_from_slice(&x.to_be_bytes()); } }
    }
}
pub fn write(root: &Tag) -> Vec<u8> {
    let mut o = vec![10];
    wstr(&mut o, "");
    wpay(&mut o, root);
    o
}

/// Puts our servers at the top of servers.dat, drops stale copies of them, keeps the player's others.
pub fn merge_servers(existing: Option<&[u8]>, ours: &[(&str, &str)], drop_hosts: &[&str]) -> Vec<u8> {
    let mut others = Vec::new();
    if let Some(Ok(root)) = existing.map(read) {
        if let Some(Tag::List(_, list)) = root.get("servers") {
            for s in list {
                let ip = s.str("ip").unwrap_or_default().to_lowercase();
                let base = ip.split(':').next().unwrap_or_default().to_string();
                if !ours.iter().any(|(_, h)| h.eq_ignore_ascii_case(&base)) && !drop_hosts.iter().any(|h| h.eq_ignore_ascii_case(&base)) {
                    others.push(s.clone());
                }
            }
        }
    }
    let mut list: Vec<Tag> = ours.iter().map(|(name, ip)| Tag::Compound(vec![
        ("name".into(), Tag::String((*name).into())),
        ("ip".into(), Tag::String((*ip).into())),
        ("acceptTextures".into(), Tag::Byte(1)),
    ])).collect();
    list.extend(others);
    write(&Tag::Compound(vec![("servers".into(), Tag::List(10, list))]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_keeps_others() {
        let first = merge_servers(None, &[("A", "a.example")], &[]);
        let mut root = read(&first).unwrap();
        if let Tag::Compound(v) = &mut root {
            if let Tag::List(_, l) = &mut v[0].1 {
                l.push(Tag::Compound(vec![("name".into(), Tag::String("Mine".into())), ("ip".into(), Tag::String("mine.example:25570".into()))]));
            }
        }
        let again = merge_servers(Some(&write(&root)), &[("B", "b.example")], &["a.example"]);
        let r = read(&again).unwrap();
        let Some(Tag::List(_, l)) = r.get("servers") else { panic!() };
        let ips: Vec<_> = l.iter().map(|s| s.str("ip").unwrap().to_string()).collect();
        assert_eq!(ips, vec!["b.example", "mine.example:25570"]);
    }
}
