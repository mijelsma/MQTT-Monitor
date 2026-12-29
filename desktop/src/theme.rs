use gpui_kit::component::{
    Icon, Selectable, Sizable,
    button::{Button, ButtonVariant, ButtonVariants},
    tag::Tag,
};
use gpui_kit::{
    BoxShadow, ElementId, FontWeight, Hsla, IntoElement, Rgba, SharedString, WindowAppearance,
    base::Button as BaseButton, div, point, prelude::*, px, relative, rgb,
};

use crate::preferences::{Appearance, ThemePreset};

pub(crate) fn selection_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
) -> Button {
    Button::new(id)
        .small()
        .label(label)
        .with_variant(if selected {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Default
        })
        .when(selected, |button| button.font_weight(FontWeight::SEMIBOLD))
        .selected(selected)
        .toggled(selected)
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Rgba,
    pub title_bar: Rgba,
    pub pane: Rgba,
    pub input: Rgba,
    pub surface: Rgba,
    pub control: Rgba,
    pub border: Rgba,
    pub primary: Rgba,
    pub secondary: Rgba,
    pub muted: Rgba,
    pub tertiary: Rgba,
    pub accent: Rgba,
    pub accent_fill: Rgba,
    pub on_accent: Rgba,
    pub selected: Rgba,
    pub success: Rgba,
    pub amber: Rgba,
    pub error: Rgba,
}

struct Surfaces {
    background: u32,
    title_bar: u32,
    pane: u32,
    input: u32,
    surface: u32,
    control: u32,
    border: u32,
}

impl Surfaces {
    fn new(preset: ThemePreset, dark: bool) -> Self {
        let [background, title_bar, pane, input, surface, control, border] = match (preset, dark) {
            (ThemePreset::Graphite, true) => [
                0x151515, 0x222221, 0x1A1A19, 0x1A1A19, 0x232322, 0x2C2C2A, 0x383836,
            ],
            (ThemePreset::Graphite, false) => [
                0xF9F8F6, 0xEFEEEA, 0xF4F3F0, 0xF5F4F1, 0xFFFFFF, 0xEDECE8, 0xDEDDD8,
            ],
            (ThemePreset::Slate, true) => [
                0x111823, 0x1D2839, 0x182130, 0x182130, 0x202B3D, 0x293950, 0x374963,
            ],
            (ThemePreset::Slate, false) => [
                0xEDF3FA, 0xDDE7F4, 0xE5EDF8, 0xF0F5FB, 0xF9FCFF, 0xE1EAF7, 0xCDD9EB,
            ],
            (ThemePreset::Forest, true) => [
                0x121B17, 0x1E2D25, 0x17231D, 0x17231D, 0x213127, 0x2B3D32, 0x384E41,
            ],
            (ThemePreset::Forest, false) => [
                0xEDF4EF, 0xDDEBE1, 0xE5EFE7, 0xF0F6F1, 0xFAFDFB, 0xE1EDE4, 0xCBDECF,
            ],
            (ThemePreset::Sand, true) => [
                0x1F1815, 0x302620, 0x271E19, 0x271E19, 0x322720, 0x41332A, 0x504136,
            ],
            (ThemePreset::Sand, false) => [
                0xFAF2E6, 0xF0E3D0, 0xF6EADC, 0xFBF4E9, 0xFFFAF3, 0xF2E6D5, 0xE4D4BF,
            ],
        };
        Self {
            background,
            title_bar,
            pane,
            input,
            surface,
            control,
            border,
        }
    }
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

    pub fn new(dark: bool, accent_color: u32, preset: ThemePreset) -> Self {
        let shade = |dark_color, light_color| rgb(if dark { dark_color } else { light_color });
        let accent = rgb(accent_color & 0xFFFFFF);
        let accent_fill = Rgba {
            r: accent.r * 0.85,
            g: accent.g * 0.85,
            b: accent.b * 0.85,
            a: accent.a,
        };
        let accent_text = if dark {
            accent.blend(Rgba {
                a: 0.15,
                ..rgb(0xFFFFFF)
            })
        } else {
            accent_fill
        };
        let tones = Surfaces::new(preset, dark);
        let surface = rgb(tones.surface);
        let on_accent = contrast_foreground(accent_fill);
        Self {
            background: rgb(tones.background),
            title_bar: rgb(tones.title_bar),
            pane: rgb(tones.pane),
            input: rgb(tones.input),
            surface,
            control: rgb(tones.control),
            border: rgb(tones.border),
            primary: shade(0xF3F2EF, 0x252422),
            secondary: shade(0xB6B5AF, 0x575550),
            muted: shade(0x94938D, 0x6E6C65),
            tertiary: shade(0x767671, 0x77756E),
            accent: accent_text,
            accent_fill,
            on_accent,
            selected: surface.blend(Rgba { a: 0.16, ..accent }),
            success: shade(0x62D1A2, 0x16764C),
            amber: shade(0xFBBF24, 0xA15B09),
            error: shade(0xFB7185, 0xAE2941),
        }
    }

    pub fn surface(self) -> gpui_kit::Div {
        div()
            .bg(self.surface)
            .border_1()
            .border_color(self.border)
            .rounded(px(11.0))
    }

    pub(crate) fn edit_target(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
    ) -> BaseButton {
        BaseButton::new(id)
            .accessibility_label(label)
            .cursor_pointer()
            .rounded(px(7.0))
            .line_height(relative(1.3))
            .hover(move |style| style.bg(self.control))
            .focus_visible(move |style| {
                style.shadow(vec![BoxShadow {
                    color: self.accent.into(),
                    offset: point(px(0.0), px(0.0)),
                    blur_radius: px(0.0),
                    spread_radius: px(2.0),
                    inset: true,
                }])
            })
    }

    pub fn icon(self, name: impl Into<Icon>, color: Rgba) -> Icon {
        Icon::new(name).text_color(color)
    }

    pub(crate) fn delete_button(self, id: impl Into<ElementId>, label: &'static str) -> Button {
        Button::new(id)
            .small()
            .ghost()
            .icon(gpui_kit::assets::IconName::Trash)
            .text_color(self.error)
            .tooltip(label)
    }

    pub fn badge(self, text: impl Into<SharedString>, color: Rgba) -> impl IntoElement {
        Tag::custom(
            Hsla::from(color).opacity(0.13),
            color.into(),
            gpui_kit::transparent_black(),
        )
        .small()
        .text_size(px(11.0))
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .rounded(px(5.0))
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
