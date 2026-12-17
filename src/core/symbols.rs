use crate::core::sysinfo::app_data_root;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::System::Diagnostics::Debug::{
    SymCleanup, SymFromNameW, SymInitializeW, SymLoadModuleExW, SymSetOptions, SYMBOL_INFOW,
    SYMOPT_DEFERRED_LOADS, SYMOPT_EXACT_SYMBOLS, SYMOPT_UNDNAME,
};

pub const TARGET_SYMBOL_NAME: &str = "CDesktopWatermark::s_DesktopBuildPaint";

#[derive(Clone, Debug)]
pub struct PdbIdentity {
    pub pdb_name: String,
    pub guid_hex: String,
    pub age: u32,
}

impl PdbIdentity {
    pub fn cache_key(&self) -> String {
        format!("{}/{}{:X}", self.pdb_name, self.guid_hex, self.age)
    }

    pub fn url_path(&self) -> String {
        format!(
            "/download/symbols/{}/{}{:X}/{}",
            self.pdb_name, self.guid_hex, self.age, self.pdb_name
        )
    }
}

fn cache_file_path() -> PathBuf {
    app_data_root().join("symbol_cache.json")
}

fn symbols_dir() -> PathBuf {
    app_data_root().join("Symbols")
}

fn read_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

pub fn extract_pdb_identity(pe_path: &Path) -> Result<PdbIdentity, String> {
    let pe = fs::read(pe_path).map_err(|e| format!("无法读取 {}: {e}", pe_path.display()))?;
    if pe.len() < 0x100 {
        return Err("PE 文件过小".into());
    }
    let pe_off = read_u32(&pe, 0x3C) as usize;
    if pe_off + 0xB0 > pe.len() || read_u32(&pe, pe_off) != 0x0000_4550 {
        return Err("无效的 PE 文件头".into());
    }

    let num_sec = read_u16(&pe, pe_off + 6) as usize;
    let opt_size = read_u16(&pe, pe_off + 20) as usize;
    let opt_off = pe_off + 24;
    let magic = read_u16(&pe, opt_off);

    let dbg_dir_off = match magic {
        0x010B => opt_off + 0x90,
        0x020B => opt_off + 0xA0,
        _ => return Err(format!("不支持的 PE Magic: 0x{magic:X}")),
    };

    let dbg_rva = read_u32(&pe, dbg_dir_off);
    let dbg_size = read_u32(&pe, dbg_dir_off + 4) as usize;
    if dbg_rva == 0 || dbg_size == 0 {
        return Err("PE 文件不包含调试目录".into());
    }

    let sec_off = opt_off + opt_size;
    let rva_to_off = |rva: u32| -> Option<usize> {
        for i in 0..num_sec {
            let s = sec_off + i * 40;
            let vs = read_u32(&pe, s + 8);
            let va = read_u32(&pe, s + 12);
            let rs = read_u32(&pe, s + 16);
            let ro = read_u32(&pe, s + 20);
            let span = vs.max(rs);
            if rva >= va && rva < va.saturating_add(span) {
                return Some((rva - va + ro) as usize);
            }
        }
        None
    };

    let off = rva_to_off(dbg_rva).ok_or("无法映射 Debug Directory RVA")?;
    for i in 0..(dbg_size / 28) {
        let entry = off + i * 28;
        let dtype = read_u32(&pe, entry + 12);
        if dtype != 2 {
            continue;
        }
        let raw_ptr = read_u32(&pe, entry + 24) as usize;
        if raw_ptr + 25 >= pe.len() || &pe[raw_ptr..raw_ptr + 4] != b"RSDS" {
            continue;
        }
        let g = &pe[raw_ptr + 4..raw_ptr + 20];
        let d1 = u32::from_le_bytes([g[0], g[1], g[2], g[3]]);
        let d2 = u16::from_le_bytes([g[4], g[5]]);
        let d3 = u16::from_le_bytes([g[6], g[7]]);
        let guid_hex = format!(
            "{:08X}{:04X}{:04X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
            d1, d2, d3, g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]
        );
        let age = read_u32(&pe, raw_ptr + 20);
        let name_start = raw_ptr + 24;
        let name_end = pe[name_start..]
            .iter()
            .position(|&b| b == 0)
            .map(|p| name_start + p)
            .unwrap_or(pe.len());
        let raw_name = String::from_utf8_lossy(&pe[name_start..name_end]);
        let pdb_name = Path::new(raw_name.as_ref())
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("shell32.pdb")
            .to_string();

        return Ok(PdbIdentity {
            pdb_name,
            guid_hex,
            age,
        });
    }

    Err("未在 PE 文件中找到 RSDS 调试信息".into())
}

pub fn lookup_cached_rva(shell32_path: &Path) -> Option<u64> {
    let pdb = extract_pdb_identity(shell32_path).ok()?;
    let cache = load_cache();
    cache.get(&pdb.cache_key()).copied().filter(|&v| v > 0)
}

pub fn resolve_desktop_build_paint_rva(
    shell32_path: &Path,
    log: &dyn Fn(&str),
) -> Result<(PdbIdentity, u64), String> {
    let pdb = extract_pdb_identity(shell32_path)?;
    log(&format!("shell32.dll 符号标识: {}", pdb.cache_key()));

    let mut cache = load_cache();
    if let Some(&rva) = cache.get(&pdb.cache_key()) {
        if rva > 0 {
            log(&format!(
                "  ✓ 命中本地符号缓存: {TARGET_SYMBOL_NAME} RVA = 0x{rva:X}"
            ));
            return Ok((pdb, rva));
        }
    }

    let pdb_folder = symbols_dir()
        .join(&pdb.pdb_name)
        .join(format!("{}{:X}", pdb.guid_hex, pdb.age));
    fs::create_dir_all(&pdb_folder).map_err(|e| format!("创建符号目录失败: {e}"))?;
    let pdb_path = pdb_folder.join(&pdb.pdb_name);

    let need_dl = !pdb_path.is_file() || fs::metadata(&pdb_path).map(|m| m.len()).unwrap_or(0) < 1024;
    if need_dl {
        log(&format!(
            "正在从微软官方符号服务器下载 {}（仅当前版本首次需要）...",
            pdb.pdb_name
        ));
        let bytes_dl = download_from_msdl(&pdb.url_path(), &pdb_path)?;
        log(&format!(
            "  ✓ 符号文件下载完成 ({:.1} MB)。",
            bytes_dl as f64 / 1024.0 / 1024.0
        ));
    }

    let rva = resolve_symbol_with_dbghelp(shell32_path, &pdb_folder, TARGET_SYMBOL_NAME)?;
    log(&format!(
        "  ✓ 成功解析 {TARGET_SYMBOL_NAME} -> RVA = 0x{rva:X}"
    ));

    cache.insert(pdb.cache_key(), rva);
    save_cache(&cache);
    let _ = fs::remove_file(&pdb_path);

    Ok((pdb, rva))
}

fn download_from_msdl(url_path: &str, dest_path: &Path) -> Result<u64, String> {
    unsafe {
        let ua = HSTRING::from("Microsoft-Symbol-Server/10.0.0.0");
        let h_session = WinHttpOpen(
            &ua,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return Err("WinHttpOpen 失败".into());
        }

        let host = HSTRING::from("msdl.microsoft.com");
        let h_connect = WinHttpConnect(h_session, &host, 443, 0);
        if h_connect.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return Err("WinHttpConnect 连接微软符号服务器失败".into());
        }

        let verb = HSTRING::from("GET");
        let path_w = HSTRING::from(url_path);
        let h_req = WinHttpOpenRequest(
            h_connect,
            &verb,
            &path_w,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_req.is_null() {
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return Err("WinHttpOpenRequest 失败".into());
        }

        let result = (|| -> Result<u64, String> {
            WinHttpSendRequest(h_req, None, None, 0, 0, 0)
                .map_err(|e| format!("发送 HTTPS 请求失败: {e}"))?;
            WinHttpReceiveResponse(h_req, std::ptr::null_mut())
                .map_err(|e| format!("接收符号服务器响应失败: {e}"))?;

            let mut status_code: u32 = 0;
            let mut status_len: u32 = 4;
            WinHttpQueryHeaders(
                h_req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status_code as *mut u32 as *mut _),
                &mut status_len,
                std::ptr::null_mut(),
            )
            .map_err(|e| format!("读取 HTTP 状态码失败: {e}"))?;

            if status_code != 200 {
                return Err(format!("符号服务器返回 HTTP {status_code}"));
            }

            let tmp_path = dest_path.with_extension("downloading");
            let mut file = File::create(&tmp_path).map_err(|e| format!("创建临时文件失败: {e}"))?;
            let mut total: u64 = 0;
            let mut buf = vec![0u8; 65536];

            loop {
                let mut avail: u32 = 0;
                WinHttpQueryDataAvailable(h_req, &mut avail)
                    .map_err(|e| format!("WinHttpQueryDataAvailable 失败: {e}"))?;
                if avail == 0 {
                    break;
                }
                let to_read = (avail as usize).min(buf.len()) as u32;
                let mut read: u32 = 0;
                WinHttpReadData(h_req, buf.as_mut_ptr() as *mut _, to_read, &mut read)
                    .map_err(|e| format!("WinHttpReadData 失败: {e}"))?;
                if read == 0 {
                    break;
                }
                file.write_all(&buf[..read as usize])
                    .map_err(|e| format!("写入 PDB 文件失败: {e}"))?;
                total += read as u64;
            }
            drop(file);
            fs::rename(&tmp_path, dest_path).map_err(|e| format!("重命名 PDB 失败: {e}"))?;
            Ok(total)
        })();

        let _ = WinHttpCloseHandle(h_req);
        let _ = WinHttpCloseHandle(h_connect);
        let _ = WinHttpCloseHandle(h_session);
        result
    }
}

fn resolve_symbol_with_dbghelp(
    dll_path: &Path,
    pdb_dir: &Path,
    symbol_name: &str,
) -> Result<u64, String> {
    unsafe {
        let fake_handle = HANDLE(0x1234_5678usize as *mut _);
        SymSetOptions(SYMOPT_UNDNAME | SYMOPT_EXACT_SYMBOLS | SYMOPT_DEFERRED_LOADS);

        let search_path = HSTRING::from(pdb_dir.as_os_str());
        SymInitializeW(fake_handle, &search_path, false)
            .map_err(|e| format!("SymInitializeW 失败: {e}"))?;

        let result = (|| -> Result<u64, String> {
            const SYNTHETIC_BASE: u64 = 0x1000_0000;
            let img = HSTRING::from(dll_path.as_os_str());
            let loaded_base = SymLoadModuleExW(
                fake_handle,
                None,
                &img,
                PCWSTR::null(),
                SYNTHETIC_BASE,
                0,
                None,
                Some(windows::Win32::System::Diagnostics::Debug::SYM_LOAD_FLAGS(0)),
            );
            if loaded_base == 0 {
                return Err("SymLoadModuleExW 加载 shell32.dll 符号失败".into());
            }

            // Allocate SYMBOL_INFOW + 256 wide chars for Name
            const NAME_CAP: usize = 256;
            let mut raw = vec![0u8; std::mem::size_of::<SYMBOL_INFOW>() + NAME_CAP * 2];
            let info = &mut *(raw.as_mut_ptr() as *mut SYMBOL_INFOW);
            info.SizeOfStruct = std::mem::size_of::<SYMBOL_INFOW>() as u32;
            info.MaxNameLen = NAME_CAP as u32;

            let sym_w = HSTRING::from(symbol_name);
            SymFromNameW(fake_handle, &sym_w, info)
                .map_err(|e| format!("未在 PDB 中找到符号 {symbol_name}: {e}"))?;

            if info.Address <= loaded_base {
                return Err(format!("符号地址异常: 0x{:X}", info.Address));
            }
            Ok(info.Address - loaded_base)
        })();

        let _ = SymCleanup(fake_handle);
        result
    }
}

fn load_cache() -> HashMap<String, u64> {
    fs::read_to_string(cache_file_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_cache(cache: &HashMap<String, u64>) {
    let p = cache_file_path();
    if let Some(dir) = p.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_string_pretty(cache) {
        let _ = fs::write(p, json);
    }
}
