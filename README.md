# Win-Watermark-Remover

Windows 预览版水印一键去除工具，纯 Rust 原生实现。采用 Win32 + Direct2D + DirectComposition + Windows 11 Mica 打造原生 WinUI 3 界面，零运行库依赖（单文件约 425 KB）。

## 下载使用

前往 [Releases](https://github.com/Liu233c/Win-Watermark-Remover/releases) 页面下载最新版本的 `win-watermark-remover.exe`，双击运行即可（自动请求管理员权限）。

## 特性

- **内存无损模式（推荐）**：通过微软官方符号服务器解析 `shell32.dll!CDesktopWatermark::s_DesktopBuildPaint` 并缓存偏移量，在 `explorer.exe` 内存中写入 `RET` (`0xC3`) 并刷新桌面重绘，零修改系统文件，实时隐藏两行水印。
- **开机自动静默去除**：可选通过 Windows 计划任务在登录时静默执行（`--silent`），毫秒级完成后自动退出，不常驻后台。
- **MUI 静态文件修改**：支持修改系统 `.mui` 语言包并自动备份至 `C:\ProgramData\WinWatermarkRemover\Backup`，重启免自启，可随时一键还原（Win11 预览版会保留第一行水印）。
- **原生 WinUI 3 外观**：自动跟随系统深浅色模式、Windows 11 Mica 云母背景、流畅进场与悬停动画。

## 方案对比

| 方案 | 效果（Win11 预览版） | 修改系统文件 | 重启保留 |
|---|---|---|---|
| **内存无损模式（推荐）** | 实时隐藏两行水印 | 否 | 配合登录计划任务（无常驻进程） |
| **MUI 静态文件修改** | 去除第二行，保留第一行水印 | 是（自动备份，可还原） | 无需自启（系统更新后可能还原） |

## 命令行参数

- `--silent`：静默执行内存无损去水印并退出（用于计划任务）。
- `--test-symbols`：仅测试从微软官方符号服务器解析本机 `shell32.dll` 符号偏移，不修改进程内存。

## 从源码构建

需要 Windows 10/11、Rust 工具链（`stable-x86_64-pc-windows-msvc`）及 Windows SDK（提供 `rc.exe`）：

```powershell
cargo build --release
```

生成的可执行文件位于 `target\release\win-watermark-remover.exe`。

## 免责声明

本工具仅用于去除 Windows Insider 预览版桌面版本/评估水印，不涉及任何系统激活或授权模块。

## 开源协议

基于 [MIT License](LICENSE) 开源。
