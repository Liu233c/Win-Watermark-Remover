use crate::core::{
    mui, patcher,
    sysinfo::{self, SystemStatus},
};
use crate::ui::anim::{is_stagger_active, stagger_entrance, Curve, Tween};
use crate::ui::gfx::{FontKind, Gfx, Rect, TextAlign, VAlign};
use crate::ui::theme::{lerp_color, palette, query_system_dark, rgba, with_alpha, ThemePalette};
use crate::ui::widgets::{
    draw_badge, draw_button, draw_settings_card_frame, draw_toggle_switch, Action, BtnStyle,
    HitRegistry,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmFlush, DwmSetWindowAttribute, DWMWINDOWATTRIBUTE,
    DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, FillRect, GetMonitorInfoW, GetStockObject, MonitorFromWindow,
    ScreenToClient, UpdateWindow, BLACK_BRUSH, HBRUSH, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const WND_CLASS: &str = "WinWatermarkRemoverRustWnd";
const TITLEBAR_H: f32 = 48.0;
const WM_APP_EVENT: u32 = WM_APP + 1;
const WM_VSYNC_TICK: u32 = WM_APP + 4;

enum AppEvent {
    Log(String),
    WorkDone,
}

fn post_event(tx: &Sender<AppEvent>, hwnd_raw: usize, ev: AppEvent) {
    let _ = tx.send(ev);
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd_raw as _)), WM_APP_EVENT, WPARAM(0), LPARAM(0));
    }
}

fn loword_i16(lp: LPARAM) -> i16 {
    (lp.0 & 0xFFFF) as u16 as i16
}

fn hiword_i16(lp: LPARAM) -> i16 {
    ((lp.0 >> 16) & 0xFFFF) as u16 as i16
}

struct VsyncPacer {
    active: Arc<(Mutex<bool>, Condvar)>,
    tick_pending: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl VsyncPacer {
    fn new(hwnd_raw: usize) -> Self {
        let active = Arc::new((Mutex::new(false), Condvar::new()));
        let tick_pending = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let act_c = Arc::clone(&active);
        let pend_c = Arc::clone(&tick_pending);
        let stop_c = Arc::clone(&stop);

        let thread = std::thread::Builder::new()
            .name("dwm-vsync-pacer".into())
            .spawn(move || {
                while !stop_c.load(Ordering::Acquire) {
                    {
                        let (lk, cvar) = &*act_c;
                        let mut g = lk.lock().unwrap();
                        while !*g && !stop_c.load(Ordering::Acquire) {
                            g = cvar.wait(g).unwrap();
                        }
                    }
                    if stop_c.load(Ordering::Acquire) {
                        break;
                    }
                    if unsafe { DwmFlush().is_err() } {
                        std::thread::sleep(Duration::from_millis(8));
                    }
                    if stop_c.load(Ordering::Acquire) {
                        break;
                    }
                    if !pend_c.swap(true, Ordering::AcqRel) {
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(hwnd_raw as _)),
                                WM_VSYNC_TICK,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
            })
            .ok();

        Self {
            active,
            tick_pending,
            stop,
            thread,
        }
    }

    fn set_active(&self, on: bool) {
        let (lk, cvar) = &*self.active;
        let mut g = lk.lock().unwrap();
        if *g != on {
            *g = on;
            if on {
                cvar.notify_one();
            }
        }
    }

    fn ack_tick(&self) {
        self.tick_pending.store(false, Ordering::Release);
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        {
            let (lk, cvar) = &*self.active;
            let mut g = lk.lock().unwrap();
            *g = false;
            cvar.notify_all();
        }
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

pub struct MainWindow {
    hwnd: HWND,
    gfx: Gfx,
    hits: HitRegistry,
    vsync: VsyncPacer,
    evt_tx: Sender<AppEvent>,
    evt_rx: Receiver<AppEvent>,
    dpi: f32,
    is_dark: bool,
    mica_enabled: bool,
    cloaked: bool,
    tracking_leave: bool,
    hover_action: Option<Action>,
    pressed_action: Option<Action>,
    stagger_start: Instant,
    auto_start_tween: Tween,
    status: SystemStatus,
    busy: bool,
    logs: Vec<String>,
    log_scroll: f32,
    log_scroll_max: f32,
}

impl MainWindow {
    pub fn run() -> windows::core::Result<()> {
        let cls_name = HSTRING::from(WND_CLASS);
        let hinst = unsafe { GetModuleHandleW(None)? };
        let hicon = unsafe {
            LoadImageW(
                Some(hinst.into()),
                PCWSTR(1 as _),
                IMAGE_ICON,
                0,
                0,
                LR_DEFAULTSIZE | LR_SHARED,
            )
            .ok()
            .map(|h| HICON(h.0))
            .unwrap_or_default()
        };

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(Self::wnd_proc),
            hInstance: hinst.into(),
            hIcon: hicon,
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
            hbrBackground: unsafe { HBRUSH(GetStockObject(BLACK_BRUSH).0) },
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            hIconSm: hicon,
            ..Default::default()
        };
        unsafe {
            RegisterClassExW(&wc);
        }

        let sys_dpi = unsafe { GetDpiForSystem() as f32 }.max(96.0);
        let scale = sys_dpi / 96.0;
        let mut wa = RECT::default();
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut wa as *mut _ as *mut _),
                Default::default(),
            );
        }
        let req_w = (720.0 * scale).round() as i32;
        let req_h = (620.0 * scale).round() as i32;
        let sx = wa.left + ((wa.right - wa.left - req_w) / 2).max(0);
        let sy = wa.top + ((wa.bottom - wa.top - req_h) / 2).max(0);

        let title = HSTRING::from("Windows 预览版水印去除");
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                &cls_name,
                &title,
                WINDOW_STYLE(
                    WS_OVERLAPPED.0
                        | WS_CAPTION.0
                        | WS_THICKFRAME.0
                        | WS_MINIMIZEBOX.0
                        | WS_MAXIMIZEBOX.0,
                ),
                sx,
                sy,
                req_w,
                req_h,
                None,
                None,
                Some(hinst.into()),
                None,
            )?
        };

        let cloak_val: u32 = 1;
        let mica_enabled = unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(13), // DWMWA_CLOAK
                &cloak_val as *const _ as *const _,
                4,
            );
            let corner_pref: u32 = 2; // DWMWCP_ROUND
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(33), // DWMWA_WINDOW_CORNER_PREFERENCE
                &corner_pref as *const _ as *const _,
                4,
            );
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            let backdrop: u32 = 2; // DWMSBT_MAINWINDOW (Windows 11 System Mica)
            let mut mica = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(38),
                &backdrop as *const _ as *const _,
                4,
            )
            .is_ok();
            if !mica {
                let legacy_mica: u32 = 1;
                mica = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(1029),
                    &legacy_mica as *const _ as *const _,
                    4,
                )
                .is_ok();
            }
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            mica
        };

        let dpi = unsafe { GetDpiForWindow(hwnd) as f32 }.max(96.0);
        let gfx = Gfx::new(hwnd, dpi)?;
        let is_dark = query_system_dark();
        let dark_val: u32 = if is_dark { 1 } else { 0 };
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const _ as *const _,
                4,
            );
        }

        let status = sysinfo::collect();
        let auto_pos = if status.auto_start_enabled { 1.0 } else { 0.0 };
        let (evt_tx, evt_rx) = mpsc::channel();

        let app = Box::new(Self {
            hwnd,
            gfx,
            hits: HitRegistry::default(),
            vsync: VsyncPacer::new(hwnd.0 as usize),
            evt_tx,
            evt_rx,
            dpi,
            is_dark,
            mica_enabled,
            cloaked: true,
            tracking_leave: false,
            hover_action: None,
            pressed_action: None,
            stagger_start: Instant::now(),
            auto_start_tween: Tween::settled(auto_pos),
            status,
            busy: false,
            logs: vec![
                "就绪。推荐优先使用「一键去除水印」（内存无损拦截，零修改系统文件）。".to_string(),
                "如需免开机自启的静态修改，也可使用下方「MUI 静态文件修改」方案。".to_string(),
            ],
            log_scroll: 0.0,
            log_scroll_max: 0.0,
        });

        let raw_ptr = Box::into_raw(app);
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr as isize);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = UpdateWindow(hwnd);
            (&mut *raw_ptr).render();
        }

        let mut msg = MSG::default();
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(raw_ptr));
        }
        Ok(())
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_NCCALCSIZE && wparam.0 != 0 && lparam.0 != 0 {
            let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
            if IsZoomed(hwnd).as_bool() {
                let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                    params.rgrc[0] = mi.rcWork;
                }
            }
            return LRESULT(0);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Self;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        (&mut *ptr).handle_msg(hwnd, msg, wparam, lparam)
    }

    fn title_caption_rects(&self, w: f32) -> (Rect, Rect, Rect) {
        let bw = 46.0;
        (
            Rect::new(w - bw * 3.0, 0.0, bw, TITLEBAR_H),
            Rect::new(w - bw * 2.0, 0.0, bw, TITLEBAR_H),
            Rect::new(w - bw, 0.0, bw, TITLEBAR_H),
        )
    }

    fn handle_msg(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                WM_GETMINMAXINFO => {
                    let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
                    let scale = self.dpi / 96.0;
                    mmi.ptMinTrackSize.x = (600.0 * scale).round() as i32;
                    mmi.ptMinTrackSize.y = (520.0 * scale).round() as i32;
                    LRESULT(0)
                }
                WM_NCHITTEST => {
                    let mut pt_client = POINT {
                        x: loword_i16(lparam) as i32,
                        y: hiword_i16(lparam) as i32,
                    };
                    let _ = ScreenToClient(hwnd, &mut pt_client);
                    let scale = self.dpi / 96.0;
                    let lx = pt_client.x as f32 / scale;
                    let ly = pt_client.y as f32 / scale;
                    let (w, h) = self.gfx.logical_size();

                    if !IsZoomed(hwnd).as_bool() {
                        let b = 6.0f32;
                        let left = lx < b;
                        let right = lx >= w - b;
                        let top = ly < 4.0;
                        let bottom = ly >= h - b;
                        if top && left { return LRESULT(HTTOPLEFT as isize); }
                        if top && right { return LRESULT(HTTOPRIGHT as isize); }
                        if bottom && left { return LRESULT(HTBOTTOMLEFT as isize); }
                        if bottom && right { return LRESULT(HTBOTTOMRIGHT as isize); }
                        if left { return LRESULT(HTLEFT as isize); }
                        if right { return LRESULT(HTRIGHT as isize); }
                        if top { return LRESULT(HTTOP as isize); }
                        if bottom { return LRESULT(HTBOTTOM as isize); }
                    }

                    if (0.0..TITLEBAR_H).contains(&ly) {
                        let (min_r, max_r, close_r) = self.title_caption_rects(w);
                        if min_r.contains(lx, ly) || max_r.contains(lx, ly) || close_r.contains(lx, ly) {
                            return LRESULT(HTCLIENT as isize);
                        }
                        return LRESULT(HTCAPTION as isize);
                    }
                    LRESULT(HTCLIENT as isize)
                }
                WM_SIZE => {
                    let nw = (lparam.0 & 0xFFFF) as u32;
                    let nh = ((lparam.0 >> 16) & 0xFFFF) as u32;
                    if nw > 0 && nh > 0 && wparam.0 != SIZE_MINIMIZED as usize {
                        let _ = self.gfx.resize(nw, nh, self.dpi);
                        self.render();
                    }
                    LRESULT(0)
                }
                WM_DPICHANGED => {
                    self.dpi = ((wparam.0 & 0xFFFF) as f32).max(96.0);
                    let suggested = &*(lparam.0 as *const RECT);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    self.gfx.dpi = self.dpi;
                    self.render();
                    LRESULT(0)
                }
                WM_SETTINGCHANGE => {
                    self.sync_system_theme();
                    self.render();
                    LRESULT(0)
                }
                WM_ERASEBKGND => LRESULT(1),
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    let _ = FillRect(hdc, &ps.rcPaint, HBRUSH(GetStockObject(BLACK_BRUSH).0));
                    let _ = EndPaint(hwnd, &ps);
                    self.render();
                    LRESULT(0)
                }
                WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
                    let (lx, ly) = if msg == WM_MOUSEMOVE {
                        let scale = self.dpi / 96.0;
                        (loword_i16(lparam) as f32 / scale, hiword_i16(lparam) as f32 / scale)
                    } else {
                        (-1000.0, -1000.0)
                    };
                    if msg == WM_MOUSEMOVE && !self.tracking_leave {
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        self.tracking_leave = TrackMouseEvent(&mut tme).is_ok();
                    }
                    let new_hov = self.hits.hit_test(lx, ly);
                    if new_hov != self.hover_action {
                        let now = Instant::now();
                        self.hits.set_hover(self.hover_action, new_hov, now);
                        self.hover_action = new_hov;
                        self.render();
                    }
                    LRESULT(0)
                }
                WM_MOUSELEAVE => {
                    self.tracking_leave = false;
                    let now = Instant::now();
                    self.hits.set_hover(self.hover_action, None, now);
                    self.hover_action = None;
                    self.render();
                    LRESULT(0)
                }
                WM_LBUTTONDOWN => {
                    let scale = self.dpi / 96.0;
                    let lx = loword_i16(lparam) as f32 / scale;
                    let ly = hiword_i16(lparam) as f32 / scale;
                    self.pressed_action = self.hits.hit_test(lx, ly);
                    if self.pressed_action.is_some() {
                        SetCapture(hwnd);
                        self.render();
                    }
                    LRESULT(0)
                }
                WM_LBUTTONUP => {
                    let scale = self.dpi / 96.0;
                    let lx = loword_i16(lparam) as f32 / scale;
                    let ly = hiword_i16(lparam) as f32 / scale;
                    let up_act = self.hits.hit_test(lx, ly);
                    let down_act = self.pressed_action.take();
                    let _ = ReleaseCapture();
                    if let Some(act) = down_act {
                        if up_act == Some(act) {
                            self.on_action(act);
                        }
                    }
                    self.render();
                    LRESULT(0)
                }
                WM_MOUSEWHEEL => {
                    let delta = ((wparam.0 >> 16) as u16 as i16) as f32;
                    self.log_scroll = (self.log_scroll - (delta / 120.0) * 36.0)
                        .clamp(0.0, self.log_scroll_max);
                    self.render();
                    LRESULT(0)
                }
                WM_APP_EVENT => {
                    self.drain_events();
                    self.render();
                    LRESULT(0)
                }
                WM_VSYNC_TICK => {
                    self.render();
                    self.vsync.ack_tick();
                    LRESULT(0)
                }
                WM_CLOSE => {
                    self.vsync.shutdown();
                    let _ = DestroyWindow(hwnd);
                    LRESULT(0)
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    LRESULT(0)
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
    }

    fn sync_system_theme(&mut self) {
        self.is_dark = query_system_dark();
        let dark_val: u32 = if self.is_dark { 1 } else { 0 };
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const _ as *const _,
                4,
            );
        }
    }

    fn push_log(&mut self, msg: String) {
        self.logs.push(msg);
        if self.logs.len() > 200 {
            self.logs.drain(0..50);
        }
        self.log_scroll = self.log_scroll_max + 100.0;
    }

    fn drain_events(&mut self) {
        while let Ok(ev) = self.evt_rx.try_recv() {
            match ev {
                AppEvent::Log(line) => self.push_log(line),
                AppEvent::WorkDone => {
                    self.busy = false;
                    self.status = sysinfo::collect();
                    let target = if self.status.auto_start_enabled { 1.0 } else { 0.0 };
                    let cur = self.auto_start_tween.value(Instant::now());
                    self.auto_start_tween = Tween::new(cur, target, 0, 180, Curve::FluentEaseOut);
                }
            }
        }
    }

    fn spawn_work<F>(&mut self, start_msg: &str, f: F)
    where
        F: FnOnce(&dyn Fn(&str)) -> Result<(), String> + Send + 'static,
    {
        if self.busy {
            return;
        }
        self.busy = true;
        self.push_log("────────────────────────────────────────".to_string());
        self.push_log(start_msg.to_string());
        let tx = self.evt_tx.clone();
        let hwnd_raw = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let log = |s: &str| {
                post_event(&tx, hwnd_raw, AppEvent::Log(s.to_string()));
            };
            if let Err(e) = f(&log) {
                log(&format!("✗ 错误: {e}"));
            }
            post_event(&tx, hwnd_raw, AppEvent::WorkDone);
        });
    }

    fn on_action(&mut self, act: Action) {
        match act {
            Action::TitleMin => unsafe {
                let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
            },
            Action::TitleMax => unsafe {
                if IsZoomed(self.hwnd).as_bool() {
                    let _ = ShowWindow(self.hwnd, SW_RESTORE);
                } else {
                    let _ = ShowWindow(self.hwnd, SW_MAXIMIZE);
                }
            },
            Action::TitleClose => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            Action::RemoveWatermark => {
                self.spawn_work("开始执行内存无损去水印...", |log| {
                    patcher::apply_memory_patch(log)
                });
            }
            Action::RevertWatermark => {
                self.spawn_work("开始实时恢复桌面水印...", |log| {
                    patcher::revert_memory_patch(log)
                });
            }
            Action::ToggleAutoStart => {
                let next = !self.status.auto_start_enabled;
                let now = Instant::now();
                let cur = self.auto_start_tween.value(now);
                self.auto_start_tween =
                    Tween::new(cur, if next { 1.0 } else { 0.0 }, 0, 180, Curve::FluentEaseOut);
                self.spawn_work(
                    if next {
                        "正在启用开机自动静默去除..."
                    } else {
                        "正在关闭开机自动运行任务..."
                    },
                    move |log| patcher::set_auto_start(next, log),
                );
            }
            Action::ApplyMuiPatch => {
                self.spawn_work("开始执行 MUI 静态文件修改（自动备份原始文件）...", |log| {
                    mui::apply_mui_patch(log)
                });
            }
            Action::RestoreMuiBackup => {
                self.spawn_work("正在从备份还原原始 MUI 系统文件...", |log| {
                    mui::restore_mui_backup(log)
                });
            }
            Action::ClearLogs => {
                self.logs.clear();
                self.log_scroll = 0.0;
            }
        }
    }

    fn render(&mut self) {
        let now = Instant::now();
        let pal = palette(self.is_dark);
        self.gfx.ensure_shadows(self.is_dark);
        self.hits.clear_frame();

        let (w, h) = self.gfx.logical_size();
        self.gfx.begin_draw();

        if !self.mica_enabled {
            self.gfx.fill_rect(Rect::new(0.0, 0.0, w, h), pal.bg_fallback);
        }

        // 1. Custom WinUI 3 TitleBar (48px)
        self.draw_titlebar(&pal, w, now);

        // 2. Main Content Area (WinUI 3 Settings-style single column)
        let pad = 28.0;
        let x = pad;
        let cw = (w - pad * 2.0).max(320.0);
        let mut y = TITLEBAR_H + 8.0;
        let mut step = 0usize;

        // Page Header + Status Pill
        {
            let (dy, a) = stagger_entrance(now, self.stagger_start, step);
            step += 1;
            let header_r = Rect::new(x, y, cw, 38.0);
            let g = self.gfx.push_transform_opacity(header_r, dy, a);
            self.gfx.draw_text(
                "Windows 预览版水印去除",
                Rect::new(x, y, cw - 110.0, 38.0),
                FontKind::Title,
                None,
                pal.text_primary,
                TextAlign::Left,
                VAlign::Center,
                false,
                true,
            );
            let (badge_txt, badge_bg, badge_fg) = if self.busy {
                ("处理中...", pal.caution_bg, pal.caution_fg)
            } else if self.status.is_patched_in_memory {
                ("水印已隐藏", pal.success_bg, pal.success_fg)
            } else {
                ("未拦截", pal.control_bg, pal.text_secondary)
            };
            draw_badge(
                &mut self.gfx,
                Rect::new(x + cw - 92.0, y + 7.0, 92.0, 24.0),
                badge_txt,
                badge_bg,
                badge_fg,
                12.0,
            );
            self.gfx.pop_transform_opacity(g);
            y += 38.0 + 16.0;
        }

        // Hero Action Card: Memory Mode (Recommended)
        {
            let hero_h = 112.0;
            let hero_r = Rect::new(x, y, cw, hero_h);
            let (dy, a) = stagger_entrance(now, self.stagger_start, step);
            step += 1;
            let g = self.gfx.push_transform_opacity(hero_r, dy, a);
            self.gfx.draw_card(hero_r, 8.0, &pal, true, 1.0);

            let ver_line = if self.status.display_version.is_empty() {
                format!("{} · Build {}", self.status.product_name, self.status.build_string)
            } else {
                format!(
                    "{} ({}) · Build {}",
                    self.status.product_name, self.status.display_version, self.status.build_string
                )
            };
            let perm_line = if self.status.is_admin {
                "内存无损模式（推荐）· 零修改系统文件，实时隐藏两行水印"
            } else {
                "⚠ 当前非管理员权限，请以管理员身份运行本程序"
            };

            self.gfx.draw_glyph(
                '\u{E7F4}',
                Rect::new(x + 18.0, y + 14.0, 24.0, 36.0),
                20.0,
                pal.accent,
            );
            self.gfx.draw_text(
                &ver_line,
                Rect::new(x + 52.0, y + 14.0, cw - 70.0, 20.0),
                FontKind::BodyStrong,
                None,
                pal.text_primary,
                TextAlign::Left,
                VAlign::Center,
                false,
                true,
            );
            self.gfx.draw_text(
                perm_line,
                Rect::new(x + 52.0, y + 35.0, cw - 70.0, 18.0),
                FontKind::Caption,
                None,
                pal.text_secondary,
                TextAlign::Left,
                VAlign::Center,
                false,
                true,
            );

            let btn_y = y + 64.0;
            draw_button(
                &mut self.gfx,
                &mut self.hits,
                &pal,
                Rect::new(x + 18.0, btn_y, 168.0, 34.0),
                "一键去除水印",
                Some('\u{E74D}'),
                BtnStyle::Accent,
                !self.busy,
                self.hover_action,
                self.pressed_action,
                Action::RemoveWatermark,
                4.0,
                now,
            );
            draw_button(
                &mut self.gfx,
                &mut self.hits,
                &pal,
                Rect::new(x + 196.0, btn_y, 136.0, 34.0),
                "实时恢复",
                Some('\u{E777}'),
                BtnStyle::Standard,
                !self.busy,
                self.hover_action,
                self.pressed_action,
                Action::RevertWatermark,
                4.0,
                now,
            );

            self.gfx.pop_transform_opacity(g);
            y += hero_h + 20.0;
        }

        // Section Heading: 持久化与兼容方案
        {
            let r = Rect::new(x, y, cw, 20.0);
            let (dy, a) = stagger_entrance(now, self.stagger_start, step);
            step += 1;
            let g = self.gfx.push_transform_opacity(r, dy, a);
            self.gfx.draw_text(
                "持久化与兼容方案",
                r,
                FontKind::BodyStrong,
                None,
                pal.text_primary,
                TextAlign::Left,
                VAlign::Center,
                false,
                false,
            );
            self.gfx.pop_transform_opacity(g);
            y += 28.0;
        }

        // SettingsCard 1: 开机自动静默去除 (ToggleSwitch)
        {
            let r = Rect::new(x, y, cw, 64.0);
            let (dy, a) = stagger_entrance(now, self.stagger_start, step);
            step += 1;
            let g = self.gfx.push_transform_opacity(r, dy, a);
            draw_settings_card_frame(
                &mut self.gfx,
                &pal,
                r,
                '\u{E7E8}',
                "开机自动静默去除",
                "登录时通过计划任务毫秒级执行并立即退出，不常驻后台",
                96.0,
            );
            let pos = self.auto_start_tween.value(now);
            let ht = self.hits.hover_factor(self.hover_action, Action::ToggleAutoStart, now);
            let lbl = if self.status.auto_start_enabled { "开" } else { "关" };
            draw_toggle_switch(
                &mut self.gfx,
                &mut self.hits,
                &pal,
                Rect::new(r.right() - 102.0, r.y + 16.0, 84.0, 32.0),
                pos,
                ht,
                lbl,
                self.pressed_action,
                Action::ToggleAutoStart,
            );
            self.gfx.pop_transform_opacity(g);
            y += 64.0 + 4.0;
        }

        // SettingsCard 2: MUI 静态文件修改 (Execute + Restore Backup)
        {
            let r = Rect::new(x, y, cw, 64.0);
            let (dy, a) = stagger_entrance(now, self.stagger_start, step);
            step += 1;
            let g = self.gfx.push_transform_opacity(r, dy, a);
            let has_backup = self.status.has_mui_backup;
            let ctrl_w = if has_backup { 194.0 } else { 104.0 };
            let desc = if has_backup {
                "已备份原始 MUI 文件，可重新应用或还原（Win11 预览版会保留第一行水印）"
            } else {
                "修改系统语言包并自动备份，重启免自启（Win11 预览版会保留第一行水印）"
            };
            draw_settings_card_frame(
                &mut self.gfx,
                &pal,
                r,
                '\u{E8B7}',
                "MUI 静态文件修改",
                desc,
                ctrl_w,
            );
            if has_backup {
                draw_button(
                    &mut self.gfx,
                    &mut self.hits,
                    &pal,
                    Rect::new(r.right() - 196.0, r.y + 16.0, 86.0, 32.0),
                    "重新应用",
                    None,
                    BtnStyle::Standard,
                    !self.busy,
                    self.hover_action,
                    self.pressed_action,
                    Action::ApplyMuiPatch,
                    4.0,
                    now,
                );
                draw_button(
                    &mut self.gfx,
                    &mut self.hits,
                    &pal,
                    Rect::new(r.right() - 102.0, r.y + 16.0, 86.0, 32.0),
                    "还原备份",
                    None,
                    BtnStyle::Danger,
                    !self.busy,
                    self.hover_action,
                    self.pressed_action,
                    Action::RestoreMuiBackup,
                    4.0,
                    now,
                );
            } else {
                draw_button(
                    &mut self.gfx,
                    &mut self.hits,
                    &pal,
                    Rect::new(r.right() - 108.0, r.y + 16.0, 92.0, 32.0),
                    "执行修改",
                    None,
                    BtnStyle::Standard,
                    !self.busy,
                    self.hover_action,
                    self.pressed_action,
                    Action::ApplyMuiPatch,
                    4.0,
                    now,
                );
            }
            self.gfx.pop_transform_opacity(g);
            y += 64.0 + 18.0;
        }

        // Section Heading: 执行日志 + 清空按钮
        {
            let r = Rect::new(x, y, cw, 24.0);
            let (dy, a) = stagger_entrance(now, self.stagger_start, step);
            step += 1;
            let g = self.gfx.push_transform_opacity(r, dy, a);
            self.gfx.draw_text(
                "执行日志",
                Rect::new(x, y, 120.0, 24.0),
                FontKind::BodyStrong,
                None,
                pal.text_primary,
                TextAlign::Left,
                VAlign::Center,
                false,
                false,
            );
            draw_button(
                &mut self.gfx,
                &mut self.hits,
                &pal,
                Rect::new(r.right() - 62.0, y, 62.0, 24.0),
                "清空",
                None,
                BtnStyle::Subtle,
                !self.logs.is_empty(),
                self.hover_action,
                self.pressed_action,
                Action::ClearLogs,
                4.0,
                now,
            );
            self.gfx.pop_transform_opacity(g);
            y += 28.0;
        }

        // Scrollable Log Card
        let log_h = (h - y - 20.0).max(80.0);
        let log_r = Rect::new(x, y, cw, log_h);
        let (log_dy, log_a) = stagger_entrance(now, self.stagger_start, step);
        let log_g = self.gfx.push_transform_opacity(log_r, log_dy, log_a);
        self.gfx.draw_card(log_r, 8.0, &pal, true, 1.0);

        let inner = log_r.inset(12.0);
        let line_h = 19.0f32;
        let total_h = self.logs.len() as f32 * line_h;
        self.log_scroll_max = (total_h - inner.h).max(0.0);
        self.log_scroll = self.log_scroll.clamp(0.0, self.log_scroll_max);

        self.gfx.push_clip(inner);
        let mut ly = inner.y - self.log_scroll;
        for line in &self.logs {
            if ly + line_h >= inner.y && ly <= inner.bottom() {
                let col = if line.contains('✗') || line.contains('⚠') {
                    pal.danger_fg
                } else if line.contains('✓') || line.starts_with("完成") || line.starts_with("MUI 静态修改完成") {
                    pal.success_fg
                } else {
                    pal.text_secondary
                };
                self.gfx.draw_text(
                    line,
                    Rect::new(inner.x, ly, inner.w, line_h),
                    FontKind::Mono,
                    None,
                    col,
                    TextAlign::Left,
                    VAlign::Center,
                    false,
                    true,
                );
            }
            ly += line_h;
        }
        self.gfx.pop_clip();
        self.gfx.pop_transform_opacity(log_g);

        let _ = self.gfx.end_draw();

        if self.cloaked {
            self.cloaked = false;
            self.gfx.play_reveal_animation();
            self.stagger_start = Instant::now();
            let zero: u32 = 0;
            unsafe {
                let _ = DwmSetWindowAttribute(
                    self.hwnd,
                    DWMWINDOWATTRIBUTE(13),
                    &zero as *const _ as *const _,
                    4,
                );
            }
        }

        let animating = is_stagger_active(now, self.stagger_start)
            || self.hits.any_animating(now)
            || self.auto_start_tween.is_active(now);
        self.vsync.set_active(animating);
    }

    fn draw_titlebar(&mut self, pal: &ThemePalette, w: f32, now: Instant) {
        self.gfx.draw_glyph(
            '\u{E7F4}',
            Rect::new(16.0, 0.0, 20.0, TITLEBAR_H),
            14.0,
            pal.accent,
        );
        let title = "Windows 预览版水印去除";
        let (tw, _) = self.gfx.measure_text(title, FontKind::Caption, Some(12.0), 260.0);
        self.gfx.draw_text(
            title,
            Rect::new(42.0, 0.0, tw + 4.0, TITLEBAR_H),
            FontKind::Caption,
            Some(12.0),
            pal.text_primary,
            TextAlign::Left,
            VAlign::Center,
            false,
            false,
        );
        self.gfx.draw_text(
            concat!("v", env!("CARGO_PKG_VERSION")),
            Rect::new(42.0 + tw + 8.0, 0.5, 60.0, TITLEBAR_H),
            FontKind::Caption,
            Some(11.0),
            pal.text_tertiary,
            TextAlign::Left,
            VAlign::Center,
            false,
            false,
        );

        let (min_r, max_r, close_r) = self.title_caption_rects(w);
        let zoomed = unsafe { IsZoomed(self.hwnd).as_bool() };
        for (r, act, ch, is_close) in [
            (min_r, Action::TitleMin, '\u{E921}', false),
            (max_r, Action::TitleMax, if zoomed { '\u{E923}' } else { '\u{E922}' }, false),
            (close_r, Action::TitleClose, '\u{E8BB}', true),
        ] {
            let ht = self.hits.hover_factor(self.hover_action, act, now);
            let prs = self.pressed_action == Some(act);
            let (bg, fg) = if is_close {
                if prs {
                    (rgba(196, 43, 28, 220), rgba(255, 255, 255, 255))
                } else {
                    (
                        rgba(196, 43, 28, (255.0 * ht).round() as u8),
                        lerp_color(pal.text_primary, rgba(255, 255, 255, 255), ht),
                    )
                }
            } else if prs {
                (pal.subtle_pressed, pal.text_primary)
            } else {
                (with_alpha(pal.subtle_hover, ht), pal.text_primary)
            };
            if bg.a > 0.005 {
                self.gfx.fill_rect(r, bg);
            }
            self.gfx.draw_glyph(ch, r, 10.0, fg);
            self.hits.push(r, act);
        }
    }
}
