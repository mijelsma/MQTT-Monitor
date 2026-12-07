use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Panel {
    Detail,
    History,
    Publish,
    Shortcuts,
}

impl Panel {
    pub const ALL: [Self; 4] = [Self::Detail, Self::History, Self::Publish, Self::Shortcuts];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Detail => "Message Detail",
            Self::History => "History",
            Self::Publish => "Publish",
            Self::Shortcuts => "Shortcuts",
        }
    }
}

#[derive(Clone, Copy)]
pub struct PanelResize {
    pub before: Panel,
    pub after: Panel,
    pub origin: f32,
    pub available: f32,
    pub weights: [f32; 4],
}

pub struct PanelMotion {
    open: [bool; 4],
    weights: [f32; 4],
    running: Option<Transition>,
}

struct Transition {
    start: Instant,
    duration: Duration,
    from: [f32; 4],
}

impl PanelMotion {
    pub fn new(open: [bool; 4]) -> Self {
        Self {
            open,
            weights: Self::target(open),
            running: None,
        }
    }

    pub fn is_open(&self, panel: Panel) -> bool {
        self.open[panel.index()]
    }

    pub fn set(&mut self, panel: Panel, open: bool, duration: Duration, now: Instant) {
        if self.is_open(panel) == open {
            return;
        }
        let (from, _) = self.sample(now);
        self.open[panel.index()] = open;
        self.weights = Self::target(self.open);
        self.running = (!duration.is_zero()).then_some(Transition {
            start: now,
            duration,
            from,
        });
    }

    pub fn resize(&mut self, drag: PanelResize, position: f32) {
        if drag.available <= 0.0 || !self.is_open(drag.before) || !self.is_open(drag.after) {
            return;
        }
        let first = drag.before.index();
        let second = drag.after.index();
        let available_weight = drag.weights[first] + drag.weights[second];
        let minimum = (56.0 / drag.available).min(available_weight * 0.45);
        let change = (position - drag.origin) / drag.available;
        let weight = (drag.weights[first] + change).clamp(minimum, available_weight - minimum);
        self.weights = drag.weights;
        self.weights[first] = weight;
        self.weights[second] = available_weight - weight;
        self.running = None;
    }

    pub fn sample(&self, now: Instant) -> ([f32; 4], bool) {
        let Some(transition) = &self.running else {
            return (self.weights, false);
        };
        let progress =
            now.duration_since(transition.start).as_secs_f32() / transition.duration.as_secs_f32();
        if progress >= 1.0 {
            return (self.weights, false);
        }
        let ease = 1.0 - (1.0 - progress).powi(3);
        (
            std::array::from_fn(|index| {
                transition.from[index] + (self.weights[index] - transition.from[index]) * ease
            }),
            true,
        )
    }

    fn target(open: [bool; 4]) -> [f32; 4] {
        let open_count = open.into_iter().filter(|open| *open).count().max(1);
        open.map(|open| if open { 1.0 / open_count as f32 } else { 0.0 })
    }
}

pub fn duration(enabled: bool, speed: u8) -> Duration {
    if !enabled {
        return Duration::ZERO;
    }
    let speed = f64::from(speed.min(100));
    let ms = if speed <= 60.0 {
        500.0 - 340.0 / 60.0 * speed
    } else {
        340.0 - 3.0 * speed
    };
    Duration::from_millis(ms.round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_and_reopening_uses_the_current_panel_size() {
        let start = Instant::now();
        let duration = Duration::from_millis(200);
        let mut panels = PanelMotion::new([true, false, false, false]);
        panels.set(Panel::History, true, duration, start);
        let middle = start + duration / 2;
        let (intermediate, moving) = panels.sample(middle);
        assert!(moving);
        assert!(intermediate[1] > 0.0 && intermediate[1] < 0.5);
        assert!((intermediate.iter().sum::<f32>() - 1.0).abs() < 0.001);
        panels.set(Panel::History, false, duration, middle);
        assert_eq!(panels.sample(middle).0, intermediate);
        assert_eq!(
            panels.sample(middle + duration),
            ([1.0, 0.0, 0.0, 0.0], false)
        );
    }

    #[test]
    fn dragging_a_divider_only_resizes_adjacent_open_panels() {
        let start = Instant::now();
        let mut panels = PanelMotion::new([true, true, true, false]);
        let weights = panels.sample(start).0;
        panels.resize(
            PanelResize {
                before: Panel::Detail,
                after: Panel::History,
                origin: 0.0,
                available: 500.0,
                weights,
            },
            42.0,
        );
        let resized = panels.sample(start).0;
        assert!(resized[0] > weights[0]);
        assert!(resized[1] < weights[1]);
        assert_eq!(resized[2..], weights[2..]);
        assert!((resized.iter().sum::<f32>() - 1.0).abs() < 0.001);
    }

    #[test]
    fn matches_the_dart_speed_mapping_and_supports_no_motion() {
        assert_eq!(duration(true, 0).as_millis(), 500);
        assert_eq!(duration(true, 50).as_millis(), 217);
        assert_eq!(duration(true, 60).as_millis(), 160);
        assert_eq!(duration(true, 100).as_millis(), 40);
        assert_eq!(duration(false, 50), Duration::ZERO);
    }
}
