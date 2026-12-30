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

#[derive(Clone, Copy, PartialEq)]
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
    pub accent_hover: Rgba,
    pub on_accent: Rgba,
    pub selected: Rgba,
    pub success: Rgba,
    pub amber: Rgba,
    pub error: Rgba,
}

pub(crate) const ACCENTS: [(&str, u32); 12] = [
    ("Blue", 0x3B82F6),
    ("Sky", 0x0EA5E9),
    ("Cyan", 0x06B6D4),
    ("Teal", 0x14B8A6),
    ("Emerald", 0x10B981),
    ("Green", 0x22C55E),
    ("Amber", 0xF59E0B),
    ("Orange", 0xF97316),
    ("Red", 0xEF4444),
    ("Pink", 0xEC4899),
    ("Violet", 0x8B5CF6),
    ("Indigo", 0x6366F1),
];

impl ThemePreset {
    pub(crate) const ALL: [Self; 8] = [
        Self::Graphite,
        Self::Obsidian,
        Self::Slate,
        Self::Iris,
        Self::Lagoon,
        Self::Forest,
        Self::Sand,
        Self::Rose,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Graphite => "Graphite",
            Self::Obsidian => "Obsidian",
            Self::Slate => "Slate",
            Self::Iris => "Iris",
            Self::Lagoon => "Lagoon",
            Self::Forest => "Forest",
            Self::Sand => "Sand",
            Self::Rose => "Rose",
        }
    }

    // Surfaces (background, title bar, pane, input, surface, control, border)
    // and foregrounds (primary, secondary, muted, tertiary).
    fn tones(self, dark: bool) -> ([u32; 7], [u32; 4]) {
        match (self, dark) {
            (Self::Graphite, true) => (
                [
                    0x151515, 0x222221, 0x1A1A19, 0x1A1A19, 0x232322, 0x2C2C2A, 0x383836,
                ],
                [0xF3F2EF, 0xBDBCB6, 0x9C9B95, 0x80807B],
            ),
            (Self::Graphite, false) => (
                [
                    0xF9F8F6, 0xEFEEEA, 0xF4F3F0, 0xF5F4F1, 0xFFFFFF, 0xEDECE8, 0xDEDDD8,
                ],
                [0x252422, 0x575550, 0x66645E, 0x807E77],
            ),
            (Self::Obsidian, true) => (
                [
                    0x050507, 0x101013, 0x0B0B0E, 0x08080B, 0x161619, 0x222226, 0x35353B,
                ],
                [0xFAFAFC, 0xC9C9CE, 0xA2A2AA, 0x83838E],
            ),
            (Self::Obsidian, false) => (
                [
                    0xFFFFFF, 0xF4F4F6, 0xFAFAFB, 0xFFFFFF, 0xFFFFFF, 0xE9E9ED, 0xD4D4DA,
                ],
                [0x111114, 0x414148, 0x60606A, 0x777783],
            ),
            (Self::Slate, true) => (
                [
                    0x0E1521, 0x192538, 0x141E2E, 0x101927, 0x1D2A3D, 0x273750, 0x354965,
                ],
                [0xEDF4FF, 0xB8C9DF, 0x97ABC6, 0x7890AF],
            ),
            (Self::Slate, false) => (
                [
                    0xF2F6FC, 0xE1EAF6, 0xEBF1FA, 0xF6FAFF, 0xFDFEFF, 0xE2EBF7, 0xC8D6EA,
                ],
                [0x192943, 0x415572, 0x536680, 0x6A809D],
            ),
            (Self::Iris, true) => (
                [
                    0x171523, 0x27233B, 0x1F1C30, 0x191725, 0x2A2640, 0x36314F, 0x484163,
                ],
                [0xF4F0FF, 0xC8C0E5, 0xAFA3CF, 0x9084AE],
            ),
            (Self::Iris, false) => (
                [
                    0xF8F6FF, 0xECE7FA, 0xF2EEFD, 0xFAF9FF, 0xFEFDFF, 0xECE7F8, 0xD9D1EB,
                ],
                [0x2A2340, 0x544B70, 0x685E82, 0x80749B],
            ),
            (Self::Lagoon, true) => (
                [
                    0x09191F, 0x102C35, 0x0D222B, 0x0A1C23, 0x15313A, 0x1C3F48, 0x2B505A,
                ],
                [0xE4F8FA, 0xB1D3D7, 0x8DB5BC, 0x69959E],
            ),
            (Self::Lagoon, false) => (
                [
                    0xF2FAFC, 0xDCEFF3, 0xE8F5F7, 0xF6FCFD, 0xFBFEFF, 0xDDEFF2, 0xC1DBE0,
                ],
                [0x12313B, 0x355E68, 0x4A6A74, 0x65848D],
            ),
            (Self::Forest, true) => (
                [
                    0x101A16, 0x1D2A23, 0x16221C, 0x122019, 0x203027, 0x2B3C32, 0x3B5042,
                ],
                [0xECF5ED, 0xBFD1C3, 0x9DB6A3, 0x809888],
            ),
            (Self::Forest, false) => (
                [
                    0xF4F8F2, 0xE3EEE2, 0xEBF3E9, 0xF7FBF6, 0xFDFFFB, 0xE2EDE1, 0xCADBC9,
                ],
                [0x20372A, 0x445F4D, 0x576D5E, 0x718877],
            ),
            (Self::Sand, true) => (
                [
                    0x1C1815, 0x2D2620, 0x241F1A, 0x211B17, 0x312921, 0x40352B, 0x534437,
                ],
                [0xFBF2E5, 0xD9C5AC, 0xBAA68D, 0x9D886F],
            ),
            (Self::Sand, false) => (
                [
                    0xFBF6ED, 0xF2E7D5, 0xF7EFDF, 0xFDF8EF, 0xFFFDF7, 0xF3E8D6, 0xE0D2BC,
                ],
                [0x382C21, 0x65513C, 0x746048, 0x927B5E],
            ),
            (Self::Rose, true) => (
                [
                    0x201519, 0x332128, 0x2A1B21, 0x23181D, 0x37252C, 0x472F38, 0x5D404B,
                ],
                [0xFFF0F3, 0xE1BEC9, 0xC49DAB, 0xA17B89],
            ),
            (Self::Rose, false) => (
                [
                    0xFFF6F6, 0xF7E4E7, 0xFCEEF0, 0xFFF8F8, 0xFFFEFD, 0xF7E5E8, 0xEACED4,
                ],
                [0x41252E, 0x704955, 0x805663, 0x9F7381],
            ),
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
        let (surfaces, text) = preset.tones(dark);
        let [background, title_bar, pane, input, surface, control, border] = surfaces.map(rgb);
        let [primary, secondary, muted, tertiary] = text.map(rgb);
        let accent_fill = accent.blend(Rgba { a: 0.15, ..rgb(0) });
        let on_accent = contrast_foreground(accent_fill);
        // Keep the label legible on hover by moving the fill away from its foreground.
        let accent_hover = accent_fill.blend(Rgba {
            a: 0.1,
            ..rgb(if on_accent == rgb(0) { 0xFFFFFF } else { 0 })
        });
        let selected = surface.blend(Rgba { a: 0.16, ..accent });
        // Keep the user's swatch for fills. Text also has to work on highlighted rows.
        let accent_text = readable_accent(accent, [selected, control, title_bar], dark);
        Self {
            background,
            title_bar,
            pane,
            input,
            surface,
            control,
            border,
            primary,
            secondary,
            muted,
            tertiary,
            accent: accent_text,
            accent_fill,
            accent_hover,
            on_accent,
            selected,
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

fn luminance(color: Rgba) -> f32 {
    let linear = |value: f32| {
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

fn readable_accent(accent: Rgba, backgrounds: [Rgba; 3], dark: bool) -> Rgba {
    let levels = backgrounds.map(luminance);
    let (target, limit) = if dark {
        let brightest = levels.into_iter().fold(0.0, f32::max);
        (rgb(0xFFFFFF), (brightest + 0.05) * 4.5 - 0.05)
    } else {
        let darkest = levels.into_iter().fold(1.0, f32::min);
        (rgb(0), (darkest + 0.05) / 4.5 - 0.05)
    };
    for step in 3..20 {
        let color = accent.blend(Rgba {
            a: step as f32 * 0.05,
            ..target
        });
        let value = luminance(color);
        if (dark && value >= limit) || (!dark && value <= limit) {
            return color;
        }
    }
    target
}

pub fn contrast_foreground(color: Rgba) -> Rgba {
    rgb(if luminance(color) <= 0.179 {
        0xFFFFFF
    } else {
        0x000000
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Rgba, b: Rgba) -> f32 {
        let a = luminance(a) + 0.05;
        let b = luminance(b) + 0.05;
        a.max(b) / a.min(b)
    }

    #[test]
    fn all_presets_keep_text_readable_in_both_modes() {
        for preset in ThemePreset::ALL {
            for dark in [false, true] {
                for (name, accent) in ACCENTS {
                    let p = Palette::new(dark, accent, preset);
                    for bg in [
                        p.background,
                        p.title_bar,
                        p.pane,
                        p.input,
                        p.surface,
                        p.control,
                    ] {
                        for fg in [p.primary, p.secondary, p.muted, p.accent] {
                            assert!(
                                contrast(fg, bg) >= 4.5,
                                "{} dark={dark} {name} {fg:?} on {bg:?}",
                                preset.name()
                            );
                        }
                    }
                    assert!(contrast(p.accent, p.selected) >= 4.5);
                    assert!(contrast(p.on_accent, p.accent_fill) >= 4.5);
                    assert!(contrast(p.on_accent, p.accent_hover) >= 4.5);
                }
            }
        }
    }
}
