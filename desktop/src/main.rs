#[cfg(feature = "capacity-probe")]
#[path = "../../perf/capacity/gpui_probe.rs"]
mod capacity_probe;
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

use gpui::{
    App, AppContext, Application, Bounds, KeyBinding, Menu, MenuItem, TitlebarOptions,
    WindowBounds, WindowOptions, actions, px, size,
};
use gpui_component::{Root, TitleBar};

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

fn main() {
    let app = Application::new().with_assets(DesktopAssets);
    app.run(|cx: &mut App| {
        gpui_component::init(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.bind_keys([
            KeyBinding::new("secondary-q", Quit, None),
            KeyBinding::new("secondary-,", OpenSettings, None),
            KeyBinding::new("secondary-f", FindTopics, None),
            KeyBinding::new("escape", GoBack, Some("MonitorWorkspace")),
            KeyBinding::new("up", PreviousTopic, Some("TopicTree")),
            KeyBinding::new("down", NextTopic, Some("TopicTree")),
            KeyBinding::new("right", ExpandTopic, Some("TopicTree")),
            KeyBinding::new("left", CollapseTopic, Some("TopicTree")),
        ]);
        cx.set_menus(vec![
            Menu {
                name: "MQTT Monitor".into(),
                items: vec![
                    MenuItem::action("Settings", OpenSettings),
                    MenuItem::separator(),
                    MenuItem::action("Quit MQTT Monitor", Quit),
                ],
            },
            Menu {
                name: "Edit".into(),
                items: vec![MenuItem::action("Find Topics", FindTopics)],
            },
        ]);
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(920.0), px(660.0)), cx);
        if let Err(error) = cx.open_window(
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
            |window, cx| {
                let workspace = cx.new(|cx| {
                    #[cfg(feature = "capacity-probe")]
                    if let Some(view) = capacity_probe::workspace(window, cx) {
                        return view;
                    }
                    Workspace::new(window, cx)
                });
                cx.new(|cx| Root::new(workspace, window, cx))
            },
        ) {
            eprintln!("Could not open MQTT Monitor: {error:#}");
            cx.quit();
        }
        cx.activate(true);
    });
}
