use crate::core::patcher::restart_explorer;
use crate::core::sysinfo::mui_backup_root;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::System::Registry::{
    RegCreateKeyExW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
    REG_DWORD, REG_OPTION_NON_VOLATILE, RRF_RT_REG_DWORD,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RT_STRING_ID: u32 = 6;
const DIR_FLAG: u32 = 0x8000_0000;

/// shell32.dll.mui watermark string IDs (preserves Safe Mode 33089 and licensing 33111..33116)
const SHELL32_IDS: &[u32] = &[
    33088, 33090, 33091, 33092, 33093, 33108, 33109, 33110, 33117, 33123,
];

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct BackupManifest {
    original_paint_desktop_version: i32,
    files: Vec<BackupEntry>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct BackupEntry {
    original_path: String,
    backup_relative_path: String,
}

fn manifest_path() -> PathBuf {
    mui_backup_root().join("manifest.json")
}

fn basebrd_ids() -> Vec<u32> {
    let mut ids = vec![12, 13, 4001];
    ids.extend(272..=417);
    ids
}

fn detect_locales(sys32: &Path) -> Vec<String> {
    let mut locales = Vec::new();
    if let Ok(rd) = fs::read_dir(sys32) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() && p.join("shell32.dll.mui").is_file() {
                if let Some(name) = entry.file_name().to_str() {
                    locales.push(name.to_string());
                }
            }
        }
    }
    locales.sort();
    locales
}

pub fn apply_mui_patch(log: &dyn Fn(&str)) -> Result<(), String> {
    let win_dir = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()));
    let sys32 = win_dir.join("System32");
    let locales = detect_locales(&sys32);
    if locales.is_empty() {
        return Err("未检测到任何系统语言包目录".into());
    }

    fs::create_dir_all(mui_backup_root()).map_err(|e| format!("创建备份目录失败: {e}"))?;
    let mut manifest = load_or_create_manifest();

    log("正在关闭注册表桌面版本号开关 (PaintDesktopVersion = 0)...");
    set_paint_desktop_version(0);

    log(&format!("检测到系统语言包: {}", locales.join(", ")));
    let base_ids = basebrd_ids();
    let mut patched_any = false;

    for loc in &locales {
        let shell_target = sys32.join(loc).join("shell32.dll.mui");
        if shell_target.is_file() {
            let rel = PathBuf::from("System32").join(loc).join("shell32.dll.mui");
            let backup = ensure_backup(&mut manifest, &shell_target, &rel, log)?;
            let count = patch_system_mui(&shell_target, &backup, SHELL32_IDS, "", log)?;
            if count > 0 {
                log(&format!("  ✓ {loc}\\shell32.dll.mui 已清除 {count} 条水印字符串"));
                patched_any = true;
            }
        }

        let base_target = win_dir.join("Branding").join("Basebrd").join(loc).join("basebrd.dll.mui");
        if base_target.is_file() {
            let rel = PathBuf::from("Basebrd").join(loc).join("basebrd.dll.mui");
            let backup = ensure_backup(&mut manifest, &base_target, &rel, log)?;
            let count = patch_system_mui(&base_target, &backup, &base_ids, " ", log)?;
            if count > 0 {
                log(&format!("  ✓ {loc}\\basebrd.dll.mui 已处理 {count} 条版本字符串"));
                patched_any = true;
            }
        }
    }

    save_manifest(&manifest)?;

    if patched_any {
        run_mcbuilder(&sys32, log);
    }
    restart_explorer(log);
    log("MUI 静态修改完成！重启后无需开机自启即可保留更改。");
    Ok(())
}

pub fn restore_mui_backup(log: &dyn Fn(&str)) -> Result<(), String> {
    let raw = fs::read_to_string(manifest_path())
        .map_err(|e| format!("未找到 MUI 备份清单: {e}"))?;
    let manifest: BackupManifest =
        serde_json::from_str(&raw).map_err(|e| format!("备份清单格式无效: {e}"))?;

    log(&format!(
        "正在恢复注册表 PaintDesktopVersion = {} ...",
        manifest.original_paint_desktop_version
    ));
    set_paint_desktop_version(manifest.original_paint_desktop_version as u32);

    let mut restored_any = false;
    for entry in &manifest.files {
        let backup_file = mui_backup_root().join(&entry.backup_relative_path);
        if !backup_file.is_file() {
            continue;
        }
        let target = Path::new(&entry.original_path);
        log(&format!("正在还原 {} ...", target.display()));
        replace_system_file(target, &backup_file)?;
        restored_any = true;
    }

    if restored_any {
        let sys32 = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()))
            .join("System32");
        run_mcbuilder(&sys32, log);
        restart_explorer(log);
    }

    let _ = fs::remove_dir_all(mui_backup_root());
    log("已成功将所有 MUI 系统文件还原至原始纯净状态！");
    Ok(())
}

fn ensure_backup(
    manifest: &mut BackupManifest,
    original: &Path,
    rel: &Path,
    log: &dyn Fn(&str),
) -> Result<PathBuf, String> {
    let backup = mui_backup_root().join(rel);
    if !backup.is_file() {
        if let Some(dir) = backup.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("创建备份子目录失败: {e}"))?;
        }
        fs::copy(original, &backup).map_err(|e| format!("备份文件失败: {e}"))?;
        log(&format!("  ✓ 已备份原始文件: {}", rel.display()));
    }
    let orig_str = original.to_string_lossy().to_string();
    if !manifest
        .files
        .iter()
        .any(|f| f.original_path.eq_ignore_ascii_case(&orig_str))
    {
        manifest.files.push(BackupEntry {
            original_path: orig_str,
            backup_relative_path: rel.to_string_lossy().to_string(),
        });
    }
    Ok(backup)
}

fn patch_system_mui(
    target: &Path,
    source_backup: &Path,
    ids: &[u32],
    replacement: &str,
    _log: &dyn Fn(&str),
) -> Result<usize, String> {
    let src = if source_backup.is_file() { source_backup } else { target };
    let mut pe = fs::read(src).map_err(|e| format!("读取 MUI 失败: {e}"))?;
    let count = patch_pe_strings_in_place(&mut pe, ids, replacement)?;
    if count == 0 {
        return Ok(0);
    }
    update_pe_checksum(&mut pe)?;

    let tmp = std::env::temp_dir().join(format!(
        "wmr_{}.mui",
        target.file_name().and_then(|s| s.to_str()).unwrap_or("tmp")
    ));
    fs::write(&tmp, &pe).map_err(|e| format!("写入临时 MUI 失败: {e}"))?;
    let res = replace_system_file(target, &tmp);
    let _ = fs::remove_file(&tmp);
    res?;
    Ok(count)
}

fn replace_system_file(target: &Path, replacement: &Path) -> Result<(), String> {
    let target_str = target.to_string_lossy().to_string();
    let _ = Command::new("takeown.exe")
        .args(["/f", &target_str, "/a"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let _ = Command::new("icacls.exe")
        .args([&target_str, "/grant", "*S-1-5-32-544:F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let displaced = format!("{target_str}.wmr_old");
    let _ = fs::remove_file(&displaced);
    fs::rename(target, &displaced).map_err(|e| format!("重命名系统文件失败 ({target_str}): {e}"))?;
    if let Err(e) = fs::copy(replacement, target) {
        let _ = fs::rename(&displaced, target);
        return Err(format!("替换系统文件失败: {e}"));
    }
    let _ = fs::remove_file(&displaced);
    Ok(())
}

fn run_mcbuilder(sys32: &Path, log: &dyn Fn(&str)) {
    let mc = sys32.join("mcbuilder.exe");
    if mc.is_file() {
        log("正在重建系统 MUI 语言缓存 (mcbuilder.exe)...");
        let _ = Command::new(mc).creation_flags(CREATE_NO_WINDOW).output();
    }
}

fn load_or_create_manifest() -> BackupManifest {
    fs::read_to_string(manifest_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| BackupManifest {
            original_paint_desktop_version: get_paint_desktop_version() as i32,
            files: Vec::new(),
        })
}

fn save_manifest(m: &BackupManifest) -> Result<(), String> {
    let json = serde_json::to_string_pretty(m).map_err(|e| format!("序列化备份清单失败: {e}"))?;
    fs::write(manifest_path(), json).map_err(|e| format!("保存备份清单失败: {e}"))
}

fn get_paint_desktop_version() -> u32 {
    unsafe {
        let sk = HSTRING::from(r"Control Panel\Desktop");
        let vn = HSTRING::from("PaintDesktopVersion");
        let mut val: u32 = 0;
        let mut size: u32 = 4;
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            &sk,
            &vn,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut val as *mut u32 as *mut _),
            Some(&mut size),
        );
        val
    }
}

fn set_paint_desktop_version(val: u32) {
    unsafe {
        let sk = HSTRING::from(r"Control Panel\Desktop");
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &sk,
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
        .is_ok()
        {
            let vn = HSTRING::from("PaintDesktopVersion");
            let bytes = val.to_le_bytes();
            let _ = RegSetValueExW(hkey, &vn, None, REG_DWORD, Some(&bytes));
        }
    }
}

// --- Pure Rust PE .rsrc RT_STRING in-place patcher & CheckSum calculator ---

fn ru16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn ru32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn patch_pe_strings_in_place(pe: &mut [u8], target_ids: &[u32], replacement: &str) -> Result<usize, String> {
    let pe_off = ru32(pe, 0x3C) as usize;
    if pe_off + 0x90 > pe.len() || ru32(pe, pe_off) != 0x0000_4550 {
        return Err("无效的 PE 文件格式".into());
    }
    let num_sec = ru16(pe, pe_off + 6) as usize;
    let opt_size = ru16(pe, pe_off + 20) as usize;
    let opt_off = pe_off + 24;
    let rsrc_dir_off = match ru16(pe, opt_off) {
        0x010B => opt_off + 0x70,
        0x020B => opt_off + 0x80,
        m => return Err(format!("不支持的 PE Magic: 0x{m:X}")),
    };
    let rsrc_rva = ru32(pe, rsrc_dir_off);
    if rsrc_rva == 0 {
        return Err("PE 文件不含 .rsrc 资源段".into());
    }

    let sec_off = opt_off + opt_size;
    let mut sections = Vec::with_capacity(num_sec);
    for i in 0..num_sec {
        let s = sec_off + i * 40;
        sections.push((ru32(pe, s + 12), ru32(pe, s + 8).max(ru32(pe, s + 16)), ru32(pe, s + 20)));
    }
    let rva_to_off = |rva: u32| -> Option<usize> {
        sections
            .iter()
            .find(|&&(va, span, _)| rva >= va && rva < va.saturating_add(span))
            .map(|&(va, _, ro)| (rva - va + ro) as usize)
    };

    let rsrc_base = rva_to_off(rsrc_rva).ok_or("无法映射 .rsrc RVA")?;
    let Some(str_dir) = find_subdir_by_id(pe, rsrc_base, rsrc_base, RT_STRING_ID) else {
        return Ok(0);
    };

    let mut by_block: HashMap<u32, HashSet<u32>> = HashMap::new();
    for &id in target_ids {
        by_block.entry((id / 16) + 1).or_default().insert(id);
    }

    let mut total_cleared = 0usize;
    for (block_id, ids) in by_block {
        let Some(blk_dir) = find_subdir_by_id(pe, rsrc_base, str_dir, block_id) else {
            continue;
        };
        let leaves = collect_leaf_entries(pe, rsrc_base, blk_dir);
        for leaf_off in leaves {
            let data_rva = ru32(pe, leaf_off);
            let data_size = ru32(pe, leaf_off + 4) as usize;
            if data_size == 0 {
                continue;
            }
            let Some(data_off) = rva_to_off(data_rva) else { continue };
            let mut entries = parse_string_block(&pe[data_off..data_off + data_size]);
            let mut modified = false;
            for &id in &ids {
                let idx = (id % 16) as usize;
                if !entries[idx].is_empty() && entries[idx] != replacement {
                    entries[idx] = replacement.to_string();
                    total_cleared += 1;
                    modified = true;
                }
            }
            if !modified {
                continue;
            }
            let encoded = encode_string_block(&entries);
            if encoded.len() > data_size {
                return Err("重编码字符串块超出原大小，无法原地替换".into());
            }
            pe[data_off..data_off + encoded.len()].copy_from_slice(&encoded);
            pe[data_off + encoded.len()..data_off + data_size].fill(0);
            pe[leaf_off + 4..leaf_off + 8].copy_from_slice(&(encoded.len() as u32).to_le_bytes());
        }
    }
    Ok(total_cleared)
}

fn find_subdir_by_id(pe: &[u8], rsrc_base: usize, dir_off: usize, target_id: u32) -> Option<usize> {
    let named = ru16(pe, dir_off + 12) as usize;
    let by_id = ru16(pe, dir_off + 14) as usize;
    let start = dir_off + 16 + named * 8;
    for i in 0..by_id {
        let e = start + i * 8;
        let id = ru32(pe, e);
        let off = ru32(pe, e + 4);
        if (id & DIR_FLAG) == 0 && id == target_id && (off & DIR_FLAG) != 0 {
            return Some(rsrc_base + (off & 0x7FFF_FFFF) as usize);
        }
    }
    None
}

fn collect_leaf_entries(pe: &[u8], rsrc_base: usize, dir_off: usize) -> Vec<usize> {
    let total = ru16(pe, dir_off + 12) as usize + ru16(pe, dir_off + 14) as usize;
    let start = dir_off + 16;
    let mut out = Vec::new();
    for i in 0..total {
        let off = ru32(pe, start + i * 8 + 4);
        if (off & DIR_FLAG) == 0 {
            out.push(rsrc_base + off as usize);
        }
    }
    out
}

fn parse_string_block(raw: &[u8]) -> [String; 16] {
    let mut out: [String; 16] = Default::default();
    let mut pos = 0usize;
    for item in &mut out {
        if pos + 2 > raw.len() {
            break;
        }
        let chars = ru16(raw, pos) as usize;
        pos += 2;
        let byte_len = (chars * 2).min(raw.len().saturating_sub(pos));
        if byte_len > 0 {
            let u16s: Vec<u16> = raw[pos..pos + byte_len]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            *item = String::from_utf16_lossy(&u16s);
            pos += byte_len;
        }
    }
    out
}

fn encode_string_block(entries: &[String; 16]) -> Vec<u8> {
    let mut buf = Vec::new();
    for s in entries {
        let u16s: Vec<u16> = s.encode_utf16().collect();
        buf.extend_from_slice(&(u16s.len() as u16).to_le_bytes());
        for w in u16s {
            buf.extend_from_slice(&w.to_le_bytes());
        }
    }
    buf
}

fn update_pe_checksum(pe: &mut [u8]) -> Result<(), String> {
    let pe_off = ru32(pe, 0x3C) as usize;
    let csum_off = pe_off + 0x58;
    if csum_off + 4 > pe.len() {
        return Err("PE 校验和偏移越界".into());
    }
    pe[csum_off..csum_off + 4].fill(0);

    let mut sum: u64 = 0;
    let mut chunks = pe.chunks_exact(2);
    for c in &mut chunks {
        sum += u16::from_le_bytes([c[0], c[1]]) as u64;
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    if let Some(&rem) = chunks.remainder().first() {
        sum += rem as u64;
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    let final_sum = ((sum & 0xFFFF) + (sum >> 16)) as u32 + pe.len() as u32;
    pe[csum_off..csum_off + 4].copy_from_slice(&final_sum.to_le_bytes());
    Ok(())
}
