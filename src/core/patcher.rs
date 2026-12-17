use crate::core::symbols::{lookup_cached_rva, resolve_desktop_build_paint_rva};
use crate::core::sysinfo::app_data_root;
use serde::{Deserialize, Serialize};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, HWND, LPARAM};
use windows::Win32::Graphics::Gdi::{
    RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RDW_UPDATENOW,
};
use windows::Win32::System::Diagnostics::Debug::{
    FlushInstructionCache, ReadProcessMemory, WriteProcessMemory,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Memory::{
    VirtualProtectEx, PAGE_EXECUTE_READWRITE, PAGE_PROTECTION_FLAGS,
};
use windows::Win32::System::ProcessStatus::{
    EnumProcessModulesEx, GetModuleBaseNameW, LIST_MODULES_ALL,
};
use windows::Win32::System::Threading::{
    OpenProcess, TerminateProcess, PROCESS_QUERY_INFORMATION, PROCESS_TERMINATE,
    PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, SystemParametersInfoW, SPIF_SENDCHANGE,
    SPI_GETDESKWALLPAPER, SPI_SETDESKWALLPAPER,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const SCHEDULED_TASK_NAME: &str = "WinWatermarkRemover_AutoLogon";

#[derive(Serialize, Deserialize)]
struct PatchState {
    pdb_key: String,
    rva: u64,
    original_byte: u8,
}

fn state_path() -> PathBuf {
    app_data_root().join("patch_state.json")
}

pub fn shell32_path() -> PathBuf {
    let sysroot = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    PathBuf::from(sysroot).join("System32").join("shell32.dll")
}

fn find_explorer_pids() -> Vec<u32> {
    let mut pids = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return pids;
        };
        let mut pe = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let end = pe
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(pe.szExeFile.len());
                let name = String::from_utf16_lossy(&pe.szExeFile[..end]);
                if name.eq_ignore_ascii_case("explorer.exe") {
                    pids.push(pe.th32ProcessID);
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    pids
}

fn find_module_base(h_proc: HANDLE, target_name: &str) -> Option<usize> {
    unsafe {
        let mut mods = vec![HMODULE::default(); 1024];
        let mut needed: u32 = 0;
        EnumProcessModulesEx(
            h_proc,
            mods.as_mut_ptr(),
            (mods.len() * std::mem::size_of::<HMODULE>()) as u32,
            &mut needed,
            LIST_MODULES_ALL,
        )
        .ok()?;
        let count = ((needed as usize) / std::mem::size_of::<HMODULE>()).min(mods.len());
        let mut name_buf = [0u16; 260];
        for &m in &mods[..count] {
            let len = GetModuleBaseNameW(h_proc, Some(m), &mut name_buf);
            if len > 0 {
                let s = String::from_utf16_lossy(&name_buf[..len as usize]);
                if s.eq_ignore_ascii_case(target_name) {
                    return Some(m.0 as usize);
                }
            }
        }
        None
    }
}

fn write_single_byte(h_proc: HANDLE, addr: usize, val: u8) -> Result<(), String> {
    unsafe {
        let mut old_prot = PAGE_PROTECTION_FLAGS(0);
        VirtualProtectEx(
            h_proc,
            addr as *const _,
            1,
            PAGE_EXECUTE_READWRITE,
            &mut old_prot,
        )
        .map_err(|e| format!("VirtualProtectEx 失败: {e}"))?;

        let write_res = WriteProcessMemory(h_proc, addr as *const _, &val as *const u8 as *const _, 1, None)
            .map_err(|e| format!("WriteProcessMemory 失败: {e}"));
        let _ = FlushInstructionCache(h_proc, Some(addr as *const _), 1);
        let mut dummy = PAGE_PROTECTION_FLAGS(0);
        let _ = VirtualProtectEx(h_proc, addr as *const _, 1, old_prot, &mut dummy);
        write_res
    }
}

pub fn check_explorer_patched() -> bool {
    let Some(rva) = lookup_cached_rva(&shell32_path()) else {
        return false;
    };
    for pid in find_explorer_pids() {
        unsafe {
            let Ok(h_proc) = OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION, false, pid)
            else {
                continue;
            };
            let patched = find_module_base(h_proc, "shell32.dll").is_some_and(|base| {
                let mut byte = 0u8;
                ReadProcessMemory(
                    h_proc,
                    (base as u64 + rva) as *const _,
                    &mut byte as *mut u8 as *mut _,
                    1,
                    None,
                )
                .is_ok()
                    && byte == 0xC3
            });
            let _ = CloseHandle(h_proc);
            if patched {
                return true;
            }
        }
    }
    false
}

pub fn apply_memory_patch(log: &dyn Fn(&str)) -> Result<(), String> {
    let s32 = shell32_path();
    let (pdb, rva) = resolve_desktop_build_paint_rva(&s32, log)?;
    let pids = find_explorer_pids();
    if pids.is_empty() {
        return Err("未找到正在运行的 explorer.exe 进程".into());
    }

    let mut patched = 0usize;
    let mut already = 0usize;

    for pid in pids {
        unsafe {
            let Ok(h_proc) = OpenProcess(
                PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_QUERY_INFORMATION,
                false,
                pid,
            ) else {
                log(&format!("  ⚠ 无法打开 explorer.exe (PID={pid})"));
                continue;
            };

            let res = (|| -> Result<(), String> {
                let Some(base) = find_module_base(h_proc, "shell32.dll") else {
                    return Ok(());
                };
                let target = (base as u64 + rva) as usize;
                let mut orig = 0u8;
                ReadProcessMemory(h_proc, target as *const _, &mut orig as *mut u8 as *mut _, 1, None)
                    .map_err(|e| format!("读取进程内存失败 (PID={pid}): {e}"))?;

                if orig == 0xC3 {
                    already += 1;
                    log(&format!("  ℹ explorer.exe (PID={pid}) 已处于无水印状态 (0x{target:X} = 0xC3)"));
                    return Ok(());
                }

                let st = PatchState {
                    pdb_key: pdb.cache_key(),
                    rva,
                    original_byte: orig,
                };
                if let Some(dir) = state_path().parent() {
                    let _ = fs::create_dir_all(dir);
                }
                if let Ok(json) = serde_json::to_string_pretty(&st) {
                    let _ = fs::write(state_path(), json);
                }

                write_single_byte(h_proc, target, 0xC3)?;
                patched += 1;
                log(&format!(
                    "  ✓ 已拦截 explorer.exe (PID={pid}) 水印绘制: 0x{target:X} (0x{orig:02X} -> 0xC3)"
                ));
                Ok(())
            })();

            let _ = CloseHandle(h_proc);
            res?;
        }
    }

    if patched == 0 && already == 0 {
        return Err("未能处理任何 explorer.exe 进程，请确认以管理员权限运行".into());
    }

    refresh_desktop(log);
    log("完成！右下角水印已实时隐藏（零修改系统文件）。");
    Ok(())
}

pub fn revert_memory_patch(log: &dyn Fn(&str)) -> Result<(), String> {
    let state: Option<PatchState> = fs::read_to_string(state_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());

    let Some(st) = state.filter(|s| s.rva > 0 && s.original_byte != 0xC3) else {
        log("未找到内存补丁记录，将重启资源管理器以恢复默认状态...");
        restart_explorer(log);
        return Ok(());
    };

    for pid in find_explorer_pids() {
        unsafe {
            let Ok(h_proc) = OpenProcess(
                PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_QUERY_INFORMATION,
                false,
                pid,
            ) else {
                continue;
            };
            if let Some(base) = find_module_base(h_proc, "shell32.dll") {
                let target = (base as u64 + st.rva) as usize;
                let mut cur = 0u8;
                if ReadProcessMemory(h_proc, target as *const _, &mut cur as *mut u8 as *mut _, 1, None)
                    .is_ok()
                    && cur == 0xC3
                {
                    if write_single_byte(h_proc, target, st.original_byte).is_ok() {
                        log(&format!(
                            "  ✓ 已恢复 explorer.exe (PID={pid}) 原始指令: 0xC3 -> 0x{:02X}",
                            st.original_byte
                        ));
                    }
                }
            }
            let _ = CloseHandle(h_proc);
        }
    }

    refresh_desktop(log);
    log("已实时恢复桌面水印绘制函数。");
    Ok(())
}

pub fn refresh_desktop(log: &dyn Fn(&str)) {
    log("正在刷新桌面重绘...");
    unsafe {
        if let Ok(progman) = FindWindowW(&HSTRING::from("Progman"), PCWSTR::null()) {
            let _ = RedrawWindow(
                Some(progman),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
            );
        }

        unsafe extern "system" fn enum_proc(hwnd: HWND, _: LPARAM) -> windows::core::BOOL {
            if FindWindowExW(Some(hwnd), None, &HSTRING::from("SHELLDLL_DefView"), PCWSTR::null()).is_ok()
            {
                let _ = RedrawWindow(
                    Some(hwnd),
                    None,
                    None,
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
                );
            }
            windows::core::BOOL::from(true)
        }
        let _ = EnumWindows(Some(enum_proc), LPARAM(0));

        let mut wp = [0u16; 512];
        if SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            wp.len() as u32,
            Some(wp.as_mut_ptr() as *mut _),
            Default::default(),
        )
        .is_ok()
            && wp[0] != 0
        {
            let _ = SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                Some(wp.as_ptr() as *mut _),
                SPIF_SENDCHANGE,
            );
        }
    }
}

pub fn is_auto_start_enabled() -> bool {
    Command::new("schtasks.exe")
        .args(["/Query", "/TN", SCHEDULED_TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|o| o.status.success())
}

pub fn set_auto_start(enable: bool, log: &dyn Fn(&str)) -> Result<(), String> {
    if enable {
        let exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
        let tr = format!("\"{}\" --silent", exe.display());
        let out = Command::new("schtasks.exe")
            .args([
                "/Create",
                "/F",
                "/TN",
                SCHEDULED_TASK_NAME,
                "/TR",
                &tr,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/DELAY",
                "0000:05",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("启动 schtasks.exe 失败: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "创建开机自启计划任务失败: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        log("  ✓ 已启用开机登录自动静默去除水印（计划任务）。");
    } else {
        let _ = Command::new("schtasks.exe")
            .args(["/Delete", "/F", "/TN", SCHEDULED_TASK_NAME])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        log("  ✓ 已关闭开机自动运行任务。");
    }
    Ok(())
}

pub fn restart_explorer(log: &dyn Fn(&str)) {
    log("正在重启 Windows 资源管理器...");
    for pid in find_explorer_pids() {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let _ = TerminateProcess(h, 0);
                let _ = CloseHandle(h);
            }
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(600));
    if find_explorer_pids().is_empty() {
        let _ = Command::new("explorer.exe").spawn();
    }
    log("  ✓ 资源管理器已重启。");
}
