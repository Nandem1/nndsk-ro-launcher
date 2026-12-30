//! Colours and fonts.

use std::borrow::Cow;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

pub const SURFACE: u32 = 0x0E0F11;
pub const PANEL: u32 = 0x151618;
pub const RAISED: u32 = 0x1C1D20;
pub const FIELD: u32 = 0x0A0B0C;
pub const LINE_SOFT: u32 = 0x1F2124;
pub const LINE: u32 = 0x26282C;
pub const LINE_STRONG: u32 = 0x34373A;
/// Edge of what can be typed in or pressed; it has to be seen without looking for it.
pub const CONTROL: u32 = 0x474B51;
pub const OUTLINE: u32 = 0x6B6F76;
pub const INK: u32 = 0xE6E7E9;
pub const MUTED: u32 = 0x8B8F96;
pub const ACCENT: u32 = 0xFF5C39;
pub const ON_ACCENT: u32 = 0x14110F;
pub const WARN: u32 = 0xE2A33A;
pub const INFO: u32 = 0x5B9BD5;
pub const OK: u32 = 0x7FB069;
pub const BAD: u32 = 0xE0604A;

pub const SANS: &str = "IBM Plex Sans";
pub const MONO: &str = "IBM Plex Mono";

pub fn apply(cx: &mut App) {
    let fonts = [
        include_bytes!("../fonts/IBMPlexSans-Regular.ttf").as_slice(),
        include_bytes!("../fonts/IBMPlexSans-Medium.ttf").as_slice(),
        include_bytes!("../fonts/IBMPlexSans-SemiBold.ttf").as_slice(),
        include_bytes!("../fonts/IBMPlexMono-Regular.ttf").as_slice(),
    ];
    if let Err(error) = cx
        .text_system()
        .add_fonts(fonts.map(Cow::Borrowed).to_vec())
    {
        eprintln!("[ro-launcher] fonts not loaded: {error}");
    }
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        let color = |hex: u32| Hsla::from(rgb(hex));
        theme.font_family = SANS.into();
        theme.mono_font_family = MONO.into();
        theme.font_size = px(13.);
        theme.radius = px(9.);
        theme.background = color(SURFACE);
        theme.foreground = color(INK);
        theme.border = color(LINE);
        theme.input = color(CONTROL);
        theme.ring = color(ACCENT);
        theme.caret = color(ACCENT);
        theme.muted = color(RAISED);
        theme.skeleton = color(LINE);
        theme.muted_foreground = color(MUTED);
        theme.popover = color(PANEL);
        theme.popover_foreground = color(INK);
        theme.accent = color(RAISED);
        theme.accent_foreground = color(INK);
        theme.primary = color(ACCENT);
        theme.primary_hover = color(0xFF7051);
        theme.primary_active = color(0xE84E2D);
        theme.primary_foreground = color(ON_ACCENT);
        theme.button_primary = color(ACCENT);
        theme.button_primary_hover = color(0xFF7051);
        theme.button_primary_active = color(0xE84E2D);
        theme.button_primary_foreground = color(ON_ACCENT);
        theme.secondary = color(RAISED);
        theme.secondary_hover = color(LINE);
        theme.secondary_active = color(LINE_STRONG);
        theme.secondary_foreground = color(INK);
        theme.progress_bar = color(ACCENT);
        theme.slider_bar = color(OUTLINE);
        theme.slider_thumb = color(INK);
        theme.switch = color(LINE_STRONG);
        theme.switch_thumb = color(INK);
        theme.tab_bar_segmented = color(PANEL);
        theme.tab_active = color(RAISED);
        theme.tab_active_foreground = color(INK);
        theme.tab_foreground = color(MUTED);
        theme.title_bar = color(SURFACE);
        theme.title_bar_border = color(SURFACE);
    });
}
