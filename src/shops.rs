//! Shops on the map: places to drive to for what changes a car (a showroom, the shops that work on
//! parts, which are data (`parts`; see `fitting`), the alignment (`alignment`), paint (`paint`), fuel (`gas`), a dyno (`dyno`), the garage park). The
//! server says where they are and what each sells (its own list, `--shops`, separate from
//! the map, e.g. `assets/shops.cfg`; none without one) when a player joins (a local
//! server, `tools/dev/run-local.sh`, has the repo's list).
//!
//! Each has a glowing marker exactly where the server's list puts it (on the road in front
//! of it), and its name floats above it when near.

mod parts;

use std::sync::Arc;

use bevy::camera::visibility::RenderLayers;
use bevy::ecs::system::SystemParam;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use crate::camera::ChaseCamera;
use crate::car::{Away, Car, CarSetup, Spectating};
use crate::catalogue::Catalogue;
use crate::input::{Action, Input, Nav, WheelConfig, WheelInput};
use crate::items::Item;
use crate::map::{MapLegend, MapMark, MapMarks, MapView};
use crate::menu::ACCENT;
use crate::menu::kit::{self, Panel, Place};
use crate::menu::nav::{Device, MenuFocus, MenuInput, MenuSet};
use crate::net::wire::{Reader, Wire, fields};
use crate::net::{Connection, Status, WantsGhost};
use crate::terrain::Terrain;

pub use parts::{Backdrop, Job, PartsShop, Prices, Trades, View};

/// The repo's list (`assets/shops.cfg`), for tests: the server has none of its own.
#[cfg(test)]
pub const LIST: &str = include_str!("../assets/shops.cfg");

/// A car within this distance of a marker's middle is on it (m), and stopped on it going
/// slower than this (m/s): a shop's or event's marker, in the game and on the server.
/// Each lets go of it farther off, by its own measure.
pub const MARKER_RADIUS: f32 = 3.5;
pub const MARKER_STOPPED: f32 = 1.5;
/// A car stopped on a shop's marker goes in; once in, it has left when this far from the
/// marker's middle (m).
const LEAVE: f32 = 6.0;
/// Names float above markers nearer than this (m).
const LABEL_RANGE: f32 = 500.0;
/// A marker's beam is this tall (m); a name floats `LABEL_LIFT` over the ground plus
/// `LABEL_CLIMB` of its distance, up to the beam's top, so names sit over the road ahead
/// at a steady angle above the horizon instead of across it.
const BEAM: f32 = 40.0;
const LABEL_LIFT: f32 = 6.0;
const LABEL_CLIMB: f32 = 0.1;
/// On the map (M), shop names show when zoomed in to fewer metres per screen point than
/// this: about 2 km across a 1280-point window, a village like Gerach filling it.
const MAP_NAMES_BELOW: f32 = 1.6;

/// What kind of shop one is: one the game knows, or one that works on parts, which is what the
/// catalogue says it is.
#[derive(Clone, PartialEq, Debug)]
pub enum ShopKind {
    /// Stock cars (trims).
    Showroom,
    /// Takes parts off, fits and sells them (or only sells them: user's decision for the tuning
    /// shops): what of it, its file in the catalogue says.
    Parts(Arc<PartsShop>),
    /// Camber, toe, tire pressures and the brakes.
    Alignment,
    Paint,
    /// Fuel of three octane ratings.
    Gas,
    /// A chassis dyno, with the ECU's tuning.
    Dyno,
    /// The garage park: everyone's own garage, for cars and parts.
    Garage,
    /// Buys anything brought, sells worn parts (see `trade`).
    Used,
    /// Sells worn stock cars (see `trade`).
    UsedCars,
    /// Players' offers of parts and cars (see `trade`).
    Market,
}

impl ShopKind {
    /// Those the game knows.
    pub const BUILT: [ShopKind; 9] = [
        Self::Showroom,
        Self::Alignment,
        Self::Paint,
        Self::Gas,
        Self::Dyno,
        Self::Garage,
        Self::Used,
        Self::UsedCars,
        Self::Market,
    ];

    /// Every kind there is with `catalogue`.
    pub fn all(catalogue: &Catalogue) -> impl Iterator<Item = ShopKind> {
        (Self::BUILT.into_iter()).chain(catalogue.shops.iter().cloned().map(Self::Parts))
    }

    /// The kind called `word` in a list of shops.
    pub fn called(catalogue: &Catalogue, word: &str) -> Option<ShopKind> {
        Self::all(catalogue).find(|kind| kind.word() == word)
    }

    /// The repo's kind of parts shop `word`, for tests.
    #[cfg(test)]
    pub fn named(word: &str) -> ShopKind {
        Self::called(&crate::catalogue::builtin(), word).unwrap_or_else(|| panic!("no {word}"))
    }

    /// Its word in a list of shops.
    pub fn word(&self) -> &str {
        match self {
            Self::Showroom => "showroom",
            Self::Parts(shop) => &shop.word,
            Self::Alignment => "alignment",
            Self::Paint => "paint",
            Self::Gas => "gas",
            Self::Dyno => "dyno",
            Self::Garage => "garage",
            Self::Used => "used",
            Self::UsedCars => "usedcars",
            Self::Market => "market",
        }
    }

    /// What it is, for people.
    pub fn title(&self) -> &str {
        match self {
            Self::Showroom => "Car dealer",
            Self::Parts(shop) => &shop.title,
            Self::Alignment => "Alignment shop",
            Self::Paint => "Paint shop",
            Self::Gas => "Gas station",
            Self::Dyno => "Dyno",
            Self::Garage => "Garage park",
            Self::Used => "Used parts shop",
            Self::UsedCars => "Used car dealer",
            Self::Market => "Marketplace",
        }
    }

    /// Several of them, as a sentence starts ("Car workshops").
    pub fn plural(&self) -> String {
        format!("{}s", self.title())
    }

    /// What it does with parts, if it's a shop for that: such a shop has the fitting window of the
    /// car's slots (see `fitting`).
    pub fn parts(&self) -> Option<&PartsShop> {
        match self {
            Self::Parts(shop) => Some(shop),
            _ => None,
        }
    }

    /// Whether it does `job`.
    pub fn does(&self, job: Job) -> bool {
        self.parts().is_some_and(|shop| shop.does(job))
    }

    /// Whether it sells parts and fits none.
    pub fn only_sells(&self) -> bool {
        (self.parts()).is_some_and(|shop| matches!(shop.trades, Trades::Sells(_)))
    }

    /// Whether it keeps loose parts for players (and has "Trunk and parts"): the garage
    /// park, the shops that work on parts (brought or waiting there to be fitted), and those
    /// that buy them (sold from the trunk or from what's held there). Not the ones that
    /// never touch a loose part: gas, alignment, paint, dyno, the car dealers.
    pub fn keeps_parts(&self) -> bool {
        matches!(
            self,
            Self::Parts(_) | Self::Garage | Self::Used | Self::Market
        )
    }

    /// Whether it has room for `part` besides `held`, what it keeps for a player, as far as it
    /// minds what those are (an engine shop keeps few engines).
    pub fn room_for(&self, catalogue: &Catalogue, held: &[Item], part: Option<&Item>) -> bool {
        let most = self.parts().and_then(|shop| shop.engines_kept);
        parts::room_for(catalogue, most, held, part)
    }

    /// Whether the rescue brings a car that can't drive on here.
    pub fn rescues(&self) -> bool {
        match self {
            Self::Gas => true,
            _ => self.parts().is_some_and(|shop| shop.rescue),
        }
    }

    pub fn color(&self) -> [u8; 3] {
        match self {
            Self::Showroom => [80, 230, 120],
            Self::Parts(shop) => shop.color,
            Self::Alignment => [90, 200, 255],
            Self::Paint => [255, 110, 190],
            Self::Gas => [255, 200, 40],
            Self::Dyno => [255, 120, 30],
            Self::Garage => [230, 230, 230],
            Self::Used => [140, 200, 90],
            Self::UsedCars => [40, 160, 100],
            Self::Market => [255, 225, 140],
        }
    }
}

/// One the game knows by its place in `BUILT`, a parts shop by its word in the catalogue.
impl Wire for ShopKind {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            Self::Parts(shop) => {
                Self::BUILT.len().put(out);
                shop.word.put(out);
            }
            _ => (Self::BUILT
                .iter()
                .position(|kind| kind == self)
                .unwrap_or(0))
            .put(out),
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let at: usize = r.get()?;
        if let Some(built) = Self::BUILT.get(at) {
            return Some(built.clone());
        }
        let word: String = r.get()?;
        let shops = &r.catalogue()?.shops;
        (shops.iter().find(|shop| shop.word == word)).map(|shop| Self::Parts(shop.clone()))
    }
}

/// A shop as the server lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shop {
    pub kind: ShopKind,
    pub name: String,
    /// Its marker's middle (map x and z), exactly as the list has it.
    pub at: Vec2,
    /// The way a car stopped on the marker faces (compass degrees, 0 north, 90 east, as
    /// the gizmos show it): a car put there (out of the garage park, a rescue to it) faces
    /// so.
    pub heading: f32,
    /// What it sells (its assortment): ids of the catalogue's part definitions and
    /// assemblies (a showroom's: trims), a `*` in one standing for anything (`tire.*`,
    /// `*-series.head.*`).
    pub sells: Vec<String>,
}

impl Shop {
    /// The yaw of a car stopped on its marker facing its `heading`.
    pub fn yaw(&self) -> f32 {
        yaw_of(self.heading)
    }

    /// Whether it sells what has the id `id`.
    pub fn sells(&self, id: &str) -> bool {
        // What's between the stars, one after another.
        let fits = |pattern: &String| {
            let mut pieces = pattern.split('*');
            let (Some(first), last) = (pieces.next(), pieces.next_back()) else {
                return false;
            };
            let Some(last) = last else { return id == first };
            let inside = (id.strip_prefix(first)).and_then(|rest| rest.strip_suffix(last));
            (inside.and_then(|inside| {
                pieces.try_fold(inside, |rest, piece| Some(rest.split_once(piece)?.1))
            }))
            .is_some()
        };
        self.sells.iter().any(fits)
    }
}

/// The yaw of a car facing `heading` (compass degrees, 0 north, 90 east).
pub fn yaw_of(heading: f32) -> f32 {
    -heading.to_radians()
}

/// Reads a word that is a marker's heading (compass degrees), none if it isn't a number.
pub fn heading_word(word: Option<&str>) -> Option<f32> {
    (word?.parse::<f32>().ok())
        .filter(|h| h.is_finite())
        .map(|h| h.rem_euclid(360.0))
}

/// A shop as a line of the list has it: what kind, still only a word.
pub struct Line {
    /// Which line (from 1).
    pub at_line: usize,
    pub word: String,
    pub name: String,
    pub at: Vec2,
    pub heading: f32,
    pub sells: Vec<String>,
}

/// Reads a list of shops: one per line, its kind, its marker's x and z and heading, and
/// its name, with `#` comments and blank lines skipped. Lines starting with `sells` list what the shop above sells (ids,
/// see `Shop::sells`).
pub fn lines(text: &str) -> Result<Vec<Line>, String> {
    let mut shops = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let wrong = |what: &str| format!("line {}: {what}: {line}", n + 1);
        let mut words = line.split_whitespace();
        let word = words.next().unwrap_or("");
        if word == "sells" {
            let shop: &mut Line = shops
                .last_mut()
                .ok_or_else(|| wrong("what a shop sells goes under its line"))?;
            shop.sells.extend(words.map(str::to_string));
            continue;
        }
        let mut number = || {
            (words.next())
                .and_then(|w| w.parse::<f32>().ok())
                .filter(|x| x.is_finite())
                .ok_or_else(|| wrong("needs x and z (m) after the kind"))
        };
        let at = Vec2::new(number()?, number()?);
        let heading = heading_word(words.next())
            .ok_or_else(|| wrong("needs the heading (compass degrees) after x and z"))?;
        let name = words.collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return Err(wrong("needs a name after the heading"));
        }
        shops.push(Line {
            at_line: n + 1,
            word: word.to_string(),
            name,
            at,
            heading,
            sells: Vec::new(),
        });
    }
    if shops.len() > usize::from(u16::MAX) {
        return Err("too many shops".into());
    }
    Ok(shops)
}

/// The shops a list has (`lines`), of the kinds there are with `catalogue`.
pub fn parse(text: &str, catalogue: &Catalogue) -> Result<Vec<Shop>, String> {
    let shop = |line: Line| {
        let kind = ShopKind::called(catalogue, &line.word).ok_or_else(|| {
            let kinds: Vec<_> = ShopKind::all(catalogue)
                .map(|kind| kind.word().to_string())
                .collect();
            format!(
                "line {}: {} isn't a kind of shop ({})",
                line.at_line,
                line.word,
                kinds.join(", ")
            )
        })?;
        Ok(Shop {
            kind,
            name: line.name,
            at: line.at,
            heading: line.heading,
            sells: line.sells,
        })
    };
    lines(text)?.into_iter().map(shop).collect()
}

/// The repo's shops, for tests.
#[cfg(test)]
pub fn listed() -> Vec<Shop> {
    parse(LIST, &crate::catalogue::builtin()).unwrap_or_else(|why| panic!("{why}"))
}

fields!(Shop {
    kind,
    name,
    at,
    heading,
    sells
});

/// A shop where the client put it.
pub struct Placed {
    pub shop: Shop,
    /// The marker's middle (map x and z): the shop's `at`.
    pub marker: Vec2,
}

/// The shops on the map: the server's, once joined.
#[derive(Resource, Default)]
pub struct Shops {
    pub list: Vec<Placed>,
    /// What's in our wallet (cents), shown in every shop's window.
    pub money: i64,
}

/// A glowing disc on the road and a beam above it.
#[derive(Component, Default)]
pub struct Marker;

pub struct ShopsPlugin;

impl Plugin for ShopsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::net::client::Leave,
            (
                crate::net::client::reset::<AtShop>,
                crate::net::client::reset::<Offer>,
            )
                .in_set(crate::net::client::Leaving::Shop),
        );
        app.init_resource::<Shops>()
            .init_resource::<AtShop>()
            .init_resource::<Offer>()
            .init_resource::<SceneBack>()
            .add_systems(
                Update,
                (
                    place,
                    (scene_back, arrive.in_set(crate::net::client::Wishing))
                        .chain()
                        .in_set(MenuSet::Windows),
                )
                    .chain(),
            )
            .add_systems(EguiPrimaryContextPass, (labels, offer));
    }
}

/// The shop the driven car is in, if any (its place in `Shops::list`).
#[derive(Resource, Default)]
pub struct AtShop {
    pub shop: Option<usize>,
    /// The car just came into it (until its window is shown).
    came_in: bool,
    /// The car was in a shop's scene last frame (`Away`): when it comes out, it's out of
    /// the shop, back at its marker with the prompt.
    was_away: bool,
    /// The trunk and parts screens open over the shop's window, if any (see `trunk`).
    pub stash: Vec<crate::trunk::Screen>,
    /// What the server said putting us here (`ToClient::Carless`), shown at the top of
    /// the shop's window until we leave.
    pub said: Option<String>,
    /// The server put us here: straight into the shop's scene, if it has one (taken by
    /// the scene: the garage park's hall).
    pub straight_in: bool,
}

impl AtShop {
    /// Whether the car just came into a shop that `is` one of some kind (once): a shop with a
    /// scene goes straight into it.
    pub fn door(&mut self, shops: &Shops, is: impl Fn(&ShopKind) -> bool) -> bool {
        let here = self.shop.and_then(|i| shops.list.get(i));
        here.is_some_and(|placed| is(&placed.shop.kind)) && std::mem::take(&mut self.came_in)
    }

    fn leave(&mut self) {
        self.shop = None;
        self.stash.clear();
        self.said = None;
        self.straight_in = false;
    }
}

/// What the disc the car is stopped on offers, said as "Press Enter to …" at the bottom
/// middle (`offer`): a shop's (set by `arrive`) or an event's (by the events' lobby), each
/// set afresh every frame.
#[derive(Resource, Default)]
pub struct Offer {
    pub shop: Option<String>,
    pub event: Option<String>,
}

/// What tells whether choose was pressed for what a disc offers (`chosen`).
#[derive(SystemParam)]
pub struct DiscChoice<'w> {
    focus: Option<Res<'w, MenuFocus>>,
    keys: Option<Res<'w, ButtonInput<KeyCode>>>,
    map: Option<Res<'w, MapView>>,
    wheel: Option<Res<'w, WheelInput>>,
    config: Option<Res<'w, WheelConfig>>,
}

impl DiscChoice<'_> {
    /// Whether going in was just pressed for what a disc offers: "Go into shop or event"
    /// (driving's, `Action::GoIn`; Enter by default), or the menus' choose where its input
    /// does nothing in driving (a pad's A, the wheel's bound choose, in `input`; the
    /// keyboard's Enter, so a profile from before the action still goes in). Not while a
    /// menu or the map has it.
    pub fn chosen(&self, input: Option<&MenuInput>) -> bool {
        let busy = self.focus.as_ref().is_some_and(|focus| focus.active)
            || self.map.as_ref().is_some_and(|map| map.open);
        let enter_free = self.config.as_ref().is_none_or(|config| {
            !(config.profile()).drives_with("", Input::Key(KeyCode::Enter), false)
        });
        !busy
            && (self.wheel.as_ref().is_some_and(|wheel| wheel.go_in)
                || input.is_some_and(|input| input.confirm)
                || (enter_free
                    && (self.keys.as_ref()).is_some_and(|keys| keys.just_pressed(KeyCode::Enter))))
    }
}

/// Stopped on a marker, going in (`DiscChoice::chosen`: Enter by default) goes into its
/// shop (with the parking brake pulled); back or moving off it, leaving. A car stopped on
/// a marker, or in a shop, is a ghost (see `WantsGhost`), so several can use a shop at
/// once.
#[allow(clippy::too_many_arguments)]
pub fn arrive(
    shops: Res<Shops>,
    (mut at, mut offer): (ResMut<AtShop>, ResMut<Offer>),
    mut ghost: ResMut<WantsGhost>,
    cars: Query<&Car>,
    (mut input, choice): (ResMut<MenuInput>, DiscChoice),
    away: Res<Away>,
    connection: Option<ResMut<Connection>>,
    spectating: Option<Res<Spectating>>,
    mut presses: Option<ResMut<crate::car::Presses>>,
) {
    offer.shop = None;
    // Stopped at a shop, the parking brake goes on (asked for in the input: the server's
    // car does it too).
    let mut park = || {
        if let Some(presses) = presses.as_deref_mut() {
            presses.counters.press(crate::car::Button::Park);
        }
    };
    // Out of a shop's scene: out of the shop, back to the prompt.
    let was_away = std::mem::replace(&mut at.was_away, away.0);
    if was_away && !away.0 && at.shop.is_some() {
        at.leave();
    }
    if away.0 && at.shop.is_some() {
        // In a shop's scene: the car stays in the shop (a ghost) until it comes out.
        ghost.0 = true;
        return;
    }
    ghost.0 = false;
    let Ok(car) = cars.single() else {
        // Without a car, in the garage park's hall (`park`) until
        // one's driven out.
        if let Some(mut connection) = connection
            && let Some(garage) = connection.carless
            && at.shop != Some(usize::from(garage))
            && shops.list.len() > usize::from(garage)
        {
            let said = connection.carless_said.take();
            at.leave();
            at.shop = Some(usize::from(garage));
            at.came_in = true;
            at.said = said.filter(|said| !said.is_empty());
            at.straight_in = true;
        }
        // (Else no car for a frame while one built anew takes its place: still in the
        // shop. Gone from the server, the shops go, and `place` lets go of the shop.)
        return;
    };
    // (While the server has the car, its markers offer nothing.)
    if spectating.as_ref().is_some_and(|s| s.0.is_some()) && at.shop.is_none() {
        return;
    }
    let p = car.body.position.xz();
    let near = |i: Option<usize>| {
        i.and_then(|i| shops.list.get(i))
            .is_some_and(|placed| placed.marker.distance(p) < LEAVE)
    };
    if !near(at.shop) {
        at.stash.clear();
    }
    if !at.stash.is_empty() && input.take_back() {
        // Back a screen in the trunk and parts.
        at.stash.pop();
    } else if at.shop.is_some() && (!near(at.shop) || input.take_back()) {
        at.leave();
    }
    let stopped = car.body.velocity.length() < MARKER_STOPPED;
    let on = (shops.list.iter()).position(|placed| placed.marker.distance(p) < MARKER_RADIUS);
    if at.shop.is_none() && stopped && on.is_some() {
        let placed = on.and_then(|i| shops.list.get(i));
        if choice.chosen(Some(&input)) {
            at.shop = on;
            at.came_in = placed.is_some();
            park();
        } else if let Some(placed) = placed {
            let shop = &placed.shop;
            offer.shop = Some(format!("go into {} ({})", shop.name, shop.kind.title()));
        }
    }
    ghost.0 = at.shop.is_some() || (stopped && on.is_some());
}

/// The window of the shop the car is in, if it's of `kind`: `contents` (told whether the
/// car just came in), then the trunk and parts where it keeps parts (back leaves): the
/// shops without a scene
/// (the dealers; a shop with one goes straight into it, `AtShop::door`). Returns whether
/// it's shown.
pub fn shop_window(
    ctx: &egui::Context,
    shops: &Shops,
    at: &mut AtShop,
    kind: ShopKind,
    contents: impl FnOnce(&mut egui::Ui, bool),
) -> bool {
    let Some(placed) = at.shop.and_then(|i| shops.list.get(i)) else {
        return false;
    };
    if placed.shop.kind != kind {
        return false;
    }
    if !at.stash.is_empty() {
        // The trunk and parts screens are up in its place.
        return true;
    }
    let came_in = std::mem::take(&mut at.came_in);
    let title = format!("{} ({})", placed.shop.name, kind.title());
    let keeps_parts = kind.keeps_parts();
    let mut stash = false;
    Panel::new("shop", &title)
        .place(Place::Right)
        .width(420.0)
        .back(Some("Leave"))
        .show(ctx, |ui| {
            if let Some(said) = &at.said {
                kit::section(ui, said);
            }
            wallet(ui, shops);
            contents(ui, came_in);
            ui.add_space(4.0);
            if keeps_parts && kit::submenu(ui, crate::trunk::Screen::List.title()).clicked() {
                stash = true;
            }
        });
    if stash {
        at.stash.push(crate::trunk::Screen::List);
    }
    true
}

/// "Press Enter to …" while stopped on a disc (`Offer`), at the bottom middle, the button
/// named for the device in use.
fn offer(
    mut contexts: EguiContexts,
    offer: Res<Offer>,
    input: Res<MenuInput>,
    config: Res<WheelConfig>,
) -> Result {
    let Some(what) = offer.shop.as_ref().or(offer.event.as_ref()) else {
        return Ok(());
    };
    // "Go into shop or event"'s key or button for the device in use, else the menus'
    // choose (which goes in where it does nothing in driving, `DiscChoice::chosen`).
    let profile = config.profile();
    let keyboard = matches!(input.device, Device::Keyboard | Device::Mouse);
    let bound = (profile.bindings_of(Action::GoIn))
        .find(|binding| matches!(binding.input, Input::Key(_)) == keyboard)
        .map(|binding| binding.label());
    let button = bound.unwrap_or_else(|| match input.device {
        Device::Keyboard | Device::Mouse => "Enter".to_string(),
        Device::Pad => "A".to_string(),
        Device::Wheel => (profile.labels(Action::Menu(Nav::Confirm)))
            .into_iter()
            .next()
            .unwrap_or_else(|| "choose".into()),
    });
    let key = egui::TextFormat::simple(FontId::proportional(20.0), ACCENT);
    let text = egui::TextFormat::simple(FontId::proportional(20.0), Color32::WHITE);
    let mut job = egui::text::LayoutJob::default();
    job.append("Press ", 0.0, text.clone());
    job.append(&button, 0.0, key);
    job.append(&format!(" to {what}"), 0.0, text);
    egui::Area::new(egui::Id::new("shop offer"))
        .anchor(Align2::CENTER_BOTTOM, egui::vec2(0.0, -150.0))
        .interactable(false)
        .show(contexts.ctx_mut()?, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_premultiplied(10, 12, 16, 210))
                .corner_radius(8.0)
                .inner_margin(12.0)
                .show(ui, |ui| ui.label(job));
        });
    Ok(())
}

/// The row every shop's window has: what's in the wallet.
fn wallet(ui: &mut egui::Ui, shops: &Shops) {
    kit::info(ui, "In your wallet", &crate::trade::euros(shops.money));
}

/// Whether the shop the car is in keeps parts (`ShopKind::keeps_parts`): only then does
/// its window have the trunk and parts.
fn keeps_parts_here(shops: &Shops, at: &AtShop) -> bool {
    (at.shop.and_then(|i| shops.list.get(i))).is_some_and(|placed| placed.shop.kind.keeps_parts())
}

/// The rows at the end of every shop scene's window: what's in the wallet, and the trunk
/// and parts where the shop keeps parts (whose screens then take the window's place:
/// `AtShop::stash`).
pub fn scene_rows(ui: &mut egui::Ui, shops: &Shops, at: &mut AtShop) {
    ui.add_space(4.0);
    wallet(ui, shops);
    if keeps_parts_here(shops, at) && kit::submenu(ui, crate::trunk::Screen::List.title()).clicked()
    {
        at.stash.push(crate::trunk::Screen::List);
    }
}

/// A shop scene's window: `panel` on the right with `rows`, then `scene_rows`. Not while
/// the trunk's screens are up in its place (`AtShop::stash`): false then, nothing drawn.
pub fn scene_window(
    ctx: &egui::Context,
    shops: &Shops,
    at: &mut AtShop,
    panel: Panel,
    rows: impl FnOnce(&mut egui::Ui),
) -> bool {
    if !at.stash.is_empty() {
        return false;
    }
    panel.place(Place::Right).show(ctx, |ui| {
        rows(ui);
        scene_rows(ui, shops, at);
    });
    true
}

/// "Back" while in a shop's scene (the pump, a lift, the booth, the showroom, the dyno's
/// room): the scene's window takes it (`take`) and leaves, out of the shop. With the trunk
/// and parts open over it, back goes back a screen there instead.
#[derive(Resource, Default)]
pub struct SceneBack(bool);

impl SceneBack {
    pub fn take(&mut self) -> bool {
        std::mem::take(&mut self.0)
    }
}

pub(crate) fn scene_back(
    mut at: ResMut<AtShop>,
    away: Res<Away>,
    mut input: ResMut<MenuInput>,
    mut back: ResMut<SceneBack>,
) {
    back.0 = away.0 && at.shop.is_some() && input.take_back() && at.stash.pop().is_none();
}

/// A shop sets our car (`car`) as `setup` has it, the same parts set otherwise (knobs,
/// paint, the ECU's tune): shown on the car at once, a preview, and asked of the server
/// (`Connection::set`), whose car it is once that's answered, taken or not (a refusal's
/// reason is `Connection::refusal`). Nothing happens if no setting differs.
pub fn set(car: &mut Car, setup: CarSetup, connection: &mut Connection) {
    let mut works = crate::fitting::settings(&car.setup.car, &setup.car);
    let ecu = &setup.engine.build.ecu;
    if *ecu != car.setup.engine.build.ecu {
        works.push(crate::fitting::Work::Tune(Box::new(ecu.clone())));
    }
    if works.is_empty() {
        return;
    }
    *car = car.rebuilt(setup);
    connection.refused = None;
    connection.set(works);
}

/// Puts the server's shops on the map (and the map, M) when they come, exactly where the
/// server says, and takes them off when we leave. A marker set down where its ground
/// wasn't here (a streamed map's) is set down again once the ground under it is
/// (`Terrain::resident`, looked at when groups came or went: `Terrain::revision`); only
/// it: putting every shop again on every batch of groups took the frame some 400 ms.
#[allow(clippy::too_many_arguments)]
pub(crate) fn place(
    mut commands: Commands,
    connection: Option<Res<Connection>>,
    (mut shops, mut at): (ResMut<Shops>, ResMut<AtShop>),
    markers: Query<Entity, With<Marker>>,
    terrain: Res<Terrain>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    (mut marks, mut legend): (ResMut<MapMarks>, ResMut<MapLegend>),
    mut missed: Local<Missed>,
) {
    // None in an event's round under way: it's in a world of its own.
    let wanted: &[Shop] = match connection.as_deref() {
        Some(c) if matches!(c.status, Status::Joined { .. }) && !c.in_private_round() => &c.shops,
        _ => &[],
    };
    let money = connection.as_deref().map_or(0, |c| c.owned.money);
    if shops.money != money {
        shops.money = money;
    }
    let current = shops.list.iter().map(|placed| &placed.shop);
    let changed = !current.eq(wanted.iter());
    if !changed {
        let list = &shops.list;
        let assets = (&mut *meshes, &mut *materials);
        missed.again::<Marker>(&mut commands, &terrain, assets, |i| {
            (list[i].marker, list[i].shop.kind.color())
        });
        return;
    }
    *at = AtShop::default();
    let assets = (&mut *meshes, &mut *materials);
    let points = wanted.iter().map(|shop| (shop.at, shop.kind.color()));
    missed.respawn(&mut commands, &markers, &terrain, assets, points);
    shops.list = (wanted.iter())
        .map(|shop| Placed {
            shop: shop.clone(),
            marker: shop.at,
        })
        .collect();
    // On the map: each shop in its kind's colour, and a legend of the kinds there are; the
    // names only zoomed in, or they'd crowd the whole map.
    let shop_marks = (shops.list.iter())
        .map(|placed| MapMark {
            at: placed.marker,
            color: placed.shop.kind.color(),
            label: placed.shop.name.clone(),
            label_below: MAP_NAMES_BELOW,
            radius: crate::map::MARK_RADIUS,
        })
        .collect();
    marks.0.insert("shops", shop_marks);
    let mut kinds: Vec<([u8; 3], String)> = Vec::new();
    for placed in &shops.list {
        let kind = &placed.shop.kind;
        if !kinds.iter().any(|(_, title)| title == kind.title()) {
            kinds.push((kind.color(), kind.title().to_string()));
        }
    }
    legend.0.insert("shops", kinds);
}

/// A marker of `color` on the ground at `at` (also the events').
/// The markers set down where their ground wasn't here (a streamed map's), by their
/// place in the list, and the map's revision they were last tried at: each set down again
/// once the ground under it is (shops' and events' alike).
#[derive(Default)]
pub struct Missed {
    markers: Vec<(usize, Entity)>,
    tried_at: u64,
}

impl Missed {
    /// Forgets them (all markers about to be set down anew), at the map's `revision`.
    pub fn clear(&mut self, revision: u64) {
        self.markers.clear();
        self.tried_at = revision;
    }

    /// Spawns list entry `i`'s marker at `at` in `color` (`spawn_marker`), noting it if its
    /// ground wasn't here.
    pub fn spawn(
        &mut self,
        commands: &mut Commands,
        terrain: &Terrain,
        (meshes, materials): (&mut Assets<Mesh>, &mut Assets<StandardMaterial>),
        i: usize,
        (at, color): (Vec2, [u8; 3]),
    ) -> Entity {
        let (entity, missed) = crate::terrain::watch_missing(|| {
            spawn_marker(commands, meshes, materials, terrain, at, color)
        });
        if missed {
            self.markers.push((i, entity));
        }
        entity
    }

    /// Every marker set down anew: the old ones (`markers`) despawned, then one with
    /// `Marker` (`T`) per entry of `list` (its point and colour), noted as at the map's
    /// revision.
    pub fn respawn<T: Component + Default>(
        &mut self,
        commands: &mut Commands,
        markers: &Query<Entity, With<T>>,
        terrain: &Terrain,
        (meshes, materials): (&mut Assets<Mesh>, &mut Assets<StandardMaterial>),
        list: impl Iterator<Item = (Vec2, [u8; 3])>,
    ) {
        for marker in markers {
            commands.entity(marker).despawn();
        }
        self.clear(terrain.revision());
        for (i, entry) in list.enumerate() {
            let entity = self.spawn(commands, terrain, (meshes, materials), i, entry);
            commands.entity(entity).insert(T::default());
        }
    }

    /// When groups came or went since they were last tried: the markers whose ground is
    /// here now despawned and spawned again where they were (`entry` gives entry `i`'s
    /// point and colour), with `Marker` (`T`) on them; those still missing kept.
    pub fn again<T: Component + Default>(
        &mut self,
        commands: &mut Commands,
        terrain: &Terrain,
        (meshes, materials): (&mut Assets<Mesh>, &mut Assets<StandardMaterial>),
        entry: impl Fn(usize) -> (Vec2, [u8; 3]),
    ) {
        if self.markers.is_empty() || self.tried_at == terrain.revision() {
            return;
        }
        self.tried_at = terrain.revision();
        for (i, entity) in std::mem::take(&mut self.markers) {
            let (at, color) = entry(i);
            if !terrain.resident(at.x, at.y) {
                self.markers.push((i, entity));
                continue;
            }
            commands.entity(entity).try_despawn();
            let entity = self.spawn(commands, terrain, (meshes, materials), i, (at, color));
            commands.entity(entity).insert(T::default());
        }
    }
}

pub fn spawn_marker(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    terrain: &Terrain,
    at: Vec2,
    [r, g, b]: [u8; 3],
) -> Entity {
    let color = Color::srgb_u8(r, g, b);
    let mut glow = |alpha: f32| {
        materials.add(StandardMaterial {
            base_color: color.with_alpha(alpha),
            emissive: color.to_linear() * 2.0,
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        })
    };
    let (disc, beam) = (glow(0.45), glow(0.18));
    let ground = terrain.sample(at.x, at.y).0;
    commands
        .spawn((
            Transform::from_xyz(at.x, ground, at.y),
            Visibility::default(),
        ))
        .with_children(|parent| {
            parent.spawn((
                Mesh3d(meshes.add(Cylinder::new(MARKER_RADIUS, 0.05))),
                MeshMaterial3d(disc),
                Transform::from_xyz(0.0, 0.12, 0.0),
                NotShadowCaster,
            ));
            parent.spawn((
                Mesh3d(meshes.add(Cylinder::new(0.35, BEAM))),
                MeshMaterial3d(beam),
                Transform::from_xyz(0.0, BEAM / 2.0, 0.0),
                NotShadowCaster,
            ));
        })
        .id()
}

/// The shops' names above their markers, when they're near and in view.
fn labels(
    mut contexts: EguiContexts,
    shops: Res<Shops>,
    terrain: Res<Terrain>,
    cameras: Query<(&Camera, &GlobalTransform, &RenderLayers), With<ChaseCamera>>,
) -> Result {
    if shops.list.is_empty() {
        return Ok(());
    }
    let labels = (shops.list.iter()).map(|placed| {
        let kind = &placed.shop.kind;
        (
            placed.marker,
            &*placed.shop.name,
            kind.title(),
            kind.color(),
        )
    });
    float_labels(&mut contexts, &cameras, &terrain, labels)
}

/// The `labels` (each as `float_label` takes it) floating over their markers, painted
/// the farthest first.
pub fn float_labels<'a>(
    contexts: &mut EguiContexts,
    cameras: &Query<(&Camera, &GlobalTransform, &RenderLayers), With<ChaseCamera>>,
    terrain: &Terrain,
    labels: impl Iterator<Item = (Vec2, &'a str, &'a str, [u8; 3])>,
) -> Result {
    let Ok((camera, view, layers)) = cameras.single() else {
        return Ok(());
    };
    // (Not over a quick travel's clouds, where the ground isn't drawn.)
    if !layers.intersects(&RenderLayers::layer(0)) {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let painter = ctx.layer_painter(egui::LayerId::background());
    let eye = view.translation().xz();
    let mut list: Vec<_> = labels.collect();
    list.sort_by(|a, b| {
        let away = |label: &(Vec2, &str, &str, [u8; 3])| label.0.distance_squared(eye);
        away(b).total_cmp(&away(a))
    });
    for label in list {
        float_label(&painter, (camera, view), terrain, label);
    }
    Ok(())
}

/// A marker's name and what it is, floating up its beam (at `at`, in `color`) when it's
/// in view within `LABEL_RANGE` (also the events'): the farther, the higher up the beam
/// (`label_height`); kept below the window's top edge. Paint the farthest first, so the
/// nearest is on top where they overlap.
pub fn float_label(
    painter: &egui::Painter,
    (camera, view): (&Camera, &GlobalTransform),
    terrain: &Terrain,
    (at, name, title, [r, g, b]): (Vec2, &str, &str, [u8; 3]),
) {
    // (Farther than that across already: no need to sample the ground.)
    if view.translation().xz().distance(at) > LABEL_RANGE {
        return;
    }
    let ground = terrain.sample(at.x, at.y).0;
    let distance = view.translation().distance(Vec3::new(at.x, ground, at.y));
    if distance > LABEL_RANGE {
        return;
    }
    let top = Vec3::new(at.x, ground + label_height(distance), at.y);
    let Ok(screen) = camera.world_to_viewport(view, top) else {
        return;
    };
    let text = format!("{name}\n{title}  {distance:.0} m");
    let galley = painter.layout_no_wrap(text, FontId::proportional(14.0), Color32::WHITE);
    let mut point = crate::menu::to_points(painter.ctx(), screen);
    point.y = point.y.max(galley.size().y + 14.0);
    let rect = Align2::CENTER_BOTTOM
        .anchor_size(point, galley.size())
        .expand(5.0);
    painter.rect_filled(rect, 4.0, Color32::from_black_alpha(210));
    painter.rect_stroke(
        rect,
        4.0,
        egui::Stroke::new(1.5, Color32::from_rgb(r, g, b)),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.min + egui::vec2(5.0, 5.0), galley, Color32::WHITE);
}

/// How high over the ground a marker's name floats (m), seen from `distance` (m) away.
fn label_height(distance: f32) -> f32 {
    (LABEL_LIFT + LABEL_CLIMB * distance).min(BEAM)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_reads() {
        let shops = listed();
        for kind in ShopKind::all(&crate::catalogue::builtin()) {
            assert!(shops.iter().any(|shop| shop.kind == kind), "no {kind:?}");
        }
    }

    #[test]
    fn a_wrong_line_says_where() {
        let parse = |text: &str| parse(text, &crate::catalogue::builtin());
        assert_eq!(
            parse("gas 1 2 90 Pumps\n# a comment\n\nbakery 3 4 0 Bread").unwrap_err(),
            "line 4: bakery isn't a kind of shop (showroom, alignment, paint, gas, dyno, garage, \
             used, usedcars, market, car, chassis, engine, fabrication, tire, \
             tuning)"
        );
        assert_eq!(
            parse("gas 1 2 90 Pumps\n\ngas 1 2 Pumps").unwrap_err(),
            "line 3: needs the heading (compass degrees) after x and z: gas 1 2 Pumps"
        );
        assert_eq!(
            parse("gas 1 x 90 Pumps").unwrap_err(),
            "line 1: needs x and z (m) after the kind: gas 1 x 90 Pumps"
        );
        assert_eq!(
            parse("# Pumps\ngas 1 2 90").unwrap_err(),
            "line 2: needs a name after the heading: gas 1 2 90"
        );
        assert!(parse("gas 1 2 inf Pumps").is_err());
        assert!(parse("gas 1 Pumps").is_err());
        assert!(parse("gas 1 2").is_err());
        let shops =
            parse("dyno -2601.5 -3784 -20.5  Rollenprüfstand  Süd # under the shop").unwrap();
        assert_eq!(
            shops,
            [Shop {
                kind: ShopKind::Dyno,
                name: "Rollenprüfstand Süd".into(),
                at: Vec2::new(-2601.5, -3784.0),
                heading: 339.5,
                sells: Vec::new(),
            }]
        );
        // The heading is the gizmos': 90 is east (+x), a yaw turning the car's forward
        // (-z) to +x.
        let east = Quat::from_rotation_y(yaw_of(90.0)) * Vec3::NEG_Z;
        assert!(east.abs_diff_eq(Vec3::X, 1e-6), "{east}");
        let shops = parse("tire 1 2 0 Rubber\n  sells rim.* tire.street\nsells tire.race").unwrap();
        assert!(shops[0].sells("rim.steel") && shops[0].sells("tire.race"));
        assert!(!shops[0].sells("tire.sport"));
        let shops = parse("engine 1 2 0 Pistons\n  sells *-series.head.* k*.b*1").unwrap();
        for id in ["b-series.head.b16", "kab.b.1"] {
            assert!(shops[0].sells(id), "{id}");
        }
        for id in [
            "b-series.head-gasket.stock",
            "b-series.pistons.b16",
            "k.b",
            "k.1",
        ] {
            assert!(!shops[0].sells(id), "{id}");
        }
        assert!(parse("sells rim.*").is_err());
    }

    #[test]
    fn what_the_shops_sell_is_in_the_catalogue() {
        let catalogue = crate::catalogue::builtin();
        let ids: Vec<&str> = (catalogue.defs.iter())
            .filter(|def| !def.absent && !def.made())
            .map(|def| def.id.as_str())
            .chain(catalogue.trims.iter().map(|trim| trim.id.as_str()))
            .chain(catalogue.assemblies.iter().map(|a| a.id.as_str()))
            .collect();
        let fuels: Vec<&str> = (crate::gas::GRADES.iter())
            .filter_map(|sold| sold.id)
            .collect();
        let mut stations = [0, 0];
        for shop in listed() {
            // A gas station's are the fuels not every one has.
            if shop.kind == ShopKind::Gas {
                stations[usize::from(!shop.sells.is_empty())] += 1;
                let fuels = |sold: &String| fuels.contains(&sold.as_str());
                assert!(shop.sells.iter().all(fuels), "{}", shop.name);
                continue;
            }
            assert_eq!(
                shop.sells.is_empty(),
                !matches!(
                    shop.kind,
                    ShopKind::Showroom | ShopKind::Parts(_) | ShopKind::Used | ShopKind::UsedCars
                ),
                "{}",
                shop.name
            );
            for pattern in &shop.sells {
                let one = Shop {
                    sells: vec![pattern.clone()],
                    ..shop.clone()
                };
                assert!(
                    ids.iter().any(|id| one.sells(id)),
                    "{} sells {pattern}: nothing has that id",
                    shop.name
                );
            }
        }
        assert!(stations[0] > 0 && stations[1] > 0, "{stations:?}");
    }

    /// Every marker of the repo's list is on a paved road for cars, inside the edge's
    /// barricades, and its heading runs along the road (either way).
    #[test]
    fn every_shop_is_by_a_road() {
        let terrain = Terrain::baked();
        let mut markers: Vec<(Vec2, String)> = Vec::new();
        for shop in listed() {
            let marker = shop.at;
            let (on, along, width) = terrain.paved_road_near(marker).unwrap();
            assert!(
                marker.distance(on) < width / 2.0,
                "{} is {:.1} m from a paved road's middle",
                shop.name,
                marker.distance(on)
            );
            assert!(
                terrain.set_down_inside(marker),
                "{} is past the barricades",
                shop.name
            );
            let facing = Vec2::new(
                shop.heading.to_radians().sin(),
                -shop.heading.to_radians().cos(),
            );
            assert!(
                facing.dot(along).abs() > 0.9,
                "{} faces across its road",
                shop.name
            );
            // Never on another's marker.
            for (other, name) in &markers {
                assert!(
                    other.distance(marker) > 4.0 * MARKER_RADIUS,
                    "{} and {name} share a marker",
                    shop.name
                );
            }
            markers.push((marker, shop.name));
        }
    }

    /// Tuning shops only sell: every part and whole engine a Gerach tuning shop sells goes
    /// into a slot that a kind of shop Gerach has fits (car workshops the workshop's slots,
    /// the engine shop the engine's, the chassis shop welded ones, tire shops wheels).
    #[test]
    fn what_tuning_shops_sell_is_fitted_somewhere() {
        let catalogue = crate::catalogue::builtin();
        let list = listed();
        let fitters: Vec<ShopKind> = (list.iter())
            .map(|shop| shop.kind.clone())
            .filter(|kind| kind.parts().is_some() && !kind.only_sells())
            .collect();
        let fitted = |def: &crate::items::PartDef| {
            (catalogue.defs.iter()).any(|holder| {
                (holder.slots.iter()).any(|slot| {
                    slot.takes(def)
                        && (fitters.iter()).any(|kind| crate::fitting::fits_into(kind, slot))
                })
            })
        };
        let mut nowhere = Vec::new();
        for shop in list.iter().filter(|shop| shop.kind.only_sells()) {
            for def in catalogue.defs.iter().filter(|def| shop.sells(&def.id)) {
                if !def.absent && !def.made() && !fitted(def) {
                    nowhere.push(format!("{}: {}", shop.name, def.id));
                }
            }
            for assembly in catalogue.assemblies.iter().filter(|a| shop.sells(&a.id)) {
                if !fitted(assembly.item.def(&catalogue)) {
                    nowhere.push(format!("{}: {}", shop.name, assembly.id));
                }
            }
        }
        assert!(nowhere.is_empty(), "fitted nowhere in Gerach: {nowhere:#?}");
    }

    /// Every part, assembly and trim of the catalogue is sold new somewhere in Gerach, at
    /// a shop of each kind whose category it is in. The categories, from the catalogue: a
    /// showroom's and a used car dealer's every trim; a tire shop's rims and tires; a car
    /// workshop's every part a workshop fits that a stock car has, every instrument cluster
    /// (those no trim has any more too) and the factory engines;
    /// a tuning shop's every other part a workshop fits (sensors, gauges, gadgets), and the
    /// stock ones its work takes (engines and mounts for swaps, exhaust manifolds, the
    /// engine's and exhaust's bolt-ons, anti-roll bars, the limited slips, the K's
    /// close-ratio gearbox); an engine shop's long blocks, heads and what's inside them; a
    /// chassis shop's what's welded in. A shop may sell less
    /// than its category (each sells a pick), but a part added to the catalogue goes into
    /// a shop of each of its kinds.
    #[test]
    fn gerach_sells_every_category_whole() {
        use crate::items::{Does, Item, Kind, PartDef};
        use crate::physics::drivetrain::Slip;
        const TUNING_STOCK: &[&str] = &["gearbox.k-6-speed-close-ratio-transverse"];
        let catalogue = crate::catalogue::builtin();
        fn walk(catalogue: &crate::catalogue::Catalogue, item: &Item, ids: &mut Vec<String>) {
            ids.push(catalogue.defs[item.def].id.clone());
            for child in item.slots.iter().flatten() {
                walk(catalogue, child, ids);
            }
        }
        let mut stock_ids = Vec::new();
        for trim in &catalogue.trims {
            walk(&catalogue, &trim.car, &mut stock_ids);
        }
        // Whether a shop called `word` fits it.
        let fits = |def: &PartDef, word: &str| {
            let shop = ShopKind::named(word);
            (catalogue.defs.iter()).any(|holder| {
                (holder.slots.iter()).any(|s| s.takes(def) && crate::fitting::fits_into(&shop, s))
            })
        };
        let workshop = |def: &PartDef| fits(def, "car") && def.kind != Kind::LongBlock;
        let stock = |def: &PartDef| {
            workshop(def) && (stock_ids.contains(&def.id) || def.kind == Kind::Cluster)
        };
        let tuning_stock = |def: &PartDef| {
            matches!(
                def.kind,
                Kind::EngineMounts | Kind::Manifold | Kind::Turbo | Kind::AntiRollBar
            ) || matches!(def.kind, Kind::EnginePart(_)) && !fits(def, "engine")
                || matches!(def.does, Does::Differential(slip) if slip != Slip::Open)
                || TUNING_STOCK.contains(&def.id.as_str())
        };
        // Whether a shop of `kind` is to sell `def` (None: it sells no parts).
        let part = |kind: &ShopKind, def: &PartDef| match kind.word() {
            "car" => Some(stock(def)),
            "tuning" => Some(workshop(def) && (!stock(def) || tuning_stock(def))),
            "tire" => Some(matches!(def.kind, Kind::Rim | Kind::Tire)),
            "engine" => Some(
                matches!(def.kind, Kind::LongBlock | Kind::Head)
                    || matches!(def.kind, Kind::EnginePart(_)) && !fits(def, "car"),
            ),
            "chassis" => Some(fits(def, "chassis")),
            "used" => Some(true),
            _ => None,
        };
        let list = listed();
        let sells = |kind: &ShopKind, id: &str| {
            (list.iter()).any(|shop| shop.kind == *kind && shop.sells(id))
        };
        let kinds: Vec<ShopKind> = ShopKind::all(&catalogue)
            .filter(|kind| *kind != ShopKind::Used)
            .collect();
        let mut missing = Vec::new();
        let mut nowhere = Vec::new();
        for def in catalogue
            .defs
            .iter()
            .filter(|def| !def.absent && !def.made())
        {
            if def.kind == Kind::Chassis {
                continue;
            }
            let mut sold = false;
            for kind in &kinds {
                if part(kind, def) == Some(true) {
                    sold = true;
                    if !sells(kind, &def.id) {
                        missing.push(format!("{} {}", kind.word(), def.id));
                    }
                }
            }
            if !sold {
                nowhere.push(def.id.as_str());
            }
        }
        for assembly in &catalogue.assemblies {
            for kind in &["car", "tuning"].map(ShopKind::named) {
                if !sells(kind, &assembly.id) {
                    missing.push(format!("{} {}", kind.word(), assembly.id));
                }
            }
        }
        for trim in &catalogue.trims {
            for kind in &[ShopKind::Showroom, ShopKind::UsedCars] {
                if !sells(kind, &trim.id) {
                    missing.push(format!("{} {}", kind.word(), trim.id));
                }
            }
        }
        assert!(missing.is_empty(), "no Gerach shop sells {missing:#?}");
        // A wheel is put together from a rim and a tire at the tire shop, never sold whole.
        assert_eq!(nowhere, ["wheel"]);
    }
}
