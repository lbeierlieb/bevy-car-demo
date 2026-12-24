//! The catalogue viewer (`bin/catalogue.rs`, native only): browse the catalogue's files as
//! the server reads them, see each car, panel, wheel and engine as the game draws it, and what
//! fits where as the shops have it. Files changed on disk are read again by itself; a mistake
//! in them is told, and the last catalogue without one stays up. Nothing's edited here.
//!
//! Pieces: `library` (the catalogue read on a thread, the lists), `fits` (what fits where, by
//! the shops' own bench), `figures` (a file's figures and units), `subject` and `stage` (the
//! picture), `ui` and `pages` (the panels), `report` (the same as text, `--report`).

pub mod figures;
pub mod fits;
pub mod library;
mod pages;
pub mod report;
pub mod stage;
pub mod subject;
mod ui;

use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use bevy_egui::{EguiGlobalSettings, EguiPlugin};

use crate::catalogue::Catalogue;
use crate::items::{Kind, Panel, Seat};
use crate::physics::exhaust::Stage;
use fits::Fits;
use library::{Library, News};

pub struct ViewerPlugin {
    /// The catalogue's folder.
    pub folder: PathBuf,
    /// What to open at first, by name or id (`Library::page`).
    pub open: Option<String>,
}

impl Plugin for ViewerPlugin {
    fn build(&self, app: &mut App) {
        let (send, news) = std::sync::mpsc::channel();
        let folder = self.folder.clone();
        std::thread::spawn(move || library::watch(&folder, &send));
        app.insert_resource(EguiGlobalSettings {
            // egui goes on a camera of its own (`stage`).
            auto_create_primary_context: false,
            ..default()
        })
        .insert_resource(Viewer {
            folder: self.folder.clone(),
            open: self.open.clone(),
            look: None,
            news: Mutex::new(news),
            library: None,
            read: 0,
            fits: None,
            reading: true,
            working: None,
            trouble: None,
            page: Page::Overview,
            back: Vec::new(),
            forward: Vec::new(),
        })
        .add_plugins((
            EguiPlugin::default(),
            crate::ui::GlyphsInTimePlugin,
            crate::ui::ShieldPlugin { pointer: true },
            stage::StagePlugin,
            ui::UiPlugin,
        ))
        .add_systems(Update, listen.in_set(Told));
    }
}

/// When the app has heard from the reading thread.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Told;

/// A page: what the right-hand side is about. By ids, which mean the same once the files are
/// read again.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    /// What there is, and what may be a mistake.
    Overview,
    /// Every engine in every car.
    Table,
    /// A car, by its shell's id.
    Car(String),
    Trim(String),
    /// A factory engine, by its code.
    Engine(String),
    Family(String),
    Maker(String),
    Part(String),
}

/// A bay to look into: a trim's own, or a cell of the table's (an engine in a car).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    Bay,
    Cell(usize, usize),
}

/// What's been read, and where the user is in it.
#[derive(Resource)]
pub struct Viewer {
    pub folder: PathBuf,
    open: Option<String>,
    /// What to look at on the page opened first: the bay (`Looking` takes it).
    pub look: Option<Look>,
    news: Mutex<Receiver<News>>,
    /// The last catalogue without a mistake, and how many have been read.
    pub library: Option<Arc<Library>>,
    pub read: u32,
    /// What fits where in it, once it's worked out; meanwhile how far that is.
    pub fits: Option<Arc<Fits>>,
    pub working: Option<(usize, usize)>,
    /// The files are being read.
    pub reading: bool,
    /// What's wrong with the files as they are now.
    pub trouble: Option<String>,
    pub page: Page,
    pub back: Vec<Page>,
    pub forward: Vec<Page>,
}

impl Viewer {
    pub fn go(&mut self, page: Page) {
        if page != self.page {
            self.back.push(std::mem::replace(&mut self.page, page));
            self.forward.clear();
        }
    }

    pub fn go_back(&mut self) {
        if let Some(page) = self.back.pop() {
            self.forward.push(std::mem::replace(&mut self.page, page));
        }
    }

    pub fn go_forward(&mut self) {
        if let Some(page) = self.forward.pop() {
            self.back.push(std::mem::replace(&mut self.page, page));
        }
    }
}

/// Takes up what the reading thread has told.
fn listen(mut viewer: ResMut<Viewer>) {
    let viewer = viewer.bypass_change_detection();
    let news: Vec<News> = match viewer.news.lock() {
        Ok(news) => news.try_iter().collect(),
        Err(_) => return,
    };
    for one in news {
        match one {
            News::Reading => viewer.reading = true,
            News::Trouble(why) => {
                // (Also in the terminal, to copy.)
                warn!("{why}");
                viewer.reading = false;
                viewer.trouble = Some(why);
            }
            News::Read(library) => {
                viewer.reading = false;
                viewer.trouble = None;
                viewer.fits = None;
                viewer.read += 1;
                if let Some(open) = viewer.open.take() {
                    match library.opened(&open) {
                        Some((page, look)) => (viewer.page, viewer.look) = (page, look),
                        None => warn!("There's no {open} in the catalogue"),
                    }
                }
                viewer.library = Some(library);
            }
            News::Working(done, of) => viewer.working = Some((done, of)),
            News::Fits(fits) => {
                viewer.working = None;
                viewer.fits = Some(fits);
            }
        }
    }
}

/// The heading parts of `kind` are listed under, and its place among the headings.
fn section(kind: Kind) -> (usize, &'static str) {
    use crate::catalogue::{DIVERTER, INTERCOOLER, RADIATOR};
    match kind {
        Kind::Chassis
        | Kind::Body(_)
        | Kind::Seat(_)
        | Kind::Flares
        | Kind::Tunnel
        | Kind::Deadening
        | Kind::Cluster
        | Kind::Horn => (0, "Body and cabin"),
        Kind::FuelTank | Kind::FuelPump => (3, "Engine parts"),
        Kind::Wheel
        | Kind::Rim
        | Kind::Tire
        | Kind::Caliper
        | Kind::Disc
        | Kind::Pads
        | Kind::MasterCylinder
        | Kind::Booster
        | Kind::BrakeValve
        | Kind::BrakeDucts
        | Kind::Spring
        | Kind::Damper
        | Kind::AntiRollBar
        | Kind::Knuckle
        | Kind::Hub
        | Kind::Bushings
        | Kind::TopMounts
        | Kind::FrontSubframe
        | Kind::RearSubframe => (1, "Wheels, brakes, suspension"),
        Kind::Gearbox
        | Kind::AxleDrive
        | Kind::Differential
        | Kind::Clutch
        | Kind::PropShaft
        | Kind::DriveShafts
        | Kind::Centre
        | Kind::EngineMounts => (2, "Drivetrain and mounts"),
        Kind::Piping(stage) if stage.takes_air() => (3, "Engine parts"),
        Kind::Piping(_) | Kind::Fans => (4, "Exhaust and cooling"),
        Kind::EnginePart(slot) if [INTERCOOLER, RADIATOR, DIVERTER].contains(&slot) => {
            (4, "Exhaust and cooling")
        }
        Kind::LongBlock | Kind::Head | Kind::EnginePart(_) | Kind::Manifold | Kind::Turbo => {
            (3, "Engine parts")
        }
        Kind::Ecu | Kind::Gadget(_) => (5, "Electronics and gauges"),
    }
}

/// What parts of `kind` are called, for people.
pub fn kind_name(catalogue: &Catalogue, kind: Kind) -> String {
    let name = match kind {
        Kind::Chassis => "Car shells",
        Kind::Body(panel) => match panel {
            Panel::FrontBumper => "Front bumpers",
            Panel::FrontLip => "Front lips",
            Panel::Bonnet => "Bonnets",
            Panel::Fender => "Fenders",
            Panel::Door => "Doors",
            Panel::RearDoor => "Rear doors",
            Panel::SideSkirt => "Side skirts",
            Panel::Mirror => "Mirrors",
            Panel::Hatch => "Hatches and lids",
            Panel::RearSpoiler => "Rear spoilers and wings",
            Panel::RearBumper => "Rear bumpers",
            Panel::Diffuser => "Diffusers",
            Panel::Canards => "Canards",
            Panel::Flare => "Bolt-on flares",
        },
        Kind::Seat(Seat::Front) => "Seats",
        Kind::Seat(Seat::Shell) => "Seats for brackets",
        Kind::Seat(Seat::RearBench) => "Rear benches",
        Kind::Wheel => "Wheels",
        Kind::Rim => "Rims",
        Kind::Tire => "Tires",
        Kind::Caliper => "Brake calipers and backing plates",
        Kind::Disc => "Brake discs and drums",
        Kind::Pads => "Brake pads and shoes",
        Kind::MasterCylinder => "Brake master cylinders",
        Kind::Booster => "Brake boosters",
        Kind::BrakeValve => "Brake balance valves",
        Kind::BrakeDucts => "Brake ducts",
        Kind::Fans => "Radiator fans",
        Kind::FuelTank => "Fuel tanks",
        Kind::FuelPump => "Fuel pumps",
        Kind::Spring => "Springs",
        Kind::Damper => "Dampers",
        Kind::AntiRollBar => "Anti-roll bars",
        Kind::Gearbox => "Gearboxes",
        Kind::AxleDrive => "Axle drives",
        Kind::Differential => "Differentials",
        Kind::Clutch => "Clutches",
        Kind::Ecu => "ECUs",
        Kind::LongBlock => "Engine blocks",
        Kind::Head => "Cylinder heads",
        Kind::EnginePart(slot) => {
            // (The catalogue's slots are called by one of them: "Throttle body".)
            let name = catalogue.slots.get(slot).map_or("Engine part", |s| &s.name);
            return match name.ends_with('s') || name.ends_with("ing") {
                true => name.into(),
                false => format!("{name}s"),
            };
        }
        Kind::Manifold => "Exhaust manifolds",
        Kind::Turbo => "Turbos",
        Kind::RearSubframe => "Rear subframes",
        Kind::PropShaft => "Prop shafts",
        Kind::Piping(stage) => match stage {
            Stage::Front => "Front pipes and downpipes",
            Stage::Catalyst => "Catalysts",
            Stage::Middle => "Middle pipes",
            Stage::Silencer => "Silencers",
            Stage::Tail => "Tailpipes",
            Stage::Filter => "Air filters",
            Stage::Inlet => "Inlet pipes",
            Stage::Hot => "Hot charge pipes",
            Stage::Cold => "Cold charge pipes",
        },
        Kind::DriveShafts => "Drive shafts",
        Kind::Centre => "Centre couplings",
        Kind::Tunnel => "Floor tunnels",
        Kind::FrontSubframe => "Front subframes",
        Kind::EngineMounts => "Engine mounts",
        Kind::Flares => "Rear flares",
        Kind::Knuckle => "Knuckles and hub carriers",
        Kind::Hub => "Hubs",
        Kind::Gadget(_) => "Sensors, gauges, laptop",
        Kind::Horn => "Horns",
        Kind::Deadening => "Sound deadening",
        Kind::Bushings => "Suspension bushings",
        Kind::TopMounts => "Top mounts, camber plates",
        Kind::Cluster => "Instrument clusters",
    };
    name.into()
}
