#![windows_subsystem = "windows"]

mod core;
mod ui;

use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(flag) = args.get(1) {
        if flag.eq_ignore_ascii_case("--silent") {
            let _ = core::patcher::apply_memory_patch(&|_| {});
            return;
        }
        if flag.eq_ignore_ascii_case("--test-symbols") {
            let s32 = core::patcher::shell32_path();
            match core::symbols::resolve_desktop_build_paint_rva(&s32, &|s| println!("{s}")) {
                Ok((pdb, rva)) => {
                    println!(
                        "PASS: {} -> {} RVA = 0x{:X}",
                        pdb.cache_key(),
                        core::symbols::TARGET_SYMBOL_NAME,
                        rva
                    );
                }
                Err(e) => {
                    eprintln!("FAIL: {e}");
                    std::process::exit(1);
                }
            }
            return;
        }
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    if let Err(e) = ui::window::MainWindow::run() {
        eprintln!("Window error: {e:?}");
    }
}
