use crate::core::models::ThemeMode;
use gpui::{rgb, Rgba};

pub const ACCENT_SWATCHES: &[&str] = &[
    "#0078D4", "#005A9E", "#0099BC", "#00B294", "#107C10", "#7A7574", "#515C6B", "#4C4A48",
    "#8E44AD", "#B146C2", "#E3008C", "#D13438", "#E74856", "#CA5010", "#F7630C", "#FFB900",
    "#0063B1", "#004E8C", "#00B7C3", "#038387", "#018574", "#0B6A0B", "#10893E", "#00CC6A",
    "#498205", "#7FBA00", "#8764B8", "#744DA9", "#6B69D6", "#C239B3", "#9A0089", "#E81123",
    "#C50F1F", "#DA3B01", "#EF6950", "#FED100",
];

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub title_bg: Rgba,
    pub title_fg: Rgba,
    pub title_hover: Rgba,
    pub window_bg: Rgba,
    pub toolbar_bg: Rgba,
    pub field_bg: Rgba,
    pub field_border: Rgba,
    pub tab_inactive_bg: Rgba,
    pub tab_active_bg: Rgba,
    pub tab_selected_fg: Rgba,
    pub chrome_fg: Rgba,
    pub muted_fg: Rgba,
    pub accent: Rgba,
    pub accent_light: Rgba,
    pub title_brand_accent: Rgba,
    pub close_hover_bg: Rgba,
    pub panel_bg: Rgba,
    pub border: Rgba,
}

impl ThemePalette {
    pub fn resolve(mode: ThemeMode, accent_hex: &str) -> Self {
        let is_dark = match mode {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => detect_os_dark(),
        };

        let accent_u32 = parse_hex_color(accent_hex).unwrap_or_else(detect_os_accent);
        let accent = rgb(accent_u32);
        let accent_light = rgb(lighten_rgb(accent_u32, 0.58));
        let title_brand_accent = if is_dark {
            rgb(lighten_rgb(accent_u32, 0.65))
        } else {
            accent
        };
        let tab_selected_fg = contrast_for(accent_u32);

        if is_dark {
            Self {
                is_dark: true,
                title_bg: rgb(0x333338),
                title_fg: rgb(0xCFCFCF),
                title_hover: rgb(0x45454B),
                window_bg: rgb(0x2B2B2E),
                toolbar_bg: rgb(0x2B2B2E),
                field_bg: rgb(0x3A3A40),
                field_border: rgb(0x4A4A52),
                tab_inactive_bg: rgb(0x333338),
                tab_active_bg: accent,
                tab_selected_fg,
                chrome_fg: rgb(0xE6E6E6),
                muted_fg: rgb(0x9E9EA8),
                accent,
                accent_light,
                title_brand_accent,
                close_hover_bg: rgb(0xE81123),
                panel_bg: rgb(0x323237),
                border: rgb(0x45454D),
            }
        } else {
            Self {
                is_dark: false,
                title_bg: rgb(0xF1F1F4),
                title_fg: rgb(0x2E2E2E),
                title_hover: rgb(0xDCDCE1),
                window_bg: rgb(0xFAFAFA),
                toolbar_bg: rgb(0xFAFAFA),
                field_bg: rgb(0xFFFFFF),
                field_border: rgb(0xCDCDD3),
                tab_inactive_bg: rgb(0xEDEDF0),
                tab_active_bg: accent,
                tab_selected_fg,
                chrome_fg: rgb(0x1F1F1F),
                muted_fg: rgb(0x666670),
                accent,
                accent_light,
                title_brand_accent,
                close_hover_bg: rgb(0xE81123),
                panel_bg: rgb(0xF3F3F6),
                border: rgb(0xD8D8DF),
            }
        }
    }

    /// Builds a flat Visual Studio-integrated palette from VSColorTheme hex colors.
    /// Automatically derives light/dark mode from the background luminance.
    pub fn from_vs_theme(bg_hex: &str, fg_hex: &str, accent_hex: &str) -> Self {
        let bg_u32 = parse_hex_color(bg_hex).unwrap_or(0x252526);
        let fg_u32 = parse_hex_color(fg_hex).unwrap_or(0xF1F1F1);
        let accent_u32 = parse_hex_color(accent_hex).unwrap_or(0x007ACC);

        let is_dark = relative_luminance(bg_u32) < 0.5;
        let bg = rgb(bg_u32);
        let fg = rgb(fg_u32);
        let accent = rgb(accent_u32);
        let accent_light = rgb(lighten_rgb(accent_u32, 0.58));
        let title_brand_accent = if is_dark {
            rgb(lighten_rgb(accent_u32, 0.65))
        } else {
            accent
        };
        let tab_selected_fg = contrast_for(accent_u32);

        Self {
            is_dark,
            title_bg: bg,
            title_fg: fg,
            title_hover: rgb(blend_rgb(bg_u32, fg_u32, 0.12)),
            window_bg: bg,
            toolbar_bg: bg,
            field_bg: rgb(blend_rgb(bg_u32, fg_u32, if is_dark { 0.08 } else { 0.04 })),
            field_border: rgb(blend_rgb(bg_u32, fg_u32, 0.28)),
            tab_inactive_bg: bg,
            tab_active_bg: accent,
            tab_selected_fg,
            chrome_fg: fg,
            muted_fg: rgb(blend_rgb(fg_u32, bg_u32, 0.35)),
            accent,
            accent_light,
            title_brand_accent,
            close_hover_bg: rgb(0xE81123),
            panel_bg: rgb(blend_rgb(bg_u32, fg_u32, if is_dark { 0.04 } else { 0.03 })),
            border: rgb(blend_rgb(bg_u32, fg_u32, 0.18)),
        }
    }
}

pub fn blend_rgb(a: u32, b: u32, t: f64) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ar = ((a >> 16) & 0xFF) as f64;
    let ag = ((a >> 8) & 0xFF) as f64;
    let ab = (a & 0xFF) as f64;
    let br = ((b >> 16) & 0xFF) as f64;
    let bg = ((b >> 8) & 0xFF) as f64;
    let bb = (b & 0xFF) as f64;
    let r = (ar + (br - ar) * t).round().clamp(0.0, 255.0) as u32;
    let g = (ag + (bg - ag) * t).round().clamp(0.0, 255.0) as u32;
    let bl = (ab + (bb - ab) * t).round().clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | bl
}

fn relative_luminance(rgb_val: u32) -> f64 {
    let r = ((rgb_val >> 16) & 0xFF) as f64;
    let g = ((rgb_val >> 8) & 0xFF) as f64;
    let b = (rgb_val & 0xFF) as f64;
    (0.299 * r + 0.587 * g + 0.114 * b) / 255.0
}

pub fn parse_hex_color(hex: &str) -> Option<u32> {
    let trimmed = hex.trim();
    if trimmed.len() != 7 || !trimmed.starts_with('#') {
        return None;
    }
    u32::from_str_radix(&trimmed[1..], 16).ok()
}

pub fn is_valid_hex_color(hex: &str) -> bool {
    parse_hex_color(hex).is_some()
}

pub fn lighten_rgb(rgb_val: u32, amount: f64) -> u32 {
    let t = amount.clamp(0.0, 1.0);
    let r = ((rgb_val >> 16) & 0xFF) as f64;
    let g = ((rgb_val >> 8) & 0xFF) as f64;
    let b = (rgb_val & 0xFF) as f64;
    let lr = (r + (255.0 - r) * t).round().clamp(0.0, 255.0) as u32;
    let lg = (g + (255.0 - g) * t).round().clamp(0.0, 255.0) as u32;
    let lb = (b + (255.0 - b) * t).round().clamp(0.0, 255.0) as u32;
    (lr << 16) | (lg << 8) | lb
}

fn contrast_for(rgb_val: u32) -> Rgba {
    let r = ((rgb_val >> 16) & 0xFF) as f64;
    let g = ((rgb_val >> 8) & 0xFF) as f64;
    let b = (rgb_val & 0xFF) as f64;
    let lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
    if lum > 0.6 {
        rgb(0x000000)
    } else {
        rgb(0xFFFFFF)
    }
}

#[cfg(windows)]
pub fn detect_os_dark() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) =
        hkcu.open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
    {
        if let Ok(val) = key.get_value::<u32, _>("AppsUseLightTheme") {
            return val == 0;
        }
    }
    true
}

#[cfg(not(windows))]
pub fn detect_os_dark() -> bool {
    true
}

#[cfg(windows)]
pub fn detect_os_accent() -> u32 {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey("Software\\Microsoft\\Windows\\DWM") {
        if let Ok(dword) = key.get_value::<u32, _>("AccentColor") {
            // DWM AccentColor is 0xAABBGGRR
            let r = dword & 0xFF;
            let g = (dword >> 8) & 0xFF;
            let b = (dword >> 16) & 0xFF;
            return (r << 16) | (g << 8) | b;
        }
    }
    0x0078D4
}

#[cfg(not(windows))]
pub fn detect_os_accent() -> u32 {
    0x0078D4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_validation() {
        assert_eq!(parse_hex_color("#0078D4"), Some(0x0078D4));
        assert_eq!(parse_hex_color(" #ff00aa "), Some(0xFF00AA));
        assert_eq!(parse_hex_color("0078D4"), None);
        assert_eq!(parse_hex_color("#12345"), None);
        assert_eq!(parse_hex_color("#GGGGGG"), None);
    }

    #[test]
    fn lighten_rgb_moves_toward_white() {
        let base = 0x0078D4;
        let light = lighten_rgb(base, 0.58);
        assert!(((light >> 16) & 0xFF) > ((base >> 16) & 0xFF));
        assert!(((light >> 8) & 0xFF) > ((base >> 8) & 0xFF));
        assert!((light & 0xFF) > (base & 0xFF));
    }

    #[test]
    fn from_vs_theme_detects_dark_and_light() {
        let dark = ThemePalette::from_vs_theme("#252526", "#F1F1F1", "#007ACC");
        assert!(dark.is_dark);
        assert_eq!(dark.window_bg, rgb(0x252526));
        assert_eq!(dark.chrome_fg, rgb(0xF1F1F1));
        assert_eq!(dark.accent, rgb(0x007ACC));

        let light = ThemePalette::from_vs_theme("#F5F5F5", "#1E1E1E", "#005A9E");
        assert!(!light.is_dark);
        assert_eq!(light.window_bg, rgb(0xF5F5F5));
        assert_eq!(light.chrome_fg, rgb(0x1E1E1E));
        assert_eq!(light.accent, rgb(0x005A9E));

        let fallback = ThemePalette::from_vs_theme("invalid", "", "nope");
        assert!(fallback.is_dark);
        assert_eq!(fallback.window_bg, rgb(0x252526));
    }

    #[test]
    fn swatch_count_is_36() {
        assert_eq!(ACCENT_SWATCHES.len(), 36);
        for s in ACCENT_SWATCHES {
            assert!(is_valid_hex_color(s), "invalid swatch {s}");
        }
    }
}
