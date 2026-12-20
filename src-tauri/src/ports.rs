use std::net::{Ipv4Addr, TcpListener};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

// MIB_TCPTABLE_OWNER_PID contains a count followed by rows of six DWORDs.
#[link(name = "iphlpapi")]
extern "system" {
    fn GetExtendedTcpTable(table: *mut u32, bytes: *mut u32, sort: i32,
        family: u32, class: u32, reserved: u32) -> u32;
}

fn owner(host: &str, port: u16) -> Option<u32> {
    let addr = host.parse::<Ipv4Addr>().ok()?;
    let mut bytes = 0;
    // AF_INET, TCP_TABLE_OWNER_PID_LISTENER. A changing table may need a retry.
    for _ in 0..3 {
        let mut data = vec![0u32; (bytes as usize).div_ceil(4)];
        let ptr = if data.is_empty() { std::ptr::null_mut() } else { data.as_mut_ptr() };
        match unsafe { GetExtendedTcpTable(ptr, &mut bytes, 0, 2, 3, 0) } {
            122 => continue,
            0 if !data.is_empty() => {
                for row in data[1..].chunks_exact(6).take(data[0] as usize) {
                    if u16::from_be(row[2] as u16) == port
                        && (addr.is_unspecified() || row[1] == 0 || row[1].to_ne_bytes() == addr.octets()) {
                        return Some(row[5]);
                    }
                }
                return None;
            }
            _ => return None,
        }
    }
    None
}

fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut row = PROCESSENTRY32W::default();
        row.dwSize = std::mem::size_of_val(&row) as u32;
        let mut ok = Process32FirstW(snapshot, &mut row).is_ok();
        let mut found = None;
        while ok {
            if row.th32ProcessID == pid {
                let n = row.szExeFile.iter().position(|&x| x == 0).unwrap_or(row.szExeFile.len());
                found = Some(String::from_utf16_lossy(&row.szExeFile[..n]));
                break;
            }
            ok = Process32NextW(snapshot, &mut row).is_ok();
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

pub fn conflict(host: &str, port: u16) -> Option<String> {
    let error = TcpListener::bind((host, port)).err()?;
    let reason = match owner(host, port) {
        Some(pid) => format!("{} (PID {pid})", process_name(pid).unwrap_or_else(|| "process".into())),
        None => error.to_string(),
    };
    Some(format!("Port {port} unavailable on {host}: {reason}"))
}

pub fn next_free(host: &str, current: u16) -> Result<u16, String> {
    let ip = host.parse::<std::net::IpAddr>().map_err(|e| e.to_string())?;
    (current as u32 + 1..=65535).chain(1024..current as u32)
        .map(|n| n as u16).find(|&port| TcpListener::bind((ip, port)).is_ok())
        .ok_or_else(|| "No available port on this interface".into())
}

#[test]
fn detects_bound_port_and_recovers() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    assert!(conflict("127.0.0.1", port).is_some());
    assert_ne!(next_free("127.0.0.1", port).unwrap(), port);
    drop(listener);
    assert!(conflict("127.0.0.1", port).is_none());
}
