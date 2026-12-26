//! The driver's place, set from the seat: how the seat is moved within what it and its mounts
//! allow (`Chair`), how the mirrors are tilted from where they aim by themselves
//! (`mirror_tilt`), and the window that does both over the driver's view (`AdjustPlugin`, "Seat
//! and mirrors" in the central menu).
//!
//! They're knobs of the parts, so they're saved with them and go with a part to another car: the
//! seat's own (on a bracket, the seat's on it), a door mirror's, the interior mirror's on the car
//! itself. The game asks (`ToServer::Adjust`), the server checks (`refused`), puts it on the car
//! as it drives and says so (`ToClient::Adjusted`, `CarSetup::adjust`). None of it changes how
//! the car drives: a seat's knobs move the eyes, only another seat or bracket moves the driver's
//! mass.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use crate::body::model::MirrorKind;
use crate::camera::ChaseCamera;
use crate::car::{Away, Car};
use crate::catalogue::Catalogue;
use crate::items::{Does, Item, Kind, Knob, Panel, Seat, knob};
use crate::menu::kit::{self, Place, rank};
use crate::menu::nav::{MenuInput, MenuSet};
use crate::net::Connection;

/// How a front seat holds its driver: how much lower than the car's own does, and how far it can
/// be moved back and up (least and most; ahead and down less than 0). All cm.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
#[cfg_attr(any(test, server), serde(deny_unknown_fields))]
pub struct Chair {
    #[cfg_attr(any(test, server), serde(default))]
    pub lower: f32,
    pub travel: [f32; 2],
    pub height: [f32; 2],
}

/// The furthest a seat is moved either way, and held lower (cm).
const FURTHEST: f32 = 15.0;
/// How far a mirror tilts either way from where it aims by itself (degrees), as its adjuster
/// lets it.
pub const MIRROR_TILT: f32 = 8.0;
/// A seat is moved only with the car all but standing, and the window closes over the second (m/s).
pub const STANDS: f32 = 1.0;
const DRIVES: f32 = 14.0;

impl Chair {
    /// Whether these are a seat's figures: it can be where it was made to be.
    pub fn fine(&self) -> bool {
        let range = |[low, high]: [f32; 2]| {
            (-FURTHEST..=0.0).contains(&low) && (0.0..=FURTHEST).contains(&high)
        };
        range(self.travel) && range(self.height) && (-5.0..=FURTHEST).contains(&self.lower)
    }

    pub fn knobs(&self) -> Vec<Knob> {
        vec![
            knob("Seat position", self.travel[0], self.travel[1], 0.0),
            knob("Seat height", self.height[0], self.height[1], 0.0),
        ]
    }
}

/// A mirror's knobs: sideways (to the right) and up (degrees).
pub fn mirror_knobs() -> Vec<Knob> {
    ["Mirror sideways", "Mirror up"]
        .map(|name| knob(name, -MIRROR_TILT, MIRROR_TILT, 0.0))
        .into()
}

/// The driver's seat in `car`: the path of the part whose knobs move it (on a bracket, the seat's on
/// it), and the chairs it's held by, the bracket's first.
fn seat(catalogue: &Catalogue, car: &Item) -> Option<(Vec<u8>, Vec<Chair>)> {
    let slots = &car.def(catalogue).slots;
    let at = slots
        .iter()
        .position(|slot| slot.kind == Kind::Seat(Seat::Front))?;
    let on = car.slots[at].as_ref()?;
    let (mut path, mut chairs) = (vec![at as u8], Vec::new());
    let mut held = Some(on);
    while let Some(part) = held {
        let Does::Seat(chair) = part.def(catalogue).does else {
            return None;
        };
        chairs.push(chair);
        let slots = &part.def(catalogue).slots;
        held = None;
        if let Some(n) = slots
            .iter()
            .position(|slot| slot.kind == Kind::Seat(Seat::Shell))
        {
            path.push(n as u8);
            held = Some(part.slots[n].as_ref()?);
        }
    }
    Some((path, chairs))
}

/// How much lower than the car's own seat the driver's in `car` holds them (m).
pub fn seat_lower(catalogue: &Catalogue, car: &Item) -> f32 {
    let chairs = seat(catalogue, car).map_or_else(Vec::new, |(_, chairs)| chairs);
    chairs.iter().map(|chair| chair.lower).sum::<f32>() / 100.0
}

/// Where the driver's eyes are from where the car's own seat has them (m, in the body's frame): by the
/// seat and how it's set, within what its bracket allows too.
pub fn eyes_moved(catalogue: &Catalogue, car: &Item) -> Vec3 {
    let Some((path, chairs)) = seat(catalogue, car) else {
        return Vec3::ZERO;
    };
    let set = crate::fitting::item_at(car, &path).map_or(&[][..], |part| &part.knobs);
    let [back, up] = [0, 1].map(|n| {
        let least = |chair: &Chair| [chair.travel, chair.height][n];
        (chairs.iter()).fold(set.get(n).copied().unwrap_or(0.0), |at, chair| {
            at.clamp(least(chair)[0], least(chair)[1])
        })
    });
    Vec3::new(0.0, up / 100.0 - seat_lower(catalogue, car), back / 100.0)
}

/// The path of the part of `car` whose knobs from `mirror_knobs` tilt its `kind` of mirror (none: that
/// one isn't fitted). The car itself has the interior one's.
pub fn mirror(catalogue: &Catalogue, car: &Item, kind: MirrorKind) -> Option<Vec<u8>> {
    let side = match kind {
        MirrorKind::Interior => return Some(Vec::new()),
        MirrorKind::Left => 0,
        MirrorKind::Right => 1,
    };
    let of = |item: &Item, kind: Kind, n: usize| {
        (item.def(catalogue).slots.iter())
            .enumerate()
            .filter(|(_, slot)| slot.kind == kind)
            .nth(n)
            .map(|(at, _)| at)
    };
    let glass = Kind::Body(Panel::Mirror);
    // On the shell of a car without doors, else on the door of its side.
    if let Some(at) = of(car, glass, side) {
        return car.slots[at].is_some().then(|| vec![at as u8]);
    }
    let door = of(car, Kind::Body(Panel::Door), side)?;
    let on = car.slots[door].as_ref()?;
    let at = of(on, glass, 0)?;
    on.slots[at].as_ref().map(|_| vec![door as u8, at as u8])
}

/// How far `car`'s mirror `kind` is tilted from where it aims by itself: to the right and up
/// (degrees).
pub fn mirror_tilt(catalogue: &Catalogue, car: &Item, kind: MirrorKind) -> [f32; 2] {
    let knobs = mirror(catalogue, car, kind)
        .and_then(|path| crate::fitting::item_at(car, &path))
        .map(|part| &part.knobs);
    [0, 1].map(|n| knobs.and_then(|knobs| knobs.get(n)).copied().unwrap_or(0.0))
}

/// Why knob `n` of the part at `path` of `car` can't be set to `value` from the driver's seat at
/// `speed` (m/s), if it can't.
#[cfg(any(test, server))]
pub fn refused(
    catalogue: &Catalogue,
    car: &Item,
    (path, n, value): (&[u8], u8, f32),
    speed: f32,
) -> Option<String> {
    let seat = seat(catalogue, car).is_some_and(|(at, _)| at == path);
    let mirror = [MirrorKind::Left, MirrorKind::Right, MirrorKind::Interior]
        .into_iter()
        .any(|kind| mirror(catalogue, car, kind).as_deref() == Some(path));
    if !seat && !mirror {
        return Some("Only the driver's seat and the mirrors are set from the seat".into());
    }
    let part = crate::fitting::item_at(car, path);
    let knob = part.and_then(|part| part.def(catalogue).knobs.get(usize::from(n)));
    if !knob.is_some_and(|knob| (knob.low..=knob.high).contains(&value)) {
        return Some("It doesn't go that far".into());
    }
    if seat && speed > STANDS {
        return Some("Stop the car to move the seat".into());
    }
    None
}

pub struct AdjustPlugin;

impl Plugin for AdjustPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::net::client::Leave,
            crate::net::client::reset::<Adjusting>.in_set(crate::net::client::Leaving::Reset),
        );
        app.init_resource::<Adjusting>()
            .add_systems(Update, back.in_set(MenuSet::Top))
            .add_systems(EguiPrimaryContextPass, window);
    }
}

/// What can be set.
const THINGS: [(&str, Option<MirrorKind>); 4] = [
    ("Seat", None),
    ("Left mirror", Some(MirrorKind::Left)),
    ("Interior mirror", Some(MirrorKind::Interior)),
    ("Right mirror", Some(MirrorKind::Right)),
];

/// How far aside of straight ahead a mirror is still well in the picture (radians).
const IN_VIEW: f32 = 0.45;

/// The least time between two requests as a slider moves (s on `Time<Real>`).
const GAP: f64 = 0.15;

/// The window, and what it holds between frames.
#[derive(Resource, Default)]
pub struct Adjusting {
    open: bool,
    /// The one of `THINGS` being set.
    thing: usize,
    /// Its knobs as set here, until the car has them (shown at once, on our car only by the server's
    /// word).
    draft: Option<(Vec<u8>, [f32; 2])>,
    sent: f64,
    /// Whether the view is still to go into the car.
    sit: bool,
    /// Which way the head is turning, until it's there (radians, left more than 0).
    turning: Option<f32>,
    /// When the refusal last taken note of came.
    refusal: Option<f64>,
}

impl Adjusting {
    /// Opens the window; the view goes into the car.
    pub fn show(&mut self) {
        *self = Self {
            open: true,
            sit: true,
            ..default()
        };
    }
}

fn back(mut input: ResMut<MenuInput>, mut adjusting: ResMut<Adjusting>) {
    if adjusting.open && input.take_back() {
        adjusting.open = false;
    }
}

/// How far the driver turns the head to have a mirror well in the picture (radians, left more than
/// 0): not at all for one that's ahead anyway.
fn turn_to(setup: &crate::car::CarSetup, kind: MirrorKind) -> f32 {
    let body = setup.build.chassis().body.model;
    let Some(model) = crate::body::model::Model::get(body) else {
        return 0.0;
    };
    let dress = crate::items::dress(&setup.build.catalogue, &setup.car);
    let glass = model.mirrors(&dress).into_iter().find(|(k, _)| *k == kind);
    let Some((_, triangles)) = glass else {
        return 0.0;
    };
    let middle =
        triangles.iter().flatten().copied().sum::<Vec3>() / (3 * triangles.len()).max(1) as f32;
    let to = middle - setup.eye - setup.eyes_moved;
    let yaw = crate::maths::atan2(-to.x, -to.z);
    yaw - yaw.clamp(-IN_VIEW, IN_VIEW)
}

/// The knobs of the part at `path` of `car`, as they're set.
fn live(car: &Item, path: &[u8]) -> [f32; 2] {
    let part = crate::fitting::item_at(car, path);
    [0, 1].map(|n| {
        part.and_then(|part| part.knobs.get(n))
            .copied()
            .unwrap_or(0.0)
    })
}

/// Asks for the knobs of `draft` that `car` hasn't got yet.
fn ask(connection: &mut Connection, car: &Item, (path, knobs): &(Vec<u8>, [f32; 2])) {
    let on_car = live(car, path);
    for n in 0..2 {
        if knobs[n] != on_car[n] {
            connection.adjust(path, n as u8, knobs[n]);
        }
    }
}

/// The window, low in the middle over the dash, so the road and the mirrors stay in view.
fn window(
    mut contexts: EguiContexts,
    mut adjusting: ResMut<Adjusting>,
    cars: Query<&Car>,
    mut cameras: Query<&mut ChaseCamera>,
    connection: Option<ResMut<Connection>>,
    away: Res<Away>,
    time: Res<Time<Real>>,
) -> Result {
    if !adjusting.open {
        // (Closed right after a slider moved: its last value is still to be asked for.)
        if let (Some(draft), Some(mut connection), Ok(car)) =
            (adjusting.draft.take(), connection, cars.single())
        {
            ask(&mut connection, &car.setup.car, &draft);
        }
        return Ok(());
    }
    let (Ok(car), Some(mut connection), Ok(mut camera)) =
        (cars.single(), connection, cameras.single_mut())
    else {
        adjusting.open = false;
        return Ok(());
    };
    let speed = car.body.velocity.length();
    if away.0 || speed > DRIVES {
        (adjusting.open, adjusting.draft) = (false, None);
        return Ok(());
    }
    if std::mem::take(&mut adjusting.sit) {
        camera.sit();
    }
    let adjusting = &mut *adjusting;
    if let Some(yaw) = adjusting.turning
        && camera.turn_head(yaw, time.delta_secs())
    {
        adjusting.turning = None;
    }
    let now = time.elapsed_secs_f64();
    let (catalogue, tree) = (&car.setup.build.catalogue, &car.setup.car);
    let path = |thing: usize| match THINGS[thing].1 {
        None => seat(catalogue, tree).map(|(path, _)| path),
        Some(kind) => mirror(catalogue, tree, kind),
    };
    // What the server refused goes back to what the car has.
    let refusal = connection.adjust_refused.clone();
    if let Some((_, at)) = &refusal
        && adjusting.refusal != Some(*at)
    {
        adjusting.refusal = Some(*at);
        adjusting.draft = None;
    }
    let mut reset = false;
    kit::Panel::new("adjust", "Seat and mirrors")
        .place(Place::Low)
        .rank(rank::WINDOW)
        .width(420.0)
        .back(Some("Close"))
        .show(contexts.ctx_mut()?, |ui| {
            let names = THINGS.map(|(name, _)| name);
            if kit::choice(ui, "Set", &mut adjusting.thing, &names).changed() {
                adjusting.draft = None;
                adjusting.turning = Some(match THINGS[adjusting.thing].1 {
                    Some(kind) => turn_to(&car.setup, kind),
                    None => 0.0,
                });
            }
            let Some(path) = path(adjusting.thing) else {
                kit::note(ui, "The car hasn't got one.");
                return;
            };
            let on_car = live(tree, &path);
            let (_, mut knobs) = (adjusting.draft.take())
                .filter(|(at, _)| *at == path)
                .unwrap_or_else(|| (path.clone(), on_car));
            match THINGS[adjusting.thing].1 {
                None => seat_rows(ui, catalogue, tree, &mut knobs, speed),
                Some(_) => {
                    let range = -MIRROR_TILT..=MIRROR_TILT;
                    let shown = |ways: [&'static str; 2]| {
                        move |v: f32| match v {
                            0.0 => "as it aims itself".to_string(),
                            v => format!("{:.1}° {}", v.abs(), ways[usize::from(v > 0.0)]),
                        }
                    };
                    let [side, up] = &mut knobs;
                    kit::slider(
                        ui,
                        "Sideways",
                        side,
                        range.clone(),
                        0.5,
                        shown(["left", "right"]),
                    );
                    kit::slider(ui, "Up and down", up, range, 0.5, shown(["down", "up"]));
                }
            }
            if kit::button(ui, "Reset").clicked() {
                (knobs, reset) = ([0.0; 2], true);
            }
            if let Some((why, _)) = &refusal {
                kit::warning(ui, why);
            }
            if knobs != on_car {
                adjusting.draft = Some((path, knobs));
            }
        });
    if let Some(draft) = &adjusting.draft
        && (reset || now - adjusting.sent >= GAP)
    {
        ask(&mut connection, tree, draft);
        adjusting.sent = now;
    }
    Ok(())
}

fn seat_rows(
    ui: &mut bevy_egui::egui::Ui,
    catalogue: &Catalogue,
    car: &Item,
    knobs: &mut [f32; 2],
    speed: f32,
) {
    let Some((_, chairs)) = seat(catalogue, car) else {
        return;
    };
    // (What the seat and its bracket both allow.)
    let range = |of: fn(&Chair) -> [f32; 2]| {
        let [low, high] = (chairs.iter()).map(of).fold([-FURTHEST, FURTHEST], |a, b| {
            [a[0].max(b[0]), a[1].min(b[1])]
        });
        low..=high
    };
    let shown = |ways: [&'static str; 2]| {
        move |v: f32| match v {
            0.0 => "as made".to_string(),
            v => format!("{:.0} cm {}", v.abs(), ways[usize::from(v > 0.0)]),
        }
    };
    ui.add_enabled_ui(speed <= STANDS, |ui| {
        let [back, up] = knobs;
        let ways = [["ahead", "back"], ["lower", "higher"]];
        kit::slider(
            ui,
            "Fore and aft",
            back,
            range(|c| c.travel),
            1.0,
            shown(ways[0]),
        );
        kit::slider(ui, "Height", up, range(|c| c.height), 1.0, shown(ways[1]));
    });
    if speed > STANDS {
        kit::note(ui, "Stop the car to move the seat.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarSetup;
    use crate::catalogue::{panels::tests::with, trim, with_every_variant};

    fn setup(catalogue: &crate::catalogue::Shared, car: &Item) -> CarSetup {
        CarSetup::looked_at(catalogue, car, &[]).expect("a car")
    }

    /// The factory's seats have their driver's eyes where the car was made for them, and every mirror a
    /// body has is one that can be set.
    #[test]
    fn factory_seats_and_mirrors_are_where_they_were_made_to_be() {
        let catalogue = with_every_variant();
        for trim in &catalogue.trims {
            assert_eq!(eyes_moved(&catalogue, &trim.car), Vec3::ZERO, "{}", trim.id);
            assert_eq!(seat_lower(&catalogue, &trim.car), 0.0, "{}", trim.id);
            let (path, _) = seat(&catalogue, &trim.car).expect("a seat");
            let part = crate::fitting::item_at(&trim.car, &path).unwrap();
            assert_eq!(part.knobs, [0.0; 2], "{}", trim.id);
            for kind in [MirrorKind::Left, MirrorKind::Right, MirrorKind::Interior] {
                let path = mirror(&catalogue, &trim.car, kind).expect("a mirror");
                let part = crate::fitting::item_at(&trim.car, &path).unwrap();
                assert_eq!(part.def(&catalogue).knobs, mirror_knobs(), "{}", trim.id);
                assert_eq!(mirror_tilt(&catalogue, &trim.car, kind), [0.0; 2]);
            }
        }
    }

    /// Whoever sits on the left has the right mirror out of the picture until the head turns; the
    /// others are ahead.
    #[test]
    fn the_head_turns_to_a_mirror_out_of_the_picture() {
        let vireo = CarSetup::named("vireo.2-0");
        assert!((-1.2..-0.3).contains(&turn_to(&vireo, MirrorKind::Right)));
        assert_eq!(turn_to(&vireo, MirrorKind::Interior), 0.0);
        assert!((0.0..0.4).contains(&turn_to(&vireo, MirrorKind::Left)));
    }

    /// A bucket on its low bracket is lighter than the car's own seat, and has its driver, eyes and
    /// weight, as much lower; it goes as far as the bracket lets it, and stays as it was set.
    #[test]
    fn a_bucket_on_a_low_bracket_sits_lower() {
        let catalogue = with_every_variant();
        let stock = &trim(&catalogue, "vireo.2-0").car;
        let bracket = with(&catalogue, stock, "vireo.seat-bracket");
        // A bracket alone holds nobody.
        assert_eq!(seat(&catalogue, &bracket), None);
        let mut car = with(&catalogue, &bracket, "seat.carbon-bucket");
        let (path, chairs) = seat(&catalogue, &car).unwrap();
        assert_eq!((path.len(), chairs.len()), (2, 2));
        let [was, is] = [stock, &car].map(|car| setup(&catalogue, car));
        assert_eq!(is.eye, was.eye + (is.body_offset - was.body_offset));
        assert!((is.eyes_moved.y + 0.05).abs() < 1e-6, "{}", is.eyes_moved);
        // Two seats of 16 kg for two of 4.8 kg.
        let saved = was.sprung_mass - is.sprung_mass;
        assert!((saved - 2.0 * (16.0 - 4.8)).abs() < 0.01, "{saved}");
        let lower = was.driver_at.y - was.body_offset.y - (is.driver_at.y - is.body_offset.y);
        assert!((lower - 0.05).abs() < 1e-6, "{lower}");
        // Set further back than the bracket goes, up by what it does.
        for (n, value) in [(0, 10.0), (1, 3.0)] {
            assert_eq!(refused(&catalogue, &car, (&path, n, value), 0.0), None);
            crate::fitting::set_knob_at(&mut car, &path, n, value);
        }
        let moved = eyes_moved(&catalogue, &car);
        assert!(
            (moved - Vec3::new(0.0, -0.02, 0.08)).length() < 1e-6,
            "{moved}"
        );
        // It's the seat's: the same one in a car with another bracket is set as it was.
        assert_eq!(
            crate::fitting::item_at(&car, &path).unwrap().knobs,
            [10.0, 3.0]
        );
    }

    /// Only the seat and the mirrors are set from the seat, within their range, the seat standing.
    #[test]
    fn the_server_checks_what_is_set_from_the_seat() {
        let catalogue = with_every_variant();
        let car = &trim(&catalogue, "vireo.2-0").car;
        let no = |path: &[u8], n, value, speed| refused(&catalogue, car, (path, n, value), speed);
        let left = mirror(&catalogue, car, MirrorKind::Left).unwrap();
        assert_eq!(no(&left, 1, MIRROR_TILT, 30.0), None);
        assert_eq!(no(&[], 0, -3.0, 0.0), None);
        assert!(no(&left, 1, MIRROR_TILT + 0.1, 0.0).is_some());
        assert!(no(&left, 2, 0.0, 0.0).is_some());
        assert!(no(&left, 0, f32::NAN, 0.0).is_some());
        assert!(no(&left[..1], 0, 0.0, 0.0).is_some());
        assert!(no(&[250, 3, 9], 0, 0.0, 0.0).is_some());
        let (seat, _) = seat(&catalogue, car).unwrap();
        assert_eq!(no(&seat, 0, 5.0, 0.0), None);
        assert!(no(&seat, 0, 5.0, 10.0).is_some());
        assert!(no(&seat, 0, 9.0, 0.0).is_some());
    }
}
