<p align="center">
  <img src="docs/images/icon.png" width="112" alt="Win-Watermark-Remover" />
</p>

<h1 align="center">Win-Watermark-Remover</h1>

<p align="center">
  Windows 预览版水印一键去除工具，纯 Rust 原生实现
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-yellow.svg" alt="License: MIT" /></a>
  <img src="https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011-0078D4.svg" alt="Platform" />
  <img src="https://img.shields.io/badge/Rust-2021-DEA584.svg" alt="Rust" />
  <img src="https://img.shields.io/badge/UI-Direct2D%20%2F%20WinUI%203%20Style-0067C0.svg" alt="UI" />
</p>

<p align="center">
  <a href="https://github.com/Liu233c/Win-Watermark-Remover/releases">Releases 下载</a> ·
  <a href="https://github.com/Liu233c/Win-Watermark-Remover/issues">问题反馈</a>
</p>

> **说明**：本工具仅用于去除 Windows Insider 预览版桌面版本/评估水印，不涉及任何系统激活或授权模块。

---

## 简介

**Win-Watermark-Remover** 是基于 Win32 + Direct2D / DirectWrite / DirectComposition + Windows 11 Mica 打造的纯 Rust 原生绿色单文件工具（零运行库依赖），自动跟随系统深浅色模式：

- **内存无损模式（推荐）**：从微软官方符号服务器解析 `shell32.dll!CDesktopWatermark::s_DesktopBuildPaint` 并缓存偏移量，在 `explorer.exe` 内存中写入 `RET` (`0xC3`) 并刷新桌面重绘，零修改系统文件，实时隐藏两行水印
- **开机自动静默去除**：通过 Windows 计划任务在登录时静默执行（`--silent`），毫秒级完成后自动退出，不常驻后台
- **MUI 静态文件修改**：支持原地修改系统 `.mui` 语言包并重算 PE 校验和，自动备份原始文件，可随时一键还原

---

## 界面预览

<p align="center">
  <img src="docs/images/screenshot.png" width="760" alt="Win-Watermark-Remover 主界面" />
</p>

---

## 方案对比

| 方案 | 效果（Win11 预览版） | 修改系统文件 | 重启保留 |
| --- | --- | --- | --- |
| **内存无损模式（推荐）** | 实时隐藏两行水印 | 否 | 配合登录计划任务（无常驻进程） |
| **MUI 静态文件修改** | 去除第二行，保留第一行水印 | 是（自动备份，可还原） | 无需自启（系统更新后可能还原） |

---

## 下载与使用

- **直接运行**：前往 [Releases 页面](https://github.com/Liu233c/Win-Watermark-Remover/releases) 下载单文件 `win-watermark-remover.exe`，双击即可运行（自动请求管理员权限）。
- **环境要求**：Windows 10 / 11（x64），无需安装 .NET 或其他运行库；首次使用内存模式需联网下载当前版本对应的 `shell32.pdb`（约 12 MB，解析缓存后自动清理，后续完全离线）。

### 命令行参数

| 参数 | 说明 |
| --- | --- |
| `--silent` | 静默执行内存无损去水印并退出（供计划任务调用） |
| `--test-symbols` | 仅测试解析本机 `shell32.dll` 符号偏移，不修改进程内存 |

---

## 本地数据目录

```text
%ProgramData%\WinWatermarkRemover\
├─ symbol_cache.json   已缓存的 shell32.dll 符号偏移（RVA）
├─ patch_state.json    当前内存拦截的原始字节记录（用于实时恢复）
└─ Backup\             MUI 静态修改前的原始系统语言包备份与清单
```

---

## 从源码构建

### 构建环境

- Windows 10 / 11（x64）
- [Rust 工具链](https://rustup.rs/)（`stable-x86_64-pc-windows-msvc`）与 Windows SDK（提供 `rc.exe`）

### 编译命令

```powershell
git clone https://github.com/Liu233c/Win-Watermark-Remover.git
cd Win-Watermark-Remover

cargo build --release
```

产物位于 `target\release\win-watermark-remover.exe`。

---

## 开源协议

基于 [MIT License](LICENSE) 开源。
