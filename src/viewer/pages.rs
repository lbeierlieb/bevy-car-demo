//! The viewer's pages, on the right: the overview, a car, a trim, an engine, a family, a
//! maker, a part; and the wide table of engines in cars. Everything named is a link to its
//! page. A part's connection points and the room it takes are a section of its page, a car's bay
//! with what hits what in it a tab of a trim's (and of a cell of the table).

use std::collections::BTreeMap;

use bevy_egui::egui::{self, Color32, RichText, text::LayoutJob};

use super::figures::{self, Entry, Value};
use super::fits::{self, Fits, Outcome, Place, Swap, Ware};
use super::library::{Library, figures_of, indexed};
use super::report;
use super::subject::Subject;
use super::ui::{AMBER, Asked, GREEN, Looking, RED};
use super::{Page, Viewer, kind_name};
use crate::geometry::fit;
use crate::items::{self, Does, Item, Kind};

/// The tab of a trim's page with its bay.
pub const BAY: usize = 2;
/// How wide the names before the values are (points).
const NAMES: f32 = 130.0;
/// A list in a file longer than this is only counted (an outline's points).
const LONG: usize = 8;

/// The size a part's page starts with: one the factory fits.
pub fn first_variant(library: &Library, page: &Page) -> usize {
    let Page::Part(id) = page else {
        return 0;
    };
    let Some(def) = items::by_id(library.catalogue(), id) else {
        return 0;
    };
    (library.uses[def].trims.values().flatten())
        .copied()
        .next()
        .unwrap_or(0)
}

pub fn page(
    ui: &mut egui::Ui,
    library: &Library,
    viewer: &Viewer,
    looking: &mut Looking,
    asked: &mut Asked,
) {
    // (A page of its own: it starts at its top.)
    let id = format!("{:?} {}", viewer.page, looking.tab);
    egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - 6.0);
            ui.add_space(4.0);
            let mut on = On {
                library,
                fits: viewer.fits.as_deref(),
                looking,
                asked,
            };
            let there = match &viewer.page {
                Page::Overview => on.overview(ui),
                Page::Table => on.cell(ui),
                Page::Car(id) => on.car(ui, id),
                Page::Trim(id) => on.trim(ui, id),
                Page::Engine(code) => on.engine(ui, code),
                Page::Family(id) => on.family(ui, id),
                Page::Maker(id) => on.maker(ui, id),
                Page::Part(id) => on.part(ui, id),
            };
            if there.is_none() {
                ui.heading("Gone");
                ui.label("It isn't in the catalogue any more.");
            }
            ui.add_space(20.0);
        });
}

/// What a page is drawn from.
struct On<'a> {
    library: &'a Library,
    fits: Option<&'a Fits>,
    looking: &'a mut Looking,
    asked: &'a mut Asked,
}

/// A heading within a page.
fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(title).strong().size(15.0));
    ui.separator();
}

/// A row: a name, and what it is.
fn row(ui: &mut egui::Ui, name: &str, contents: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_top(|ui| {
        let size = egui::vec2(NAMES, 0.0);
        ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(NAMES);
            // (Level with the first line beside it.)
            ui.add_space(2.0);
            ui.weak(name);
        });
        ui.vertical(|ui| ui.horizontal_wrapped(contents));
    });
}

/// A comma close to what's before it.
fn comma(ui: &mut egui::Ui) {
    let spacing = ui.spacing().item_spacing.x;
    ui.add_space(-spacing);
    ui.label(",");
    ui.add_space(4.0 - spacing);
}

/// A swap's colour and word.
fn swap_word(swap: &Swap) -> (Color32, &'static str) {
    match swap {
        Swap::Factory => (Color32::WHITE, "factory"),
        Swap::Drives { .. } => (GREEN, "swap"),
        Swap::Hits(_) => (RED, "hits"),
        Swap::No { mounted: true, .. } => (AMBER, "no drive"),
        Swap::No { mounted: false, .. } => (Color32::from_gray(120), "-"),
    }
}

/// How something goes on something, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum How {
    Factory,
    Goes,
    But,
    Hits,
    No,
}

impl How {
    fn said(self) -> (Color32, &'static str) {
        match self {
            How::Factory => (Color32::WHITE, "From the factory"),
            How::Goes => (GREEN, "Goes on"),
            How::But => (AMBER, "Goes on, but then"),
            How::Hits => (RED, "Goes there, but hits something"),
            How::No => (RED, "Doesn't go on"),
        }
    }

    fn of(outcome: &Outcome) -> (How, &str) {
        match outcome {
            Outcome::Goes => (How::Goes, ""),
            Outcome::But(why) => (How::But, why),
            Outcome::Hits(why) => (How::Hits, why),
            Outcome::No(why) => (How::No, why),
        }
    }
}

impl On<'_> {
    fn link(&mut self, ui: &mut egui::Ui, page: Page, text: &str) {
        if ui.link(text).clicked() {
            self.asked.0 = Some(page);
        }
    }

    /// A link to the part `def` in its size `variant`, whatever page that has.
    fn part_link(&mut self, ui: &mut egui::Ui, def: usize, variant: usize) {
        let catalogue = self.library.catalogue();
        let made = &catalogue.defs[def];
        if made.absent || made.kind == Kind::Wheel {
            ui.weak(&made.name);
            return;
        }
        let page = match made.kind {
            Kind::Chassis => Page::Car(made.id.clone()),
            _ => Page::Part(made.id.clone()),
        };
        self.link(ui, page, &made.name);
        if let Some(variant) = made.variants.get(variant) {
            ui.label(&variant.name);
        }
        ui.small(RichText::new(&made.id).weak());
    }

    fn ware_link(&mut self, ui: &mut egui::Ui, ware: Ware) {
        let catalogue = self.library.catalogue();
        match ware {
            Ware::Part(def) => {
                let id = catalogue.defs[def].id.clone();
                self.link(ui, Page::Part(id), ware.name(catalogue));
            }
            Ware::Engine(a) => {
                if let Some(code) = fits::code_of(catalogue, a) {
                    self.link(ui, Page::Engine(code.into()), ware.name(catalogue));
                }
            }
        }
        ui.small(RichText::new(ware.id(catalogue)).weak());
    }

    fn maker_row(&mut self, ui: &mut egui::Ui, maker: Option<usize>) {
        let catalogue = self.library.catalogue();
        row(ui, "Maker", |ui| match maker {
            Some(maker) => {
                let maker = &catalogue.makers[maker];
                self.link(ui, Page::Maker(maker.id.clone()), &maker.name);
            }
            None => _ = ui.weak("not said"),
        });
    }

    /// Its id and its file, and the comment at the file's top.
    fn identity(&mut self, ui: &mut egui::Ui, id: &str) {
        row(ui, "Id", |ui| _ = ui.monospace(id));
        if let Some((path, text)) = self.library.file(id) {
            row(ui, "File", |ui| _ = ui.monospace(path));
            let (about, ..) = figures_of(text);
            if !about.is_empty() {
                row(ui, "Its comment", |ui| {
                    ui.label(RichText::new(about).italics());
                });
            }
        } else {
            row(ui, "File", |ui| _ = ui.weak("none: the code makes it"));
        }
    }

    /// The trims `trims` (their places) as links, a car's name for all of its trims.
    fn trims(&mut self, ui: &mut egui::Ui, trims: &[usize]) {
        let catalogue = self.library.catalogue();
        let mut first = true;
        let mut comma = |ui: &mut egui::Ui| {
            if !std::mem::take(&mut first) {
                comma(ui);
            }
        };
        for (c, chassis) in catalogue.chassis.iter().enumerate() {
            let own = |t: usize| catalogue.trims[t].car.def(catalogue).does == Does::Chassis(c);
            let all: Vec<usize> = (0..catalogue.trims.len()).filter(|&t| own(t)).collect();
            let these: Vec<usize> = trims.iter().copied().filter(|&t| own(t)).collect();
            if these.is_empty() {
                continue;
            }
            if these.len() == all.len() {
                comma(ui);
                let id = catalogue.trims[all[0]].car.def(catalogue).id.clone();
                self.link(ui, Page::Car(id), &chassis.name);
                continue;
            }
            for t in these {
                comma(ui);
                let trim = &catalogue.trims[t];
                self.link(ui, Page::Trim(trim.id.clone()), &trim.name);
            }
        }
    }

    fn engines(&mut self, ui: &mut egui::Ui, engines: &[usize]) {
        for (n, &engine) in engines.iter().enumerate() {
            if n > 0 {
                comma(ui);
            }
            if let Some(code) = fits::code_of(self.library.catalogue(), engine) {
                self.link(ui, Page::Engine(code.into()), code);
            }
        }
    }

    fn tabs(&mut self, ui: &mut egui::Ui, names: &[&str]) -> usize {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for (n, name) in names.iter().enumerate() {
                let text = RichText::new(*name).size(15.0);
                if ui.selectable_label(self.looking.tab == n, text).clicked() {
                    self.looking.tab = n;
                }
            }
        });
        ui.separator();
        self.looking.tab.min(names.len() - 1)
    }

    // The pages.

    fn overview(&mut self, ui: &mut egui::Ui) -> Option<()> {
        let library = self.library;
        let catalogue = library.catalogue();
        ui.heading("The catalogue");
        ui.label(
            "Pick something on the left (the arrow keys go up and down the list), or search. \
             Files you change are read again by themselves.",
        );
        ui.add_space(6.0);
        let parts = (catalogue.defs.iter())
            .filter(|def| {
                !def.absent && !def.made() && !matches!(def.kind, Kind::Chassis | Kind::Wheel)
            })
            .count();
        for (name, count) in [
            ("Cars", catalogue.chassis.len()),
            ("Trims", catalogue.trims.len()),
            ("Engine families", catalogue.families.len()),
            ("Engines", catalogue.assemblies.len()),
            ("Parts", parts),
            ("Makers", catalogue.makers.len()),
        ] {
            row(ui, name, |ui| _ = ui.label(count.to_string()));
        }
        let start = &catalogue.trims[catalogue.start];
        row(ui, "Players start in", |ui| {
            self.link(ui, Page::Trim(start.id.clone()), &start.name);
        });
        section(ui, "Worth a look");
        ui.weak(
            "None of these needs to be a mistake: places wait for tuning parts, and gauges and \
             sensors are for players to add.",
        );
        let unused = report::unused(catalogue, &library.uses);
        let by_kind =
            indexed((unused.iter()).map(|&d| (kind_name(catalogue, catalogue.defs[d].kind), d)));
        let title = format!(
            "Parts no car or engine has from the factory ({})",
            unused.len()
        );
        egui::CollapsingHeader::new(title)
            .id_salt("unused")
            .show(ui, |ui| {
                for (kind, parts) in by_kind {
                    egui::CollapsingHeader::new(format!("{kind} ({})", parts.len())).show(
                        ui,
                        |ui| {
                            for def in parts {
                                ui.horizontal_wrapped(|ui| self.part_link(ui, def, 0));
                            }
                        },
                    );
                }
            });
        let Some(fits) = self.fits else {
            ui.weak("Whether every part goes where it is, is being worked out…");
            return Some(());
        };
        let empty = report::empty_places(catalogue, fits);
        egui::CollapsingHeader::new(format!("Places nothing's made for ({})", empty.len()))
            .id_salt("empty")
            .show(ui, |ui| {
                for (place, cars) in &empty {
                    row(ui, place, |ui| _ = ui.label(cars.join(", ")));
                }
            });
        let wrong = report::misfits(catalogue, fits);
        egui::CollapsingHeader::new(format!(
            "Factory parts a shop wouldn't put back ({})",
            wrong.len()
        ))
        .id_salt("misfits")
        .show(ui, |ui| {
            for line in &wrong {
                ui.colored_label(RED, line);
            }
            if wrong.is_empty() {
                ui.label("Every one goes where the factory has it, and the car drives.");
            }
        });
        Some(())
    }

    fn car(&mut self, ui: &mut egui::Ui, id: &str) -> Option<()> {
        let catalogue = self.library.catalogue();
        let def = &catalogue.defs[items::by_id(catalogue, id)?];
        let Does::Chassis(c) = def.does else {
            return None;
        };
        let chassis = &catalogue.chassis[c];
        ui.heading(&chassis.name);
        ui.label(&chassis.about);
        ui.add_space(4.0);
        row(ui, "Kind", |ui| _ = ui.label(&chassis.class));
        self.maker_row(ui, def.maker);
        self.identity(ui, id);
        match self.tabs(ui, &["Trims", "Engines", "Figures"]) {
            0 => {
                for trim in items::trims_of(catalogue, c) {
                    ui.horizontal_wrapped(|ui| {
                        self.link(ui, Page::Trim(trim.id.clone()), &trim.name);
                        let engine = trim.car.find(catalogue, Kind::LongBlock);
                        if let Some(Does::Block { family, version }) =
                            engine.map(|engine| engine.def(catalogue).does.clone())
                        {
                            let code = &catalogue.families[family].versions[version].code;
                            ui.weak("with the");
                            self.link(ui, Page::Engine(code.clone()), code);
                        }
                        if trim.base {
                            ui.weak("the plain one");
                        }
                    });
                }
                ui.add_space(6.0);
                ui.weak("A trim's page has its parts, and what else goes in each place.");
            }
            1 => {
                let Some(fits) = self.fits else {
                    ui.weak("Being worked out…");
                    return Some(());
                };
                self.swaps(ui, fits, |swaps| {
                    (swaps.iter().enumerate())
                        .map(|(e, cars)| ((e, c), &cars[c]))
                        .collect()
                });
            }
            _ => self.figures(ui, id),
        }
        Some(())
    }

    /// Swaps, the best first: each engine in a car, or an engine in each car.
    fn swaps<'f>(
        &mut self,
        ui: &mut egui::Ui,
        fits: &'f Fits,
        which: impl Fn(&'f [Vec<Swap>]) -> Vec<((usize, usize), &'f Swap)>,
    ) {
        let catalogue = self.library.catalogue();
        let swaps = which(&fits.swaps);
        let of_a_car = (swaps.windows(2)).all(|pair| pair[0].0.1 == pair[1].0.1);
        let order = |swap: &Swap| match swap {
            Swap::Factory => 0,
            Swap::Drives { .. } => 1,
            Swap::No { mounted: true, .. } => 2,
            Swap::Hits(_) => 3,
            Swap::No { mounted: false, .. } => 4,
        };
        for (rank, title) in [
            (0, "From the factory"),
            (1, "Swaps that drive"),
            (2, "Goes in, but nothing drives the wheels"),
            (3, "Hits something in the car"),
            (4, "Doesn't go in"),
        ] {
            let these: Vec<_> = (swaps.iter()).filter(|(_, s)| order(s) == rank).collect();
            if these.is_empty() {
                continue;
            }
            section(ui, title);
            for ((engine, chassis), swap) in these {
                ui.horizontal_wrapped(|ui| {
                    if of_a_car {
                        self.engines(ui, &[*engine]);
                    } else {
                        let shell =
                            (catalogue.defs.iter()).find(|def| def.does == Does::Chassis(*chassis));
                        if let Some(shell) = shell {
                            self.link(ui, Page::Car(shell.id.clone()), &shell.name);
                        }
                    }
                });
                if *swap != &Swap::Factory {
                    ui.indent((engine, chassis), |ui| self.swap(ui, swap));
                }
            }
        }
    }

    /// What a swap needs, or why it isn't one.
    fn swap(&mut self, ui: &mut egui::Ui, swap: &Swap) {
        let catalogue = self.library.catalogue();
        match swap {
            Swap::Factory => {}
            Swap::Drives { needs, gearbox } => {
                for id in needs {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(def) = items::by_id(catalogue, id) {
                            self.part_link(ui, def, 0);
                        } else if let Some(a) =
                            (catalogue.assemblies.iter()).position(|a| a.id == *id)
                        {
                            self.ware_link(ui, Ware::Engine(a));
                        }
                    });
                }
                ui.weak(format!("Drives through the {gearbox}"));
            }
            Swap::Hits(why) | Swap::No { why, .. } => _ = ui.label(why),
        }
    }

    fn trim(&mut self, ui: &mut egui::Ui, id: &str) -> Option<()> {
        let catalogue = self.library.catalogue();
        let t = catalogue.trims.iter().position(|trim| trim.id == id)?;
        let trim = &catalogue.trims[t];
        let shell = trim.car.def(catalogue);
        ui.heading(&trim.name);
        row(ui, "Car", |ui| {
            self.link(ui, Page::Car(shell.id.clone()), &shell.name)
        });
        self.maker_row(ui, shell.maker);
        self.identity(ui, id);
        let said = |n: u32| match n {
            0 => "not said yet".to_string(),
            n => n.to_string(),
        };
        row(ui, "Year", |ui| _ = ui.label(said(trim.year.into())));
        row(ui, "Price", |ui| {
            ui.label(match trim.price {
                0 => "not said yet".into(),
                cents => format!("{} €", cents / 100),
            });
        });
        if let Some(paint) = trim.car.paint.and_then(|paint| catalogue.paints.get(paint)) {
            row(ui, "Paint", |ui| _ = ui.label(&paint.name));
        }
        match self.tabs(ui, &["Parts", "What fits", "Bay", "Figures"]) {
            0 => self.tree(ui, &trim.car, 0),
            1 => {
                ui.weak(
                    "What goes in each place with the rest of the car as it is, as the shops \
                     have it. What goes on the engine is on the engine's page.",
                );
                if let Some(fits) = self.fits {
                    self.places(ui, &fits.cars[t]);
                } else {
                    ui.weak("Being worked out…");
                }
            }
            BAY => self.bay(ui, &trim.car),
            _ => self.figures(ui, id),
        }
        Some(())
    }

    /// What hits what in `car`, and what's looked at: the parts with a geometry and the room
    /// taken in the shell.
    fn bay(&mut self, ui: &mut egui::Ui, car: &Item) {
        let catalogue = self.library.catalogue();
        let hits = fit::check(catalogue, car);
        if hits.is_empty() {
            ui.colored_label(GREEN, "Nothing in it is in anything's way.");
        }
        for hit in &hits {
            ui.colored_label(RED, hit.says());
        }
        ui.weak(
            "Only parts that have a geometry are checked. Parts joined to each other don't count.",
        );
        for part in fit::placed(catalogue, car) {
            let names: Vec<String> = part.shapes().into_iter().map(|(name, _)| name).collect();
            if names.is_empty() {
                continue;
            }
            ui.add_space(4.0);
            self.part_link(ui, part.item.def, part.item.variant);
            ui.indent(&part.path, |ui| _ = ui.weak(counted(&names)));
        }
        let setup = crate::car::CarSetup::looked_at(catalogue, car, &[]);
        let rides = setup.map_or(Vec::new(), |setup| fit::riding(catalogue, car, &setup));
        for (n, part) in rides.iter().enumerate() {
            let names = part.shapes.iter().map(|shape| match part.corner {
                Some(corner) => format!("{} {}", crate::items::CORNERS[corner], shape.name),
                None => shape.name.clone(),
            });
            ui.add_space(4.0);
            self.part_link(ui, part.item.def, part.item.variant);
            ui.indent(("rides", n), |ui| {
                _ = ui.weak(counted(&names.collect::<Vec<_>>()))
            });
        }
    }

    /// A part's connection points and the room it takes, in its own frame.
    fn geometry(&mut self, ui: &mut egui::Ui, def: usize) {
        let geometries = &self.library.catalogue().geometry;
        let Some(geometry) = geometries.in_size(def, self.looking.variant).cloned() else {
            ui.weak("It has none yet, so nothing checks whether it's in something's way.");
            return;
        };
        ui.checkbox(&mut self.looking.room, "Show it in the picture");
        if let Some(held) = &geometry.held {
            row(ui, "Held at", |ui| {
                ui.label(held.interface.as_deref().unwrap_or(&held.name));
            });
        }
        let cm = |x: f32| format!("{:.1}", x * 100.0);
        for point in &geometry.points {
            row(ui, &point.name, |ui| {
                let at = point.pose.at.to_array().map(cm).join(", ");
                ui.label(format!("at {at} cm"));
                if let Some([wide, high]) = point.opening {
                    ui.label(format!("open {} by {} cm", cm(wide), cm(high)));
                }
                ui.weak(point.interface.as_deref().unwrap_or(""));
            });
        }
        let names: Vec<String> = (geometry.shapes.iter())
            .map(|shape| shape.name.clone())
            .collect();
        if !names.is_empty() {
            row(ui, "Takes room", |ui| _ = ui.label(counted(&names)));
        }
        let axle = |front: bool| if front { "Front" } else { "Rear" };
        for well in &geometry.wells {
            row(ui, &format!("{} wheel well", axle(well.front)), |ui| {
                let (inner, turned) = (cm(well.inner), cm(well.turned));
                let long = cm(well.ends[1] - well.ends[0]);
                ui.label(format!("inside {inner} cm from the middle, {long} cm long"));
                if well.turned < well.inner {
                    ui.weak(format!(
                        "{turned} cm for a turned wheel, as the factory's needs"
                    ));
                }
            });
        }
        for arch in &geometry.arches {
            row(ui, &format!("{} wing's lip", axle(arch.front)), |ui| {
                ui.label(format!(
                    "{} cm from the middle, over the wheel",
                    cm(arch.lip)
                ));
            });
        }
    }

    fn engine(&mut self, ui: &mut egui::Ui, code: &str) -> Option<()> {
        let catalogue = self.library.catalogue();
        let engine = crate::swaps::whole_engine(catalogue, code)?;
        let assembly = &catalogue.assemblies[engine];
        let block = assembly.item.def(catalogue);
        let (family, version) = catalogue.find_engine(code)?;
        let family = &catalogue.families[family];
        ui.heading(&assembly.name);
        row(ui, "Family", |ui| {
            self.link(ui, Page::Family(family.id.clone()), &family.name)
        });
        self.maker_row(ui, block.maker);
        row(ui, "Sold as", |ui| _ = ui.monospace(&assembly.id));
        self.identity(ui, &block.id);
        let made = &family.versions[version].block;
        row(ui, "Size", |ui| {
            let litres = made.displacement() * 1000.0;
            ui.label(format!("{litres:.2} l, {} cylinders", made.cylinders));
        });
        let boxes: Vec<usize> = (catalogue.defs.iter().enumerate())
            .filter(|(_, def)| match def.does {
                Does::Gearbox(g) => catalogue.gearboxes[g].bellhousing == family.bellhousing,
                _ => false,
            })
            .map(|(d, _)| d)
            .collect();
        let trims: Vec<usize> = (0..catalogue.trims.len())
            .filter(|&t| {
                let has = catalogue.trims[t].car.find(catalogue, Kind::LongBlock);
                has.is_some_and(|fitted| fitted.def == assembly.item.def)
            })
            .collect();
        row(ui, "In", |ui| self.trims(ui, &trims));
        match self.tabs(ui, &["Parts", "What fits", "In cars", "Figures"]) {
            0 => {
                self.tree(ui, &assembly.item, 0);
                section(ui, "Gearboxes that bolt to it");
                for def in boxes {
                    ui.horizontal_wrapped(|ui| self.part_link(ui, def, 0));
                }
            }
            1 => {
                ui.weak(
                    "What goes in each place with the rest of the engine as it is, as the \
                     shops have it.",
                );
                if let Some(fits) = self.fits {
                    self.places(ui, &fits.engines[engine]);
                } else {
                    ui.weak("Being worked out…");
                }
            }
            2 => {
                let Some(fits) = self.fits else {
                    ui.weak("Being worked out…");
                    return Some(());
                };
                self.swaps(ui, fits, |swaps| {
                    (swaps[engine].iter().enumerate())
                        .map(|(c, swap)| ((engine, c), swap))
                        .collect()
                });
            }
            _ => self.figures(ui, &block.id),
        }
        Some(())
    }

    fn family(&mut self, ui: &mut egui::Ui, id: &str) -> Option<()> {
        let catalogue = self.library.catalogue();
        let family = catalogue.families.iter().find(|family| family.id == id)?;
        ui.heading(&family.name);
        ui.label(&family.about);
        ui.add_space(4.0);
        self.identity(ui, id);
        row(ui, "Bellhousing", |ui| _ = ui.label(&family.bellhousing));
        section(ui, "Its engines");
        for version in &family.versions {
            if let Some(a) = crate::swaps::whole_engine(catalogue, &version.code) {
                ui.horizontal_wrapped(|ui| self.ware_link(ui, Ware::Engine(a)));
            }
        }
        section(ui, "Figures");
        self.figures(ui, id);
        Some(())
    }

    fn maker(&mut self, ui: &mut egui::Ui, id: &str) -> Option<()> {
        let library = self.library;
        let catalogue = library.catalogue();
        let maker = catalogue.makers.iter().position(|maker| maker.id == id)?;
        let made = &catalogue.makers[maker];
        ui.heading(&made.name);
        row(ui, "Id", |ui| _ = ui.monospace(id));
        let path = format!("makers/{id}.ron");
        if let Some((path, text)) = library.text(&path) {
            row(ui, "File", |ui| _ = ui.monospace(path));
            let (about, ..) = figures_of(text);
            row(ui, "Its comment", |ui| {
                _ = ui.label(RichText::new(about).italics())
            });
        }
        let kinds: Vec<String> = (made.kinds.iter())
            .map(|kind| {
                use crate::catalogue::MakerKind;
                match kind {
                    MakerKind::Cars => "whole cars",
                    MakerKind::Supplier => "parts for the car makers",
                    MakerKind::Aftermarket => "parts for people's cars",
                }
                .to_string()
            })
            .collect();
        row(ui, "Makes", |ui| _ = ui.label(kinds.join(", ")));
        row(ui, "Price level", |ui| {
            ui.label((made.price_level).map_or("not said".into(), |n| format!("{n} of 5")));
        });
        row(ui, "From", |ui| {
            ui.label(made.origin.as_deref().unwrap_or("not said"));
        });
        let parts = indexed(
            (catalogue.defs.iter().enumerate())
                .filter(|(_, def)| def.maker == Some(maker))
                .map(|(d, def)| (kind_name(catalogue, def.kind), d)),
        );
        let count: usize = parts.values().map(Vec::len).sum();
        section(ui, &format!("What it makes ({count})"));
        for (kind, parts) in parts {
            egui::CollapsingHeader::new(format!("{kind} ({})", parts.len()))
                .default_open(count <= 20)
                .show(ui, |ui| {
                    for def in parts {
                        ui.horizontal_wrapped(|ui| self.part_link(ui, def, 0));
                    }
                });
        }
        Some(())
    }

    fn part(&mut self, ui: &mut egui::Ui, id: &str) -> Option<()> {
        let library = self.library;
        let catalogue = library.catalogue();
        let d = items::by_id(catalogue, id)?;
        let def = &catalogue.defs[d];
        ui.heading(&def.name);
        row(ui, "Kind", |ui| {
            _ = ui.label(kind_name(catalogue, def.kind))
        });
        self.maker_row(ui, def.maker);
        self.identity(ui, id);
        let uses = &library.uses[d];
        if !def.variants.is_empty() {
            section(ui, &format!("Sizes ({})", def.variants.len()));
            ui.weak("The bright ones are on a factory car. Pick one to see it and where it goes.");
            let factory: Vec<usize> = uses.trims.values().flatten().copied().collect();
            let sizes = |ui: &mut egui::Ui, looking: &mut Looking| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
                    for (v, variant) in def.variants.iter().enumerate() {
                        let color = match factory.contains(&v) {
                            true => Color32::WHITE,
                            false => Color32::from_gray(150),
                        };
                        let text = RichText::new(&variant.name).color(color).small();
                        if ui.selectable_label(looking.variant == v, text).clicked() {
                            looking.variant = v;
                        }
                    }
                });
            };
            match def.variants.len() > 30 {
                true => {
                    _ = egui::ScrollArea::vertical()
                        .id_salt("sizes")
                        .max_height(130.0)
                        .show(ui, |ui| sizes(ui, self.looking))
                }
                false => sizes(ui, self.looking),
            }
        }
        let variant = self.looking.variant;
        let mut made = Item::new(catalogue, d, 0);
        made.variant = variant.min(def.variant_count() - 1);
        for (what, value) in crate::owned::facts(catalogue, &made) {
            row(ui, what, |ui| _ = ui.label(value));
        }
        section(ui, "From the factory in");
        let trims: Vec<usize> = (uses.trims.iter())
            .filter(|(_, sizes)| def.variants.is_empty() || sizes.contains(&variant))
            .map(|(&trim, _)| trim)
            .collect();
        let engines: Vec<usize> = uses.engines.keys().copied().collect();
        if trims.is_empty() && engines.is_empty() {
            ui.label(match def.variants.is_empty() {
                true => "No car and no engine.",
                false => "No car in this size.",
            });
        }
        if !trims.is_empty() {
            row(ui, "Cars", |ui| self.trims(ui, &trims));
        }
        if !engines.is_empty() {
            row(ui, "Engines", |ui| self.engines(ui, &engines));
        }
        section(ui, "Interfaces");
        row(ui, "Goes on", |ui| {
            // (A rim and a tire meet by their size, a rim and its hub by the bolts.)
            let size = def
                .variants
                .get(variant)
                .and_then(|variant| match variant.size {
                    items::Size::Rim(rim) => {
                        let bolts = rim.bolts.label();
                        Some(format!("bead.{}, {bolts}", rim.diameter))
                    }
                    items::Size::Tire(tire) => Some(format!("bead.{}", tire.rim)),
                    _ => None,
                });
            let mounts = match (size, def.mounts.is_empty()) {
                (Some(size), _) => format!("{size}, by its size"),
                (None, true) => "any place for its kind".to_string(),
                (None, false) => def.mounts.join(", "),
            };
            ui.label(mounts);
        });
        if !def.needs.is_empty() {
            row(ui, "Needs", |ui| _ = ui.label(def.needs.join(", ")));
        }
        if !def.provides.is_empty() {
            row(ui, "Provides", |ui| _ = ui.label(def.provides.join(", ")));
        }
        for slot in &def.slots {
            row(ui, "Has a place for", |ui| {
                ui.label(&slot.name);
                ui.weak(slot.mount.as_deref().unwrap_or("any of its kind"));
            });
        }
        section(ui, "Geometry");
        self.geometry(ui, d);
        section(ui, "Where it goes");
        self.where_it_goes(ui, d, variant);
        section(ui, "Figures");
        self.figures(ui, id);
        Some(())
    }

    /// The cars and engines part `def` goes onto in its size `variant`, and why not the others.
    fn where_it_goes(&mut self, ui: &mut egui::Ui, def: usize, variant: usize) {
        let library = self.library;
        let catalogue = library.catalogue();
        if catalogue.defs[def].kind == Kind::LongBlock {
            ui.horizontal_wrapped(|ui| {
                ui.label("Into a car as the whole engine:");
                let engine = (catalogue.assemblies.iter()).position(|a| a.item.def == def);
                self.engines(ui, engine.as_slice());
            });
            return;
        }
        let Some(fits) = self.fits else {
            ui.weak("Being worked out…");
            return;
        };
        let tried = fits.tried.get(&Ware::Part(def));
        // Alike by how, why and where: which cars or engines.
        type Key<'k> = (bool, How, &'k str, &'k str);
        let mut groups: BTreeMap<Key, Vec<usize>> = BTreeMap::new();
        let uses = &library.uses[def];
        for &at in tried.into_iter().flatten() {
            let (place, outcomes) = fits.at(at);
            let Some(outcome) = outcomes.get(variant) else {
                continue;
            };
            let factory = place.fitted == Some((def, variant))
                || place.fitted.is_some_and(|(had, _)| had == def)
                    && catalogue.defs[def].variants.is_empty();
            let has = if at.on_car {
                &uses.trims
            } else {
                &uses.engines
            };
            let (how, why) = match factory && has.contains_key(&at.whole) {
                true => (How::Factory, ""),
                false => How::of(outcome),
            };
            let key = (!at.on_car, how, why, place.name.as_str());
            let wholes = groups.entry(key).or_default();
            if !wholes.contains(&at.whole) {
                wholes.push(at.whole);
            }
        }
        if groups.is_empty() {
            ui.label("No car or engine has a place for one.");
            return;
        }
        let mut last = None;
        for ((engines, how, why, place), wholes) in &groups {
            let head = (*engines, *how, *why);
            let same = |last: (bool, How, &str)| (last.0, last.1) == (head.0, head.1);
            // (A reason is said once for all the places it's for.)
            let why = Some(*why).filter(|why| last != Some(head) && !why.is_empty());
            if !last.replace(head).is_some_and(same) {
                let (color, said) = how.said();
                ui.add_space(4.0);
                ui.label(RichText::new(said).color(color).strong());
            }
            ui.indent((head, place), |ui| {
                if let Some(why) = why {
                    ui.label(why);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.weak(format!("{place}:"));
                    match engines {
                        true => self.engines(ui, wholes),
                        false => self.trims(ui, wholes),
                    }
                });
            });
        }
        let on_cars = groups.keys().any(|(engines, ..)| !engines);
        let without: Vec<usize> = (0..catalogue.trims.len())
            .filter(|trim| {
                !(groups.iter()).any(|((engines, ..), wholes)| !engines && wholes.contains(trim))
            })
            .collect();
        if on_cars && !without.is_empty() {
            ui.add_space(4.0);
            ui.weak("No place for one");
            ui.indent("without", |ui| {
                ui.horizontal_wrapped(|ui| self.trims(ui, &without));
            });
        }
    }

    /// The places of a car or an engine, each with what goes there.
    fn places(&mut self, ui: &mut egui::Ui, places: &[Place]) {
        let catalogue = self.library.catalogue();
        for (p, place) in places.iter().enumerate() {
            let goes = (place.tries.iter())
                .filter(|(_, sizes)| {
                    (sizes.iter()).any(|o| !matches!(o, Outcome::No(_) | Outcome::Hits(_)))
                })
                .count();
            let title = match (goes, place.made) {
                (0, false) => format!("{} (nothing's made for it)", place.name),
                (n, _) => format!("{} ({n} of {})", place.name, place.tries.len()),
            };
            let weak = goes == 0;
            let title = match weak {
                true => RichText::new(title).weak(),
                false => RichText::new(title),
            };
            egui::CollapsingHeader::new(title)
                .id_salt(("place", p))
                .show(ui, |ui| {
                    row(ui, "Interface", |ui| {
                        ui.label(place.mount.as_deref().unwrap_or("any part of its kind"));
                    });
                    if let Some((def, variant)) = place.fitted {
                        row(ui, "Has now", |ui| self.part_link(ui, def, variant));
                    }
                    let mut ordered: Vec<(How, &str, Ware, String)> = Vec::new();
                    for (ware, sizes) in &place.tries {
                        let (how, why, note) = in_sizes(catalogue, *ware, sizes);
                        let had = match *ware {
                            Ware::Part(def) => def,
                            Ware::Engine(a) => catalogue.assemblies[a].item.def,
                        };
                        let how = match place.fitted {
                            Some((def, _)) if def == had => How::Factory,
                            _ => how,
                        };
                        let why = if how == How::Factory { "" } else { why };
                        ordered.push((how, why, *ware, note));
                    }
                    ordered.sort_by_key(|(how, why, ..)| (*how, *why));
                    let no = ordered.partition_point(|(how, ..)| *how < How::Hits);
                    let refused = ordered.split_off(no);
                    self.wares(ui, &ordered);
                    // (Mostly every other car's: out of the way.)
                    if !refused.is_empty() {
                        egui::CollapsingHeader::new(format!("Doesn't go on ({})", refused.len()))
                            .id_salt(("refused", p))
                            .default_open(ordered.is_empty())
                            .show(ui, |ui| self.wares(ui, &refused));
                    }
                });
        }
    }

    /// Wares under how and why they go on or not (in that order).
    fn wares(&mut self, ui: &mut egui::Ui, ordered: &[(How, &str, Ware, String)]) {
        let catalogue = self.library.catalogue();
        let mut last = None;
        for (how, why, ware, note) in ordered {
            if last != Some((how, why)) {
                last = Some((how, why));
                let (color, said) = how.said();
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(said).color(color).strong());
                    ui.label(*why);
                });
            }
            ui.indent(("ware", ware.id(catalogue)), |ui| {
                ui.horizontal_wrapped(|ui| {
                    self.ware_link(ui, *ware);
                    ui.label(note);
                });
            });
        }
    }

    /// What's fitted to `item`, down its tree, a pair's two alike once.
    fn tree(&mut self, ui: &mut egui::Ui, item: &Item, depth: usize) {
        let catalogue = self.library.catalogue();
        let slots = &item.def(catalogue).slots;
        let mut done = vec![false; slots.len()];
        for i in 0..slots.len() {
            if std::mem::replace(&mut done[i], true) {
                continue;
            }
            let (slot, fitted) = (&slots[i], &item.slots[i]);
            let mut name = slot.name.clone();
            let plain = fits::sideless(&slot.name);
            let twin = plain.as_ref().and_then(|plain| {
                (i + 1..slots.len()).find(|&k| {
                    fits::sideless(&slots[k].name).as_ref() == Some(plain)
                        && item.slots[k] == *fitted
                })
            });
            if let (Some(twin), Some(plain)) = (twin, plain) {
                done[twin] = true;
                name = format!("{plain}, both");
            }
            ui.horizontal_top(|ui| {
                ui.add_space(14.0 * depth as f32);
                row(ui, &name, |ui| match fitted {
                    Some(item) if item.def(catalogue).kind == Kind::Wheel => {}
                    Some(item) => self.part_link(ui, item.def, item.variant),
                    None => _ = ui.weak("empty"),
                });
            });
            if let Some(item) = fitted {
                self.tree(ui, item, depth + 1);
            }
        }
    }

    /// The figures of `id`'s file, and the file itself.
    fn figures(&mut self, ui: &mut egui::Ui, id: &str) {
        let Some((path, text)) = self.library.file(id) else {
            ui.weak("It has no file.");
            return;
        };
        let (_, kind, entries) = figures_of(text);
        for entry in &entries {
            // (A trim's parts are its first tab.)
            let parts = kind == "Trim" && entry.key.as_deref() == Some("parts");
            if !parts {
                self.entry(ui, &kind, entry);
            }
        }
        ui.add_space(8.0);
        egui::CollapsingHeader::new("The file as it is")
            .id_salt(("file", path))
            .show(ui, |ui| {
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(text).monospace().small()).extend());
                });
            });
    }

    fn entry(&mut self, ui: &mut egui::Ui, kind: &str, entry: &Entry) {
        let key = entry.key.as_deref().unwrap_or("");
        let name = figures::words(key);
        let named = |ui: &mut egui::Ui| {
            if !entry.over.is_empty() {
                ui.small(RichText::new("[?]").weak())
                    .on_hover_text(&entry.over);
            }
        };
        let note = match entry.note.is_empty() {
            true => figures::unit(kind, key).to_string(),
            false => entry.note.clone(),
        };
        match (&entry.value, entry.value.line()) {
            (Value::Plain(text), _) => row(ui, &name, |ui| {
                self.plain(ui, text, &note);
                named(ui);
            }),
            (_, Some(line)) => row(ui, &name, |ui| {
                value(ui, &line, &note);
                named(ui);
            }),
            (Value::Group(tag, entries), None) => {
                let keyed = entries.iter().any(|entry| entry.key.is_some());
                if !keyed && entries.len() > LONG {
                    row(ui, &name, |ui| {
                        value(
                            ui,
                            &format!("{} of them, in the file", entries.len()),
                            &note,
                        );
                        named(ui);
                    });
                    return;
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&name).strong());
                    if !tag.is_empty() {
                        ui.label(tag);
                    }
                    // (An empty label would be drawn over by the next one.)
                    if !note.is_empty() {
                        ui.weak(&note);
                    }
                    named(ui);
                });
                ui.indent((kind, key, entries.len()), |ui| {
                    for entry in entries {
                        self.entry(ui, kind, entry);
                    }
                });
            }
        }
    }

    /// A word or number; a link where it's something's id.
    fn plain(&mut self, ui: &mut egui::Ui, text: &str, note: &str) {
        let page = (self.library.opened.paths.contains_key(text))
            .then(|| self.library.page(text))
            .flatten();
        match page {
            Some(page) => {
                self.link(ui, page, text);
                ui.weak(note);
            }
            None => value(ui, text, note),
        }
    }

    /// The table's page: the cell picked.
    fn cell(&mut self, ui: &mut egui::Ui) -> Option<()> {
        let catalogue = self.library.catalogue();
        ui.heading("Engines in cars");
        ui.label(
            "Every factory engine put into every car's plain trim, as a car workshop does it: \
             the family's engine mounts, the engine whole, a gearbox that bolts to it, its ECU.",
        );
        ui.add_space(4.0);
        for (swap, says) in [
            (Swap::Factory, "a trim has it"),
            (
                Swap::Drives {
                    needs: Vec::new(),
                    gearbox: String::new(),
                },
                "it runs and drives with new parts",
            ),
            (
                Swap::Hits(String::new()),
                "it's mounted, but something's in its way: the shop refuses it",
            ),
            (
                Swap::No {
                    mounted: true,
                    why: String::new(),
                },
                "it goes in, but nothing takes its power to the wheels",
            ),
            (
                Swap::No {
                    mounted: false,
                    why: String::new(),
                },
                "it doesn't go in",
            ),
        ] {
            let (color, word) = swap_word(&swap);
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(color, RichText::new(word).strong());
                ui.label(says);
            });
        }
        let Some((engine, chassis)) = self.looking.cell else {
            ui.add_space(8.0);
            ui.label("Click a cell to see what the swap needs, or why it can't be done.");
            return Some(());
        };
        let Some(fits) = self.fits else {
            ui.weak("Being worked out…");
            return Some(());
        };
        let swap = fits.swaps.get(engine)?.get(chassis)?;
        let code = fits::code_of(catalogue, engine)?;
        let shell = (catalogue.defs.iter()).find(|def| def.does == Does::Chassis(chassis))?;
        section(ui, &format!("{code} in the {}", shell.name));
        ui.horizontal_wrapped(|ui| {
            self.engines(ui, &[engine]);
            ui.label("in the");
            self.link(ui, Page::Car(shell.id.clone()), &shell.name);
        });
        let (color, word) = swap_word(swap);
        ui.colored_label(color, RichText::new(word).strong());
        self.swap(ui, swap);
        if swapped(self.library, engine, chassis, fits).is_some() {
            ui.checkbox(&mut self.looking.see_cell, "Show it in the bay");
        }
        Some(())
    }
}

/// The car `chassis` with `engine` in it, to look into its bay, if it's mounted.
pub fn swapped(library: &Library, engine: usize, chassis: usize, fits: &Fits) -> Option<Subject> {
    let catalogue = library.catalogue();
    let car = match fits.swaps.get(engine)?.get(chassis)? {
        Swap::Factory => {
            let trim = (items::trims_of(catalogue, chassis).into_iter()).find(|trim| {
                let block = catalogue.assemblies[engine].item.def;
                (trim.car.find(catalogue, Kind::LongBlock)).is_some_and(|had| had.def == block)
            })?;
            trim.car.clone()
        }
        _ => fits.swapped[engine][chassis].clone()?,
    };
    let code = fits::code_of(catalogue, engine)?;
    Some(Subject::Bay {
        name: format!("{} with the {code}", catalogue.chassis[chassis].name),
        car: Box::new(car),
    })
}

/// `names` in words, each once with how many there are.
fn counted(names: &[String]) -> String {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for name in names {
        match counts.iter_mut().find(|(had, _)| had == name) {
            Some((_, n)) => *n += 1,
            None => counts.push((name, 1)),
        }
    }
    (counts.iter())
        .map(|(name, n)| match n {
            1 => (*name).to_string(),
            n => format!("{name} (in {n} pieces)"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// `sizes`' outcomes of `ware` as one: how and why the best of them goes, and which sizes do,
/// where it comes in several.
fn in_sizes<'a>(
    catalogue: &crate::catalogue::Catalogue,
    ware: Ware,
    sizes: &'a [Outcome],
) -> (How, &'a str, String) {
    let best = (sizes.iter().map(How::of)).min().unwrap_or((How::No, ""));
    let Ware::Part(def) = ware else {
        return (best.0, best.1, String::new());
    };
    let variants = &catalogue.defs[def].variants;
    if variants.len() < 2 {
        return (best.0, best.1, String::new());
    }
    let fine: Vec<&str> = (sizes.iter().zip(variants))
        .filter(|(outcome, _)| !matches!(outcome, Outcome::No(_) | Outcome::Hits(_)))
        .map(|(_, variant)| variant.name.as_str())
        .collect();
    let note = match fine.len() {
        0 => "in no size".into(),
        n if n == variants.len() => "in every size".into(),
        n => format!("in {n} of {} sizes: {}", variants.len(), fine.join(", ")),
    };
    (best.0, best.1, note)
}

/// A value with its unit or comment after it, weaker.
fn value(ui: &mut egui::Ui, text: &str, note: &str) {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let small = egui::TextStyle::Small.resolve(ui.style());
    let mut job = LayoutJob::default();
    let strong = ui.visuals().strong_text_color();
    job.append(text, 0.0, egui::TextFormat::simple(font, strong));
    if !note.is_empty() {
        let weak = ui.visuals().weak_text_color();
        job.append(note, 8.0, egui::TextFormat::simple(small, weak));
    }
    job.wrap.max_width = ui.available_width();
    ui.label(job);
}

/// The table of engines and cars, in the picture's place.
pub fn table(ui: &mut egui::Ui, library: &Library, viewer: &Viewer, looking: &mut Looking) {
    let catalogue = library.catalogue();
    let Some(fits) = viewer.fits.as_deref() else {
        ui.centered_and_justified(|ui| ui.weak("Being worked out…"));
        return;
    };
    ui.add_space(6.0);
    egui::ScrollArea::both().show(ui, |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        // (Every car beside each other in a window as it opens.)
        ui.spacing_mut().button_padding.x = 2.0;
        egui::Grid::new("engines in cars")
            .striped(true)
            .min_col_width(0.0)
            .spacing(egui::vec2(2.0, 6.0))
            .show(ui, |ui| {
                ui.label("");
                for chassis in &catalogue.chassis {
                    ui.vertical_centered(|ui| ui.small(RichText::new(&chassis.name).strong()));
                }
                ui.end_row();
                for (engine, cars) in fits.swaps.iter().enumerate() {
                    ui.strong(fits::code_of(catalogue, engine).unwrap_or("?"));
                    for (chassis, swap) in cars.iter().enumerate() {
                        let (color, word) = swap_word(swap);
                        let picked = looking.cell == Some((engine, chassis));
                        let text = RichText::new(word).color(color).small();
                        ui.vertical_centered(|ui| {
                            let hover = match swap {
                                Swap::Factory => "A trim has it".to_string(),
                                Swap::Drives { needs, gearbox } => {
                                    format!("With {}.\nGearbox: {gearbox}", needs.join(", "))
                                }
                                Swap::Hits(why) | Swap::No { why, .. } => why.clone(),
                            };
                            if (ui.selectable_label(picked, text).on_hover_text(hover)).clicked() {
                                looking.cell = Some((engine, chassis));
                            }
                        });
                    }
                    ui.end_row();
                }
            });
    });
}
