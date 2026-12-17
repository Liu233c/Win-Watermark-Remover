use crate::ui::anim::{Curve, Tween};
use crate::ui::gfx::{FontKind, Gfx, Rect, TextAlign, VAlign};
use crate::ui::theme::{lerp_color, with_alpha, ThemePalette};
use std::collections::HashMap;
use std::time::Instant;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    TitleMin,
    TitleMax,
    TitleClose,
    RemoveWatermark,
    RevertWatermark,
    ToggleAutoStart,
    ApplyMuiPatch,
    RestoreMuiBackup,
    ClearLogs,
}

#[derive(Default)]
pub struct HitRegistry {
    items: Vec<(Rect, Action)>,
    hover_tweens: HashMap<Action, Tween>,
}

impl HitRegistry {
    pub fn clear_frame(&mut self) {
        self.items.clear();
    }

    pub fn push(&mut self, rect: Rect, action: Action) {
        self.items.push((rect, action));
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<Action> {
        for (r, act) in self.items.iter().rev() {
            if r.contains(x, y) {
                return Some(*act);
            }
        }
        None
    }

    pub fn set_hover(&mut self, prev: Option<Action>, next: Option<Action>, now: Instant) {
        if prev == next {
            return;
        }
        if let Some(p) = prev {
            let cur = self.hover_tweens.get(&p).map(|t| t.value(now)).unwrap_or(1.0);
            self.hover_tweens
                .insert(p, Tween::new(cur, 0.0, 0, 140, Curve::FluentEaseOut));
        }
        if let Some(n) = next {
            let cur = self.hover_tweens.get(&n).map(|t| t.value(now)).unwrap_or(0.0);
            self.hover_tweens
                .insert(n, Tween::new(cur, 1.0, 0, 110, Curve::FluentEaseOut));
        }
    }

    pub fn hover_factor(&self, hovered: Option<Action>, action: Action, now: Instant) -> f32 {
        if let Some(tw) = self.hover_tweens.get(&action) {
            tw.value(now)
        } else if hovered == Some(action) {
            1.0
        } else {
            0.0
        }
    }

    pub fn any_animating(&self, now: Instant) -> bool {
        self.hover_tweens.values().any(|t| t.is_active(now))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BtnStyle {
    Standard,
    Accent,
    Subtle,
    Danger,
}

#[allow(clippy::too_many_arguments)]
pub fn draw_button(
    gfx: &mut Gfx,
    hits: &mut HitRegistry,
    pal: &ThemePalette,
    rect: Rect,
    label: &str,
    icon: Option<char>,
    style: BtnStyle,
    enabled: bool,
    hovered: Option<Action>,
    pressed: Option<Action>,
    action: Action,
    radius: f32,
    now: Instant,
) {
    let is_prs = enabled && pressed == Some(action);
    let ht = if enabled {
        hits.hover_factor(hovered, action, now)
    } else {
        0.0
    };

    let (bg, fg) = match style {
        BtnStyle::Accent => {
            if !enabled {
                (pal.control_disabled, pal.text_disabled)
            } else if is_prs {
                (pal.accent_pressed, pal.accent_fg)
            } else {
                (lerp_color(pal.accent, pal.accent_hover, ht), pal.accent_fg)
            }
        }
        BtnStyle::Subtle => {
            let b = if !enabled {
                with_alpha(pal.subtle_hover, 0.0)
            } else if is_prs {
                pal.subtle_pressed
            } else {
                with_alpha(pal.subtle_hover, ht)
            };
            (b, if enabled { pal.text_primary } else { pal.text_disabled })
        }
        BtnStyle::Danger => (
            if !enabled {
                pal.control_disabled
            } else if is_prs {
                pal.control_pressed
            } else {
                lerp_color(pal.control_bg, pal.danger_bg, ht)
            },
            if enabled { pal.danger_fg } else { pal.text_disabled },
        ),
        BtnStyle::Standard => (
            if !enabled {
                pal.control_disabled
            } else if is_prs {
                pal.control_pressed
            } else {
                lerp_color(pal.control_bg, pal.control_hover, ht)
            },
            if enabled { pal.text_primary } else { pal.text_disabled },
        ),
    };

    match style {
        BtnStyle::Subtle => {
            gfx.fill_round(rect, radius, bg);
        }
        BtnStyle::Accent => {
            gfx.fill_round(rect, radius, bg);
            if enabled {
                gfx.stroke_accent_elevation(rect, radius, pal);
            } else {
                gfx.stroke_control_elevation(rect, radius, pal);
            }
        }
        BtnStyle::Standard | BtnStyle::Danger => {
            // WinUI BackgroundSizing=InnerBorderEdge
            gfx.fill_round(rect.inset(1.0), (radius - 1.0).max(0.0), bg);
            gfx.stroke_control_elevation(rect, radius, pal);
        }
    }

    match (icon, label.is_empty()) {
        (Some(ch), true) => {
            gfx.draw_glyph(ch, rect, 13.0, fg);
        }
        (Some(ch), false) => {
            let (tw, _) = gfx.measure_text(label, FontKind::Body, None, rect.w - 28.0);
            let total = 14.0 + 6.0 + tw;
            let start_x = rect.x + ((rect.w - total) * 0.5).max(8.0);
            gfx.draw_glyph(ch, Rect::new(start_x, rect.y, 14.0, rect.h), 12.5, fg);
            gfx.draw_text(
                label,
                Rect::new(start_x + 20.0, rect.y, (rect.right() - start_x - 24.0).max(10.0), rect.h),
                FontKind::Body,
                None,
                fg,
                TextAlign::Left,
                VAlign::Center,
                false,
                true,
            );
        }
        (None, false) => {
            gfx.draw_text(
                label,
                rect.inset(4.0),
                FontKind::Body,
                None,
                fg,
                TextAlign::Center,
                VAlign::Center,
                false,
                true,
            );
        }
        (None, true) => {}
    }

    if enabled {
        hits.push(rect, action);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_toggle_switch(
    gfx: &mut Gfx,
    hits: &mut HitRegistry,
    pal: &ThemePalette,
    rect: Rect,
    pos: f32,
    hover_t: f32,
    label: &str,
    pressed: Option<Action>,
    action: Action,
) {
    let pos = pos.clamp(0.0, 1.0);
    let hover_t = hover_t.clamp(0.0, 1.0);
    let is_prs = pressed == Some(action);
    let track_w = 40.0;
    let track_h = 20.0;
    let track = Rect::new(
        rect.right() - track_w,
        rect.y + (rect.h - track_h) * 0.5,
        track_w,
        track_h,
    );
    if !label.is_empty() {
        gfx.draw_text(
            label,
            Rect::new(rect.x, rect.y, (track.x - rect.x - 10.0).max(20.0), rect.h),
            FontKind::Body,
            None,
            pal.text_primary,
            TextAlign::Right,
            VAlign::Center,
            false,
            false,
        );
    }

    let off_bg = lerp_color(pal.control_bg, pal.subtle_hover, hover_t);
    let on_bg = lerp_color(pal.accent, pal.accent_hover, hover_t);
    let track_bg = lerp_color(off_bg, on_bg, pos);
    gfx.fill_round(track, 10.0, track_bg);
    if pos < 0.999 {
        gfx.stroke_round(track, 10.0, 1.0, with_alpha(pal.text_tertiary, 1.0 - pos));
    }

    let cy = track.y + 10.0;
    let knob_col = lerp_color(pal.text_secondary, pal.accent_fg, pos);
    if is_prs {
        let w = 17.0f32;
        let h = 14.0f32;
        let min_x = track.x + 3.0;
        let max_x = track.right() - 3.0 - w;
        let kx = min_x + (max_x - min_x) * pos;
        gfx.fill_round(Rect::new(kx, cy - h * 0.5, w, h), h * 0.5, knob_col);
    } else {
        let rad = 6.0 + 1.0 * hover_t;
        let cx = (track.x + 10.0) + (track.w - 20.0) * pos;
        gfx.fill_circle(cx, cy, rad, knob_col);
    }

    hits.push(rect, action);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_settings_card_frame(
    gfx: &mut Gfx,
    pal: &ThemePalette,
    rect: Rect,
    icon: char,
    title: &str,
    desc: &str,
    control_w: f32,
) {
    gfx.draw_card(rect, 4.0, pal, true, 1.0);
    gfx.draw_glyph(icon, Rect::new(rect.x + 18.0, rect.y, 20.0, rect.h), 18.0, pal.text_primary);
    let text_x = rect.x + 54.0;
    let text_w = (rect.w - 54.0 - control_w - 24.0).max(60.0);
    if desc.is_empty() {
        gfx.draw_text(
            title,
            Rect::new(text_x, rect.y, text_w, rect.h),
            FontKind::Body,
            None,
            pal.text_primary,
            TextAlign::Left,
            VAlign::Center,
            false,
            true,
        );
    } else {
        let pair_top = rect.y + (rect.h - 40.0) * 0.5;
        gfx.draw_text(
            title,
            Rect::new(text_x, pair_top, text_w, 20.0),
            FontKind::Body,
            None,
            pal.text_primary,
            TextAlign::Left,
            VAlign::Center,
            false,
            true,
        );
        gfx.draw_text(
            desc,
            Rect::new(text_x, pair_top + 22.0, text_w, 18.0),
            FontKind::Caption,
            None,
            pal.text_secondary,
            TextAlign::Left,
            VAlign::Center,
            false,
            true,
        );
    }
}

pub fn draw_badge(
    gfx: &mut Gfx,
    rect: Rect,
    text: &str,
    bg: D2D1_COLOR_F,
    fg: D2D1_COLOR_F,
    radius: f32,
) {
    gfx.fill_round(rect, radius, bg);
    gfx.draw_text(
        text,
        rect.inset(2.0),
        FontKind::CaptionStrong,
        None,
        fg,
        TextAlign::Center,
        VAlign::Center,
        false,
        false,
    );
}
