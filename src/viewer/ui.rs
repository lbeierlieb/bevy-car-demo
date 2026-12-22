//! The viewer's panels: the bar on top (back, forward, what the reading thread is at, a
//! mistake in the files), the lists on the left, the page on the right (`pages`), and the
//! picture between them (`stage`) or a wide page in its place.

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, RichText};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use super::library::{By, Library};
use super::stage::Stage;
use super::subject::{self, Subject};
use super::{Look, Page, Viewer, pages};

pub const RED: Color32 = Color32::from_rgb(255, 120, 110);
pub const AMBER: Color32 = Color32::from_rgb(245, 190, 90);
pub const GREEN: Color32 = Color32::from_rgb(120, 220, 130);
/// The panels' widths to begin with (points).
const LIST: f32 = 280.0;
const PAGE: f32 = 445.0;

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Looking>()
            .add_systems(EguiPrimaryContextPass, panels);
    }
}

/// What's picked in the panels beside the page itself.
#[derive(Resource, Default)]
pub struct Looking {
    by: By,
    search: String,
    /// The page these are for, and the size of the part shown.
    of: Option<(Page, u32)>,
    pub variant: usize,
    pub tab: usize,
    /// The panels of the car shown are taken off.
    pub panels_off: bool,
    /// The table's cell looked at: the engine and the car.
    pub cell: Option<(usize, usize)>,
    /// The cell's car with the engine in it is shown in the table's place.
    pub see_cell: bool,
    /// The room a part takes is shown, not its picture.
    pub room: bool,
    /// The list scrolls to the page's row once.
    scroll: bool,
}

/// What a page asks for: the page to go to.
#[derive(Default)]
pub struct Asked(pub Option<Page>);

fn style(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 5.0);
        if let Some(small) = style.text_styles.get_mut(&egui::TextStyle::Small) {
            small.size = 11.0;
        }
        // Everything's to read: text can be marked and copied.
        style.interaction.selectable_labels = true;
        style.visuals.override_text_color = Some(Color32::from_gray(215));
        style.visuals.hyperlink_color = Color32::from_rgb(130, 185, 255);
    });
}

fn panels(
    mut contexts: EguiContexts,
    mut viewer: ResMut<Viewer>,
    mut looking: ResMut<Looking>,
    mut stage: ResMut<Stage>,
    mut styled: Local<bool>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if !std::mem::replace(&mut *styled, true) {
        style(&ctx);
    }
    let viewer = viewer.bypass_change_detection();
    keys(&ctx, viewer, &mut looking);
    let mut root = egui::Ui::new(
        ctx.clone(),
        "viewer".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );
    egui::Panel::top("bar").show(&mut root, |ui| bar(ui, viewer));
    let Some(library) = viewer.library.clone() else {
        egui::CentralPanel::default().show(&mut root, |ui| {
            ui.centered_and_justified(|ui| {
                ui.label(match viewer.trouble {
                    Some(_) => "No catalogue: mend the files, they're read again by themselves.",
                    None => "Reading the catalogue…",
                })
            });
        });
        stage.rect = None;
        return Ok(());
    };
    let now = (viewer.page.clone(), viewer.read);
    if looking.of.as_ref() != Some(&now) {
        let same_page = (looking.of.as_ref()).is_some_and(|(page, _)| *page == now.0);
        if !same_page {
            (looking.tab, looking.panels_off, looking.cell) = (0, false, None);
            (looking.see_cell, looking.room) = (false, false);
            match viewer.look.take() {
                Some(Look::Bay) => looking.tab = pages::BAY,
                Some(Look::Cell(engine, car)) => {
                    (looking.cell, looking.see_cell) = (Some((engine, car)), true);
                }
                None => {}
            }
            looking.variant = pages::first_variant(&library, &now.0);
            looking.scroll = true;
        }
        looking.of = Some(now);
    }
    let mut asked = Asked::default();
    egui::Panel::left("lists")
        .default_size(LIST)
        .size_range(200.0..=500.0)
        .show(&mut root, |ui| {
            lists(ui, &library, viewer, &mut looking, &mut asked);
        });
    let seen = (looking.cell.filter(|_| looking.see_cell))
        .zip(viewer.fits.as_deref())
        .and_then(|((engine, car), fits)| pages::swapped(&library, engine, car, fits));
    let wide = viewer.page == Page::Table && seen.is_none();
    egui::Panel::right("page")
        .default_size(PAGE)
        .size_range(320.0..=900.0)
        .show(&mut root, |ui| {
            pages::page(ui, &library, viewer, &mut looking, &mut asked);
        });
    if wide {
        egui::CentralPanel::default().show(&mut root, |ui| {
            pages::table(ui, &library, viewer, &mut looking);
        });
        stage.rect = None;
    } else {
        let want = seen.unwrap_or_else(|| wanted(&library, &viewer.page, &looking));
        if stage.want != want {
            stage.want = want;
        }
        let rect = root.available_rect_before_wrap();
        over_the_picture(&ctx, rect, &library, &stage.want, &mut looking);
        stage.rect = Some(Rect::new(rect.min.x, rect.min.y, rect.max.x, rect.max.y));
    }
    if let Some(page) = asked.0 {
        viewer.go(page);
    }
    Ok(())
}

/// What the picture shows on `page`.
fn wanted(library: &Library, page: &Page, looking: &Looking) -> Subject {
    let catalogue = library.catalogue();
    let start = &catalogue.trims[catalogue.start].id;
    let panels = !looking.panels_off;
    match page {
        Page::Overview => subject::of_car(library, start, panels),
        Page::Table => Subject::None(String::new()),
        Page::Trim(id) if looking.tab == pages::BAY => (catalogue.trims.iter())
            .find(|trim| trim.id == *id)
            .map_or(Subject::None(String::new()), |trim| Subject::Bay {
                name: trim.name.clone(),
                car: Box::new(trim.car.clone()),
            }),
        Page::Car(id) | Page::Trim(id) => subject::of_car(library, id, panels),
        Page::Engine(code) => subject::of_engine(library, code),
        Page::Family(id) => (catalogue.families.iter())
            .find(|family| family.id == *id)
            .and_then(|family| family.versions.first())
            .map_or(Subject::None(String::new()), |version| {
                subject::of_engine(library, &version.code)
            }),
        Page::Maker(_) => Subject::None("Pick something they make.".into()),
        Page::Part(id) => {
            crate::items::by_id(catalogue, id).map_or(Subject::None(String::new()), |def| {
                if looking.room && subject::has_room(library, def) {
                    let variant = looking.variant;
                    return Subject::Room { def, variant };
                }
                subject::of_part(library, def, looking.variant)
            })
        }
    }
}

/// The keys: Ctrl+F searches, Alt with an arrow and the mouse's side buttons go back and
/// forward. (The list's arrows are `lists`', R the picture's.)
fn keys(ctx: &egui::Context, viewer: &mut Viewer, looking: &mut Looking) {
    let (back, forward, find) = ctx.input_mut(|input| {
        use egui::{Key, Modifiers, PointerButton};
        (
            input.consume_key(Modifiers::ALT, Key::ArrowLeft)
                || input.pointer.button_pressed(PointerButton::Extra1),
            input.consume_key(Modifiers::ALT, Key::ArrowRight)
                || input.pointer.button_pressed(PointerButton::Extra2),
            input.consume_key(Modifiers::COMMAND, Key::F),
        )
    });
    if back {
        viewer.go_back();
    }
    if forward {
        viewer.go_forward();
    }
    if find {
        ctx.memory_mut(|memory| memory.request_focus(search_id()));
        looking.search.clear();
    }
}

fn search_id() -> egui::Id {
    egui::Id::new("search")
}

fn bar(ui: &mut egui::Ui, viewer: &mut Viewer) {
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        let button = |ui: &mut egui::Ui, text: &str, live: bool, hint: &str| {
            ui.add_enabled(live, egui::Button::new(text))
                .on_hover_text(hint)
                .clicked()
        };
        if button(ui, "Back", !viewer.back.is_empty(), "Alt+Left") {
            viewer.go_back();
        }
        if button(ui, "Forward", !viewer.forward.is_empty(), "Alt+Right") {
            viewer.go_forward();
        }
        ui.separator();
        for (name, page) in [
            ("Overview", Page::Overview),
            ("Engines in cars", Page::Table),
        ] {
            if ui.selectable_label(viewer.page == page, name).clicked() {
                viewer.go(page);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some((done, of)) = viewer.working {
                ui.add(
                    egui::ProgressBar::new(done as f32 / of.max(1) as f32)
                        .desired_width(160.0)
                        .text(format!("what fits: {done} of {of}")),
                );
            }
            let state = match (&viewer.library, viewer.reading) {
                (_, true) => "Reading the files…".to_string(),
                (Some(library), _) => {
                    let files = library.opened.files.len();
                    format!("{files} files in {}", viewer.folder.display())
                }
                (None, _) => viewer.folder.display().to_string(),
            };
            ui.weak(state);
        });
    });
    if let Some(why) = &viewer.trouble {
        egui::Frame::new()
            .fill(Color32::from_rgb(90, 25, 22))
            .inner_margin(8.0)
            .corner_radius(4.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("The server would refuse the files as they are:").strong());
                ui.label(RichText::new(why).color(Color32::WHITE));
                if viewer.library.is_some() {
                    ui.label("What's shown is the last catalogue without a mistake.");
                }
            });
    }
    ui.add_space(3.0);
}

/// The left: how to browse, the search, and the rows under their headings.
fn lists(
    ui: &mut egui::Ui,
    library: &Library,
    viewer: &Viewer,
    looking: &mut Looking,
    asked: &mut Asked,
) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        for by in By::ALL {
            if ui.selectable_label(looking.by == by, by.name()).clicked() {
                looking.by = by;
                looking.scroll = true;
            }
        }
    });
    ui.horizontal(|ui| {
        let clear = !looking.search.is_empty();
        let width = ui.available_width() - if clear { 34.0 } else { 0.0 };
        ui.add(
            egui::TextEdit::singleline(&mut looking.search)
                .id(search_id())
                .hint_text("Search names, ids, makers (Ctrl+F)")
                .desired_width(width),
        );
        if clear && ui.button("X").on_hover_text("Clear").clicked() {
            looking.search.clear();
            looking.scroll = true;
        }
    });
    ui.separator();
    let search = looking.search.trim().to_lowercase();
    let scroll = std::mem::take(&mut looking.scroll);
    // The rows shown, in order, for the arrows.
    let mut shown: Vec<usize> = Vec::new();
    let mut found = 0;
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            for group in &library.groups[looking.by as usize] {
                let hits = |rows: &[usize]| -> Vec<usize> {
                    (rows.iter().copied())
                        .filter(|&row| library.rows[row].found(&search))
                        .collect()
                };
                let subs: Vec<(&str, Vec<usize>)> = (group.subs.iter())
                    .map(|(name, rows)| (name.as_str(), hits(rows)))
                    .filter(|(_, rows)| !rows.is_empty())
                    .collect();
                let count: usize = subs.iter().map(|(_, rows)| rows.len()).sum();
                if count == 0 {
                    continue;
                }
                found += count;
                let holds = |rows: &[usize]| {
                    rows.iter()
                        .any(|&row| library.rows[row].page == viewer.page)
                };
                // Searching opens what has something; else the page's own headings open
                // once it's gone to.
                let open = |rows: bool| match search.is_empty() {
                    false => Some(true),
                    true => (scroll && rows).then_some(true),
                };
                let here = subs.iter().any(|(_, rows)| holds(rows));
                egui::CollapsingHeader::new(format!("{} ({count})", group.name))
                    .id_salt((looking.by as usize, &group.name))
                    .open(open(here))
                    .show(ui, |ui| {
                        for (name, rows) in &subs {
                            let title = match rows.len() {
                                1 => name.to_string(),
                                n => format!("{name} ({n})"),
                            };
                            egui::CollapsingHeader::new(title)
                                .id_salt((looking.by as usize, &group.name, *name))
                                .open(open(holds(rows)))
                                .show(ui, |ui| {
                                    for &row in rows {
                                        shown.push(row);
                                        list_row(ui, library, viewer, row, scroll, asked);
                                    }
                                });
                        }
                    });
            }
            if found == 0 {
                ui.weak("Nothing's called that.");
            }
        });
    // The arrows go through what's shown, wherever the keyboard is but in a list of its own.
    let step = ui.ctx().input_mut(|input| {
        let none = egui::Modifiers::NONE;
        i32::from(input.consume_key(none, egui::Key::ArrowDown))
            - i32::from(input.consume_key(none, egui::Key::ArrowUp))
    });
    if step != 0 && !shown.is_empty() {
        let at = (shown.iter()).position(|&row| library.rows[row].page == viewer.page);
        let last = shown.len() - 1;
        let next = match at {
            Some(at) => at.saturating_add_signed(step as isize).min(last),
            None => 0,
        };
        asked.0 = Some(library.rows[shown[next]].page.clone());
    }
}

fn list_row(
    ui: &mut egui::Ui,
    library: &Library,
    viewer: &Viewer,
    row: usize,
    scroll: bool,
    asked: &mut Asked,
) {
    let row = &library.rows[row];
    let picked = row.page == viewer.page;
    let mut text = egui::text::LayoutJob::default();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let small = egui::TextStyle::Small.resolve(ui.style());
    let color = match picked {
        true => Color32::WHITE,
        false => ui.visuals().text_color(),
    };
    text.append(&row.name, 0.0, egui::TextFormat::simple(font, color));
    let weak = ui.visuals().weak_text_color();
    text.append(&row.id, 8.0, egui::TextFormat::simple(small, weak));
    let button = egui::Button::selectable(picked, text).truncate();
    let response = ui.add(button).on_hover_text(&row.id);
    if picked && scroll {
        response.scroll_to_me(Some(egui::Align::Center));
    }
    if response.clicked() {
        asked.0 = Some(row.page.clone());
    }
}

/// What the picture says of itself: what it shows and how to turn it, or why there's none.
fn over_the_picture(
    ctx: &egui::Context,
    rect: egui::Rect,
    library: &Library,
    subject: &Subject,
    looking: &mut Looking,
) {
    let area = |name: &str, at: egui::Pos2, pivot: egui::Align2| {
        egui::Area::new(egui::Id::new(name))
            .order(egui::Order::Middle)
            .fixed_pos(at)
            .pivot(pivot)
            .constrain_to(rect)
    };
    let width = (rect.width() - 24.0).max(80.0);
    if let Subject::None(why) = subject {
        area("no picture", rect.center(), egui::Align2::CENTER_CENTER).show(ctx, |ui| {
            egui::Frame::window(ui.style()).show(ui, |ui| {
                ui.set_max_width(width.min(300.0));
                ui.label(RichText::new("No picture").strong());
                ui.label(why);
            });
        });
        return;
    }
    let corner = rect.left_bottom() + egui::vec2(8.0, -8.0);
    area("picture", corner, egui::Align2::LEFT_BOTTOM).show(ctx, |ui| {
        let frame = egui::Frame::new()
            .fill(Color32::from_black_alpha(150))
            .inner_margin(6.0)
            .corner_radius(4.0);
        frame.show(ui, |ui| {
            ui.set_max_width(width);
            ui.label(RichText::new(subject::words(library, subject)).strong());
            if matches!(subject, Subject::Car { .. }) {
                ui.checkbox(&mut looking.panels_off, "Take the body panels off");
            }
            ui.small("Drag to turn, right button to move, wheel to zoom, R to start over");
            ui.small("The floor's lines are a metre apart");
        });
    });
}
