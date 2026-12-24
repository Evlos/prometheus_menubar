use gpui::{Rgba, Window, WindowAppearance, rgb, rgba};

pub const UI_FONT: &str = "Segoe UI Variable Text";
pub const UI_FONT_DISPLAY: &str = "Segoe UI Variable Display";
pub const MONO_FONT: &str = "Cascadia Mono";

#[derive(Clone, Copy)]
pub struct Theme {
    pub window_bg: Rgba,
    pub card_bg: Rgba,
    pub card_border: Rgba,
    pub row_bg: Rgba,
    pub row_border: Rgba,
    pub field_bg: Rgba,
    pub field_border: Rgba,
    pub text: Rgba,
    pub text_secondary: Rgba,
    pub text_muted: Rgba,
    pub accent: Rgba,
    pub accent_hover: Rgba,
    pub accent_text: Rgba,
    pub control_bg: Rgba,
    pub control_hover: Rgba,
    pub control_border: Rgba,
    pub selected_bg: Rgba,
    pub hover_bg: Rgba,
    pub divider: Rgba,
    pub success: Rgba,
    pub danger: Rgba,
    pub danger_hover_bg: Rgba,
    pub warning: Rgba,
    pub switch_off: Rgba,
    pub knob: Rgba,
    pub bar_bg: Rgba,
    pub bar_border: Rgba,
    pub bar_track: Rgba,
    /// the reference design style bars: quota used (pink) and elapsed time (green).
    pub quota_bar: Rgba,
    pub time_bar: Rgba,
    pub popover_bg: Rgba,
}

impl Theme {
    pub fn for_window(window: &Window) -> Self {
        match window.appearance() {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            _ => Self::light(),
        }
    }

    pub fn light() -> Self {
        Self {
            window_bg: rgba(0xF3F3F3E6),
            card_bg: rgba(0xFFFFFFC4),
            card_border: rgba(0x00000014),
            row_bg: rgba(0xFFFFFF9E),
            row_border: rgba(0x00000012),
            field_bg: rgba(0xFFFFFFE0),
            field_border: rgba(0x00000029),
            text: rgb(0x1A1A1A),
            text_secondary: rgb(0x5A5A5A),
            text_muted: rgb(0x787878),
            accent: rgb(0x0067C0),
            accent_hover: rgb(0x1975C5),
            accent_text: rgb(0xFFFFFF),
            control_bg: rgba(0xFFFFFFB8),
            control_hover: rgba(0x0000000D),
            control_border: rgba(0x00000022),
            selected_bg: rgba(0x0067C01C),
            hover_bg: rgba(0x0000000A),
            divider: rgba(0x00000014),
            success: rgb(0x0F7B0F),
            danger: rgb(0xC42B1C),
            danger_hover_bg: rgba(0xC42B1C16),
            warning: rgb(0x9D5D00),
            switch_off: rgba(0x00000042),
            knob: rgb(0xFFFFFF),
            bar_bg: rgba(0xFFFFFFF0),
            bar_border: rgba(0x0000001C),
            bar_track: rgba(0x0000001F),
            quota_bar: rgb(0xB83A8A),
            time_bar: rgb(0x1D9B3C),
            popover_bg: rgba(0xFFFFFFF7),
        }
    }

    pub fn dark() -> Self {
        Self {
            window_bg: rgba(0x202020E6),
            card_bg: rgba(0x2D2D2DCC),
            card_border: rgba(0xFFFFFF16),
            row_bg: rgba(0xFFFFFF0A),
            row_border: rgba(0xFFFFFF12),
            field_bg: rgba(0x1B1B1BCC),
            field_border: rgba(0xFFFFFF2E),
            text: rgb(0xFFFFFF),
            text_secondary: rgb(0xC8C8C8),
            text_muted: rgb(0x9C9C9C),
            accent: rgb(0x4CC2FF),
            accent_hover: rgb(0x6FCBFF),
            accent_text: rgb(0x001A26),
            control_bg: rgba(0xFFFFFF10),
            control_hover: rgba(0xFFFFFF1C),
            control_border: rgba(0xFFFFFF2A),
            selected_bg: rgba(0x4CC2FF24),
            hover_bg: rgba(0xFFFFFF0D),
            divider: rgba(0xFFFFFF17),
            success: rgb(0x6CCB5F),
            danger: rgb(0xFF99A4),
            danger_hover_bg: rgba(0xFF99A424),
            warning: rgb(0xFCE100),
            switch_off: rgba(0xFFFFFF42),
            knob: rgb(0xFFFFFF),
            bar_bg: rgba(0x2B2B2BF2),
            bar_border: rgba(0xFFFFFF1F),
            bar_track: rgba(0xFFFFFF24),
            quota_bar: rgb(0xE77BC3),
            time_bar: rgb(0x2EE74C),
            popover_bg: rgba(0x2B2B2BFA),
        }
    }
}
