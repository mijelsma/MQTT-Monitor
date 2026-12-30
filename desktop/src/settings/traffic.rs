use super::*;
use crate::preferences::{TrafficSettings, TrafficView};

fn choice(
    id: &'static str,
    choices: Vec<(u32, String)>,
    value: u32,
    apply: fn(&mut TrafficSettings, u32),
    cx: &mut Context<Workspace>,
) -> impl IntoElement + use<> {
    let owner = cx.weak_entity();
    let label = choices
        .iter()
        .find(|c| c.0 == value)
        .map(|c| c.1.clone())
        .unwrap_or_else(|| value.to_string());
    Button::new(id)
        .small()
        .outline()
        .icon(IconName::ChevronDown)
        .label(label)
        .dropdown_menu(move |mut menu, _, _| {
            for (n, text) in &choices {
                let n = *n;
                let owner = owner.clone();
                menu = menu.item(
                    PopupMenuItem::new(text.clone())
                        .checked(value == n)
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |view, cx| {
                                let old = view.preferences.traffic;
                                apply(&mut view.preferences.traffic, n);
                                view.preferences.traffic.normalize();
                                view.traffic_defaults(old);
                                view.save(cx);
                            });
                        }),
                );
            }
            menu
        })
}

impl Workspace {
    pub(super) fn traffic_settings(&self, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences.traffic;
        let windows = |min, max| {
            [
                (30, "30 s"),
                (60, "1 min"),
                (300, "5 min"),
                (900, "15 min"),
                (1800, "30 min"),
                (3600, "1 h"),
            ]
            .into_iter()
            .filter(|(secs, _)| *secs >= min && *secs <= max)
            .map(|(secs, label)| (secs, label.to_owned()))
            .collect()
        };
        theme.surface()
            .child(setting_row(theme, tr("Default view"), tr("Choose how Traffic opens."),
                choice("traffic-start", TrafficView::ALL.into_iter().map(|mode|(mode as u32, mode.label().into())).collect(),p.view as u32, |p,v|p.view = TrafficView::ALL[v as usize],cx)))
            .child(setting_row(theme, tr("Time window"), tr("Initial period for totals and charts."),
                choice("traffic-period",windows(30,p.retention_secs),p.window_secs,|p,v|p.window_secs=v,cx)))
            .child(setting_row(theme,tr("Visible nodes"),tr("Group smaller branches to keep the visualisation readable."),
                choice("traffic-budget",[10,25,50,100,200].map(|n|(n,n.to_string())).to_vec(),p.max_nodes as u32,|p,v|p.max_nodes=v as usize,cx)))
            .child(Self::toggle(theme,"traffic-packets",tr("Packet animation"),tr("Show movement in Flow when animations are enabled."),p.packets,|p,v|p.traffic.packets=v,cx))
            .child(setting_row(theme,tr("Traffic history"),tr("Maximum time to keep traffic statistics per connection. Shortening this discards older samples."),
                choice("traffic-retention",windows(60,3600),p.retention_secs,|p,v|p.retention_secs=v,cx)))
            .child(setting_row(theme,tr("Refresh interval"),tr("How often to refresh Traffic while it is visible."),
                choice("traffic-interval",[250,500,1000,2000,5000].map(|n|(n,format!("{n} ms"))).to_vec(),p.refresh_ms as u32,|p,v|p.refresh_ms=v as u64,cx)))
            .into_any_element()
    }
}
