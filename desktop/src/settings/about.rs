use super::*;
use gpui_kit::assets::IconName as Glyph;

const RELEASES: &str = "https://github.com/mijelsma/MQTT-Monitor/releases";
const AUTHOR: &str = "Michel Jelsma";

#[cfg(any(target_os = "macos", windows))]
const VERSION: &str = crate::updates::VERSION;
#[cfg(not(any(target_os = "macos", windows)))]
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn platform() -> String {
    let os = match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "ios" => "iPadOS",
        "linux" => "Linux",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "ARM64",
        "x86_64" => "x64",
        other => other,
    };
    match option_env!("MQTT_BUILD_NUMBER") {
        Some(build) => format!("Build {build} · {os} {arch}"),
        None => format!("{os} {arch}"),
    }
}

impl Workspace {
    pub(super) fn about_view(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let platform = platform();
        let details = format!("MQTT Monitor {VERSION} · {platform}");
        let identity = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .h(px(116.))
                    .overflow_hidden()
                    .child(
                        gpui_kit::svg()
                            .data(include_bytes!("topics.svg"))
                            .w(px(600.))
                            .h(px(116.))
                            .flex_shrink_0()
                            .text_color(theme.accent),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(gpui_kit::img("monitor-app.png").size(px(84.))),
                    ),
            )
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(27.))
                    .line_height(px(34.))
                    .child("MQTT Monitor"),
            )
            .child(div().text_size(px(14.)).text_color(theme.secondary).child(
                crate::i18n::localized!("Made by {AUTHOR}", "Gemaakt door {AUTHOR}"),
            ))
            .child(
                theme
                    .edit_target("copy-build-details", tr("Copy version info"))
                    .debug_selector(|| "mqtt-copy-build".into())
                    .mt_1()
                    .px_2()
                    .py_1()
                    .gap_1p5()
                    .items_center()
                    .flex_wrap()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(theme.muted)
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.accent)
                            .child(format!("v{VERSION}")),
                    )
                    .child("·")
                    .child(platform)
                    .child(theme.icon(IconName::Copy, theme.muted).size(px(13.)))
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tr("Copy version info"))
                            .build(window, cx)
                    })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(details.clone()));
                        view.report(tr("Version info copied.").into(), false, cx);
                    })),
            );
        let page = div()
            .w_full()
            .max_w(px(610.))
            .mx_auto()
            .flex()
            .flex_col()
            .gap_5()
            .child(identity);
        #[cfg(any(target_os = "macos", windows))]
        let page = page.child(self.update_settings(theme, cx));
        page.child(project_links(theme)).into_any_element()
    }

    #[cfg(any(target_os = "macos", windows))]
    fn update_settings(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        use crate::updates::{State, enabled};
        let panel = theme.surface().overflow_hidden();
        if !enabled() {
            return panel
                .child(setting_row(
                    theme,
                    tr("Development build"),
                    tr("Automatic updates are off for this build."),
                    Button::new("view-releases")
                        .small()
                        .outline()
                        .rounded(px(7.))
                        .label(tr("Releases"))
                        .icon(Glyph::ExternalLink)
                        .on_click(|_, _, cx| cx.open_url(RELEASES)),
                ))
                .into_any_element();
        }
        let busy = matches!(self.update_state, State::Checking | State::Downloading);
        let (status, detail, label) = match &self.update_state {
            State::Idle => (
                tr("Software updates"),
                tr("Check for a newer version.").to_owned(),
                tr("Check now"),
            ),
            State::Checking => (tr("Checking…"), String::new(), tr("Check now")),
            State::Current => (
                tr("Up to date"),
                tr("You are using the latest version.").to_owned(),
                tr("Check now"),
            ),
            State::Available(v) => (
                tr("Update available"),
                format!("MQTT Monitor {v}"),
                tr("Download"),
            ),
            State::Downloading => (
                tr("Downloading and verifying…"),
                String::new(),
                tr("Download"),
            ),
            State::Ready(v, _) => (
                tr("Ready to install"),
                format!("MQTT Monitor {v}"),
                tr("Install and restart"),
            ),
            State::Failed(reason) => (tr("Update failed"), reason.clone(), tr("Try again")),
        };
        let mut card = panel.child(setting_row(
            theme,
            status,
            detail,
            Button::new("check-updates")
                .small()
                .primary()
                .rounded(px(7.))
                .label(label)
                .disabled(busy)
                .on_click(cx.listener(|view, _, _, cx| match view.update_state {
                    State::Available(_) => view.download_update(cx),
                    State::Ready(..) => view.install_update(cx),
                    _ => view.check_updates(cx),
                })),
        ));
        if let State::Available(version) | State::Ready(version, _) = &self.update_state {
            let url = format!("https://github.com/mijelsma/MQTT-Monitor/releases/tag/v{version}");
            card = card.child(
                Button::new("release-notes")
                    .ghost()
                    .small()
                    .label(tr("Release notes"))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        card.child(Self::toggle(
            theme,
            "auto-update",
            tr("Check at startup"),
            tr("Ask before downloading or installing."),
            self.preferences.check_updates,
            |prefs, v| prefs.check_updates = v,
            cx,
        ))
        .child(setting_row(
            theme,
            tr("Include beta releases"),
            tr("Also look for preview versions."),
            Switch::new("beta-updates")
                .checked(self.preferences.beta_updates)
                .disabled(busy)
                .on_click(cx.listener(|view, v: &bool, _, cx| {
                    view.preferences.beta_updates = *v;
                    view.save(cx);
                    view.check_updates(cx);
                })),
        ))
        .into_any_element()
    }
}

fn project_links(theme: Palette) -> impl IntoElement {
    let links = [
        (Glyph::FileText, tr("Release notes"), RELEASES),
        (
            Glyph::Bug,
            tr("Report an issue"),
            "https://github.com/mijelsma/MQTT-Monitor/issues/new",
        ),
        (
            Glyph::Code,
            tr("Source code"),
            "https://github.com/mijelsma/MQTT-Monitor",
        ),
        (
            Glyph::Scale,
            tr("License · AGPL-3.0"),
            "https://github.com/mijelsma/MQTT-Monitor/blob/main/LICENSE",
        ),
        (
            Glyph::Heart,
            tr("Support on Ko-fi"),
            "https://ko-fi.com/micheljelsma",
        ),
    ];
    let link = |(icon, label, url): (Glyph, &'static str, &'static str)| {
        theme
            .edit_target(url, label)
            .px_2()
            .py_1()
            .gap_1p5()
            .items_center()
            .text_size(px(13.))
            .text_color(theme.secondary)
            .child(
                theme
                    .icon(
                        icon,
                        if icon == Glyph::Heart {
                            theme.error
                        } else {
                            theme.muted
                        },
                    )
                    .size(px(14.)),
            )
            .child(label)
            .on_click(move |_, _, cx| cx.open_url(url))
    };
    let row = || {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap_1()
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .child(row().children(links[..3].iter().copied().map(link)))
        .child(row().children(links[3..].iter().copied().map(link)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{TestAppContext, base::Root, size};

    #[gpui_kit::test]
    fn about_copies_only_version_and_platform(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut prefs = Preferences {
                    startup_connection: StartupConnection::Disconnected,
                    animations: false,
                    ..Default::default()
                };
                prefs.brokers[0].password =
                    Some(crate::preferences::FilePassword("test-only".into()));
                let mut view = Workspace::from_preferences(window, cx, None, prefs, None);
                view.page = Page::Settings;
                view.section = SettingsSection::About;
                view
            });
            Root::new(view, window, cx)
        });
        cx.simulate_resize(size(px(920.), px(660.)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let button = cx.debug_bounds("mqtt-copy-build").unwrap();
        cx.simulate_click(button.center(), Default::default());
        let copied = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap();
        assert_eq!(copied, format!("MQTT Monitor {VERSION} · {}", platform()));
    }
}
