use windows::core::PCWSTR;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

#[derive(Clone, Copy, Debug)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub bg_fallback: D2D1_COLOR_F,
    pub card_bg: D2D1_COLOR_F,
    pub card_border: D2D1_COLOR_F,
    pub control_bg: D2D1_COLOR_F,
    pub control_hover: D2D1_COLOR_F,
    pub control_pressed: D2D1_COLOR_F,
    pub control_disabled: D2D1_COLOR_F,
    pub control_border: D2D1_COLOR_F,
    pub subtle_hover: D2D1_COLOR_F,
    pub subtle_pressed: D2D1_COLOR_F,
    pub text_primary: D2D1_COLOR_F,
    pub text_secondary: D2D1_COLOR_F,
    pub text_tertiary: D2D1_COLOR_F,
    pub text_disabled: D2D1_COLOR_F,
    pub accent: D2D1_COLOR_F,
    pub accent_hover: D2D1_COLOR_F,
    pub accent_pressed: D2D1_COLOR_F,
    pub accent_fg: D2D1_COLOR_F,
    pub success_bg: D2D1_COLOR_F,
    pub success_fg: D2D1_COLOR_F,
    pub caution_bg: D2D1_COLOR_F,
    pub caution_fg: D2D1_COLOR_F,
    pub danger_bg: D2D1_COLOR_F,
    pub danger_fg: D2D1_COLOR_F,
}

pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: a as f32 / 255.0,
    }
}

pub const fn with_alpha(mut c: D2D1_COLOR_F, alpha: f32) -> D2D1_COLOR_F {
    c.a *= alpha.clamp(0.0, 1.0);
    c
}

pub fn lerp_color(a: D2D1_COLOR_F, b: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F {
    let t = t.clamp(0.0, 1.0);
    D2D1_COLOR_F {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

pub fn query_system_dark() -> bool {
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
        .encode_utf16()
        .collect();
    let valname: Vec<u16> = "AppsUseLightTheme\0".encode_utf16().collect();
    let mut val: u32 = 1;
    let mut size: u32 = 4;
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(valname.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut val as *mut u32 as _),
            Some(&mut size),
        )
    };
    ok.is_ok() && val == 0
}

pub fn palette(is_dark: bool) -> ThemePalette {
    if is_dark {
        ThemePalette {
            is_dark: true,
            bg_fallback: rgba(0x20, 0x20, 0x20, 0xFF),
            card_bg: rgba(0xFF, 0xFF, 0xFF, 0x0D),
            card_border: rgba(0x00, 0x00, 0x00, 0x29),
            control_bg: rgba(0xFF, 0xFF, 0xFF, 0x0F),
            control_hover: rgba(0xFF, 0xFF, 0xFF, 0x15),
            control_pressed: rgba(0xFF, 0xFF, 0xFF, 0x08),
            control_disabled: rgba(0xFF, 0xFF, 0xFF, 0x0A),
            control_border: rgba(0xFF, 0xFF, 0xFF, 0x12),
            subtle_hover: rgba(0xFF, 0xFF, 0xFF, 0x0F),
            subtle_pressed: rgba(0xFF, 0xFF, 0xFF, 0x0A),
            text_primary: rgba(0xFF, 0xFF, 0xFF, 0xFF),
            text_secondary: rgba(0xFF, 0xFF, 0xFF, 0xC5),
            text_tertiary: rgba(0xFF, 0xFF, 0xFF, 0x8B),
            text_disabled: rgba(0xFF, 0xFF, 0xFF, 0x5D),
            accent: rgba(0x60, 0xCD, 0xFF, 0xFF),
            accent_hover: rgba(0x70, 0xD3, 0xFF, 0xFF),
            accent_pressed: rgba(0x4C, 0xB8, 0xEC, 0xFF),
            accent_fg: rgba(0x00, 0x00, 0x00, 0xFF),
            success_bg: rgba(0x39, 0x3D, 0x1B, 0xFF),
            success_fg: rgba(0x6C, 0xCB, 0x5F, 0xFF),
            caution_bg: rgba(0x43, 0x35, 0x19, 0xFF),
            caution_fg: rgba(0xFC, 0xE1, 0x00, 0xFF),
            danger_bg: rgba(0x44, 0x27, 0x26, 0xFF),
            danger_fg: rgba(0xFF, 0x99, 0xA4, 0xFF),
        }
    } else {
        ThemePalette {
            is_dark: false,
            bg_fallback: rgba(0xF3, 0xF3, 0xF3, 0xFF),
            card_bg: rgba(0xFF, 0xFF, 0xFF, 0xB3),
            card_border: rgba(0x00, 0x00, 0x00, 0x0F),
            control_bg: rgba(0xFF, 0xFF, 0xFF, 0xB3),
            control_hover: rgba(0xF9, 0xF9, 0xF9, 0x80),
            control_pressed: rgba(0xF9, 0xF9, 0xF9, 0x4D),
            control_disabled: rgba(0xF9, 0xF9, 0xF9, 0x4D),
            control_border: rgba(0x00, 0x00, 0x00, 0x0F),
            subtle_hover: rgba(0x00, 0x00, 0x00, 0x09),
            subtle_pressed: rgba(0x00, 0x00, 0x00, 0x06),
            text_primary: rgba(0x1B, 0x1B, 0x1B, 0xFF),
            text_secondary: rgba(0x00, 0x00, 0x00, 0x9E),
            text_tertiary: rgba(0x00, 0x00, 0x00, 0x72),
            text_disabled: rgba(0x00, 0x00, 0x00, 0x5C),
            accent: rgba(0x00, 0x5F, 0xB8, 0xFF),
            accent_hover: rgba(0x18, 0x70, 0xC4, 0xFF),
            accent_pressed: rgba(0x00, 0x52, 0xA0, 0xFF),
            accent_fg: rgba(0xFF, 0xFF, 0xFF, 0xFF),
            success_bg: rgba(0xDF, 0xF6, 0xDD, 0xFF),
            success_fg: rgba(0x0F, 0x7B, 0x0F, 0xFF),
            caution_bg: rgba(0xFF, 0xF4, 0xCE, 0xFF),
            caution_fg: rgba(0x9D, 0x5D, 0x00, 0xFF),
            danger_bg: rgba(0xFD, 0xE7, 0xE9, 0xFF),
            danger_fg: rgba(0xC4, 0x2B, 0x1C, 0xFF),
        }
    }
}
