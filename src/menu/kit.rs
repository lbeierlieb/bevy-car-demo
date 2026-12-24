//! The menus' look: panels with a title and a prompt line, and big rows (buttons,
//! toggles, choices, sliders) that work with six buttons as well as with the mouse. Left
//! and right change a focused toggle, choice or slider; choose clicks a button or
//! toggles.

use bevy_egui::egui::{
    self, Align2, Color32, CornerRadius, EventFilter, FontFamily, FontId, Key, Rect, Response,
    Sense, Stroke, Ui, pos2, vec2,
};

use super::nav::{self, Device};
use super::{ACCENT, MEDIUM, PANEL};

/// A row's height and its text size (points).
pub const ROW: f32 = 40.0;
const ROW_TEXT: f32 = 17.0;
const TITLE: f32 = 25.0;
const MARGIN: f32 = 18.0;

pub(super) const ROW_FILL: Color32 = Color32::from_rgb(34, 37, 43);
const ROW_HOVER: Color32 = Color32::from_rgb(48, 52, 60);
pub(super) const ROW_FOCUS: Color32 = Color32::from_rgb(74, 58, 30);
pub(super) const TEXT: Color32 = Color32::from_rgb(236, 236, 232);
pub(super) const WEAK: Color32 = Color32::from_rgb(150, 152, 156);
pub(super) const ON: Color32 = Color32::from_rgb(90, 190, 110);

/// Where a panel sits.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    /// In the middle of the window (the central menu, the start menu).
    Center,
    /// At the right edge, leaving the scene in view (shops, lobbies).
    Right,
    /// At the bottom, in the middle: over the dash, the road and the mirrors in view.
    Low,
}

/// How menus outrank each other for the focus (see `nav::claim`).
pub mod rank {
    pub const WINDOW: u8 = 10;
    pub const START: u8 = 20;
    pub const CENTRAL: u8 = 30;
    pub const INTRO: u8 = 40;
}

/// A panel: title, then the contents (scrolling when they don't fit), then the prompt
/// line. It claims the focus at its rank.
pub struct Panel<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub place: Place,
    pub rank: u8,
    pub width: f32,
    /// What "back" does here, for the prompt line (none: no back).
    pub back: Option<&'a str>,
    /// Whether there's anything to choose (else the prompt line doesn't offer it).
    pub choose: bool,
    /// See `Panel::notice`.
    pub notice: Vec<String>,
}

impl<'a> Panel<'a> {
    pub fn new(id: &'a str, title: &'a str) -> Self {
        Self {
            id,
            title,
            place: Place::Center,
            rank: rank::WINDOW,
            width: 440.0,
            back: Some("Back"),
            choose: true,
            notice: Vec::new(),
        }
    }

    pub fn place(mut self, place: Place) -> Self {
        self.place = place;
        self
    }

    pub fn rank(mut self, rank: u8) -> Self {
        self.rank = rank;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub fn back(mut self, back: Option<&'a str>) -> Self {
        self.back = back;
        self
    }

    /// What's said in red under its title, over whatever its list is scrolled to.
    pub fn notice(mut self, notice: Vec<String>) -> Self {
        self.notice = notice;
        self
    }

    /// Whether there's anything to choose, for the prompt line.
    pub fn choose(mut self, choose: bool) -> Self {
        self.choose = choose;
        self
    }

    pub fn show<R>(self, ctx: &egui::Context, contents: impl FnOnce(&mut Ui) -> R) -> R {
        let screen = ctx.content_rect();
        let width = self.width.min(screen.width() - 2.0 * MARGIN);
        let (anchor, offset) = match self.place {
            Place::Center => (Align2::CENTER_CENTER, vec2(0.0, 0.0)),
            Place::Right => (Align2::RIGHT_TOP, vec2(-MARGIN, MARGIN)),
            Place::Low => (Align2::CENTER_BOTTOM, vec2(0.0, -MARGIN)),
        };
        let most_height = screen.height() - 2.0 * MARGIN;
        egui::Area::new(egui::Id::new(self.id))
            .order(egui::Order::Foreground)
            .anchor(anchor, offset)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(PANEL)
                    .stroke(Stroke::new(1.0, Color32::from_gray(58)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_width(width - 32.0);
                        ui.set_max_height(most_height - 32.0);
                        nav::claim(ui, self.rank);
                        ui.label(
                            egui::RichText::new(self.title)
                                .font(FontId::new(TITLE, FontFamily::Name(MEDIUM.into())))
                                .color(TEXT),
                        );
                        ui.add_space(6.0);
                        let top = ui.cursor().top();
                        for line in &self.notice {
                            warning(ui, line);
                        }
                        let noticed = ui.cursor().top() - top;
                        let prompt_height = 26.0;
                        let inner = egui::ScrollArea::vertical()
                            .max_height(most_height - 32.0 - TITLE - 16.0 - prompt_height - noticed)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                nav::follow_focus(ui);
                                ui.spacing_mut().item_spacing.y = 6.0;
                                contents(ui)
                            })
                            .inner;
                        ui.add_space(6.0);
                        prompt(ui, self.choose, self.back);
                        inner
                    })
                    .inner
            })
            .inner
    }
}

/// The device the menus were last worked with (as `nav` saw it).
pub fn device(ctx: &egui::Context) -> Device {
    nav::device(ctx)
}

/// "Enter Choose   Esc Back", named for the device in use (either left out when there's
/// nothing to choose or no back).
fn prompt(ui: &mut Ui, choose: bool, back: Option<&str>) {
    let (choose_key, go_back) = match device(ui.ctx()) {
        Device::Keyboard => ("Enter", "Esc"),
        Device::Mouse => ("Click", "Esc"),
        Device::Pad => ("A", "B"),
        Device::Wheel => ("Choose button", "Back button"),
    };
    let mut job = egui::text::LayoutJob::default();
    let key = egui::TextFormat::simple(FontId::new(13.0, FontFamily::Name(MEDIUM.into())), ACCENT);
    let text = egui::TextFormat::simple(FontId::proportional(13.0), WEAK);
    if choose {
        job.append(choose_key, 0.0, key.clone());
        job.append("Choose", 6.0, text.clone());
    }
    if let Some(back) = back {
        job.append(go_back, if choose { 22.0 } else { 0.0 }, key);
        job.append(back, 6.0, text);
    }
    if !job.sections.is_empty() {
        ui.label(job);
    }
}

/// Whether the row has the focus (egui's `Response::has_focus` also wants the window to
/// have it, which a window under Xvfb never gets; keys only come with it anyway).
pub fn focused(ui: &Ui, response: &Response) -> bool {
    ui.memory(|m| m.has_focus(response.id))
}

/// `contents` in an id scope of its own (`salt` within `ui`'s): its widgets keep their ids
/// whatever rows come and go before it. (`Ui::push_id` doesn't do that: egui still makes
/// a child's ids of the parent's running count, so the focus jumped to another widget when
/// a note above appeared.)
pub fn scoped<R>(ui: &mut Ui, salt: &str, contents: impl FnOnce(&mut Ui) -> R) -> R {
    let id = ui.id().with(salt);
    ui.scope_builder(egui::UiBuilder::new().id(id), contents)
        .inner
}

/// Space for a focusable widget, and its response. Disabled, it has another id: egui
/// keeps a widget among the arrows' targets for as long as its id is drawn, and a
/// disabled one can't keep the focus, so a row disabled under the menu (a button while
/// the dyno runs) took the focus from the arrows and dropped it, and the menu gave it to
/// its first row again: stuck there. Pressed with the mouse, it takes the focus
/// (`nav::take_pressed`).
pub fn allocate(ui: &mut Ui, size: egui::Vec2, sense: Sense) -> (Rect, Response) {
    let id = ui.next_auto_id();
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let id = if ui.is_enabled() {
        id.with("on")
    } else {
        id.with("off")
    };
    let response = ui.interact(rect, id, sense);
    nav::take_pressed(ui, &response);
    (rect, response)
}

/// A small button for the mouse alone, outside the menus (watching's bar). It
/// never takes the focus: egui's arrows look for the next widget in every layer, so a
/// focusable one under an open menu took the focus from the menu's rows (it was the
/// nearest below the first row) and the menu could no longer be worked.
pub fn mouse_button(ui: &mut Ui, label: &str) -> Response {
    ui.add(egui::Button::new(label).small().sense(MOUSE_ONLY))
}

/// The sense of whatever outside the menus takes clicks or drags (a map): never focusable,
/// as `mouse_button`.
pub const MOUSE_ONLY: Sense = Sense::CLICK.union(Sense::DRAG);

/// The common part of a row: its rect and response (focusable), its background painted.
fn row(ui: &mut Ui, height: f32, sense: Sense) -> (Rect, Response) {
    row_sized(ui, vec2(ui.available_width(), height), sense)
}

/// `row` of its own `size`.
fn row_sized(ui: &mut Ui, size: egui::Vec2, sense: Sense) -> (Rect, Response) {
    let (rect, response) = allocate(ui, size, sense);
    let fill = if focused(ui, &response) {
        ROW_FOCUS
    } else if response.hovered() && ui.is_enabled() {
        ROW_HOVER
    } else {
        ROW_FILL
    };
    ui.painter().rect_filled(rect, 7.0, fill);
    (rect, response)
}

fn text_color(ui: &Ui) -> Color32 {
    if ui.is_enabled() { TEXT } else { WEAK }
}

fn row_font() -> FontId {
    FontId::new(ROW_TEXT, FontFamily::Name(MEDIUM.into()))
}

/// Keeps left and right for the focused row (they change it rather than moving the
/// focus), and says which was pressed: -1, 0 or 1.
fn sideways(ui: &Ui, response: &Response) -> i32 {
    if !focused(ui, response) {
        return 0;
    }
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            response.id,
            EventFilter {
                horizontal_arrows: true,
                ..Default::default()
            },
        );
    });
    ui.input(|i| i.num_presses(Key::ArrowRight) as i32 - i.num_presses(Key::ArrowLeft) as i32)
}

/// A button as wide as the panel. `detail` is shown weaker on the right.
pub fn button(ui: &mut Ui, label: &str) -> Response {
    button_with(ui, label, "")
}

pub fn button_with(ui: &mut Ui, label: &str, detail: &str) -> Response {
    labelled(ui, label, detail, 14.0, WEAK)
}

/// A clickable row with `label` on the left and `detail` on the right in `color`, `inset`
/// from the edge.
fn labelled(ui: &mut Ui, label: &str, detail: &str, inset: f32, color: Color32) -> Response {
    let (rect, response) = row(ui, ROW, Sense::click());
    let painter = ui.painter();
    let y = rect.center().y;
    let label = painter.text(
        pos2(rect.left() + 14.0, y),
        Align2::LEFT_CENTER,
        label,
        row_font(),
        text_color(ui),
    );
    if !detail.is_empty() {
        // (Cut short where it would run into the label.)
        let right = rect.right() - inset;
        let mut job = egui::text::LayoutJob::simple_singleline(
            detail.to_string(),
            FontId::proportional(15.0),
            color,
        );
        let room = (right - label.right() - 12.0).max(0.0);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let galley = painter.layout_job(job);
        let at = pos2(right - galley.size().x, y - galley.size().y / 2.0);
        painter.galley(at, galley, color);
    }
    response
}

/// A row that goes on to another screen (a chevron on the right).
pub fn submenu(ui: &mut Ui, label: &str) -> Response {
    submenu_with(ui, label, "")
}

/// `submenu` showing what's set there (left of the chevron).
pub fn submenu_with(ui: &mut Ui, label: &str, value: &str) -> Response {
    submenu_toned(ui, label, value, Tone::Quiet)
}

/// `submenu_with` with the value in `tone`'s colour (quiet: as `submenu_with`).
pub fn submenu_toned(ui: &mut Ui, label: &str, value: &str, tone: Tone) -> Response {
    let response = labelled(ui, label, value, 34.0, tone.color());
    let r = response.rect;
    let c = pos2(r.right() - 18.0, r.center().y);
    ui.painter().add(egui::Shape::line(
        vec![c + vec2(-4.0, -6.0), c, c + vec2(-4.0, 6.0)],
        Stroke::new(2.0, WEAK),
    ));
    response
}

/// What a row of a tree (`branch`) shows.
pub struct Branch<'a> {
    /// How deep it is (0: at the root), indenting it.
    pub depth: usize,
    pub label: &'a str,
    /// What's there, weaker on the right (cut short before the label).
    pub value: &'a str,
    /// Whether what's below it is shown, if it has anything below (else a leaf).
    pub open: Option<bool>,
    /// Whether it does anything (greyed when not: it still opens and closes).
    pub live: bool,
    /// A line under it: why it matters, and how much (a warning in red, else weaker).
    pub why: Option<(&'a str, Tone)>,
}

/// How loud a line under a row is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    Quiet,
    Caution,
    Alarm,
}

impl Tone {
    /// Its colour: weak, the accent, red.
    pub fn color(self) -> Color32 {
        match self {
            Tone::Quiet => WEAK,
            Tone::Caution => ACCENT,
            Tone::Alarm => Color32::from_rgb(255, 110, 90),
        }
    }
}

/// What a press on a tree's row was.
pub struct Pressed {
    pub response: Response,
    /// Left (-1) or right (1) while it has the focus (the arrows don't move the focus
    /// sideways there).
    pub side: i32,
    /// Clicked on its arrow (open or close), not the row.
    pub arrow: bool,
}

/// A row of a tree with the id `id` (kept whatever rows come and go above it, so the
/// focus stays on it as branches open and close): indented, an arrow when it has rows
/// below, label and value, maybe a line under it. Left and right are kept for it (the
/// caller opens, closes or goes to the parent).
pub fn branch(ui: &mut Ui, id: egui::Id, row: Branch) -> Pressed {
    let height = if row.why.is_some() { 50.0 } else { 36.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let response = ui.interact(rect, id, Sense::click());
    nav::take_pressed(ui, &response);
    let fill = if focused(ui, &response) {
        ROW_FOCUS
    } else if response.hovered() {
        ROW_HOVER
    } else {
        ROW_FILL
    };
    let side = sideways(ui, &response);
    let painter = ui.painter();
    painter.rect_filled(rect, 7.0, fill);
    let indent = rect.left() + 10.0 + 16.0 * row.depth as f32;
    let y = rect.top() + 18.0;
    let arrow_at = pos2(indent + 5.0, y);
    match row.open {
        Some(open) => {
            let points = if open {
                vec![
                    arrow_at + vec2(-5.0, -3.0),
                    arrow_at + vec2(5.0, -3.0),
                    arrow_at + vec2(0.0, 4.0),
                ]
            } else {
                vec![
                    arrow_at + vec2(-3.0, -5.0),
                    arrow_at + vec2(4.0, 0.0),
                    arrow_at + vec2(-3.0, 5.0),
                ]
            };
            let color = if row.live { ACCENT } else { WEAK };
            painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
        }
        None => {
            painter.circle_filled(arrow_at, 2.0, Color32::from_gray(90));
        }
    }
    let color = if row.live { TEXT } else { WEAK };
    let label = painter.text(
        pos2(indent + 16.0, y),
        Align2::LEFT_CENTER,
        row.label,
        FontId::new(16.0, FontFamily::Name(MEDIUM.into())),
        color,
    );
    let right = rect.right() - 12.0;
    let room = (right - label.right() - 16.0).max(0.0);
    let mut job = egui::text::LayoutJob::simple_singleline(
        row.value.to_string(),
        FontId::proportional(14.0),
        WEAK,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let galley = painter.layout_job(job);
    painter.galley(
        pos2(right - galley.size().x, y - galley.size().y / 2.0),
        galley,
        WEAK,
    );
    if let Some((why, tone)) = row.why {
        let color = tone.color();
        let mut job = egui::text::LayoutJob::simple_singleline(
            why.to_string(),
            FontId::proportional(13.0),
            color,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(right - indent - 16.0);
        let galley = painter.layout_job(job);
        painter.galley(pos2(indent + 16.0, rect.top() + 30.0), galley, color);
    }
    // (Only a mouse click: choose pressed on the row isn't on its arrow wherever the
    // pointer is.)
    let arrow = response.clicked_by(egui::PointerButton::Primary)
        && row.open.is_some()
        && (ui.input(|i| i.pointer.interact_pos())).is_some_and(|p| p.x < indent + 14.0);
    Pressed {
        response,
        side,
        arrow,
    }
}

/// One of a few rows of which one is picked (a ring on the right, filled on the one
/// picked): choose (or a click) picks it, the caller keeps which. Greyed (disabled) where
/// it can't be picked.
pub fn option(ui: &mut Ui, label: &str, picked: bool) -> Response {
    let response = labelled(ui, label, "", 14.0, WEAK);
    let color = if ui.is_enabled() { ACCENT } else { WEAK };
    let c = pos2(response.rect.right() - 24.0, response.rect.center().y);
    ui.painter().circle_stroke(c, 8.0, Stroke::new(2.0, color));
    if picked {
        ui.painter().circle_filled(c, 4.5, color);
    }
    response
}

/// A row with a switch: choose (or a click) flips it, left turns it off, right on.
pub fn toggle(ui: &mut Ui, label: &str, on: &mut bool) -> Response {
    let (rect, mut response) = row(ui, ROW, Sense::click());
    let old = *on;
    match sideways(ui, &response) {
        -1 => *on = false,
        1 => *on = true,
        _ => {}
    }
    if response.clicked() {
        *on ^= true;
    }
    if *on != old {
        response.mark_changed();
    }
    let painter = ui.painter();
    let y = rect.center().y;
    painter.text(
        pos2(rect.left() + 14.0, y),
        Align2::LEFT_CENTER,
        label,
        row_font(),
        text_color(ui),
    );
    // The switch: a pill with a knob.
    let pill = Rect::from_center_size(pos2(rect.right() - 38.0, y), vec2(44.0, 22.0));
    painter.rect_filled(pill, 11.0, if *on { ON } else { Color32::from_gray(80) });
    let knob = if *on {
        pill.right() - 11.0
    } else {
        pill.left() + 11.0
    };
    painter.circle_filled(pos2(knob, y), 8.0, Color32::WHITE);
    response
}

/// A row choosing one of `options`: left and right step through them, choose (or a
/// click) goes to the next.
pub fn choice(
    ui: &mut Ui,
    label: &str,
    index: &mut usize,
    options: &[impl AsRef<str>],
) -> Response {
    choice_by(ui, label, index, options.len(), |i| {
        options[i].as_ref().to_string()
    })
}

/// `choice` among `count` options, only the one shown named (`name`, given its place
/// among them).
pub fn choice_by(
    ui: &mut Ui,
    label: &str,
    index: &mut usize,
    count: usize,
    name: impl FnOnce(usize) -> String,
) -> Response {
    let (rect, mut response) = row(ui, ROW, Sense::click());
    let named = count;
    let count = count.max(1);
    let old = *index;
    let step = sideways(ui, &response);
    if step < 0 {
        *index = index.saturating_sub(1);
    } else if step > 0 {
        *index = (*index + 1).min(count - 1);
    }
    if response.clicked() {
        *index = (*index + 1) % count;
    }
    if *index != old {
        response.mark_changed();
    }
    let painter = ui.painter();
    let y = rect.center().y;
    let label = painter.text(
        pos2(rect.left() + 14.0, y),
        Align2::LEFT_CENTER,
        label,
        row_font(),
        text_color(ui),
    );
    let value = if *index < named {
        name(*index)
    } else {
        String::new()
    };
    let right = rect.right() - 14.0;
    let text_right = right - 16.0;
    // A long value is cut short (…) before it reaches the label and the left arrow.
    let room = (text_right - label.right() - 32.0).max(0.0);
    let mut job = egui::text::LayoutJob::simple_singleline(value, FontId::proportional(16.0), TEXT);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let galley = painter.layout_job(job);
    let text_left = text_right - galley.size().x;
    painter.galley(pos2(text_left, y - galley.size().y / 2.0), galley, TEXT);
    arrow(painter, pos2(text_left - 12.0, y), -1.0, *index > 0);
    arrow(painter, pos2(right - 4.0, y), 1.0, *index + 1 < count);
    response
}

/// `edit` (a row) on a copy of `value`: the new value if it changed, so a setting kept
/// where writing it counts as a change (a resource's field) is written only then.
pub fn edited<T: Copy>(value: T, edit: impl FnOnce(&mut T) -> Response) -> Option<T> {
    let mut copy = value;
    edit(&mut copy).changed().then_some(copy)
}

/// `choice` over any values: `options` in order, each named by `name`. Returns whether
/// the value changed.
pub fn pick<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    value: &mut T,
    options: &[T],
    name: impl Fn(T) -> String,
) -> bool {
    let mut index = options.iter().position(|o| o == value).unwrap_or(0);
    let changed = choice_by(ui, label, &mut index, options.len(), |i| name(options[i])).changed();
    if changed && let Some(&new) = options.get(index) {
        *value = new;
    }
    changed
}

/// A line of warning, in red.
pub fn warning(ui: &mut Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(14.0)
            .color(Color32::from_rgb(255, 110, 90)),
    );
}

/// A small triangle pointing left (-1) or right (1), dimmed when it can't go further.
fn arrow(painter: &egui::Painter, at: egui::Pos2, side: f32, live: bool) {
    let color = if live { ACCENT } else { Color32::from_gray(70) };
    painter.add(egui::Shape::convex_polygon(
        vec![
            at + vec2(side * 5.0, 0.0),
            at + vec2(-side * 4.0, -6.0),
            at + vec2(-side * 4.0, 6.0),
        ],
        color,
        Stroke::NONE,
    ));
}

/// How wide a `mover` is.
pub const MOVER: f32 = 34.0;

/// A small button `height` high with an arrow up (`up`) or down on it, for moving a row
/// up or down a list; its arrow greyed where it can't go (not `live`: a press does
/// nothing then). It stays enabled either way, so the focus stays on it when the row
/// gets to the end of its list.
pub fn mover(ui: &mut Ui, up: bool, live: bool, height: f32) -> Response {
    let (rect, response) = row_sized(ui, vec2(MOVER, height), Sense::click());
    let live = live && ui.is_enabled();
    let color = if live { ACCENT } else { Color32::from_gray(70) };
    let (c, side) = (rect.center(), if up { -1.0 } else { 1.0 });
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            c + vec2(0.0, side * 5.0),
            c + vec2(6.0, -side * 4.0),
            c + vec2(-6.0, -side * 4.0),
        ],
        color,
        Stroke::NONE,
    ));
    response
}

/// A row with a value and a bar: left and right step it by `step`, the mouse drags it.
pub fn slider(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    shown: impl Fn(f32) -> String,
) -> Response {
    let (lo, hi) = (*range.start(), *range.end());
    let (rect, mut response) = row(ui, ROW + 10.0, Sense::click_and_drag());
    let old = *value;
    let steps = sideways(ui, &response);
    if steps != 0 {
        *value = ((*value / step).round() + steps as f32) * step;
    }
    let bar = Rect::from_min_max(
        pos2(rect.left() + 14.0, rect.bottom() - 13.0),
        pos2(rect.right() - 14.0, rect.bottom() - 9.0),
    );
    if let Some(pointer) = response.interact_pointer_pos()
        && (response.dragged() || response.clicked())
    {
        let t = ((pointer.x - bar.left()) / bar.width()).clamp(0.0, 1.0);
        *value = ((lo + t * (hi - lo)) / step).round() * step;
    }
    *value = value.clamp(lo, hi);
    if *value != old {
        response.mark_changed();
    }
    let painter = ui.painter();
    let y = rect.top() + 17.0;
    painter.text(
        pos2(rect.left() + 14.0, y),
        Align2::LEFT_CENTER,
        label,
        row_font(),
        text_color(ui),
    );
    painter.text(
        pos2(rect.right() - 14.0, y),
        Align2::RIGHT_CENTER,
        shown(*value),
        FontId::proportional(16.0),
        TEXT,
    );
    let t = if hi > lo {
        (*value - lo) / (hi - lo)
    } else {
        0.0
    };
    painter.rect_filled(bar, 2.0, Color32::from_gray(70));
    let filled = Rect::from_min_max(bar.min, pos2(bar.left() + t * bar.width(), bar.bottom()));
    painter.rect_filled(filled, 2.0, ACCENT);
    painter.circle_filled(pos2(filled.right(), bar.center().y), 6.0, Color32::WHITE);
    response
}

/// Colour swatches in rows of `per_row`, the picked one ringed in white. One widget for
/// the focus, meant for a picker screen of its own: the arrows move the pick and stay in
/// it, a click picks. Changed when the pick changed.
pub fn swatches(
    ui: &mut Ui,
    colors: &[(&str, Color32)],
    per_row: usize,
    picked: &mut usize,
) -> Response {
    let gap = 8.0;
    let rows = colors.len().div_ceil(per_row);
    let width = (ui.available_width() - gap * (per_row as f32 - 1.0)) / per_row as f32;
    let height = 40.0;
    let size = vec2(ui.available_width(), rows as f32 * (height + gap) - gap);
    let (rect, mut response) = allocate(ui, size, Sense::click());
    let cell = |i: usize| {
        let (r, c) = (i / per_row, i % per_row);
        Rect::from_min_size(
            rect.min + vec2(c as f32 * (width + gap), r as f32 * (height + gap)),
            vec2(width, height),
        )
    };
    let old = *picked;
    if focused(ui, &response) && ui.is_enabled() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
        let (up, down, left, right) = ui.input(|i| {
            (
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
            )
        });
        let (r, c) = (*picked / per_row, *picked % per_row);
        if left && c > 0 {
            *picked -= 1;
        }
        if right && c + 1 < per_row && *picked + 1 < colors.len() {
            *picked += 1;
        }
        if up && r > 0 {
            *picked -= per_row;
        }
        if down && r + 1 < rows && *picked + per_row < colors.len() {
            *picked += per_row;
        }
    }
    if response.clicked()
        && let Some(pointer) = response.interact_pointer_pos()
        && let Some(i) = (0..colors.len()).find(|&i| cell(i).contains(pointer))
    {
        *picked = i;
    }
    let painter = ui.painter();
    for (i, (_, color)) in colors.iter().enumerate() {
        let r = cell(i);
        painter.rect_filled(r, 7.0, *color);
        if i == *picked {
            painter.rect_stroke(
                r.shrink(1.0),
                7.0,
                Stroke::new(3.0, Color32::WHITE),
                egui::StrokeKind::Inside,
            );
        }
    }
    if let Some(pointer) = response.hover_pos()
        && let Some(i) = (0..colors.len()).find(|&i| cell(i).contains(pointer))
    {
        response.clone().on_hover_text(colors[i].0);
    }
    if *picked != old {
        response.mark_changed();
    }
    response
}

/// A row with a bar filling up and what's going on.
pub fn progress(ui: &mut Ui, label: &str, fraction: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 7.0, ROW_FILL);
    let filled = Rect::from_min_max(
        rect.min,
        pos2(
            rect.left() + fraction.clamp(0.0, 1.0) * rect.width(),
            rect.bottom(),
        ),
    );
    painter.rect_filled(filled, 7.0, Color32::from_rgb(110, 80, 25));
    painter.text(
        pos2(rect.left() + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        row_font(),
        TEXT,
    );
}

/// A heading between groups of rows.
pub fn section(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(text)
            .font(FontId::new(14.0, FontFamily::Name(MEDIUM.into())))
            .color(ACCENT),
    );
}

/// A line of explanation, weaker and wrapped.
pub fn note(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(14.0).color(WEAK));
}

/// A text field that the arrows pass over like any row: choose (Enter, a click) starts
/// typing, Enter keeps what was typed, Esc throws it away, and either way the focus is
/// back on the row. With `rows` over 1 it takes several lines: Enter is a new line, and
/// leaving it (Esc, a click elsewhere) keeps the text. Changed when the text was kept.
pub fn text_field(ui: &mut Ui, text: &mut String, hint: &str, rows: usize) -> Response {
    field(ui, text, hint, rows, false)
}

/// A one-line field like `text_field` whose text never shows (dots instead).
pub fn password_field(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    field(ui, text, hint, 1, true)
}

fn field(ui: &mut Ui, text: &mut String, hint: &str, rows: usize, secret: bool) -> Response {
    // The same id whether it's the row or the field being typed in.
    let id = ui.next_auto_id().with("text field");
    let edit_id = id.with("editing");
    let typing: Option<String> = ui.data(|d| d.get_temp(edit_id));
    let font = FontId::proportional(16.0);
    if let Some(mut draft) = typing {
        let edit = if rows > 1 {
            egui::TextEdit::multiline(&mut draft).desired_rows(rows)
        } else {
            egui::TextEdit::singleline(&mut draft).password(secret)
        };
        // Esc is the field's: left to egui, it drops the focus before the field sees it,
        // and the menu would give it to its first row.
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
            ..Default::default()
        };
        let mut response = ui.add(
            edit.id(edit_id)
                .event_filter(filter)
                .hint_text(hint)
                .desired_width(f32::INFINITY)
                .font(font)
                .margin(vec2(12.0, 10.0)),
        );
        nav::drop_on_press_outside(ui, &response);
        let escape = focused(ui, &response) && ui.input(|i| i.key_pressed(Key::Escape));
        // Enter (single line) ends it in egui; a click elsewhere too, leaving the focus
        // where it went.
        let entered = response.lost_focus();
        if escape || entered {
            if !(escape && rows == 1) && draft != *text {
                *text = draft;
                response.mark_changed();
            }
            ui.data_mut(|d| d.remove::<String>(edit_id));
            let clicked_away = entered && ui.memory(|m| m.focused().is_some());
            if !clicked_away {
                ui.memory_mut(|m| m.request_focus(id));
            }
        } else {
            ui.data_mut(|d| d.insert_temp(edit_id, draft));
        }
        return response;
    }
    let lines = rows.max(1) as f32;
    let height = ROW + (lines - 1.0) * 20.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let response = ui.interact(rect, id, Sense::click());
    nav::take_pressed(ui, &response);
    let fill = if focused(ui, &response) {
        ROW_FOCUS
    } else if response.hovered() {
        ROW_HOVER
    } else {
        ROW_FILL
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 7.0, fill);
    painter.rect_stroke(
        rect,
        7.0,
        Stroke::new(1.0, Color32::from_gray(70)),
        egui::StrokeKind::Inside,
    );
    let (shown, color) = if text.is_empty() {
        (hint.to_string(), WEAK)
    } else if secret {
        ("•".repeat(text.chars().count()), TEXT)
    } else {
        (text.clone(), TEXT)
    };
    let galley = painter.layout(shown, font, color, rect.width() - 28.0 - 50.0);
    let top = if rows > 1 {
        rect.top() + 10.0
    } else {
        rect.center().y - galley.size().y / 2.0
    };
    painter
        .with_clip_rect(rect.shrink(4.0))
        .galley(pos2(rect.left() + 12.0, top), galley, color);
    painter.text(
        pos2(rect.right() - 14.0, rect.center().y),
        Align2::RIGHT_CENTER,
        "Edit",
        FontId::proportional(14.0),
        WEAK,
    );
    if response.clicked() {
        ui.data_mut(|d| d.insert_temp(edit_id, text.clone()));
        ui.memory_mut(|m| m.request_focus(edit_id));
    }
    response
}

/// A line of text (not focusable), with a value on the right.
pub fn info(ui: &mut Ui, label: &str, value: &str) {
    info_toned(ui, label, value, Tone::Quiet);
}

/// `info` with the value in `tone`'s colour (quiet: as `info`).
pub fn info_toned(ui: &mut Ui, label: &str, value: &str, tone: Tone) {
    let width = ui.available_width();
    let fonts = (FontId::proportional(16.0), FontId::proportional(15.0));
    let label = ui.painter().layout_no_wrap(label.into(), fonts.0, TEXT);
    let value = ui
        .painter()
        .layout_no_wrap(value.into(), fonts.1, tone.color());
    // A value too long to go beside its label goes on a line of its own under it.
    let beside = label.size().x + value.size().x + 3.0 * 14.0 <= width;
    let height = if beside { 28.0 } else { 48.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter();
    let (top, bottom) = if beside {
        (rect.center().y, rect.center().y)
    } else {
        (rect.top() + 13.0, rect.bottom() - 12.0)
    };
    let left = pos2(rect.left() + 14.0, top - label.size().y / 2.0);
    let right = pos2(
        rect.right() - 14.0 - value.size().x,
        bottom - value.size().y / 2.0,
    );
    painter.galley(left, label, TEXT);
    painter.galley(right, value, tone.color());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Runs a pass with these keys pressed (and released), drawing `ui`.
    fn pass(ctx: &egui::Context, keys: &[Key], ui: &dyn Fn(&mut Ui)) {
        let mut input = egui::RawInput::default();
        for &key in keys {
            for pressed in [true, false] {
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
        }
        let _ = ctx.run_ui(input, |root| {
            Panel::new("test", "Test").show(root.ctx(), ui);
        });
    }

    #[test]
    fn rows_work_with_the_arrows_and_enter() {
        let ctx = egui::Context::default();
        super::super::style(&ctx);
        nav::hook(&ctx);
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        let (on, volume, clicked) = (Cell::new(true), Cell::new(1.0), Cell::new(0));
        let draw = |ui: &mut Ui| {
            if button(ui, "First").clicked() {
                clicked.set(clicked.get() + 1);
            }
            let mut o = on.get();
            toggle(ui, "Sound", &mut o);
            on.set(o);
            let mut v = volume.get();
            slider(ui, "Volume", &mut v, 0.0..=1.0, 0.05, |v| format!("{v}"));
            volume.set(v);
        };
        // The focus goes to the first row; Enter clicks it.
        pass(&ctx, &[], &draw);
        pass(&ctx, &[], &draw);
        pass(&ctx, &[Key::Enter], &draw);
        assert_eq!(clicked.get(), 1);
        // Down to the toggle; left turns it off and doesn't move the focus.
        pass(&ctx, &[Key::ArrowDown], &draw);
        pass(&ctx, &[Key::ArrowLeft], &draw);
        pass(&ctx, &[], &draw);
        assert!(!on.get());
        // Down to the slider; left twice steps it down.
        pass(&ctx, &[Key::ArrowDown], &draw);
        pass(&ctx, &[Key::ArrowLeft], &draw);
        pass(&ctx, &[Key::ArrowLeft], &draw);
        assert!((volume.get() - 0.9).abs() < 1e-5, "{}", volume.get());
    }

    #[test]
    fn a_row_disabled_under_the_menu_doesnt_stop_the_arrows() {
        let ctx = egui::Context::default();
        super::super::style(&ctx);
        nav::hook(&ctx);
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        let (page, holding) = (Cell::new(0), Cell::new(false));
        let draw = |ui: &mut Ui| {
            let mut p = page.get();
            choice(ui, "Page", &mut p, &["A", "B"]);
            page.set(p);
            let _ = ui.add_enabled_ui(!holding.get(), |ui| button(ui, "Run"));
            if holding.get() {
                if button(ui, "Stop").clicked() {
                    holding.set(false);
                }
            } else if ui
                .add_enabled_ui(true, |ui| button(ui, "Hold"))
                .inner
                .clicked()
            {
                holding.set(true);
            }
            button(ui, "Back");
        };
        pass(&ctx, &[], &draw);
        pass(&ctx, &[], &draw);
        pass(&ctx, &[Key::ArrowDown], &draw);
        pass(&ctx, &[Key::ArrowDown], &draw);
        pass(&ctx, &[Key::Enter], &draw);
        assert!(holding.get());
        for _ in 0..3 {
            pass(&ctx, &[], &draw);
        }
        // The focus went back to the top; "Run" is disabled now, so down goes to "Stop".
        pass(&ctx, &[Key::ArrowDown], &draw);
        pass(&ctx, &[], &draw);
        pass(&ctx, &[Key::Enter], &draw);
        assert!(!holding.get(), "stuck on the top row");
    }

    #[test]
    fn a_text_field_is_typed_in_only_after_choose() {
        let ctx = egui::Context::default();
        super::super::style(&ctx);
        nav::hook(&ctx);
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        let text = std::cell::RefCell::new(String::from("Keyboard"));
        let (above, below) = (Cell::new(0), Cell::new(0));
        let draw = |ui: &mut Ui| {
            if button(ui, "Above").clicked() {
                above.set(above.get() + 1);
            }
            text_field(ui, &mut text.borrow_mut(), "", 1);
            if button(ui, "Below").clicked() {
                below.set(below.get() + 1);
            }
        };
        let typed = |ctx: &egui::Context, s: &str| {
            let mut input = egui::RawInput::default();
            input.events.push(egui::Event::Text(s.into()));
            let _ = ctx.run_ui(input, |root| {
                Panel::new("test", "Test").show(root.ctx(), draw);
            });
        };
        let field_focused = || ctx.text_edit_focused();
        pass(&ctx, &[], &draw);
        pass(&ctx, &[], &draw);
        pass(&ctx, &[Key::ArrowDown], &draw);
        // On the row, the arrows pass and typing does nothing.
        typed(&ctx, "x");
        assert!(!field_focused());
        pass(&ctx, &[Key::ArrowDown], &draw);
        pass(&ctx, &[Key::Enter], &draw);
        assert_eq!(below.get(), 1);
        pass(&ctx, &[Key::ArrowUp], &draw);
        // Enter starts typing, Esc throws it away and leaves the focus on the row.
        pass(&ctx, &[Key::Enter], &draw);
        pass(&ctx, &[], &draw);
        assert!(field_focused());
        typed(&ctx, " 2");
        pass(&ctx, &[Key::Escape], &draw);
        pass(&ctx, &[], &draw);
        assert!(!field_focused());
        assert_eq!(*text.borrow(), "Keyboard");
        // Again, and Enter keeps it; the focus stays on the row (Enter again types).
        pass(&ctx, &[Key::Enter], &draw);
        pass(&ctx, &[], &draw);
        typed(&ctx, " 2");
        pass(&ctx, &[Key::Enter], &draw);
        pass(&ctx, &[], &draw);
        assert_eq!(*text.borrow(), "Keyboard 2");
        assert!(!field_focused());
        pass(&ctx, &[Key::Enter], &draw);
        pass(&ctx, &[], &draw);
        assert!(field_focused());
        assert_eq!((above.get(), below.get()), (0, 1));
    }

    /// Runs a pass with the mouse at `at`, its left button pressed or let go there.
    fn mouse(ctx: &egui::Context, at: egui::Pos2, pressed: Option<bool>, ui: &dyn Fn(&mut Ui)) {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
            ..Default::default()
        };
        input.events.push(egui::Event::PointerMoved(at));
        if let Some(pressed) = pressed {
            input.events.push(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        let _ = ctx.run_ui(input, |root| {
            Panel::new("test", "Test").show(root.ctx(), ui);
        });
    }

    #[test]
    fn a_click_keeps_the_focus_on_the_row_clicked() {
        let ctx = egui::Context::default();
        super::super::style(&ctx);
        nav::hook(&ctx);
        let rows = std::cell::RefCell::new(Vec::new());
        let clicked = Cell::new(None);
        let mut on = [false; 30];
        let on = std::cell::RefCell::new(&mut on);
        let draw = |ui: &mut Ui| {
            rows.borrow_mut().clear();
            for i in 0..30 {
                let response = toggle(ui, &format!("Row {i}"), &mut on.borrow_mut()[i]);
                if response.clicked() {
                    clicked.set(Some(i));
                }
                rows.borrow_mut().push((response.id, response.rect));
            }
        };
        let away = pos2(5.0, 5.0);
        for _ in 0..3 {
            mouse(&ctx, away, None, &draw);
        }
        // The list scrolls: its last rows are out of the window.
        assert!(rows.borrow()[29].1.top() > 720.0);
        // Down to row 2 with the arrows, then a click on a row further down.
        pass(&ctx, &[Key::ArrowDown], &draw);
        pass(&ctx, &[Key::ArrowDown], &draw);
        let (id, rect) = rows.borrow()[9];
        mouse(&ctx, rect.center(), Some(true), &draw);
        mouse(&ctx, rect.center(), None, &draw);
        mouse(&ctx, rect.center(), Some(false), &draw);
        for _ in 0..3 {
            mouse(&ctx, rect.center(), None, &draw);
        }
        assert_eq!(clicked.get(), Some(9));
        assert!(on.borrow()[9]);
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(id),
            "the focus left the row"
        );
        assert_eq!(rows.borrow()[9].1, rect, "the list scrolled");
        // A click beside the panel keeps it there too.
        mouse(&ctx, away, Some(true), &draw);
        mouse(&ctx, away, Some(false), &draw);
        for _ in 0..3 {
            mouse(&ctx, away, None, &draw);
        }
        assert_eq!(ctx.memory(|m| m.focused()), Some(id));
        assert_eq!(rows.borrow()[9].1, rect);
        // The arrows go on from there.
        pass(&ctx, &[Key::ArrowDown], &draw);
        pass(&ctx, &[], &draw);
        assert_eq!(ctx.memory(|m| m.focused()), Some(rows.borrow()[10].0));
    }

    #[test]
    fn a_press_beside_a_text_field_ends_the_typing() {
        let ctx = egui::Context::default();
        super::super::style(&ctx);
        nav::hook(&ctx);
        let text = std::cell::RefCell::new(String::from("Keyboard"));
        let draw = |ui: &mut Ui| {
            button(ui, "Above");
            text_field(ui, &mut text.borrow_mut(), "", 1);
        };
        let away = pos2(5.0, 5.0);
        for _ in 0..2 {
            mouse(&ctx, away, None, &draw);
        }
        pass(&ctx, &[Key::ArrowDown], &draw);
        pass(&ctx, &[Key::Enter], &draw);
        pass(&ctx, &[], &draw);
        assert!(ctx.text_edit_focused());
        mouse(&ctx, away, Some(true), &draw);
        mouse(&ctx, away, Some(false), &draw);
        mouse(&ctx, away, None, &draw);
        assert!(!ctx.text_edit_focused(), "still typing");
        assert!(
            ctx.memory(|m| m.focused()).is_some(),
            "the focus went nowhere"
        );
    }

    /// A menu of `ROWS` buttons, a note above them that comes and goes every pass, and a
    /// small button of another layer (watching's bar) just under its row `under`: the
    /// rows the focus is on, from the start and after each press of down. `focusable`
    /// makes that button egui's own (focusable) small button.
    fn walk_down_beside_a_bar(focusable: bool, under: usize) -> Vec<usize> {
        const ROWS: usize = 6;
        let ctx = egui::Context::default();
        super::super::style(&ctx);
        nav::hook(&ctx);
        let rows = std::cell::RefCell::new(vec![(egui::Id::NULL, Rect::NOTHING); ROWS]);
        let pass_nr = Cell::new(0);
        let run = |keys: &[Key]| {
            let mut input = egui::RawInput::default();
            for &key in keys {
                for pressed in [true, false] {
                    input.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            pass_nr.set(pass_nr.get() + 1);
            let _ = ctx.run_ui(input, |root| {
                let ctx = root.ctx();
                Panel::new("test", "Test").show(ctx, |ui| {
                    if pass_nr.get() % 2 == 0 {
                        note(ui, "A timer that comes and goes");
                    }
                    for i in 0..ROWS {
                        let response = scoped(ui, &format!("row {i}"), |ui| {
                            button(ui, &format!("Row {i}"))
                        });
                        rows.borrow_mut()[i] = (response.id, response.rect);
                    }
                });
                // The bar: a small button just under a row, behind the panel.
                let above = rows.borrow()[under].1;
                if above.is_positive() {
                    egui::Area::new(egui::Id::new("bar"))
                        .fixed_pos(above.center_bottom() + vec2(0.0, 4.0))
                        .show(ctx, |ui| {
                            if focusable {
                                let _ = ui.small_button("Start again");
                            } else {
                                mouse_button(ui, "Start again");
                            }
                        });
                }
            });
        };
        for _ in 0..3 {
            run(&[]);
        }
        let row_of = || {
            let focused = ctx.memory(|m| m.focused());
            rows.borrow()
                .iter()
                .position(|(id, _)| Some(*id) == focused)
        };
        let mut seen = vec![row_of().expect("no row has the focus")];
        for _ in 0..ROWS + 2 {
            run(&[Key::ArrowDown]);
            run(&[]);
            seen.push(row_of().expect("the focus left the menu"));
        }
        seen
    }

    #[test]
    fn the_arrows_walk_every_row_beside_the_race_bar() {
        let seen = walk_down_beside_a_bar(false, 0);
        assert_eq!(seen, [0, 1, 2, 3, 4, 5, 5, 5, 5], "{seen:?}");
    }

    #[test]
    fn a_focusable_widget_outside_the_menu_doesnt_throw_the_focus_to_the_top() {
        // Down from the row above it, egui gives the button the focus: the menu gives it
        // back to that row, never to the first.
        let seen = walk_down_beside_a_bar(true, 2);
        assert_eq!(&seen[..3], [0, 1, 2], "{seen:?}");
        assert!(seen.windows(2).all(|w| w[0] <= w[1]), "{seen:?}");
    }
}
