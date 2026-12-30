#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#[cfg(not(target_os = "ios"))]
use crate::i18n::tr;
// GPUI's derive macros refer to `gpui` even when consumed through the Kit facade.
extern crate gpui_kit as gpui;

mod charts;
mod credentials;
#[cfg(any(target_os = "macos", target_os = "windows", test))]
mod flutter_migration;
#[cfg(not(any(target_os = "macos", target_os = "windows", test)))]
mod flutter_migration {
    pub fn load_from_flutter() -> anyhow::Result<Option<crate::preferences::Preferences>> {
        Ok(None)
    }
}
mod i18n;
mod icons;
mod inspector;
mod inspector_payload;
mod monitor;
mod panel_motion;
mod preferences;
mod settings;
mod terminal;
mod theme;
mod topic_tree;
mod traffic;
#[cfg(any(target_os = "macos", windows))]
mod updates;
mod workspace;
mod workspace_view;

use gpui_kit::{App, AppContext, KeyBinding, TaskExt, WindowOptions, actions};
#[cfg(not(target_os = "ios"))]
use gpui_kit::{
    Bounds, Menu, MenuItem, TitlebarOptions, WindowBounds, component::TitleBar, px, size,
};

use icons::DesktopAssets;
use workspace::Workspace;

const VERSION: &str = match option_env!("MQTT_RELEASE_VERSION") {
    Some(version) => version,
    None => "2.0.0-dev.0",
};

actions!(
    mqtt_monitor,
    [
        Quit,
        OpenSettings,
        FindTopics,
        GoBack,
        PreviousTopic,
        NextTopic,
        ExpandTopic,
        CollapseTopic,
    ]
);

fn key_bindings() -> Vec<KeyBinding> {
    let (quit, settings, find) = if cfg!(target_vendor = "apple") {
        ("cmd-q", "cmd-,", "cmd-f")
    } else {
        ("ctrl-q", "ctrl-,", "ctrl-f")
    };
    let mut keys = vec![
        KeyBinding::new(settings, OpenSettings, None),
        KeyBinding::new(find, FindTopics, None),
        KeyBinding::new("escape", GoBack, Some("MonitorWorkspace")),
        KeyBinding::new("up", PreviousTopic, Some("TopicTree")),
        KeyBinding::new("down", NextTopic, Some("TopicTree")),
        KeyBinding::new("right", ExpandTopic, Some("TopicTree")),
        KeyBinding::new("left", CollapseTopic, Some("TopicTree")),
    ];
    if !cfg!(target_os = "ios") {
        keys.push(KeyBinding::new(quit, Quit, None));
    }
    keys
}

#[cfg(not(target_os = "ios"))]
fn window_options(cx: &mut App) -> WindowOptions {
    cx.on_action(|_: &Quit, cx| cx.quit());
    set_menus(cx);
    configure_window(cx)
}

#[cfg(not(target_os = "ios"))]
pub(crate) fn set_menus(cx: &mut App) {
    cx.set_menus(vec![
        Menu {
            name: "MQTT Monitor".into(),
            disabled: false,
            items: vec![
                MenuItem::action(tr("Settings"), OpenSettings),
                MenuItem::separator(),
                MenuItem::action(tr("Quit MQTT Monitor"), Quit),
            ],
        },
        Menu {
            name: tr("Edit").into(),
            disabled: false,
            items: vec![MenuItem::action(tr("Find Topics"), FindTopics)],
        },
    ]);
}

#[cfg(not(target_os = "ios"))]
fn configure_window(cx: &mut App) -> WindowOptions {
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();

    let bounds = Bounds::centered(None, size(px(920.0), px(660.0)), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        #[cfg(target_os = "linux")]
        app_id: Some("com.micheljelsma.mqttmonitor".into()),
        titlebar: Some(if cfg!(target_os = "macos") {
            TitleBar::title_bar_options()
        } else {
            TitlebarOptions {
                title: Some("MQTT Monitor".into()),
                appears_transparent: false,
                traffic_light_position: None,
            }
        }),
        window_min_size: Some(size(px(620.0), px(430.0))),
        ..Default::default()
    }
}

#[cfg(target_os = "ios")]
fn window_options(_: &mut App) -> WindowOptions {
    WindowOptions::default()
}

fn main() {
    #[cfg(target_os = "ios")]
    let app = gpui_kit::Application::with_platform(gpui_platform_ios::current_platform(false));
    #[cfg(not(target_os = "ios"))]
    let app = gpui_kit::application();

    app.with_assets(DesktopAssets).run(|cx: &mut App| {
        // The iOS font catalog may not expose any of GPUI's fallback families.
        // Kit probes the font stack during init, before the first window opens.
        #[cfg(target_os = "ios")]
        cx.text_system()
            .add_fonts(vec![
                std::borrow::Cow::Borrowed(include_bytes!("../fonts/NotoSans-Regular.ttf")),
                std::borrow::Cow::Borrowed(include_bytes!("../fonts/FiraMono-Medium.ttf")),
            ])
            .expect("register bundled iPad fonts");
        gpui_kit::init(cx);
        cx.bind_keys(key_bindings());
        gpui_kit::open_window(window_options(cx), cx, |window, cx| {
            cx.new(|cx| Workspace::new(window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn application_key_bindings_are_valid() {
        assert_eq!(
            super::key_bindings().len(),
            if cfg!(target_os = "ios") { 7 } else { 8 }
        );
    }
}
