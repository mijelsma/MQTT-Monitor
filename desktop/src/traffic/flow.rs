//! Topic flow. Only projected branches enter layout. Rows are allocated by leaf
//! count, never by traffic, so changing rates can resize ribbons without moving labels.
use super::*;
use gpui_kit::{
    Bounds, ClickEvent, CursorStyle, MouseButton, MouseDownEvent, MouseMoveEvent, PathBuilder,
    PinchEvent, Pixels, Point, ScrollEvent, StyleRefinement,
    assets::IconName as Glyph,
    canvas,
    component::{menu::ContextMenuExt, tooltip::Tooltip},
    point,
};
use std::{cell::Cell, collections::HashMap, rc::Rc, time::Instant};

#[derive(Default)]
pub(super) struct FlowState {
    bounds: Rc<Cell<Bounds<Pixels>>>,
    layer: std::cell::RefCell<Option<Entity<FlowLayer>>>,
    // Only overrides. Auto-expansion adapts to resizing the panel.
    open: HashMap<String, bool>,
    hover: Option<String>,
    drag: Option<Point<Pixels>>,
    camera: Camera,
}

#[derive(Clone, Copy, PartialEq)]
struct Camera {
    scale: f32,
    x: f32,
    y: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            scale: 1.,
            x: 0.,
            y: 0.,
        }
    }
}

impl Camera {
    fn zoom(&mut self, factor: f32, x: f32, y: f32) {
        let scale = (self.scale * factor).clamp(0.55, 4.);
        self.x = x - (x - self.x) * scale / self.scale;
        self.y = y - (y - self.y) * scale / self.scale;
        self.scale = scale;
    }
}

impl FlowState {
    fn zoom(&mut self, factor: f32, position: Option<Point<Pixels>>) {
        let center = self.bounds.get().center();
        let delta = position.unwrap_or(center) - center;
        self.camera.zoom(factor, delta.x.as_f32(), delta.y.as_f32());
        self.limit_pan();
    }

    fn limit_pan(&mut self) {
        let bounds = self.bounds.get().size;
        let limit = |v: f32, extent: Pixels| {
            let max = extent.as_f32() * self.camera.scale * 0.5;
            v.clamp(-max, max)
        };
        self.camera.x = limit(self.camera.x, bounds.width);
        self.camera.y = limit(self.camera.y, bounds.height);
        self.hover = None;
    }
}

#[derive(Clone, Default)]
struct Tile {
    index: usize,
    depth: usize,
    // Child slots in the breadth-first layout, not indices into the raw topic store.
    children: std::ops::Range<usize>,
    leaves: usize,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    highlighted: bool,
}

impl Tile {
    fn visible(&self, width: f32, height: f32) -> bool {
        self.x + self.width / 2. > 0.
            && self.x - self.width / 2. < width
            && self.y + self.height / 2. > 0.
            && self.y - self.height / 2. < height
    }
}

fn key(index: usize, branch: &Branch) -> String {
    // An empty leading topic level is distinct from the virtual broker root.
    if index == 0 {
        return "root".into();
    }
    let kind = if branch.other { "other" } else { "topic" };
    format!("{kind}/{}", branch.path)
}

fn layout(tree: &[Branch], flow: &FlowState, width: f32, height: f32) -> Vec<Tile> {
    if tree.is_empty() {
        return vec![];
    }
    let columns = ((width / 176.) as usize).max(2);
    let rows = ((height - 16.) / 34.).max(4.) as usize;
    let mut tiles = vec![Tile {
        leaves: 1,
        ..Default::default()
    }];
    let mut leaf_count = 1;
    let mut max_depth = 0;
    let mut i = 0;
    while i < tiles.len() {
        let index = tiles[i].index;
        let branch = &tree[index];
        let depth = tiles[i].depth + 1;
        let extra = branch.children.len().saturating_sub(1);
        // Continuing a single-child path costs no additional screen rows.
        let auto = i == 0
            || (depth < columns
                && (extra == 0
                    || leaf_count + extra <= rows
                    || (leaf_count == 1 && (extra + 1) as f32 * 20. <= height - 16.)));
        if !branch.children.is_empty()
            && flow.open.get(&key(index, branch)).copied().unwrap_or(auto)
        {
            let start = tiles.len();
            tiles.extend(branch.children.iter().map(|&index| Tile {
                index,
                depth,
                leaves: 1,
                ..Default::default()
            }));
            tiles[i].children = start..tiles.len();
            leaf_count += extra;
            max_depth = depth;
        }
        i += 1;
    }

    // Subtrees get disjoint vertical spans. A second pass centers each parent
    // over its children, so connectors never cross, even on an asymmetric tree.
    for i in (0..tiles.len()).rev() {
        if !tiles[i].children.is_empty() {
            tiles[i].leaves = tiles[i].children.clone().map(|c| tiles[c].leaves).sum();
        }
    }
    let camera = flow.camera;
    let columns = (max_depth + 1) as f32;
    let available = (width - 40.).max(20.);
    let w = (available / (columns + (columns - 1.) * 0.48)).min(182.);
    let stride = ((available - w) / (columns - 1.).max(1.)).min(430.);
    let pitch = ((height - 16.).max(10.) / leaf_count as f32).min(88.);
    let mut hovered = None;
    for i in 0..tiles.len() {
        let mut start = tiles[i].y;
        for child in tiles[i].children.clone() {
            tiles[child].y = start;
            start += tiles[child].leaves as f32;
        }
        let tile = &mut tiles[i];
        let lane = (tile.y + tile.leaves as f32 / 2.) - leaf_count as f32 / 2.;
        tile.x = width / 2.
            + camera.x
            + (tile.depth as f32 - max_depth as f32 / 2.) * stride * camera.scale;
        tile.y = height / 2. + camera.y + lane * pitch * camera.scale;
        tile.width = (w * camera.scale).min(258.);
        let space = pitch * tile.leaves as f32 * camera.scale;
        tile.height = (space - (space * 0.18).min(12.)).min(if i == 0 { 68. } else { 56. });
        if flow
            .hover
            .as_ref()
            .is_some_and(|id| id == &key(tile.index, &tree[tile.index]))
        {
            hovered = Some(i);
        }
    }

    if let Some(active) = hovered {
        tiles[active].highlighted = true;
        for i in (0..tiles.len()).rev() {
            tiles[i].highlighted |= tiles[i].children.clone().any(|c| tiles[c].highlighted);
        }
    } else {
        for tile in &mut tiles {
            tile.highlighted = true;
        }
    }
    tiles
}

#[derive(Clone, Copy)]
struct Ribbon {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    thickness: f32,
    color: Hsla,
    packets: usize,
    phase: f32,
}

impl Ribbon {
    fn curve(&self, t: f32) -> (f32, f32) {
        // Cubic controls at 48% and 52% of the horizontal interval.
        let s = 1. - t;
        let tx = t * (1.44 * s * s + 1.56 * s * t + t * t);
        let ty = t * t * (3. - 2. * t);
        (
            self.x0 + (self.x1 - self.x0) * tx,
            self.y0 + (self.y1 - self.y0) * ty,
        )
    }

    fn paint(&self, origin: Point<Pixels>, window: &mut Window) {
        let p = |x, y| origin + point(px(x), px(y));
        let (x0, y0, x1, y1) = (self.x0, self.y0, self.x1, self.y1);
        let dx = (x1 - x0) * 0.48;
        let half = self.thickness * 0.5;
        let mut path = PathBuilder::fill();
        path.move_to(p(x0, y0 - half));
        path.cubic_bezier_to(
            p(x1, y1 - half),
            p(x0 + dx, y0 - half),
            p(x1 - dx, y1 - half),
        );
        path.line_to(p(x1, y1 + half));
        path.cubic_bezier_to(
            p(x0, y0 + half),
            p(x1 - dx, y1 + half),
            p(x0 + dx, y0 + half),
        );
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, self.color);
        }
    }
}

fn ribbons(
    tiles: &[Tile],
    tree: &[Branch],
    theme: Palette,
    width: f32,
    height: f32,
    now: u64,
) -> Vec<Ribbon> {
    let mut edges = Vec::new();
    let Some(root) = tree.first() else {
        return edges;
    };
    let total = &root.stats;
    let weight = |i: usize| {
        let s = &tree[tiles[i].index].stats;
        let fraction = if total.rate > 0. {
            s.rate / total.rate
        } else {
            s.messages as f64 / total.messages.max(1) as f64
        };
        (fraction.clamp(0., 1.) as f32).sqrt()
    };
    for tile in tiles {
        if tile.children.is_empty() {
            continue;
        }
        let port = tile.height * 0.72;
        let desired = |i: usize| (1.6 + 21. * weight(i)).min(tiles[i].height * 0.66);
        let gap = (port * 0.25 / tile.children.len() as f32).min(2.);
        let sum: f32 = tile.children.clone().map(desired).sum();
        let spaces = gap * (tile.children.len() - 1) as f32;
        let scale = ((port - spaces) / sum.max(0.01)).min(1.);
        let mut top = tile.y - (sum * scale + spaces) * 0.5;
        for i in tile.children.clone() {
            let child = &tiles[i];
            let stats = &tree[child.index].stats;
            let thickness = desired(i) * scale;
            let y0 = top + thickness / 2.;
            top += thickness + gap;
            let x0 = tile.x + tile.width / 2. - 1.;
            let x1 = child.x - child.width / 2. + 1.;
            if x1 < 0.
                || x0 > width
                || (y0.min(child.y) - thickness > height)
                || y0.max(child.y) + thickness < 0.
            {
                continue;
            }
            let recent = 1. - (now.saturating_sub(stats.last_ms) as f32 / 12_000.).min(1.);
            let active = stats.rate > 0. && recent > 0.;
            let alpha = if !child.highlighted {
                0.065
            } else {
                0.17 + recent * (0.13 + weight(i) * 0.28)
            };
            let color = if recent > 0. {
                theme.accent
            } else {
                theme.tertiary
            };
            let packets = if active && child.highlighted {
                1 + (stats.rate.log10().max(0.) as usize).min(2)
            } else {
                0
            };
            edges.push(Ribbon {
                x0,
                y0,
                x1,
                y1: child.y,
                thickness: thickness.max(1.),
                color: Hsla::from(color).opacity(alpha),
                packets,
                phase: {
                    use std::hash::{DefaultHasher, Hash, Hasher};
                    let mut hasher = DefaultHasher::new();
                    let branch = &tree[child.index];
                    (&branch.path, branch.other).hash(&mut hasher);
                    (hasher.finish() as u32) as f32 / u32::MAX as f32
                },
            });
        }
    }
    edges
}

const STEPS: usize = 32;

// Invert distance along the cubic once per layout. Uniform t on a Bézier speeds
// up near steep bends and can make a perfectly regular frame cadence look jerky.
struct Track {
    edge: Ribbon,
    distances: [f32; STEPS + 1],
}

impl Track {
    fn new(edge: Ribbon) -> Self {
        let mut distances = [0.; STEPS + 1];
        let mut prev = edge.curve(0.);
        for i in 1..=STEPS {
            let next = edge.curve(i as f32 / STEPS as f32);
            distances[i] = distances[i - 1] + (next.0 - prev.0).hypot(next.1 - prev.1);
            prev = next;
        }
        Self { edge, distances }
    }

    fn position(&self, fraction: f32) -> (f32, f32) {
        let distance = self.distances[STEPS] * fraction;
        let hi = self
            .distances
            .partition_point(|d| *d < distance)
            .clamp(1, STEPS);
        let start = self.distances[hi - 1];
        let local = (distance - start) / (self.distances[hi] - start).max(f32::EPSILON);
        self.edge.curve((hi as f32 - 1. + local) / STEPS as f32)
    }

    fn paint(&self, origin: Point<Pixels>, progress: f32, accent: Hsla, window: &mut Window) {
        let edge = &self.edge;
        let radius = (edge.thickness * 0.24).clamp(1.7, 3.);
        // Adding a packet should never reposition an existing one.
        for offset in [0., 0.4, 0.7].into_iter().take(edge.packets) {
            let (x, y) = self.position((progress + edge.phase + offset).fract());
            let clearance = (x - edge.x0).min(edge.x1 - x) - radius - 1.;
            if clearance <= 0. {
                continue;
            }
            let color = accent.opacity((clearance / 5.).min(1.));
            // Rounded quads snap to device pixels. A vector circle keeps its
            // fractional center and constant diameter even on 1x displays.
            let p = |dx: f32, dy: f32| origin + point(px(x + dx * radius), px(y + dy * radius));
            let mut dot = PathBuilder::fill();
            const K: f32 = 0.552_284_8;
            dot.move_to(p(1., 0.));
            dot.cubic_bezier_to(p(0., 1.), p(1., K), p(K, 1.));
            dot.cubic_bezier_to(p(-1., 0.), p(-K, 1.), p(-1., K));
            dot.cubic_bezier_to(p(0., -1.), p(-1., -K), p(-K, -1.));
            dot.cubic_bezier_to(p(1., 0.), p(K, -1.), p(1., -K));
            dot.close();
            if let Ok(path) = dot.build() {
                window.paint_path(path, color);
            }
        }
    }
}

// This cached sibling of the packet canvas reuses GPUI's layout, labels,
// hitboxes and painted ribbons between updates, even at high refresh rates.
struct FlowLayer {
    owner: gpui_kit::WeakEntity<Workspace>,
    tree: std::sync::Weak<Vec<Branch>>,
    theme: Palette,
    dutch: bool,
    hover: Option<String>,
    selected: Option<String>,
    focus: Option<String>,
    camera: Camera,
    open: HashMap<String, bool>,
    size: gpui_kit::Size<Pixels>,
    tiles: Vec<Tile>,
    links: Rc<Vec<Ribbon>>,
    tracks: Rc<Vec<Track>>,
}

impl FlowLayer {
    fn matches(&self, state: &Traffic, theme: Palette) -> bool {
        let flow = &state.flow;
        self.tree.ptr_eq(&Arc::downgrade(&state.tree))
            && self.size == flow.bounds.get().size
            && self.theme == theme
            && self.dutch == crate::i18n::dutch()
            && self.camera == flow.camera
            && self.hover == flow.hover
            && self.selected == state.selected
            && self.focus == state.focus
            && self.open == flow.open
    }

    fn new(state: &Traffic, theme: Palette, cx: &Context<Workspace>) -> Self {
        let flow = &state.flow;
        let size = flow.bounds.get().size;
        let (w, h) = (size.width.as_f32(), size.height.as_f32());
        let mut tiles = layout(&state.tree, flow, w, h);
        let links = Rc::new(ribbons(&tiles, &state.tree, theme, w, h, state.data.end_ms));
        let tracks = Rc::new(
            links
                .iter()
                .copied()
                .filter(|e| e.packets > 0)
                .map(Track::new)
                .collect(),
        );
        tiles.retain(|tile| tile.visible(w, h));
        Self {
            owner: cx.weak_entity(),
            tree: Arc::downgrade(&state.tree),
            theme,
            dutch: crate::i18n::dutch(),
            size,
            tiles,
            links,
            tracks,
            hover: flow.hover.clone(),
            selected: state.selected.clone(),
            focus: state.focus.clone(),
            camera: flow.camera,
            open: flow.open.clone(),
        }
    }
}

impl Render for FlowLayer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let links = self.links.clone();
        let cards = self
            .owner
            .update(cx, |view, cx| {
                self.tiles
                    .iter()
                    .map(|tile| view.traffic_tile(tile, self.theme, cx))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        div()
            .size_full()
            .child(
                canvas(
                    |_, _, _| (),
                    move |area, (), window, _| {
                        for edge in links.iter() {
                            edge.paint(area.origin, window);
                        }
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .children(cards)
    }
}

impl Workspace {
    pub(super) fn traffic_flow(
        &self,
        theme: Palette,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let flow = &self.traffic.flow;
        let layer = {
            let mut slot = flow.layer.borrow_mut();
            if slot
                .as_ref()
                .is_none_or(|v| !v.read(cx).matches(&self.traffic, theme))
            {
                let fresh = FlowLayer::new(&self.traffic, theme, cx);
                *slot = Some(cx.new(|_| fresh));
            }
            slot.as_ref().unwrap().clone()
        };
        let tracks = layer.read(cx).tracks.clone();
        let animate = self.preferences.animations
            && self.preferences.traffic.packets
            && self.traffic.paused.is_none()
            && !cx.reduce_motion()
            && !tracks.is_empty();
        let bounds = flow.bounds.clone();
        let speed = 0.25 + 0.004 * f64::from(self.preferences.animation_speed);
        let dragging = flow.drag.is_some();
        let board = div()
            .id("flow-board")
            .size_full()
            .relative()
            .overflow_hidden()
            .on_hover(cx.listener(|view, over: &bool, _, cx| {
                if !over && view.traffic.flow.hover.take().is_some() {
                    cx.notify();
                }
            }))
            .cursor(if dragging {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, _, cx| {
                    view.traffic.flow.drag = Some(event.position);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                let flow = &mut view.traffic.flow;
                if event.dragging()
                    && let Some(previous) = flow.drag
                {
                    let delta = event.position - previous;
                    flow.camera.x += delta.x.as_f32();
                    flow.camera.y += delta.y.as_f32();
                    flow.drag = Some(event.position);
                    flow.limit_pan();
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    if view.traffic.flow.drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    if view.traffic.flow.drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .on_scroll(cx.listener(|view, event: &ScrollEvent, _, cx| {
                let flow = &mut view.traffic.flow;
                let delta = event.delta.pixel_delta(px(28.));
                if !event.delta.precise() || event.modifiers.control || event.modifiers.platform {
                    flow.zoom(
                        (delta.y.as_f32() * 0.0045).clamp(-0.45, 0.45).exp(),
                        Some(event.position),
                    );
                } else {
                    flow.camera.x += delta.x.as_f32();
                    flow.camera.y += delta.y.as_f32();
                    flow.limit_pan();
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .on_pinch(cx.listener(|view, event: &PinchEvent, _, cx| {
                view.traffic
                    .flow
                    .zoom(1. + event.delta, Some(event.position));
                cx.stop_propagation();
                cx.notify();
            }))
            .child(layer.cached(StyleRefinement::default().size_full()))
            .child(
                canvas(
                    move |next, window, _| {
                        let resized = bounds.replace(next).size != next.size;
                        if resized || animate {
                            window.request_animation_frame();
                        }
                    },
                    move |area, (), window, _| {
                        if !animate {
                            return;
                        }
                        static START: std::sync::LazyLock<Instant> =
                            std::sync::LazyLock::new(Instant::now);
                        let progress = (START.elapsed().as_secs_f64() * speed).fract() as f32;
                        for track in tracks.iter() {
                            track.paint(area.origin, progress, theme.accent.into(), window);
                        }
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            );
        let controls = theme
            .surface()
            .absolute()
            .left_3()
            .bottom_3()
            .p_0p5()
            .flex()
            .items_center()
            .child(self.flow_control(
                "flow-out",
                Glyph::Minus,
                t("Zoom out", "Uitzoomen"),
                0.8,
                cx,
            ))
            .child(
                div()
                    .w(px(42.))
                    .text_center()
                    .text_color(theme.secondary)
                    .text_size(px(11.))
                    .child(format!("{:.0}%", flow.camera.scale * 100.)),
            )
            .child(self.flow_control("flow-in", Glyph::Plus, t("Zoom in", "Inzoomen"), 1.25, cx))
            .child(div().mx_1().h(px(14.)).w(px(1.)).bg(theme.border))
            .child(self.flow_control(
                "flow-fit",
                Glyph::Maximize,
                t("Fit to view", "Passend maken"),
                0.,
                cx,
            ));

        div()
            .relative()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .bg(theme.background)
            .child(board)
            .child(controls)
            .into_any_element()
    }

    fn flow_control(
        &self,
        id: &'static str,
        icon: Glyph,
        tooltip: &'static str,
        factor: f32,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id)
            .ghost()
            .small()
            .size(px(25.))
            .icon(icon)
            .tooltip(tooltip)
            .on_click(cx.listener(move |view, _, _, cx| {
                let flow = &mut view.traffic.flow;
                if factor == 0. {
                    flow.camera = Camera::default();
                    flow.open.clear();
                } else {
                    flow.zoom(factor, None);
                }
                cx.notify();
            }))
    }

    fn traffic_tile(&self, tile: &Tile, theme: Palette, cx: &mut Context<Self>) -> AnyElement {
        let node = &self.traffic.tree[tile.index];
        let stats = &node.stats;
        let (w, h) = (tile.width, tile.height);
        let id = key(tile.index, node);
        let is_other = node.other;
        let root = tile.index == 0;
        let broker = root && self.traffic.focus.is_none();
        let parent_root = tile.depth == 1 && self.traffic.focus.is_none();
        let expanded = !tile.children.is_empty();
        let expandable = !node.children.is_empty();
        let active = !broker && !is_other && self.traffic.selected.as_ref() == Some(&node.path);
        let hover = self.traffic.flow.hover.as_ref() == Some(&id);
        let color = if stats.rate > 0. {
            theme.accent
        } else {
            theme.muted
        };
        let share = 100. * stats.messages as f64 / self.traffic.data.total.messages.max(1) as f64;
        let speed = rate(stats.rate);
        let throughput = format!("{}/s", bytes(stats.throughput));
        let age_text = age(self.traffic.data.end_ms, stats.last_ms);
        let label = if is_other {
            format!("{} · {}", t("Other", "Overig"), stats.topics)
        } else if node.label.is_empty() {
            t("(empty)", "(leeg)").to_owned()
        } else {
            node.label.clone()
        };
        let title = if broker || is_other || node.path.is_empty() {
            label.clone()
        } else {
            node.path.clone()
        };
        let hint = if is_other {
            t("View topics in Statistics", "Bekijk topics in Statistieken")
        } else if broker {
            t(
                "Click to toggle branches",
                "Klik om takken in of uit te klappen",
            )
        } else {
            if node.id.is_some() && !expandable {
                t(
                    "Click to inspect this topic",
                    "Klik om dit topic te bekijken",
                )
            } else {
                t("Double-click to focus", "Dubbelklik om in te zoomen")
            }
        };
        let tooltip = format!(
            "{title}\n{speed}   ·   {throughput}   ·   {share:.1}%\n{} {}   ·   {} {}\n{hint}",
            stats.topics,
            if stats.topics == 1 { "topic" } else { "topics" },
            t("Last active", "Laatst actief"),
            age_text
        );
        let path = node.path.clone();
        let click_id = id.clone();
        let hover_id = id.clone();
        let debug_index = tile.index;
        let tall = h >= 38. && w >= 64.;
        let compact = h < 28. || w < 105.;
        let show_fold = expandable && w > 57. && h > 16.;
        // Preserve the actual broker name when its count would crowd out the label.
        let show_count = tall
            && w >= 144.
            && !is_other
            && stats.topics > 1
            && (!broker || (w >= 175. && stats.topics < 1000));
        let title_size = if compact {
            11.
        } else if root {
            14.
        } else {
            12.5
        };
        let fold_label = if expanded {
            t("Collapse branch", "Tak inklappen")
        } else {
            t("Expand branch", "Tak uitklappen")
        };
        let card = div()
            .id(format!("traffic-node-{id}"))
            .debug_selector(move || format!("mqtt-flow-node-{debug_index}"))
            .role(gpui_kit::Role::Button)
            .aria_label(format!("{title}, {speed}, {throughput}"))
            .size_full()
            .flex()
            .items_center()
            .overflow_hidden()
            .cursor_pointer()
            .bg(if active || hover {
                theme.selected
            } else if is_other {
                theme.pane
            } else {
                theme.surface
            })
            .rounded(px(if compact { 5. } else { 8. }))
            .border_1()
            .border_color(if active || hover {
                theme.accent
            } else {
                theme.border
            })
            .when(is_other, |d| d.border_dashed())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_hover(cx.listener(move |view, over: &bool, _, cx| {
                let flow = &mut view.traffic.flow;
                if *over && flow.drag.is_none() {
                    flow.hover = Some(hover_id.clone());
                } else if flow.hover.as_ref() == Some(&hover_id) {
                    flow.hover = None;
                } else {
                    return;
                }
                cx.notify();
            }))
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
            .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                if is_other {
                    view.traffic_other((!parent_root).then(|| path.clone()), cx);
                } else if broker {
                    view.traffic.flow.open.insert(click_id.clone(), !expanded);
                    cx.notify();
                } else if event.click_count() >= 2 {
                    view.traffic_focus(Some(path.clone()), cx);
                } else {
                    view.traffic_select(path.clone(), cx);
                }
            }))
            .when(h < 14. || w < 42., |d| d.child(div().size_full().bg(color)))
            .when(h >= 14. && w >= 42., |d| {
                d.child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .pl(px(if compact { 5. } else { 10. }))
                        .pr(px(if show_fold { 1. } else { 7. }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .when(root && w > 108., |d| {
                                    d.child(
                                        theme
                                            .icon(Glyph::Network, theme.accent)
                                            .size(px(14.))
                                            .flex_shrink_0(),
                                    )
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(title_size))
                                        .line_height(px(title_size + 3.))
                                        .text_color(if is_other {
                                            theme.secondary
                                        } else {
                                            theme.primary
                                        })
                                        .child(label),
                                )
                                .when(show_count, |d| {
                                    d.child(
                                        div()
                                            .flex_shrink_0()
                                            .px_1()
                                            .rounded(px(4.))
                                            .bg(theme.control)
                                            .text_size(px(10.))
                                            .line_height(px(14.))
                                            .text_color(theme.secondary)
                                            .child(stats.topics.to_string()),
                                    )
                                })
                                .when(!tall && w > 118., |d| {
                                    d.child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(color)
                                            .child(speed.clone()),
                                    )
                                }),
                        )
                        .when(tall, |d| {
                            d.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .line_height(px(15.))
                                    .text_size(px(11.))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_color(color)
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(speed),
                                    )
                                    .when(w >= 145., |d| {
                                        d.child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .text_color(theme.secondary)
                                                .child(throughput),
                                        )
                                    }),
                            )
                        })
                        .when(h >= 54. && w >= 132., |d| {
                            let info = if broker {
                                if !show_count && stats.active != stats.topics {
                                    format!(
                                        "{} / {} {}",
                                        stats.active,
                                        stats.topics,
                                        t("active", "actief")
                                    )
                                } else {
                                    format!("{} {}", stats.active, t("active", "actief"))
                                }
                            } else {
                                format!("{share:.1}%  ·  {age_text}")
                            };
                            d.child(
                                div()
                                    .truncate()
                                    .text_size(px(10.5))
                                    .line_height(px(14.))
                                    .text_color(theme.muted)
                                    .child(info),
                            )
                        }),
                )
                .when(show_fold, |d| {
                    d.child(
                        div()
                            .id(("traffic-fold", tile.index))
                            .role(gpui_kit::Role::Button)
                            .aria_label(fold_label)
                            .w(px(23.))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.control))
                            .tooltip(move |window, cx| Tooltip::new(fold_label).build(window, cx))
                            .child(
                                theme
                                    .icon(
                                        if expanded {
                                            Glyph::ChevronDown
                                        } else {
                                            Glyph::ChevronRight
                                        },
                                        theme.secondary,
                                    )
                                    .size(px(13.)),
                            )
                            .on_click(cx.listener(move |view, _, _, cx| {
                                cx.stop_propagation();
                                view.traffic.flow.open.insert(id.clone(), !expanded);
                                cx.notify();
                            })),
                    )
                })
            });
        let card = if is_other || broker {
            card.into_any_element()
        } else {
            card.context_menu(self.traffic_menu(node.path.clone(), cx))
                .into_any_element()
        };
        div()
            .absolute()
            .left(px(tile.x - w / 2.))
            .top(px(tile.y - h / 2.))
            .w(px(w))
            .h(px(h))
            .opacity(if tile.highlighted { 1. } else { 0.45 })
            .child(card)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::ThemePreset;

    fn sample() -> Vec<Branch> {
        [
            ("", vec![1, 2], 1000.),
            ("a", vec![3, 4], 900.),
            ("a2", vec![], 100.),
            ("a/a", vec![], 900.),
            ("a/b", vec![], 0.),
        ]
        .into_iter()
        .map(|(path, children, rate)| Branch {
            path: path.into(),
            children,
            stats: TrafficStats {
                rate,
                last_ms: 100_000,
                ..Default::default()
            },
            ..Default::default()
        })
        .collect()
    }

    #[test]
    fn layout_is_stable_and_hover_uses_ancestry_not_string_prefix() {
        let mut tree = sample();
        let mut state = FlowState::default();
        let tiles = layout(&tree, &state, 900., 360.);
        tree[1].stats.rate = 10.;
        tree[2].stats.rate = 990.;
        state.hover = Some(key(3, &tree[3]));
        let next = layout(&tree, &state, 900., 360.);
        assert_eq!(next.len(), 5);
        for (old, new) in tiles.iter().zip(&next) {
            assert_eq!((old.x, old.y), (new.x, new.y));
            assert_eq!(new.highlighted, matches!(new.index, 0 | 1 | 3));
        }
        state.open.insert(key(1, &tree[1]), false);
        assert_eq!(layout(&tree, &state, 900., 360.).len(), 3);
        state.open.insert(key(1, &tree[1]), true);
        assert_eq!(layout(&tree, &state, 260., 100.).len(), 5);
    }

    #[test]
    fn expand_a_shared_prefix_when_the_children_fit_in_compact_rows() {
        let mut tree: Vec<_> = (0..12)
            .map(|i| Branch {
                path: format!("node-{i}"),
                ..Default::default()
            })
            .collect();
        tree[0].children = vec![1];
        tree[1].children = (2..12).collect();
        let state = FlowState::default();
        let visible = layout(&tree, &state, 900., 260.);
        assert_eq!(visible.len(), 12);
        assert!(visible.iter().all(|tile| tile.height >= 14.));
        assert_eq!(layout(&tree, &state, 900., 140.).len(), 2);
    }

    #[test]
    fn fit_keeps_tiles_separate_and_zoom_preserves_anchor() {
        let tree = sample();
        for (width, height) in [(240., 150.), (620., 180.), (900., 360.), (1440., 720.)] {
            let tiles = layout(&tree, &FlowState::default(), width, height);
            for (i, tile) in tiles.iter().enumerate() {
                assert!(tile.x >= tile.width / 2. && tile.x + tile.width / 2. <= width);
                assert!(tile.y >= tile.height / 2. && tile.y + tile.height / 2. <= height);
                for other in &tiles[..i] {
                    assert!(
                        (tile.x - other.x).abs() >= (tile.width + other.width) / 2.
                            || (tile.y - other.y).abs() >= (tile.height + other.height) / 2.
                    );
                }
            }
        }
        let mut camera = Camera::default();
        for factor in [1.25, 10., 0.001] {
            camera.zoom(factor, 112., -40.);
            assert!((112. * camera.scale + camera.x - 112.).abs() < 0.001);
            assert!((-40. * camera.scale + camera.y + 40.).abs() < 0.001);
        }
    }

    #[test]
    fn packets_travel_evenly_on_steep_and_flat_ribbons() {
        let theme = Palette::new(true, 0x3B82F6, ThemePreset::Graphite);
        let tree = sample();
        let tiles = layout(&tree, &FlowState::default(), 900., 360.);
        let edge = ribbons(&tiles, &tree, theme, 900., 360., 100_000)[0];
        for dy in [0., 80., 340., -340.] {
            let track = Track::new(Ribbon {
                x0: 0.,
                x1: 120.,
                y0: 0.,
                y1: dy,
                ..edge
            });
            let expected = track.distances[STEPS] / 120.;
            let mut last = track.position(0.);
            for frame in 1..=120 {
                let next = track.position(frame as f32 / 120.);
                let distance = (next.0 - last.0).hypot(next.1 - last.1);
                assert!(
                    (distance / expected - 1.).abs() < 0.06,
                    "{dy}: {distance} vs {expected}"
                );
                last = next;
            }
        }
    }

    #[test]
    fn packet_phase_follows_topic_when_siblings_or_rates_change() {
        let theme = Palette::new(true, 0x3B82F6, ThemePreset::Graphite);
        let mut tree = sample();
        let get_links = |tree: &[Branch]| {
            let tiles = layout(tree, &FlowState::default(), 900., 360.);
            ribbons(&tiles, tree, theme, 900., 360., 100_000)
        };
        let before = get_links(&tree);
        tree[0].children.reverse();
        tree[1].stats.rate = 1.;
        let after = get_links(&tree);
        assert_ne!(before[0].packets, after[1].packets);
        assert_eq!(before[0].phase, after[1].phase);
    }

    #[test]
    fn traffic_controls_ribbon_width_and_packet_density() {
        let tree = sample();
        let tiles = layout(&tree, &FlowState::default(), 900., 360.);
        let theme = Palette::new(true, 0x3B82F6, ThemePreset::Graphite);
        let edges = ribbons(&tiles, &tree, theme, 900., 360., 100_000);
        assert_eq!(edges.len(), 4);
        assert!(edges[0].thickness > edges[1].thickness);
        assert_eq!(edges[3].packets, 0);
        for edge in &edges {
            assert_eq!(edge.curve(0.), (edge.x0, edge.y0));
            let (x, y) = edge.curve(1.);
            assert!((x - edge.x1).abs() < 0.001 && (y - edge.y1).abs() < 0.001);
            assert!(edge.packets <= 3);
        }
        assert!(
            ribbons(&tiles, &tree, theme, 900., 360., 120_000)
                .iter()
                .all(|edge| edge.packets == 0)
        );
    }
}
