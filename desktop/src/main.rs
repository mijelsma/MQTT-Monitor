// GPUI's derive macros refer to `gpui` even when consumed through the Kit facade.
extern crate gpui_kit as gpui;

mod charts;
mod credentials;
mod flutter_migration;
mod icons;
mod inspector;
mod inspector_payload;
mod monitor;
mod panel_motion;
mod preferences;
mod settings;
mod theme;
mod topic_tree;
mod workspace;
mod workspace_view;

use gpui_kit::component::TitleBar;
use gpui_kit::{
    App, AppContext, Bounds, KeyBinding, Menu, MenuItem, TaskExt, TitlebarOptions, WindowBounds,
    WindowOptions, actions, px, size,
};

use icons::DesktopAssets;
use workspace::Workspace;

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

fn key_bindings() -> [KeyBinding; 8] {
    let (quit, settings, find) = if cfg!(target_os = "macos") {
        ("cmd-q", "cmd-,", "cmd-f")
    } else {
        ("ctrl-q", "ctrl-,", "ctrl-f")
    };
    [
        KeyBinding::new(quit, Quit, None),
        KeyBinding::new(settings, OpenSettings, None),
        KeyBinding::new(find, FindTopics, None),
        KeyBinding::new("escape", GoBack, Some("MonitorWorkspace")),
        KeyBinding::new("up", PreviousTopic, Some("TopicTree")),
        KeyBinding::new("down", NextTopic, Some("TopicTree")),
        KeyBinding::new("right", ExpandTopic, Some("TopicTree")),
        KeyBinding::new("left", CollapseTopic, Some("TopicTree")),
    ]
}

fn main() {
    let app = gpui_kit::application().with_assets(DesktopAssets);
    app.run(|cx: &mut App| {
        gpui_kit::init(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.bind_keys(key_bindings());
        cx.set_menus(vec![
            Menu {
                name: "MQTT Monitor".into(),
                disabled: false,
                items: vec![
                    MenuItem::action("Settings", OpenSettings),
                    MenuItem::separator(),
                    MenuItem::action("Quit MQTT Monitor", Quit),
                ],
            },
            Menu {
                name: "Edit".into(),
                disabled: false,
                items: vec![MenuItem::action("Find Topics", FindTopics)],
            },
        ]);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(920.0), px(660.0)), cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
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
            },
            cx,
            |window, cx| cx.new(|cx| Workspace::new(window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn application_key_bindings_are_valid() {
        assert_eq!(super::key_bindings().len(), 8);
    }
}
