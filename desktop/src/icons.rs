use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};
use gpui_component::Icon;
use gpui_component_assets::Assets;

pub struct DesktopAssets;

#[derive(Clone, Copy)]
pub enum MonitorIcon {
    Connect,
    Disconnect,
    Dashboard,
    History,
    Publish,
    Shortcuts,
    Waiting,
    Clear,
}

use MonitorIcon::*;

// These monitor glyphs supplement the GPUI Component icon set.
const MONITOR_ICONS: [(MonitorIcon, &str, &str); 8] = [
    (
        Connect,
        "monitor-icons/connect.svg",
        r#"M9.5 15H7a4 4 0 0 1 0-8h3m4.5 0H17a4 4 0 0 1 0 8h-3M8 11h8"#,
    ),
    (
        Disconnect,
        "monitor-icons/disconnect.svg",
        r#"M3 3l18 18M10 15H7a4 4 0 0 1-3.5-6M14 7h3a4 4 0 0 1 3.5 6"#,
    ),
    (
        Dashboard,
        "monitor-icons/dashboard.svg",
        r#"M5 19v-7m7 7V5m7 14v-9"#,
    ),
    (
        History,
        "monitor-icons/history.svg",
        r#"M4.6 6.6A8.5 8.5 0 1 1 3.5 16M3 4v5h5m4-2v5l3 2"#,
    ),
    (
        Publish,
        "monitor-icons/publish.svg",
        r#"M3.5 4.5l17 7.5-17 7.5L6 12 3.5 4.5ZM6 12h8"#,
    ),
    (
        Shortcuts,
        "monitor-icons/shortcuts.svg",
        r#"m13.5 2-8 12H11l-.5 8 8-12H13z"#,
    ),
    (
        Waiting,
        "monitor-icons/waiting.svg",
        r#"M6.5 3.5h11v3.2L12 12l5.5 5.3v3.2h-11v-3.2L12 12 6.5 6.7z"#,
    ),
    (
        Clear,
        "monitor-icons/clear.svg",
        r#"M3 6h12m-9 0 1 14h5l1-14m-5 0V4h3v2m6 3h4m-4 4h3m-3 4h2"#,
    ),
];

impl From<MonitorIcon> for Icon {
    fn from(icon: MonitorIcon) -> Self {
        Icon::default().path(MONITOR_ICONS[icon as usize].1)
    }
}

impl AssetSource for DesktopAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, _, drawing)) = MONITOR_ICONS.iter().find(|(_, name, _)| *name == path) {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{drawing}" fill="none" stroke="black" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/></svg>"#,
            );
            return Ok(Some(Cow::Owned(svg.into_bytes())));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut files = Assets.list(path)?;
        files.extend(
            MONITOR_ICONS.iter().filter_map(|(_, name, _)| {
                name.starts_with(path).then(|| SharedString::from(*name))
            }),
        );
        Ok(files)
    }
}
