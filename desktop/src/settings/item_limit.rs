use gpui_kit::component::{
    input::{Input, InputEvent, InputState},
    slider::{Slider, SliderEvent, SliderState},
};
use gpui_kit::{App, AppContext, Context, Div, Entity, Subscription, Window, div, prelude::*, px};

use crate::theme::Palette;
use crate::workspace::Workspace;

/// Only commit finished gestures. Typing 7500 must not first trim the
/// selected topic to 7, 75 or 750 messages.
pub(crate) struct ItemLimit {
    slider: Entity<SliderState>,
    number: Entity<InputState>,
    max: usize,
    _subscriptions: [Subscription; 2],
}

impl ItemLimit {
    pub fn new(
        value: usize,
        max: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
        commit: fn(&mut Workspace, usize, &mut Context<Workspace>),
    ) -> Self {
        let value = value.clamp(1, max);
        let slider = cx.new(|_| {
            SliderState::new()
                .min(1.)
                .max(max as f32)
                .step(1.)
                .default_value(value as f32)
        });
        let number = cx.new(|cx| {
            InputState::new(window, cx)
                .validate(|s, _| s.bytes().all(|c| c.is_ascii_digit()))
                .default_value(value.to_string())
        });

        let field = number.clone();
        let slide = cx.subscribe_in(
            &slider,
            window,
            move |view, _, event: &SliderEvent, window, cx| match event {
                SliderEvent::Change(value) => {
                    field.update(cx, |input, cx| {
                        input.set_value(value.to_string(), window, cx)
                    });
                    cx.notify();
                }
                SliderEvent::Release(value) => commit(view, value.start() as usize, cx),
            },
        );

        let thumb = slider.clone();
        let mut previous = value;
        let type_number = cx.subscribe_in(
            &number,
            window,
            move |view, field, event: &InputEvent, window, cx| {
                let current = thumb.read(cx).value().start() as usize;
                if matches!(event, InputEvent::Focus) {
                    previous = current;
                    return;
                }
                let text = field.read(cx).value();
                let finished = !matches!(event, InputEvent::Change);
                if text.is_empty() && !finished {
                    return;
                }
                let value = if text.is_empty() {
                    previous
                } else {
                    text.parse::<usize>().unwrap_or(max).clamp(1, max)
                };
                if current != value {
                    thumb.update(cx, |slider, cx| slider.set_value(value as f32, window, cx));
                    cx.notify();
                }
                if finished {
                    previous = value;
                    if text.as_ref() != value.to_string() {
                        field.update(cx, |input, cx| {
                            input.set_value(value.to_string(), window, cx)
                        });
                    }
                    commit(view, value, cx);
                }
            },
        );
        Self {
            slider,
            number,
            max,
            _subscriptions: [slide, type_number],
        }
    }

    pub fn value(&self, cx: &App) -> usize {
        self.slider.read(cx).value().start() as usize
    }

    pub fn render(&self, id: &'static str, label: &'static str, theme: Palette) -> Div {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_1()
            .px_4()
            .py_3()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(div().flex_1().min_w_0().child(label))
                    .child(
                        div()
                            .debug_selector(move || format!("mqtt-{id}-number"))
                            .w(px(88.))
                            .flex_shrink_0()
                            .child(Input::new(&self.number).aria_label(label)),
                    ),
            )
            .child(
                div()
                    .debug_selector(move || format!("mqtt-{id}-slider"))
                    .px_2()
                    .flex()
                    .items_center()
                    .h(px(32.))
                    .child(Slider::new(&self.slider).accessibility_label(label)),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_color(theme.muted)
                    .text_size(px(11.))
                    .child("1")
                    .child(self.max.to_string()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{Preferences, StartupConnection};
    use crate::settings::SettingsSection;
    use crate::workspace::Page;
    use gpui_kit::{TestAppContext, base::Root, size};

    #[gpui_kit::test]
    fn inspector_slider_and_input_share_a_draft_until_commit(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let prefs = Preferences {
                startup_connection: StartupConnection::Disconnected,
                animations: false,
                ..Default::default()
            };
            let view = cx.new(|cx| {
                let mut view = Workspace::from_preferences(window, cx, None, prefs, None);
                view.page = Page::Settings;
                view.section = SettingsSection::Inspector;
                view
            });
            workspace = Some(view.clone());
            Root::new(view, window, cx)
        });
        let workspace = workspace.unwrap();
        cx.simulate_resize(size(px(1024.), px(1050.)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let input = cx.debug_bounds("mqtt-inline-array-number").unwrap();
        cx.simulate_click(input.center(), Default::default());
        cx.simulate_keystrokes("cmd-a");
        cx.simulate_input("3");
        cx.simulate_keystrokes("enter");
        workspace.read_with(cx, |view, cx| {
            assert_eq!(view.inline_arrays.value(cx), 3);
            assert_eq!(view.preferences.json_inline_array_max_items, 3);
        });
        let input = cx.debug_bounds("mqtt-history-number").unwrap();
        cx.simulate_click(input.center(), Default::default());
        cx.simulate_keystrokes("cmd-a");
        cx.simulate_input("7234");
        workspace.read_with(cx, |view, cx| {
            assert_eq!(view.open_history.value(cx), 7234);
            assert_eq!(view.preferences.open_topic_history, 5000);
        });
        cx.simulate_keystrokes("enter");
        assert_eq!(
            workspace.read_with(cx, |v, _| v.preferences.open_topic_history),
            7234
        );
        cx.simulate_keystrokes("cmd-a");
        cx.simulate_input("12345");
        cx.simulate_keystrokes("enter");
        workspace.read_with(cx, |view, cx| {
            assert_eq!(view.preferences.open_topic_history, 10000);
            assert_eq!(view.open_history.number.read(cx).value().as_ref(), "10000");
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let track = cx.debug_bounds("mqtt-history-slider").unwrap();
        assert!(track.size.width > px(100.));
        cx.simulate_click(track.center(), Default::default());
        workspace.read_with(cx, |view, cx| {
            let limit = view.preferences.open_topic_history;
            assert!((4900..=5100).contains(&limit), "{limit}");
            assert_eq!(view.open_history.value(cx), limit);
            assert_eq!(
                view.open_history.number.read(cx).value().as_ref(),
                limit.to_string()
            );
        });
    }
}
