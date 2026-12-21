use inflect_core::{InflectError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessMemSnapshot {
    pub pid: u32,
    pub rss_bytes: u64,
    pub phys_footprint_bytes: u64,
    pub peak_phys_footprint_bytes: u64,
    pub pageins: u64,
    pub diskio_bytesread: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MachineMetadata {
    pub os: String,
    pub os_version: Option<String>,
    pub arch: String,
    pub cpu_brand: Option<String>,
    pub cpu_cores: u32,
    pub total_memory_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gpu_adapters: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct LoadAverage {
    pub one_min: f64,
    pub five_min: f64,
    pub fifteen_min: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelFileInfo {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

pub fn bytes_to_mb(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

#[cfg(any(test, target_os = "windows"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WindowsMemCounters {
    working_set_bytes: u64,
    private_working_set_bytes: Option<u64>,
    private_usage_bytes: u64,
    peak_working_set_bytes: u64,
    page_fault_count: u64,
}

#[cfg(any(test, target_os = "windows"))]
fn windows_mem_snapshot(
    pid: u32,
    counters: WindowsMemCounters,
    io_read_bytes: u64,
) -> ProcessMemSnapshot {
    let private_bytes = counters
        .private_working_set_bytes
        .filter(|&bytes| bytes > 0)
        .unwrap_or(counters.private_usage_bytes);
    ProcessMemSnapshot {
        pid,
        rss_bytes: counters.working_set_bytes,
        phys_footprint_bytes: private_bytes,
        peak_phys_footprint_bytes: counters.peak_working_set_bytes,
        pageins: counters.page_fault_count,
        diskio_bytesread: io_read_bytes,
    }
}

#[cfg(any(test, target_os = "windows"))]
fn format_windows_os_version(
    product_name: Option<&str>,
    display_version: Option<&str>,
    build_number: Option<&str>,
    ubr: Option<u32>,
) -> Option<String> {
    let build_str = build_number.map(str::trim).filter(|s| !s.is_empty());
    let build_num = build_str.and_then(|s| s.parse::<u32>().ok());
    let product = product_name.map(str::trim).filter(|s| !s.is_empty());
    let version = display_version.map(str::trim).filter(|s| !s.is_empty());

    let family = if let Some(name) = product
        && name.contains("Server")
    {
        name.to_owned()
    } else if let Some(num) = build_num {
        if num >= 22_000 {
            "Windows 11".to_owned()
        } else {
            "Windows 10".to_owned()
        }
    } else {
        return product.map(str::to_owned);
    };

    let build_label = match (build_str, ubr) {
        (Some(b), Some(rev)) => Some(format!("build {b}.{rev}")),
        (Some(b), None) => Some(format!("build {b}")),
        _ => None,
    };

    let mut out = family;
    if let Some(ver) = version {
        out.push(' ');
        out.push_str(ver);
    }
    if let Some(build) = build_label {
        out.push_str(" (");
        out.push_str(&build);
        out.push(')');
    }
    Some(out)
}

#[cfg(any(test, target_os = "windows"))]
fn decode_reg_utf16le(bytes: &[u8]) -> Option<String> {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for &[lo, hi] in bytes.as_chunks::<2>().0 {
        let unit = u16::from_le_bytes([lo, hi]);
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    let decoded = String::from_utf16_lossy(&units);
    let trimmed = decoded.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(any(test, target_os = "windows"))]
fn normalize_gpu_adapters(raw: &[(String, bool)]) -> Vec<String> {
    let mut out = Vec::new();
    for (name, is_mirror) in raw {
        if *is_mirror {
            continue;
        }
        let trimmed = name.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !out.iter().any(|existing: &String| existing == trimmed) {
            out.push(trimmed.to_owned());
        }
    }
    out
}

#[cfg(target_os = "macos")]
pub fn mem_for_pid(pid: u32) -> Option<ProcessMemSnapshot> {
    use std::mem::MaybeUninit;

    let mut info = MaybeUninit::<libc::rusage_info_v4>::zeroed();
    let rc = unsafe {
        libc::proc_pid_rusage(
            pid as i32,
            libc::RUSAGE_INFO_V4,
            info.as_mut_ptr() as *mut libc::rusage_info_t,
        )
    };
    if rc != 0 {
        return None;
    }
    let info = unsafe { info.assume_init() };
    Some(ProcessMemSnapshot {
        pid,
        rss_bytes: info.ri_resident_size,
        phys_footprint_bytes: info.ri_phys_footprint,
        peak_phys_footprint_bytes: info.ri_lifetime_max_phys_footprint,
        pageins: info.ri_pageins,
        diskio_bytesread: info.ri_diskio_bytesread,
    })
}

#[cfg(target_os = "windows")]
pub fn mem_for_pid(pid: u32) -> Option<ProcessMemSnapshot> {
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetProcessIoCounters, IO_COUNTERS, OpenProcess,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    struct ProcessHandle {
        handle: HANDLE,
        owned: bool,
    }

    impl Drop for ProcessHandle {
        fn drop(&mut self) {
            if self.owned && !self.handle.is_null() {
                unsafe {
                    CloseHandle(self.handle);
                }
            }
        }
    }

    let proc_handle = if pid == std::process::id() {
        ProcessHandle {
            handle: unsafe { GetCurrentProcess() },
            owned: false,
        }
    } else {
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return None;
        }
        ProcessHandle {
            handle,
            owned: true,
        }
    };

    let mut ex2 = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    let counters = if unsafe {
        K32GetProcessMemoryInfo(
            proc_handle.handle,
            (&mut ex2 as *mut PROCESS_MEMORY_COUNTERS_EX2).cast::<PROCESS_MEMORY_COUNTERS>(),
            ex2.cb,
        )
    } != 0
    {
        WindowsMemCounters {
            working_set_bytes: ex2.WorkingSetSize as u64,
            private_working_set_bytes: Some(ex2.PrivateWorkingSetSize as u64),
            private_usage_bytes: ex2.PrivateUsage as u64,
            peak_working_set_bytes: ex2.PeakWorkingSetSize as u64,
            page_fault_count: u64::from(ex2.PageFaultCount),
        }
    } else {
        let mut ex = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        if unsafe {
            K32GetProcessMemoryInfo(
                proc_handle.handle,
                (&mut ex as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
                ex.cb,
            )
        } == 0
        {
            return None;
        }
        WindowsMemCounters {
            working_set_bytes: ex.WorkingSetSize as u64,
            private_working_set_bytes: None,
            private_usage_bytes: ex.PrivateUsage as u64,
            peak_working_set_bytes: ex.PeakWorkingSetSize as u64,
            page_fault_count: u64::from(ex.PageFaultCount),
        }
    };

    let mut io = IO_COUNTERS::default();
    let io_read_bytes = if unsafe { GetProcessIoCounters(proc_handle.handle, &mut io) } != 0 {
        io.ReadTransferCount
    } else {
        0
    };

    Some(windows_mem_snapshot(pid, counters, io_read_bytes))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn mem_for_pid(_pid: u32) -> Option<ProcessMemSnapshot> {
    None
}

pub fn self_mem() -> Option<ProcessMemSnapshot> {
    mem_for_pid(std::process::id())
}

#[cfg(unix)]
pub fn current_load_average() -> Option<LoadAverage> {
    let mut avg = [0.0_f64; 3];
    let n = unsafe { libc::getloadavg(avg.as_mut_ptr(), 3) };
    if n < 3 {
        return None;
    }
    Some(LoadAverage {
        one_min: avg[0],
        five_min: avg[1],
        fifteen_min: avg[2],
    })
}

#[cfg(not(unix))]
pub fn current_load_average() -> Option<LoadAverage> {
    None
}

pub fn collect_machine_metadata() -> MachineMetadata {
    let cpu_cores = std::thread::available_parallelism()
        .map(|n| u32::try_from(n.get()).unwrap_or(u32::MAX))
        .unwrap_or(1);

    #[cfg(target_os = "macos")]
    let (os_version, cpu_brand, total_memory_bytes, gpu_adapters) = {
        let product = run_cmd_trimmed("sw_vers", &["-productVersion"]);
        let build = run_cmd_trimmed("sw_vers", &["-buildVersion"]);
        let os_version = match (product, build) {
            (Some(p), Some(b)) => Some(format!("macOS {p} ({b})")),
            (Some(p), None) => Some(format!("macOS {p}")),
            _ => None,
        };
        let cpu_brand = run_cmd_trimmed("sysctl", &["-n", "machdep.cpu.brand_string"]);
        let total_memory_bytes =
            run_cmd_trimmed("sysctl", &["-n", "hw.memsize"]).and_then(|s| s.parse::<u64>().ok());
        (os_version, cpu_brand, total_memory_bytes, Vec::new())
    };

    #[cfg(target_os = "windows")]
    let (os_version, cpu_brand, total_memory_bytes, gpu_adapters) = {
        let os_version = windows_os_version();
        let cpu_brand = windows_cpu_brand();
        let total_memory_bytes = windows_total_memory_bytes();
        let gpu_adapters = windows_gpu_adapters();
        (os_version, cpu_brand, total_memory_bytes, gpu_adapters)
    };

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let (os_version, cpu_brand, total_memory_bytes, gpu_adapters) = (None, None, None, Vec::new());

    MachineMetadata {
        os: std::env::consts::OS.to_owned(),
        os_version,
        arch: std::env::consts::ARCH.to_owned(),
        cpu_brand,
        cpu_cores,
        total_memory_bytes,
        gpu_adapters,
    }
}

#[cfg(target_os = "windows")]
pub fn windows_gpu_adapters() -> Vec<String> {
    use std::mem::size_of;
    use windows_sys::Win32::Graphics::Gdi::{
        DISPLAY_DEVICE_MIRRORING_DRIVER, DISPLAY_DEVICEW, EnumDisplayDevicesW,
    };

    let mut raw = Vec::new();
    for index in 0..256u32 {
        let mut device = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        let ok = unsafe { EnumDisplayDevicesW(std::ptr::null(), index, &mut device, 0) };
        if ok == 0 {
            break;
        }
        let is_mirror = (device.StateFlags & DISPLAY_DEVICE_MIRRORING_DRIVER) != 0;
        let len = device
            .DeviceString
            .iter()
            .position(|&u| u == 0)
            .unwrap_or(device.DeviceString.len());
        let name = String::from_utf16_lossy(&device.DeviceString[..len]);
        raw.push((name, is_mirror));
    }
    normalize_gpu_adapters(&raw)
}

#[cfg(target_os = "windows")]
fn windows_os_version() -> Option<String> {
    use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;

    const SUBKEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let product = read_reg_string(HKEY_LOCAL_MACHINE, SUBKEY, "ProductName");
    let display_version = read_reg_string(HKEY_LOCAL_MACHINE, SUBKEY, "DisplayVersion")
        .or_else(|| read_reg_string(HKEY_LOCAL_MACHINE, SUBKEY, "ReleaseId"));
    let build_number = read_reg_string(HKEY_LOCAL_MACHINE, SUBKEY, "CurrentBuildNumber");
    let ubr = read_reg_dword(HKEY_LOCAL_MACHINE, SUBKEY, "UBR");

    format_windows_os_version(
        product.as_deref(),
        display_version.as_deref(),
        build_number.as_deref(),
        ubr,
    )
}

#[cfg(target_os = "windows")]
fn windows_cpu_brand() -> Option<String> {
    use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;

    read_reg_string(
        HKEY_LOCAL_MACHINE,
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "ProcessorNameString",
    )
}

#[cfg(target_os = "windows")]
fn windows_total_memory_bytes() -> Option<u64> {
    use std::mem::size_of;
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut status) } != 0 && status.ullTotalPhys > 0 {
        Some(status.ullTotalPhys)
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(target_os = "windows")]
struct OwnedRegKey(windows_sys::Win32::System::Registry::HKEY);

#[cfg(target_os = "windows")]
impl Drop for OwnedRegKey {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::System::Registry::RegCloseKey(self.0);
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn open_reg_key(
    root: windows_sys::Win32::System::Registry::HKEY,
    subkey: &str,
) -> Option<OwnedRegKey> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{HKEY, KEY_READ, RegOpenKeyExW};

    let subkey_w = to_wide(subkey);
    let mut hkey: HKEY = std::ptr::null_mut();
    let rc = unsafe { RegOpenKeyExW(root, subkey_w.as_ptr(), 0, KEY_READ, &mut hkey) };
    (rc == ERROR_SUCCESS).then_some(OwnedRegKey(hkey))
}

#[cfg(target_os = "windows")]
fn read_reg_string(
    root: windows_sys::Win32::System::Registry::HKEY,
    subkey: &str,
    value_name: &str,
) -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE, RegQueryValueExW,
    };

    let key = open_reg_key(root, subkey)?;
    let name_w = to_wide(value_name);
    let mut value_type: REG_VALUE_TYPE = 0;
    let mut byte_len: u32 = 0;
    let rc = unsafe {
        RegQueryValueExW(
            key.0,
            name_w.as_ptr(),
            std::ptr::null(),
            &mut value_type,
            std::ptr::null_mut(),
            &mut byte_len,
        )
    };
    if rc != ERROR_SUCCESS || byte_len == 0 || (value_type != REG_SZ && value_type != REG_EXPAND_SZ)
    {
        return None;
    }

    let mut bytes = vec![0u8; byte_len as usize];
    let rc = unsafe {
        RegQueryValueExW(
            key.0,
            name_w.as_ptr(),
            std::ptr::null(),
            &mut value_type,
            bytes.as_mut_ptr(),
            &mut byte_len,
        )
    };
    if rc != ERROR_SUCCESS {
        return None;
    }
    bytes.truncate(byte_len as usize);
    decode_reg_utf16le(&bytes)
}

#[cfg(target_os = "windows")]
fn read_reg_dword(
    root: windows_sys::Win32::System::Registry::HKEY,
    subkey: &str,
    value_name: &str,
) -> Option<u32> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{REG_DWORD, REG_VALUE_TYPE, RegQueryValueExW};

    let key = open_reg_key(root, subkey)?;
    let name_w = to_wide(value_name);
    let mut value_type: REG_VALUE_TYPE = 0;
    let mut raw = [0u8; 4];
    let mut byte_len = raw.len() as u32;
    let rc = unsafe {
        RegQueryValueExW(
            key.0,
            name_w.as_ptr(),
            std::ptr::null(),
            &mut value_type,
            raw.as_mut_ptr(),
            &mut byte_len,
        )
    };
    if rc != ERROR_SUCCESS || value_type != REG_DWORD || byte_len != 4 {
        return None;
    }
    Some(u32::from_ne_bytes(raw))
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path).map_err(|err| {
        InflectError::Io(format!(
            "failed to open {} for hashing: {err}",
            path.display()
        ))
    })?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|err| {
            InflectError::Io(format!(
                "failed to read {} for hashing: {err}",
                path.display()
            ))
        })?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

#[cfg(target_os = "macos")]
fn run_cmd_trimmed(program: &str, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() { None } else { Some(text) }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure modes covered:
    // 1. EX2 PrivateWorkingSetSize is ignored or falls back to 0 when EX fallback is used.
    // 2. Windows 11 reports "Windows 10" because ProductName stays "Windows 10 Pro" in the registry.
    // 3. Windows Server is mislabeled as Windows 11 on build >= 22000.
    // 4. Missing DisplayVersion or UBR leaves dangling spaces or empty parens.
    // 5. UTF-16LE registry strings with trailing NULs, odd lengths, or padding fail to decode cleanly.
    // 6. Multi-monitor EnumDisplayDevicesW output repeats adapters or includes mirroring drivers.

    #[test]
    fn windows_mem_snapshot_prefers_private_working_set_and_falls_back_to_private_usage() {
        let ex2 = windows_mem_snapshot(
            1234,
            WindowsMemCounters {
                working_set_bytes: 50_000_000,
                private_working_set_bytes: Some(18_000_000),
                private_usage_bytes: 24_000_000,
                peak_working_set_bytes: 62_000_000,
                page_fault_count: 900,
            },
            4_096,
        );
        assert_eq!(ex2.pid, 1234);
        assert_eq!(ex2.rss_bytes, 50_000_000);
        assert_eq!(ex2.phys_footprint_bytes, 18_000_000);
        assert_eq!(ex2.peak_phys_footprint_bytes, 62_000_000);
        assert_eq!(ex2.pageins, 900);
        assert_eq!(ex2.diskio_bytesread, 4_096);

        let ex_fallback = windows_mem_snapshot(
            1234,
            WindowsMemCounters {
                working_set_bytes: 50_000_000,
                private_working_set_bytes: None,
                private_usage_bytes: 24_000_000,
                peak_working_set_bytes: 62_000_000,
                page_fault_count: 900,
            },
            0,
        );
        assert_eq!(ex_fallback.phys_footprint_bytes, 24_000_000);

        let zero_pws = windows_mem_snapshot(
            1234,
            WindowsMemCounters {
                working_set_bytes: 50_000_000,
                private_working_set_bytes: Some(0),
                private_usage_bytes: 21_000_000,
                peak_working_set_bytes: 55_000_000,
                page_fault_count: 100,
            },
            0,
        );
        assert_eq!(zero_pws.phys_footprint_bytes, 21_000_000);
    }

    #[test]
    fn formats_windows_os_version_across_win11_win10_server_and_partial_keys() {
        assert_eq!(
            format_windows_os_version(
                Some("Windows 10 Pro"),
                Some("24H2"),
                Some("26100"),
                Some(2605),
            )
            .as_deref(),
            Some("Windows 11 24H2 (build 26100.2605)")
        );
        assert_eq!(
            format_windows_os_version(
                Some("Windows 10 Home"),
                Some("22H2"),
                Some("19045"),
                Some(5131),
            )
            .as_deref(),
            Some("Windows 10 22H2 (build 19045.5131)")
        );
        assert_eq!(
            format_windows_os_version(
                Some("Windows Server 2025 Standard"),
                Some("24H2"),
                Some("26100"),
                None,
            )
            .as_deref(),
            Some("Windows Server 2025 Standard 24H2 (build 26100)")
        );
        assert_eq!(
            format_windows_os_version(None, None, Some("22631"), Some(4037)).as_deref(),
            Some("Windows 11 (build 22631.4037)")
        );
        assert_eq!(
            format_windows_os_version(Some("Windows 10 Enterprise"), None, None, None).as_deref(),
            Some("Windows 10 Enterprise")
        );
        assert_eq!(format_windows_os_version(None, None, None, None), None);
    }

    #[test]
    fn decodes_registry_utf16le_and_deduplicates_gpu_adapters() {
        let mut raw_cpu = Vec::new();
        for u in "  Intel(R) Core(TM) i7-13700H  \0trailing".encode_utf16() {
            raw_cpu.extend_from_slice(&u.to_le_bytes());
        }
        raw_cpu.push(0xFF); // odd trailing byte must not panic
        assert_eq!(
            decode_reg_utf16le(&raw_cpu).as_deref(),
            Some("Intel(R) Core(TM) i7-13700H")
        );
        assert_eq!(decode_reg_utf16le(&[0, 0]), None);

        let adapters = normalize_gpu_adapters(&[
            ("NVIDIA GeForce RTX 4070".to_owned(), false),
            ("NVIDIA GeForce RTX 4070 ".to_owned(), false),
            ("RDPDD Chained DD".to_owned(), true),
            ("   ".to_owned(), false),
            ("Intel(R) UHD Graphics".to_owned(), false),
        ]);
        assert_eq!(
            adapters,
            vec![
                "NVIDIA GeForce RTX 4070".to_owned(),
                "Intel(R) UHD Graphics".to_owned(),
            ]
        );
    }
}
