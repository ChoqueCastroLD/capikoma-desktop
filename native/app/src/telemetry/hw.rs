//! The PC's facts, read once off the UI thread, and the process's memory. No hostname, no user name, no paths.

use std::path::Path;

#[derive(Debug, Default, Clone)]
pub struct Facts {
    pub os: String,
    pub lang: String,
    pub cpu: String,
    pub cores: usize,
    pub ram_mb: u64,
    /// "2560x1440 1.25; 1920x1080 1"
    pub monitors: String,
    /// Free where the models live.
    pub disk_mb: Option<u64>,
    /// On battery now (None: no way to tell).
    pub battery: Option<bool>,
    pub driver: Option<String>,
    /// The cards the system lists: (name, video memory in MB).
    pub gpus: Vec<(String, u64)>,
}

impl Facts {
    pub fn vram_for(&self, name: &str) -> Option<u64> {
        self.gpus.iter().find(|(n, _)| n == name).or(self.gpus.first()).map(|g| g.1).filter(|m| *m > 0)
    }
}

/// Words of a PC's as they may go: nothing that looks like a path or an address.
pub fn text(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '/' | '\\' | '@')).take(160).collect::<String>().trim().to_string()
}

pub fn read(models: Option<&Path>) -> Facts {
    let mut f = imp::read(models);
    f.cores = std::thread::available_parallelism().map_or(0, |n| n.get());
    f.os = text(&f.os);
    f.cpu = text(&f.cpu);
    f.lang = f.lang.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(16).collect();
    f
}

/// What the process holds in memory now (MB).
pub fn process_mb() -> u64 {
    imp::process_mb()
}

#[cfg(windows)]
mod imp {
    use super::{Facts, Path};
    use windows_sys::Win32::Foundation::{ERROR_SUCCESS, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_QWORD, RRF_RT_REG_SZ, RegGetValueW};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn reg_str(root: HKEY, key: &str, val: &str) -> Option<String> {
        let (k, v) = (wide(key), wide(val));
        let mut buf = [0u16; 256];
        let mut len = std::mem::size_of_val(&buf) as u32;
        // SAFETY: the strings are NUL-terminated, the buffer and its size in bytes are ours.
        let r = unsafe { RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len) };
        if r != ERROR_SUCCESS {
            return None;
        }
        let n = (len as usize / 2).saturating_sub(1).min(buf.len());
        Some(String::from_utf16_lossy(&buf[..n]).trim().to_string())
    }

    fn reg_num(root: HKEY, key: &str, val: &str) -> Option<u64> {
        let (k, v) = (wide(key), wide(val));
        let mut out = 0u64;
        let mut len = 8u32;
        // SAFETY: as in reg_str; the value is at most 8 bytes.
        let r =
            unsafe { RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_REG_QWORD | RRF_RT_REG_DWORD, std::ptr::null_mut(), (&raw mut out).cast(), &mut len) };
        (r == ERROR_SUCCESS).then_some(out)
    }

    pub fn read(models: Option<&Path>) -> Facts {
        const NT: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
        let build = reg_str(HKEY_LOCAL_MACHINE, NT, "CurrentBuild").unwrap_or_default();
        let name = if build.parse::<u32>().is_ok_and(|b| b >= 22000) {
            "Windows 11".to_string()
        } else {
            reg_str(HKEY_LOCAL_MACHINE, NT, "ProductName").unwrap_or_else(|| "Windows".into())
        };
        let display = reg_str(HKEY_LOCAL_MACHINE, NT, "DisplayVersion").unwrap_or_default();
        let os = format!("{name} {display} {build}").split_whitespace().collect::<Vec<_>>().join(" ");
        let lang = reg_str(HKEY_CURRENT_USER, "Control Panel\\International", "LocaleName").unwrap_or_default();
        let cpu = reg_str(HKEY_LOCAL_MACHINE, "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0", "ProcessorNameString").unwrap_or_default();
        // SAFETY: the structs are zeroed with their size set, as these calls ask.
        let ram_mb = unsafe {
            let mut m: MEMORYSTATUSEX = std::mem::zeroed();
            m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut m) != 0 { m.ullTotalPhys >> 20 } else { 0 }
        };
        let battery = unsafe {
            let mut p: SYSTEM_POWER_STATUS = std::mem::zeroed();
            (GetSystemPowerStatus(&mut p) != 0 && p.BatteryFlag != 128 && p.ACLineStatus != 255).then_some(p.ACLineStatus == 0)
        };
        let mut gpus = vec![];
        let mut driver = None;
        const CLASS: &str = "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";
        for i in 0..8 {
            let key = format!("{CLASS}\\{i:04}");
            let Some(desc) = reg_str(HKEY_LOCAL_MACHINE, &key, "DriverDesc") else { continue };
            let mb = reg_num(HKEY_LOCAL_MACHINE, &key, "HardwareInformation.qwMemorySize").unwrap_or(0) >> 20;
            if driver.is_none() {
                driver = reg_str(HKEY_LOCAL_MACHINE, &key, "DriverVersion");
            }
            gpus.push((desc, mb));
        }
        let disk_mb = models.and_then(|p| {
            let mut at = p;
            while !at.exists() {
                at = at.parent()?;
            }
            let w = wide(&at.to_string_lossy());
            let mut free = 0u64;
            // SAFETY: a NUL-terminated path; only the free bytes are asked for.
            (unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } != 0).then_some(free >> 20)
        });
        Facts { os, lang, cpu, cores: 0, ram_mb, monitors: monitors(), disk_mb, battery, driver, gpus }
    }

    fn monitors() -> String {
        unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> i32 {
            // SAFETY: `out` is the Vec below, alive for the whole of EnumDisplayMonitors; the info is zeroed with its size set.
            unsafe {
                let out = &mut *(out as *mut Vec<String>);
                let mut i: MONITORINFO = std::mem::zeroed();
                i.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(m, &mut i) != 0 {
                    let (mut x, mut y) = (96u32, 96u32);
                    let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
                    out.push(format!("{}x{} {}", i.rcMonitor.right - i.rcMonitor.left, i.rcMonitor.bottom - i.rcMonitor.top, x as f32 / 96.0));
                }
            }
            1
        }
        let mut v: Vec<String> = vec![];
        // SAFETY: the callback only runs during the call, and casts back what is passed here.
        unsafe {
            EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &raw mut v as LPARAM);
        }
        v.join("; ")
    }

    pub fn process_mb() -> u64 {
        // SAFETY: the counters are zeroed with their size passed, for this process's pseudo-handle.
        unsafe {
            let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) != 0 { (c.WorkingSetSize >> 20) as u64 } else { 0 }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Facts, Path};

    fn field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
        text.lines().find(|l| l.starts_with(name)).and_then(|l| l.split_once([':', '='])).map(|(_, v)| v.trim().trim_matches('"'))
    }

    pub fn read(_: Option<&Path>) -> Facts {
        let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
        let os = field(&read("/etc/os-release"), "PRETTY_NAME").unwrap_or(std::env::consts::OS).to_string();
        let cpu = field(&read("/proc/cpuinfo"), "model name").unwrap_or_default().to_string();
        let ram_mb = field(&read("/proc/meminfo"), "MemTotal").and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok()).map_or(0, |k| k >> 10);
        let lang = std::env::var("LANG").unwrap_or_default().split('.').next().unwrap_or_default().to_string();
        Facts { os, lang, cpu, ram_mb, ..Facts::default() }
    }

    pub fn process_mb() -> u64 {
        // (pages resident, 4 KB each here)
        std::fs::read_to_string("/proc/self/statm").ok().and_then(|s| s.split_whitespace().nth(1)?.parse::<u64>().ok()).map_or(0, |p| p * 4 / 1024)
    }
}
