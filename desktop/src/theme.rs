use gpui::{Hsla, IntoElement, Rgba, SharedString, WindowAppearance, div, prelude::*, px, rgb};
use gpui_component::{Icon, IconName};

use crate::preferences::Appearance;

#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Rgba,
    pub input: Rgba,
    pub surface: Rgba,
    pub control: Rgba,
    pub border: Rgba,
    pub primary: Rgba,
    pub secondary: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub accent_fill: Rgba,
    pub on_accent: Rgba,
    pub selected: Rgba,
    pub success: Rgba,
    pub amber: Rgba,
    pub error: Rgba,
}

impl Palette {
    pub fn dark(appearance: Appearance, system: WindowAppearance) -> bool {
        match appearance {
            Appearance::Dark => true,
            Appearance::Light => false,
            Appearance::System => matches!(
                system,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        }
    }

    pub fn new(dark: bool, accent_color: u32) -> Self {
        let shade = |dark_color, light_color| rgb(if dark { dark_color } else { light_color });
        let accent = rgb(accent_color & 0xFFFFFF);
        let accent_fill = Rgba {
            r: accent.r * 0.85,
            g: accent.g * 0.85,
            b: accent.b * 0.85,
            a: accent.a,
        };
        let accent_text = if dark { accent } else { accent_fill };
        let on_accent = contrast_foreground(accent_fill);
        Self {
            background: shade(0x09090B, 0xFAFAFA),
            input: shade(0x27272A, 0xF4F4F5),
            surface: shade(0x18181B, 0xFFFFFF),
            control: shade(0x1C1C20, 0xEFF1F5),
            border: shade(0x2E2E33, 0xDCE0E8),
            primary: shade(0xFAFAFA, 0x171C26),
            secondary: shade(0xA1A1AA, 0x52525B),
            muted: shade(0x71717A, 0x71717A),
            accent: accent_text,
            accent_fill,
            on_accent,
            selected: shade(0x18263E, 0xDCEDFF),
            success: shade(0x4ADE80, 0x15803D),
            amber: shade(0xFBBF24, 0xA15B09),
            error: shade(0xFB7185, 0xAE2941),
        }
    }

    pub fn surface(self) -> gpui::Div {
        div()
            .bg(self.surface)
            .border_1()
            .border_color(self.border)
            .rounded(px(11.0))
    }

    pub fn icon(self, name: IconName, color: Rgba) -> Icon {
        Icon::new(name).text_color(color)
    }

    pub fn badge(self, text: impl Into<SharedString>, color: Rgba) -> impl IntoElement {
        div()
            .text_size(px(11.0))
            .text_color(color)
            .font_weight(gpui::FontWeight::MEDIUM)
            .bg(Hsla::from(color).opacity(0.13))
            .rounded(px(5.0))
            .px_1p5()
            .py_0p5()
            .child(text.into())
    }
}

pub fn contrast_foreground(color: Rgba) -> Rgba {
    let linear = |value: f32| {
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = 0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b);
    rgb(if luminance <= 0.179 {
        0xFFFFFF
    } else {
        0x09090B
    })
}
