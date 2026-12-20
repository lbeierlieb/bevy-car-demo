//! The game's side of the event view's menus (`view::Menu`): the window the server sends
//! (a lobby, a question, the results) drawn with the kit's rows, whatever the game. What
//! a player does in it goes back as `ToServer::EventAct` (`Connection::menu_act`).
//!
//! - An edit shows at once: our copy of the row keeps our value until a menu comes that
//!   acks our act (`Menu::acked` at least its `seq`); a menu older than one taken (a lower
//!   `rev`) is dropped (`Acks`).
//! - The focus stays on a row by its id when rows come and go (each row is drawn in a
//!   scope of its own id, so egui's ids within it don't depend on the rows above).
//! - Submenus open and close here (back is instant); back with none open, or the row
//!   `view::LEAVE`, leaves the event (the game's own leaving, `lobby::leave`).

use crate::maths;
use std::collections::HashMap;

use bevy::prelude::*;
use bevy_egui::egui;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use super::view::{self, Act, Menu, MenuAct, Row, RowKind, View};
use crate::menu::kit::{self, Panel, Place};
use crate::menu::nav::MenuInput;
use crate::net::Connection;

pub struct MenusPlugin;

impl Plugin for MenusPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::net::client::Leave,
            crate::net::client::reset::<Opened>.in_set(crate::net::client::Leaving::Reset),
        );
        app.init_resource::<Opened>()
            .add_systems(
                Update,
                close_submenu
                    .in_set(crate::menu::nav::MenuSet::Windows)
                    .before(super::lobby::arrive)
                    .run_if(resource_exists::<Connection>),
            )
            .add_systems(EguiPrimaryContextPass, window);
    }
}

/// Our acts on the menus and what they keep: the last act's number, and the rows we
/// changed (by menu and row id) with our act, shown until a menu acks it.
#[derive(Default, Debug)]
pub struct Acks {
    seq: u32,
    edits: HashMap<(u16, u16), (u32, Act)>,
}

impl Acks {
    /// Takes the view the server sent in place of `current`: its menu dropped (ours kept)
    /// if it's an older revision of the same menu; our edits it acks (or of another menu)
    /// forgotten.
    pub fn take(&mut self, current: &mut Option<View>, new: Option<View>) {
        let Some(mut new) = new else {
            *current = None;
            self.edits.clear();
            return;
        };
        let old = current.as_mut().and_then(|view| view.menu.take());
        if let (Some(old), Some(menu)) = (old, &new.menu)
            && old.id == menu.id
            && menu.rev < old.rev
        {
            new.menu = Some(old);
        }
        match &new.menu {
            Some(menu) => {
                (self.edits).retain(|&(id, _), &mut (seq, _)| id == menu.id && seq > menu.acked)
            }
            None => self.edits.clear(),
        }
        *current = Some(new);
    }

    /// Forgets our edits (out of the event).
    pub fn clear(&mut self) {
        self.edits.clear();
    }

    /// Our act on `row` of `menu` (as we saw it, revision `rev`), numbered: kept as an
    /// edit unless it's a press or a move.
    pub fn act(&mut self, menu: u16, rev: u32, row: u16, act: Act) -> MenuAct {
        self.seq += 1;
        if matches!(act, Act::Toggle(_) | Act::Choose(_) | Act::Slide(_)) {
            self.edits.insert((menu, row), (self.seq, act));
        }
        MenuAct {
            menu,
            rev,
            seq: self.seq,
            row,
            act,
        }
    }

    /// `menu` with our edits on its rows (in submenus too).
    pub fn shown(&self, menu: &Menu) -> Menu {
        let mut menu = menu.clone();
        self.edit(menu.id, &mut menu.rows);
        menu
    }

    fn edit(&self, id: u16, rows: &mut [Row]) {
        for row in rows {
            let edit = self.edits.get(&(id, row.id)).map(|&(_, act)| act);
            match (&mut row.kind, edit) {
                (RowKind::Toggle { on, .. }, Some(Act::Toggle(new))) => *on = new,
                (RowKind::Choice { options, index, .. }, Some(Act::Choose(new)))
                    if usize::from(new) < options.len() =>
                {
                    *index = new
                }
                (
                    RowKind::Slider {
                        min, max, value, ..
                    },
                    Some(Act::Slide(new)),
                ) => *value = new.clamp(*min, *max),
                (RowKind::Submenu { rows, .. }, _) => self.edit(id, rows),
                _ => {}
            }
        }
    }
}

/// The submenus open in the menu shown (their rows' ids, outermost first), and the row
/// to give the focus back to.
#[derive(Resource, Default)]
pub struct Opened {
    menu: Option<u16>,
    pub(crate) path: Vec<u16>,
    /// The egui ids of the submenu rows gone into, to focus again coming back.
    came_from: Vec<egui::Id>,
    refocus: Option<egui::Id>,
}

/// Back with a submenu open closes it (before the lobby takes back as leaving).
pub(crate) fn close_submenu(mut opened: ResMut<Opened>, mut input: Option<ResMut<MenuInput>>) {
    if opened.path.is_empty() {
        return;
    }
    if input.as_mut().is_some_and(|input| input.take_back()) {
        opened.path.pop();
        opened.refocus = opened.came_from.pop();
    }
}

/// What came of drawing a menu: acts on rows, and whether leave was chosen.
#[derive(Default, Debug, PartialEq)]
pub struct Done {
    pub acts: Vec<(u16, Act)>,
    pub leave: bool,
}

/// The server's menu for the event we're in, if there is one.
fn window(
    mut contexts: EguiContexts,
    connection: Option<ResMut<Connection>>,
    mut opened: ResMut<Opened>,
    mut state: ResMut<super::lobby::EventState>,
) -> Result {
    let Some(mut connection) = connection else {
        return Ok(());
    };
    let Some(menu) = (connection.view.as_ref()).and_then(|view| view.menu.as_ref()) else {
        opened.menu = None;
        opened.path.clear();
        return Ok(());
    };
    let menu = connection.acks.shown(menu);
    let ctx = contexts.ctx_mut()?;
    let done = show(ctx, &menu, &mut opened);
    for (row, act) in done.acts {
        connection.menu_act(menu.id, menu.rev, row, act);
    }
    if done.leave {
        super::lobby::leave(&mut connection, &mut state);
    }
    Ok(())
}

/// Draws `menu` (our edits on it) in a panel, the submenus `opened` says open.
pub fn show(ctx: &egui::Context, menu: &Menu, opened: &mut Opened) -> Done {
    if opened.menu != Some(menu.id) {
        *opened = Opened {
            menu: Some(menu.id),
            ..default()
        };
    }
    if let Some(id) = opened.refocus.take() {
        ctx.memory_mut(|m| m.request_focus(id));
    }
    // The rows shown: the innermost open submenu's (as far as it's still there).
    let mut rows = &menu.rows;
    let mut title = menu.title.as_str();
    for depth in 0..opened.path.len() {
        let found = rows.iter().find_map(|row| match &row.kind {
            RowKind::Submenu { label, rows, .. } if row.id == opened.path[depth] => {
                Some((label, rows))
            }
            _ => None,
        });
        let Some((label, inner)) = found else {
            opened.path.truncate(depth);
            opened.came_from.truncate(depth);
            break;
        };
        rows = inner;
        title = label;
    }
    let place = match menu.place {
        view::Place::Center => Place::Center,
        view::Place::Right => Place::Right,
    };
    let back = if opened.path.is_empty() {
        "Leave"
    } else {
        "Back"
    };
    let mut done = Done::default();
    let mut into = None;
    let path = opened.path.clone();
    Panel::new("event menu", title)
        .place(place)
        .width(menu.width)
        .back(Some(back))
        .show(ctx, |ui| {
            for row in rows {
                let id = egui::Id::new(("event menu", menu.id, &path, row.id));
                ui.scope_builder(egui::UiBuilder::new().id(id), |ui| {
                    match draw_row(ui, row) {
                        Some(Drawn::Act(act)) if row.id == view::LEAVE => {
                            done.leave |= act == Act::Press;
                        }
                        Some(Drawn::Act(act)) => done.acts.push((row.id, act)),
                        Some(Drawn::Open(egui)) => into = Some((row.id, egui)),
                        None => {}
                    }
                });
            }
        });
    if let Some((row, egui)) = into {
        opened.path.push(row);
        opened.came_from.push(egui);
        // The submenu starts at its first row.
        ctx.memory_mut(|m| m.surrender_focus(egui));
    }
    done
}

/// Draws `rows` in a menu of the game's own (the central menu's rows, `view::CENTRAL`),
/// each in a scope of its id: the acts on them (submenus aren't opened there).
pub fn rows_in(ui: &mut egui::Ui, rows: &[Row]) -> Vec<(u16, Act)> {
    let mut acts = Vec::new();
    for row in rows {
        let id = egui::Id::new(("event rows", row.id));
        ui.scope_builder(egui::UiBuilder::new().id(id), |ui| {
            if let Some(Drawn::Act(act)) = draw_row(ui, row) {
                acts.push((row.id, act));
            }
        });
    }
    acts
}

/// What drawing a row came to.
enum Drawn {
    Act(Act),
    /// A submenu chosen (its row's egui id).
    Open(egui::Id),
}

/// Draws a row (greyed out unless it's enabled), with its arrows if it can be moved;
/// what was done to it, if anything.
fn draw_row(ui: &mut egui::Ui, row: &Row) -> Option<Drawn> {
    if !row.enabled {
        ui.disable();
    }
    let Some(moves) = row.moves else {
        return draw(ui, &row.kind);
    };
    // The row narrowed, its arrows on the right as high as it is.
    ui.horizontal(|ui| {
        let gap = 4.0;
        ui.spacing_mut().item_spacing.x = gap;
        let width = (ui.available_width() - 2.0 * (kit::MOVER + gap)).max(kit::MOVER);
        let size = egui::vec2(width, 0.0);
        let layout = egui::Layout::top_down(egui::Align::Min);
        let main = ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.set_width(width);
            draw(ui, &row.kind)
        });
        let height = main.response.rect.height().max(1.0);
        let mut drawn = main.inner;
        for (up, live, act) in [(true, moves.up, Act::Up), (false, moves.down, Act::Down)] {
            if kit::mover(ui, up, live, height).clicked() && live {
                drawn = Some(Drawn::Act(act));
            }
        }
        drawn
    })
    .inner
}

/// Draws a row's kind with the kit; what was done to it, if anything.
fn draw(ui: &mut egui::Ui, kind: &RowKind) -> Option<Drawn> {
    match kind {
        RowKind::Section(text) => kit::section(ui, text),
        RowKind::Note(text) => kit::note(ui, text),
        RowKind::Warning(text) => kit::warning(ui, text),
        RowKind::Info { label, value } => kit::info(ui, label, value),
        RowKind::Button { label, detail } => {
            if kit::button_with(ui, label, detail).clicked() {
                return Some(Drawn::Act(Act::Press));
            }
        }
        RowKind::Toggle { label, on } => {
            let mut on = *on;
            if kit::toggle(ui, label, &mut on).changed() {
                return Some(Drawn::Act(Act::Toggle(on)));
            }
        }
        RowKind::Choice {
            label,
            options,
            index,
        } => {
            let mut index = usize::from(*index);
            if kit::choice(ui, label, &mut index, options).changed() {
                return Some(Drawn::Act(Act::Choose(index as u16)));
            }
        }
        RowKind::Slider {
            label,
            min,
            max,
            step,
            value,
            unit,
        } => {
            let mut value = *value;
            let shown = |v: f32| slider_text(v, *step, unit);
            if kit::slider(ui, label, &mut value, *min..=*max, *step, shown).changed() {
                return Some(Drawn::Act(Act::Slide(value)));
            }
        }
        RowKind::Table { cells } => table(ui, cells),
        RowKind::Submenu { label, value, .. } => {
            let response = kit::submenu_with(ui, label, value);
            if response.clicked() {
                return Some(Drawn::Open(response.id));
            }
        }
    }
    None
}

/// A table: a grid of text, each cell in its colour, the first column smaller.
fn table(ui: &mut egui::Ui, cells: &[Vec<(String, view::Rgba)>]) {
    let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
    egui::Grid::new("table")
        .num_columns(columns)
        .spacing(egui::vec2(28.0, 4.0))
        .show(ui, |ui| {
            for line in cells {
                for (i, (text, color)) in line.iter().enumerate() {
                    let [r, g, b, a] = color.0;
                    let color = egui::Color32::from_rgba_unmultiplied(r, g, b, a);
                    let size = if i == 0 { 15.0 } else { 16.0 };
                    ui.label(egui::RichText::new(text).size(size).color(color));
                }
                ui.end_row();
            }
        });
    ui.add_space(6.0);
}

/// A slider's value as shown: as many decimals as its step has, then its unit.
fn slider_text(value: f32, step: f32, unit: &str) -> String {
    let decimals = (0..3)
        .find(|&d| {
            let scaled = step * maths::powi(10f32, d);
            (scaled - scaled.round()).abs() < 1e-3
        })
        .unwrap_or(3) as usize;
    if unit.is_empty() {
        format!("{value:.decimals$}")
    } else {
        format!("{value:.decimals$} {unit}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Key;

    fn row(id: u16, kind: RowKind) -> Row {
        Row {
            id,
            enabled: true,
            kind,
            moves: None,
        }
    }

    fn button(id: u16, label: &str) -> Row {
        row(
            id,
            RowKind::Button {
                label: label.into(),
                detail: String::new(),
            },
        )
    }

    fn toggle(id: u16, on: bool) -> Row {
        row(
            id,
            RowKind::Toggle {
                label: "Traffic".into(),
                on,
            },
        )
    }

    fn menu(rev: u32, acked: u32, rows: Vec<Row>) -> Menu {
        Menu {
            id: 1,
            rev,
            acked,
            title: "Lobby".into(),
            place: view::Place::Right,
            width: 440.0,
            rows,
        }
    }

    fn view_with(menu: Menu) -> Option<View> {
        Some(View {
            menu: Some(menu),
            ..View::default()
        })
    }

    /// A context like the game's, and a pass of it pressing `keys`, drawing `menu`.
    struct Screen {
        ctx: egui::Context,
        opened: Opened,
    }

    impl Screen {
        fn new() -> Self {
            let ctx = egui::Context::default();
            crate::menu::style(&ctx);
            crate::menu::nav::hook(&ctx);
            let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
            Self {
                ctx,
                opened: Opened::default(),
            }
        }

        fn pass(&mut self, menu: &Menu, keys: &[Key]) -> Done {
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
            let mut done = Done::default();
            let _ = self.ctx.run_ui(input, |root| {
                done = show(root.ctx(), menu, &mut self.opened);
            });
            done
        }
    }

    /// The rows are drawn and work with the arrows: the focus starts on the first that
    /// takes it; choose presses a button, right turns a toggle on, a disabled row is passed
    /// over, the leave row leaves.
    #[test]
    fn a_menu_is_drawn_and_acted_on() {
        let mut disabled = button(4, "Start");
        disabled.enabled = false;
        let menu = menu(
            1,
            0,
            vec![
                row(1, RowKind::Section("Players".into())),
                button(2, "Make Ben the host"),
                toggle(3, false),
                disabled,
                button(view::LEAVE, "Leave"),
            ],
        );
        let mut screen = Screen::new();
        screen.pass(&menu, &[]);
        screen.pass(&menu, &[]);
        assert_eq!(
            screen.pass(&menu, &[Key::Enter]).acts,
            vec![(2, Act::Press)]
        );
        screen.pass(&menu, &[Key::ArrowDown]);
        assert_eq!(
            screen.pass(&menu, &[Key::ArrowRight]).acts,
            vec![(3, Act::Toggle(true))]
        );
        screen.pass(&menu, &[Key::ArrowDown]);
        let done = screen.pass(&menu, &[Key::Enter]);
        assert!(done.leave, "past the disabled row to leave: {done:?}");
        assert!(done.acts.is_empty());
    }

    /// An edit shows at once and stays until a menu acks it: a menu still showing the old
    /// value (sent before the server had our act) doesn't undo it; one acking it shows the
    /// server's word, even if that's the old value (refused).
    #[test]
    fn an_edit_shows_before_its_ack() {
        let mut acks = Acks::default();
        let mut view = None;
        acks.take(&mut view, view_with(menu(1, 0, vec![toggle(3, false)])));
        let on = |view: &Option<View>, acks: &Acks| {
            let shown = acks.shown(view.as_ref().unwrap().menu.as_ref().unwrap());
            matches!(shown.rows[0].kind, RowKind::Toggle { on: true, .. })
        };
        assert!(!on(&view, &acks));
        let act = acks.act(1, 1, 3, Act::Toggle(true));
        assert_eq!(act.seq, 1);
        assert!(on(&view, &acks), "shown at once");
        acks.take(&mut view, view_with(menu(2, 0, vec![toggle(3, false)])));
        assert!(
            on(&view, &acks),
            "a menu from before the act doesn't undo it"
        );
        acks.take(&mut view, view_with(menu(3, 1, vec![toggle(3, true)])));
        assert!(on(&view, &acks));
        acks.take(&mut view, view_with(menu(4, 1, vec![toggle(3, false)])));
        assert!(!on(&view, &acks), "acked: the server's word");
        // A press keeps nothing.
        assert_eq!(acks.act(1, 4, 2, Act::Press).seq, 2);
        assert!(acks.edits.is_empty());
    }

    /// A menu with an older revision than the one we have is dropped; the rest of its view
    /// is taken.
    #[test]
    fn an_older_menu_is_dropped() {
        let mut acks = Acks::default();
        let mut view = None;
        acks.take(&mut view, view_with(menu(5, 0, vec![toggle(3, true)])));
        let mut older = view_with(menu(4, 0, vec![toggle(3, false)])).unwrap();
        older.central = vec![button(1, "Start again")];
        acks.take(&mut view, Some(older));
        let view = view.unwrap();
        assert_eq!(view.menu.as_ref().unwrap().rev, 5);
        assert_eq!(view.central.len(), 1);
        let mut acks = Acks::default();
        let mut other = None;
        acks.take(&mut other, view_with(menu(5, 0, Vec::new())));
        let mut next = menu(1, 0, Vec::new());
        next.id = 2;
        acks.take(&mut other, view_with(next));
        assert_eq!(
            other.unwrap().menu.unwrap().id,
            2,
            "another menu, whatever its revision"
        );
    }

    /// The focus stays on its row when rows come above it (a player joining).
    #[test]
    fn the_focus_stays_on_its_row_when_rows_come_above() {
        let before = menu(1, 0, vec![button(1, "Start"), button(2, "Leave")]);
        let after = menu(
            2,
            0,
            vec![
                row(3, RowKind::Note("Ben joined".into())),
                button(4, "Make Ben the host"),
                button(1, "Start"),
                button(2, "Leave"),
            ],
        );
        let mut screen = Screen::new();
        screen.pass(&before, &[]);
        screen.pass(&before, &[]);
        screen.pass(&before, &[Key::ArrowDown]);
        screen.pass(&after, &[]);
        assert_eq!(
            screen.pass(&after, &[Key::Enter]).acts,
            vec![(2, Act::Press)]
        );
    }

    /// A submenu opens on the client and its rows act with their own ids; back (as the
    /// game's back) closes it, the focus back on its row.
    #[test]
    fn a_submenu_opens_and_closes_here() {
        let menu = menu(
            1,
            0,
            vec![
                button(1, "Start"),
                row(
                    2,
                    RowKind::Submenu {
                        label: "AI drivers".into(),
                        value: "2".into(),
                        rows: vec![button(5, "Add AI driver")],
                    },
                ),
            ],
        );
        let mut screen = Screen::new();
        screen.pass(&menu, &[]);
        screen.pass(&menu, &[]);
        screen.pass(&menu, &[Key::ArrowDown]);
        assert_eq!(screen.pass(&menu, &[Key::Enter]), Done::default());
        assert_eq!(screen.opened.path, vec![2]);
        screen.pass(&menu, &[]);
        assert_eq!(
            screen.pass(&menu, &[Key::Enter]).acts,
            vec![(5, Act::Press)]
        );
        screen.opened.path.pop();
        screen.opened.refocus = screen.opened.came_from.pop();
        screen.pass(&menu, &[]);
        assert_eq!(screen.pass(&menu, &[Key::Enter]), Done::default());
        assert_eq!(screen.opened.path, vec![2], "back on the submenu's row");
    }

    #[test]
    fn slider_values_show_their_steps_decimals() {
        assert_eq!(slider_text(10.0, 1.0, "s"), "10 s");
        assert_eq!(slider_text(2.5, 0.5, ""), "2.5");
        assert_eq!(slider_text(0.25, 0.05, "bar"), "0.25 bar");
    }
}
