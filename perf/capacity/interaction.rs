use std::time::Instant;

use gpui::{Context, ScrollStrategy, Window};

use crate::workspace::Workspace;

pub struct InteractionProbe {
    action: Action,
    pending: Option<(Instant, Expected)>,
    samples: Vec<u64>,
    attempts: usize,
}

enum Action {
    Scroll,
    Search,
    Detail,
}

#[derive(Clone, Copy)]
enum Expected {
    Row(usize),
    Search(&'static str),
    Detail(u32),
}

impl InteractionProbe {
    pub fn new(scene: &str) -> Option<Self> {
        let action = match scene {
            "interaction-scroll" => Action::Scroll,
            "interaction-search" => Action::Search,
            "interaction-detail" => Action::Detail,
            _ => return None,
        };
        Some(Self {
            action,
            pending: None,
            samples: Vec::new(),
            attempts: 0,
        })
    }

    pub fn report(
        &mut self,
        view: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> (usize, Vec<u64>) {
        if self.pending.is_none() {
            let started = Instant::now();
            let alternate = self.attempts.is_multiple_of(2);
            let target = match self.action {
                Action::Scroll => {
                    let row = if alternate {
                        view.monitor.outline.len().saturating_sub(40)
                    } else {
                        100
                    };
                    view.tree_scroll
                        .scroll_to_item_strict(row, ScrollStrategy::Top);
                    cx.notify();
                    Some(Expected::Row(row))
                }
                Action::Search => {
                    let query = if alternate { "capacity" } else { "device" };
                    view.search
                        .update(cx, |input, cx| input.set_value(query, window, cx));
                    Some(Expected::Search(query))
                }
                Action::Detail => {
                    let label = if alternate {
                        "device-00000"
                    } else {
                        "device-00001"
                    };
                    let id = view
                        .monitor
                        .outline
                        .iter()
                        .find(|row| row.label.as_ref() == label)
                        .map(|row| row.id);
                    if let Some(id) = id {
                        view.choose_topic(id, false, window, cx);
                    }
                    id.map(Expected::Detail)
                }
            };
            if let Some(target) = target {
                self.attempts += 1;
                self.pending = Some((started, target));
            }
        }
        (self.attempts, std::mem::take(&mut self.samples))
    }

    pub fn observe(view: &mut Workspace) {
        let Some(probe) = &mut view.interactions else {
            return;
        };
        let Some((started, target)) = probe.pending else {
            return;
        };
        let ready = match target {
            Expected::Row(index) => view.monitor.live_row(index).is_some(),
            Expected::Search(query) => {
                view.monitor.query == query && view.monitor.outline_is_current()
            }
            Expected::Detail(id) => {
                view.monitor.selected == Some(id) && view.monitor.detail.is_some()
            }
        };
        if ready {
            probe.samples.push(started.elapsed().as_micros() as u64);
            probe.pending = None;
        }
    }
}
