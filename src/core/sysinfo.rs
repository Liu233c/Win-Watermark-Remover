use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Security::{
    AllocateAndInitializeSid, CheckTokenMembership, FreeSid, PSID, SECURITY_NT_AUTHORITY,
};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};

const SECURITY_BUILTIN_DOMAIN_RID: u32 = 0x0000_0020;
const DOMAIN_ALIAS_RID_ADMINS: u32 = 0x0000_0220;

#[derive(Clone, Debug)]
pub struct SystemStatus {
    pub product_name: String,
    pub display_version: String,
    pub build_string: String,
    pub is_admin: bool,
    pub has_mui_backup: bool,
    pub auto_start_enabled: bool,
    pub is_patched_in_memory: bool,
}

pub fn app_data_root() -> PathBuf {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".to_string());
    PathBuf::from(base).join("WinWatermarkRemover")
}

pub fn mui_backup_root() -> PathBuf {
    app_data_root().join("Backup")
}

pub fn is_admin() -> bool {
    unsafe {
        let mut sid = PSID::default();
        if AllocateAndInitializeSid(
            &SECURITY_NT_AUTHORITY,
            2,
            SECURITY_BUILTIN_DOMAIN_RID,
            DOMAIN_ALIAS_RID_ADMINS,
            0,
            0,
            0,
            0,
            0,
            0,
            &mut sid,
        )
        .is_err()
        {
            return false;
        }
        let mut member = windows::core::BOOL::from(false);
        let ok = CheckTokenMembership(None, sid, &mut member).is_ok() && member.as_bool();
        FreeSid(sid);
        ok
    }
}

fn reg_get_sz_lm(subkey: &str, value: &str) -> Option<String> {
    let sk: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let vn: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let mut size: u32 = 0;
    let res = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(sk.as_ptr()),
            PCWSTR(vn.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    };
    if res.is_err() || size < 2 {
        return None;
    }
    let mut buf = vec![0u16; (size as usize) / 2];
    let res = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(sk.as_ptr()),
            PCWSTR(vn.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    if res.is_err() {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

fn reg_get_dword_lm(subkey: &str, value: &str) -> Option<u32> {
    let sk: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let vn: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let mut val: u32 = 0;
    let mut size: u32 = 4;
    let res = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(sk.as_ptr()),
            PCWSTR(vn.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut val as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    if res.is_ok() {
        Some(val)
    } else {
        None
    }
}

pub fn collect() -> SystemStatus {
    let subkey = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let mut product_name = reg_get_sz_lm(subkey, "ProductName").unwrap_or_else(|| "Windows".into());
    let display_version = reg_get_sz_lm(subkey, "DisplayVersion").unwrap_or_default();
    let current_build = reg_get_sz_lm(subkey, "CurrentBuildNumber")
        .or_else(|| reg_get_sz_lm(subkey, "CurrentBuild"))
        .unwrap_or_default();
    let ubr = reg_get_dword_lm(subkey, "UBR");

    if let Ok(bn) = current_build.parse::<u32>() {
        if bn >= 22000 && product_name.starts_with("Windows 10") {
            product_name = format!("Windows 11{}", &product_name["Windows 10".len()..]);
        }
    }

    let build_string = match ubr {
        Some(u) => format!("{current_build}.{u}"),
        None => current_build,
    };

    let has_mui_backup = mui_backup_root().join("manifest.json").is_file();
    let auto_start_enabled = crate::core::patcher::is_auto_start_enabled();
    let is_patched_in_memory = crate::core::patcher::check_explorer_patched();

    SystemStatus {
        product_name,
        display_version,
        build_string,
        is_admin: is_admin(),
        has_mui_backup,
        auto_start_enabled,
        is_patched_in_memory,
    }
}
