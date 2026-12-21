//! Small Windows helpers: total memory and SRV records.

/// Total physical memory in MiB.
#[cfg(windows)]
pub fn total_memory_mb() -> u64 {
    use windows_sys::Win32::System::SystemInformation::*;
    unsafe {
        let mut s: MEMORYSTATUSEX = std::mem::zeroed();
        s.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut s) != 0 { s.ullTotalPhys / 1024 / 1024 } else { 8192 }
    }
}
#[cfg(not(windows))]
pub fn total_memory_mb() -> u64 { 8192 }

/// Looks up `_minecraft._tcp.<host>` the way the game does. None when there is no record.
#[cfg(windows)]
pub fn srv(host: &str) -> Option<(String, u16)> {
    use windows_sys::Win32::NetworkManagement::Dns::*;
    let name: Vec<u16> = format!("_minecraft._tcp.{host}").encode_utf16().chain(Some(0)).collect();
    unsafe {
        let mut rec: *mut DNS_RECORDW = std::ptr::null_mut();
        let rc = DnsQuery_W(name.as_ptr(), DNS_TYPE_SRV, DNS_QUERY_STANDARD, std::ptr::null_mut(), &mut rec as *mut _ as *mut _, std::ptr::null_mut());
        if rc != 0 || rec.is_null() { return None; }
        let mut out = None;
        let mut r = rec;
        while !r.is_null() {
            if (*r).wType == DNS_TYPE_SRV {
                let d = (*r).Data.SRV;
                let mut len = 0;
                while *d.pNameTarget.add(len) != 0 { len += 1; }
                let target = String::from_utf16_lossy(std::slice::from_raw_parts(d.pNameTarget, len));
                out = Some((target.trim_end_matches('.').to_string(), d.wPort));
                break;
            }
            r = (*r).pNext;
        }
        DnsFree(rec as *const _, DnsFreeRecordList);
        out
    }
}
#[cfg(not(windows))]
pub fn srv(_host: &str) -> Option<(String, u16)> { None }
