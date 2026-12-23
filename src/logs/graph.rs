//! A log's graph: stacked plots over time of the channels chosen, a cursor that reads
//! every channel at its moment, zoom and pan. One focusable widget, like the ECU grids:
//! while it has the focus, left and right move the cursor (the view follows it), choose
//! zooms in around it; up and down leave it. The mouse: a click puts the cursor there, a
//! drag pans, the wheel zooms around the pointer.

use bevy_egui::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2,
};

use super::{Channel, GROUPS, Log, RATE};
use crate::menu::kit;

/// The graph's height (its plots share it), the time axis' under them, and the gap between
/// plots (points).
const HEIGHT: f32 = 360.0;
const AXIS: f32 = 18.0;
const GAP: f32 = 4.0;
/// The shortest stretch the view zooms in to (s), and the cursor's step (a share of the
/// view).
const SHORTEST: f32 = 1.0;
const STEP: f32 = 0.01;
/// The mouse wheel's scroll (points) that zooms by e (one notch zooms in by about a fifth).
const WHEEL: f32 = 200.0;
const COLORS: [Color32; 6] = [
    Color32::from_rgb(255, 170, 50),
    Color32::from_rgb(90, 170, 255),
    Color32::from_rgb(120, 220, 130),
    Color32::from_rgb(230, 120, 220),
    Color32::from_rgb(240, 220, 90),
    Color32::from_rgb(90, 220, 220),
];
const RED: Color32 = Color32::from_rgb(235, 70, 60);
const TARGET: Color32 = Color32::from_rgb(200, 200, 205);
const GRID: Color32 = Color32::from_rgb(48, 52, 60);
const WEAK: Color32 = Color32::from_rgb(150, 152, 156);
const TEXT: Color32 = Color32::from_rgb(236, 236, 232);

/// What the graph shows: the channels chosen, the stretch of time in view (from `start`,
/// `span` long, s), and the cursor (s).
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub chosen: Vec<Channel>,
    pub start: f32,
    pub span: f32,
    pub cursor: f32,
}

impl View {
    /// The whole of `log`, with the channels shown first: engine speed, throttle, λ and its
    /// target, spark (and, with knock control, knock and the spark it pulls back).
    pub fn of(log: &Log) -> Self {
        let chosen = [
            Channel::Rpm,
            Channel::Throttle,
            Channel::Wideband,
            Channel::Narrowband,
            Channel::TargetLambda,
            Channel::Spark,
            Channel::Knock,
            Channel::KnockRetard,
        ]
        .into_iter()
        // (Knock with knock control's retard, where the ECU has it.)
        .filter(|&c| log.index(c).is_some())
        .filter(|&c| c != Channel::Knock || log.index(Channel::KnockRetard).is_some())
        .collect();
        Self {
            chosen,
            start: 0.0,
            span: log.seconds().max(SHORTEST),
            cursor: 0.0,
        }
    }

    /// Zooms by `factor` (under 1: in) around the cursor, within the log.
    pub fn zoom(&mut self, factor: f32, log: &Log) {
        self.zoom_at(factor, self.cursor, log);
    }

    /// Zooms by `factor` (under 1: in) around time `at` (s), which stays where it is in
    /// the view, within the log.
    fn zoom_at(&mut self, factor: f32, at: f32, log: &Log) {
        let whole = log.seconds().max(SHORTEST);
        let span = (self.span * factor).clamp(SHORTEST.min(whole), whole);
        let share = ((at - self.start) / self.span).clamp(0.0, 1.0);
        self.start = at - share * span;
        self.span = span;
        self.keep_in(log);
    }

    /// The whole log in view.
    pub fn whole(&mut self, log: &Log) {
        self.start = 0.0;
        self.span = log.seconds().max(SHORTEST);
    }

    fn keep_in(&mut self, log: &Log) {
        let whole = log.seconds().max(SHORTEST);
        self.span = self.span.min(whole);
        self.start = self.start.clamp(0.0, (whole - self.span).max(0.0));
        self.cursor = self.cursor.clamp(0.0, log.seconds());
    }

    /// Moves the cursor by `by` (s), the view following it.
    fn move_cursor(&mut self, by: f32, log: &Log) {
        self.cursor = (self.cursor + by).clamp(0.0, log.seconds());
        if self.cursor < self.start {
            self.start = self.cursor;
        } else if self.cursor > self.start + self.span {
            self.start = self.cursor - self.span;
        }
        self.keep_in(log);
    }

    /// The plots: each a channel, λ's target drawn over a wideband sensor's λ.
    fn plots(&self, log: &Log) -> Vec<(Channel, Option<Channel>)> {
        let wideband =
            self.chosen.contains(&Channel::Wideband) && log.index(Channel::Wideband).is_some();
        (Channel::ALL.into_iter())
            .filter(|c| self.chosen.contains(c) && log.index(*c).is_some())
            .filter(|&c| !(c == Channel::TargetLambda && wideband))
            .map(|c| {
                let over = (c == Channel::Wideband && self.chosen.contains(&Channel::TargetLambda))
                    .then_some(Channel::TargetLambda);
                (c, over)
            })
            .collect()
    }
}

/// How far the view zooms for the mouse wheel scrolled by `scroll` (points, up: in).
fn wheel_zoom(scroll: f32) -> f32 {
    (-scroll / WHEEL).exp()
}

/// The sample nearest time `t` (s).
fn sample_at(log: &Log, t: f32) -> usize {
    ((t * RATE as f32).round().max(0.0) as usize).min(log.len().saturating_sub(1))
}

/// The graph, as wide as there's room for.
pub fn graph(ui: &mut egui::Ui, view: &mut View, log: &Log) {
    let plots = view.plots(log);
    let width = ui.available_width();
    let height = HEIGHT;
    let (rect, response) = kit::allocate(ui, vec2(width, height), Sense::click_and_drag());
    let area = Rect::from_min_max(rect.min + vec2(0.0, 0.0), rect.max - vec2(0.0, AXIS));
    let to_x = |t: f32, view: &View| area.left() + (t - view.start) / view.span * area.width();
    // The arrows and choose, while it has the focus.
    let focused = kit::focused(ui, &response);
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            );
        });
        let (left, right, enter) = ui.input(|i| {
            (
                i.num_presses(egui::Key::ArrowLeft),
                i.num_presses(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::Enter),
            )
        });
        let steps = right as f32 - left as f32;
        if steps != 0.0 {
            view.move_cursor(steps * STEP * view.span, log);
        }
        if enter {
            view.zoom(0.5, log);
        }
    }
    // The mouse wheel (or a pinch) over it zooms around the pointer's time, and is used
    // up so the window doesn't scroll.
    if response.hovered()
        && let Some(pointer) = ui.input(|i| i.pointer.hover_pos())
    {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        if scroll != 0.0 || pinch != 1.0 {
            ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
            let t = view.start + (pointer.x - area.left()) / area.width() * view.span;
            view.zoom_at(wheel_zoom(scroll) / pinch, t, log);
        }
    }
    if let Some(pointer) = response.interact_pointer_pos() {
        if response.dragged() && response.drag_delta().x != 0.0 {
            view.start -= response.drag_delta().x / area.width() * view.span;
            view.keep_in(log);
        } else if response.clicked() || response.drag_started() {
            let t = view.start + (pointer.x - area.left()) / area.width() * view.span;
            view.cursor = t.clamp(0.0, log.seconds());
        }
    }
    let painter = ui.painter_at(rect);
    let fill = if focused {
        Color32::from_rgb(28, 26, 22)
    } else {
        Color32::from_rgb(22, 24, 29)
    };
    painter.rect_filled(area, 6.0, fill);
    if focused {
        painter.rect_stroke(
            area,
            6.0,
            Stroke::new(1.5, crate::menu::ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    let (from, to) = (
        sample_at(log, view.start),
        sample_at(log, view.start + view.span) + 1,
    );
    let cursor = sample_at(log, view.cursor);
    for (k, &(channel, over)) in plots.iter().enumerate() {
        let count = plots.len() as f32;
        let tall = (area.height() - GAP * (count - 1.0)) / count;
        let top = area.top() + k as f32 * (tall + GAP);
        let plot = Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), tall));
        if k > 0 {
            painter.line_segment(
                [
                    pos2(plot.left(), top - GAP / 2.0),
                    pos2(plot.right(), top - GAP / 2.0),
                ],
                Stroke::new(1.0, GRID),
            );
        }
        let index = log.index(channel).expect("a channel the log has");
        let over_index = over.and_then(|c| log.index(c));
        let mut extent = log.extent(index, from, to);
        if let Some(over) = over_index {
            let more = log.extent(over, from, to);
            extent = (extent.0.min(more.0), extent.1.max(more.1));
        }
        let (lo, hi) = padded(extent);
        let inner = plot.shrink2(vec2(0.0, 6.0));
        let to_y = |v: f32| inner.bottom() - (v - lo) / (hi - lo) * inner.height();
        // Over 100 % is past what the injectors, or the pump, can do: the line red there.
        if matches!(channel, Channel::InjectorDuty | Channel::PumpShare) && hi > 100.0 && lo < 100.0
        {
            painter.line_segment(
                [
                    pos2(plot.left(), to_y(100.0)),
                    pos2(plot.right(), to_y(100.0)),
                ],
                Stroke::new(1.0, RED.gamma_multiply(0.6)),
            );
        }
        let color = COLORS[k % COLORS.len()];
        if let Some(over) = over_index {
            line(
                &painter,
                log,
                over,
                (from, to),
                inner.width(),
                &|i| to_x(i as f32 / RATE as f32, view),
                &to_y,
                TARGET,
            );
        }
        line(
            &painter,
            log,
            index,
            (from, to),
            inner.width(),
            &|i| to_x(i as f32 / RATE as f32, view),
            &to_y,
            color,
        );
        // The name and the value at the cursor top left, the scale's ends on the right.
        let value = log.value(cursor, index);
        let mut label = format!("{}  {}", channel.name(), channel.show(value));
        if let Some(over) = over_index {
            label += &format!(
                "   target {}",
                Channel::TargetLambda.show(log.value(cursor, over))
            );
        }
        let warn = matches!(channel, Channel::InjectorDuty | Channel::PumpShare) && value > 100.0;
        // On a dark patch, over the lines.
        let ink = if warn { RED } else { color };
        let galley = painter.layout_no_wrap(label, FontId::proportional(13.0), ink);
        let at = plot.left_top() + vec2(8.0, 4.0);
        let patch = Rect::from_min_size(at, galley.size()).expand(3.0);
        painter.rect_filled(patch, 3.0, fill.gamma_multiply(0.85));
        painter.galley(at, galley, ink);
        for (v, align, y) in [
            (hi, Align2::RIGHT_TOP, plot.top() + 3.0),
            (lo, Align2::RIGHT_BOTTOM, plot.bottom() - 3.0),
        ] {
            painter.text(
                pos2(plot.right() - 6.0, y),
                align,
                short(channel, v),
                FontId::proportional(11.0),
                WEAK,
            );
        }
    }
    // The cursor, and the time axis.
    let x = to_x(view.cursor, view);
    if (area.left()..=area.right()).contains(&x) {
        painter.line_segment(
            [pos2(x, area.top()), pos2(x, area.bottom())],
            Stroke::new(1.5, TEXT),
        );
    }
    let tick = nice_step(view.span / 8.0);
    let mut t = (view.start / tick).ceil() * tick;
    while t <= view.start + view.span + 1e-3 {
        let x = to_x(t, view);
        painter.line_segment(
            [pos2(x, area.bottom()), pos2(x, area.bottom() + 4.0)],
            Stroke::new(1.0, WEAK),
        );
        let label_x = x.clamp(area.left() + 16.0, area.right() - 16.0);
        painter.text(
            pos2(label_x, area.bottom() + 5.0),
            Align2::CENTER_TOP,
            time_label(t, tick),
            FontId::proportional(11.0),
            WEAK,
        );
        t += tick;
    }
}

/// A plot's line: the samples `range` of the channel at `index`, as a polyline; with more
/// samples than points across, each point's lowest and highest.
#[allow(clippy::too_many_arguments)]
fn line(
    painter: &egui::Painter,
    log: &Log,
    index: usize,
    (from, to): (usize, usize),
    width: f32,
    x: &dyn Fn(usize) -> f32,
    y: &dyn Fn(f32) -> f32,
    color: Color32,
) {
    let to = to.min(log.len());
    if to <= from + 1 {
        return;
    }
    let mut points: Vec<Pos2> = Vec::new();
    let per = ((to - from) as f32 / width.max(1.0)).floor().max(1.0) as usize;
    let mut i = from;
    while i < to {
        let end = (i + per).min(to);
        if per == 1 {
            points.push(pos2(x(i), y(log.value(i, index))));
        } else {
            let (lo, hi) = log.extent(index, i, end);
            points.push(pos2(x(i), y(lo)));
            points.push(pos2(x(i), y(hi)));
        }
        i = end;
    }
    painter.add(Shape::line(points, Stroke::new(1.5, color)));
}

/// A plot's range from its values' extent: a little more either way, and some range for a
/// flat line.
fn padded((lo, hi): (f32, f32)) -> (f32, f32) {
    if !lo.is_finite() || !hi.is_finite() {
        return (0.0, 1.0);
    }
    let room = ((hi - lo) * 0.08).max(0.5 * (hi.abs().max(lo.abs()) * 0.02).max(0.05));
    // (Values that never go below nothing: the scale starts there.)
    let low = if lo >= 0.0 {
        (lo - room).max(0.0)
    } else {
        lo - room
    };
    (low, hi + room)
}

/// A scale's end, short.
fn short(channel: Channel, value: f32) -> String {
    match channel {
        Channel::TargetLambda | Channel::Wideband | Channel::Narrowband => format!("{value:.2}"),
        _ if (value.abs()) < 10.0 => format!("{value:.1}"),
        _ => format!("{value:.0}"),
    }
}

/// A tick spacing near `rough` (s): 1, 2 or 5 times a power of ten.
fn nice_step(rough: f32) -> f32 {
    let power = 10f32.powf(rough.max(0.05).log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * power)
        .find(|&step| step >= rough)
        .unwrap_or(10.0 * power)
}

/// A time on the axis: m:ss, with tenths when the ticks are that close.
fn time_label(t: f32, tick: f32) -> String {
    let minutes = (t / 60.0).floor();
    let seconds = t - 60.0 * minutes;
    if tick < 1.0 {
        format!("{minutes:.0}:{seconds:04.1}")
    } else {
        format!("{minutes:.0}:{seconds:02.0}")
    }
}

/// A reading's line (points).
const LINE: f32 = 15.5;

/// Every channel's value at the cursor, by group, compact.
pub fn readings(ui: &mut egui::Ui, view: &View, log: &Log) {
    let sample = sample_at(log, view.cursor);
    let groups: Vec<(&str, Vec<(usize, Channel)>)> = (GROUPS.iter().enumerate())
        .map(|(group, name)| {
            let channels: Vec<(usize, Channel)> = (log.channels.iter().copied().enumerate())
                .filter(|(_, c)| c.group() == group)
                .collect();
            (*name, channels)
        })
        .filter(|(_, channels)| !channels.is_empty())
        .collect();
    let lines = 1 + groups.iter().map(|(_, c)| 1 + c.len()).sum::<usize>();
    let width = ui.available_width();
    let size = vec2(width, lines as f32 * LINE + 4.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let medium = |size| FontId::new(size, egui::FontFamily::Name(crate::menu::MEDIUM.into()));
    let mut y = rect.top();
    let at = format!("At {}", time_label(view.cursor, 0.1));
    painter.text(
        pos2(rect.left(), y),
        Align2::LEFT_TOP,
        at,
        medium(14.0),
        TEXT,
    );
    for (name, channels) in groups {
        y += LINE;
        let heading = pos2(rect.left(), y + 2.0);
        painter.text(
            heading,
            Align2::LEFT_TOP,
            name,
            medium(12.0),
            crate::menu::ACCENT,
        );
        for (index, channel) in channels {
            y += LINE;
            let value = log.value(sample, index);
            let warn =
                matches!(channel, Channel::InjectorDuty | Channel::PumpShare) && value > 100.0;
            let font = FontId::proportional(12.5);
            painter.text(
                pos2(rect.left(), y),
                Align2::LEFT_TOP,
                channel.name(),
                font.clone(),
                WEAK,
            );
            let color = if warn { RED } else { TEXT };
            painter.text(
                pos2(rect.right(), y),
                Align2::RIGHT_TOP,
                channel.show(value),
                font,
                color,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(seconds: usize) -> Log {
        let mut log = Log::new(vec![Channel::Rpm, Channel::Wideband, Channel::TargetLambda]);
        for i in 0..seconds * RATE as usize {
            log.push([1000.0 + i as f32, 0.9, 0.88]);
        }
        log
    }

    #[test]
    fn the_view_zooms_around_the_cursor_and_follows_it() {
        let log = log(60);
        let mut view = View::of(&log);
        assert_eq!((view.start, view.span), (0.0, 60.0));
        // λ and its target in one plot.
        assert_eq!(
            view.plots(&log),
            [
                (Channel::Rpm, None),
                (Channel::Wideband, Some(Channel::TargetLambda))
            ]
        );
        view.cursor = 30.0;
        view.zoom(0.5, &log);
        assert_eq!((view.start, view.span), (15.0, 30.0));
        view.move_cursor(20.0, &log);
        assert_eq!((view.cursor, view.start), (50.0, 20.0));
        view.move_cursor(100.0, &log);
        assert_eq!(
            (view.cursor, view.start),
            (log.seconds(), log.seconds() - 30.0)
        );
        for _ in 0..20 {
            view.zoom(0.5, &log);
        }
        assert_eq!(view.span, SHORTEST);
        view.zoom(1000.0, &log);
        assert_eq!((view.start, view.span), (0.0, log.seconds()));
        // The wheel zooms around the pointer's time, which stays put.
        view.whole(&log);
        view.zoom_at(wheel_zoom(WHEEL * 2.0_f32.ln()), 45.0, &log);
        assert!((view.span - 30.0).abs() < 1e-3, "{}", view.span);
        assert!((view.start - 22.5).abs() < 1e-3, "{}", view.start);
        view.zoom_at(wheel_zoom(-WHEEL * 2.0_f32.ln()), 45.0, &log);
        assert_eq!((view.start, view.span), (0.0, log.seconds()));
        assert_eq!(nice_step(7.3), 10.0);
        assert_eq!(nice_step(0.3), 0.5);
        assert_eq!(time_label(75.0, 10.0), "1:15");
    }
}
