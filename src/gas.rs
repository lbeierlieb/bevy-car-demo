//! The gas stations: the car at a pump under the station's canopy, the filler flap open
//! and the nozzle in, the hose from the pump. The window on the right picks the grade and
//! how much, and pumps at a pump's pace; the pump's display shows the litres ticking up.
//! The server fills the car (see "Server authority" in the notes): the game asks for
//! what the pump lets through and shows the server's tank with what's on its way.
//!
//! The forecourt is high up over the shop (on a meadow of its own, as far as the eye
//! goes); the driven car stays parked on the shop's marker meanwhile (a ghost, its input
//! held like in the dyno's room), and the car at the pump is drawn from its looks, the
//! engine off.

use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId, Stroke};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use crate::camera::ChaseCamera;
use crate::car::{Car, CarSetup};
use crate::menu::kit::{self, Panel};
use crate::physics::engine::suits;
use crate::physics::fuel::{Fuel, Grade};
use crate::scene::{self, Builder, InScene, Orbit, Room, Scene, Stage, Swing};
use crate::shops::{self, AtShop, SceneBack, Shop, ShopKind, Shops};
use crate::terrain::Terrain;

/// A fuel at the pump.
#[derive(Clone, Copy)]
pub struct Sold {
    pub name: &'static str,
    pub fuel: Grade,
    /// What a litre costs (cents; 0: the pump asks nothing).
    pub price: i64,
    /// What stands for it in a station's `sells`; none: every station has it.
    pub id: Option<&'static str>,
    /// The nozzle's grip.
    color: [f32; 3],
}

/// The grades.
pub const GRADES: [Sold; 4] = [
    Sold::petrol("Super 95", 95.0, [0.10, 0.55, 0.20]),
    Sold::petrol("Super Plus 98", 98.0, [0.12, 0.30, 0.80]),
    Sold::petrol("Racing 102", 102.0, [0.85, 0.18, 0.10]),
    Sold {
        name: "E85",
        fuel: Grade {
            octane: 104.0,
            ethanol: 0.85,
        },
        price: 110,
        id: Some("fuel.e85"),
        color: [0.95, 0.68, 0.05],
    },
];

impl Sold {
    const fn petrol(name: &'static str, octane: f32, color: [f32; 3]) -> Self {
        Self {
            name,
            fuel: Grade::petrol(octane),
            price: 0,
            id: None,
            color,
        }
    }

    /// Whether the station `shop` has it.
    pub fn at(&self, shop: &Shop) -> bool {
        self.id.is_none_or(|id| shop.sells(id))
    }

    /// The most of it (L) that `money` (cents) pays for, `owed` cents of a cent's fractions owed.
    pub fn affords(&self, money: i64, owed: f32) -> f32 {
        match self.price {
            0 => f32::MAX,
            price => ((money as f32 - owed) / price as f32).max(0.0),
        }
    }
}

/// How fast a pump fills (L/s): a little quicker than a real one (about 0.7).
const FLOW: f32 = 1.0;
/// How much the pump lets through before the server is asked for it (L), and how long
/// what was asked may stay out of the server's tank before the pump gives up (s).
const ASK: f32 = 0.5;
const NO_ANSWER: f32 = 2.0;
/// How far over the ground at the shop the forecourt is (m).
const ABOVE: f32 = 600.0;
/// The pump island: its width, height and length (m), and the gap between it and the car.
const ISLAND: Vec3 = Vec3::new(1.2, 0.15, 7.5);
const ISLAND_GAP: f32 = 0.6;
/// The pump: across the island, up and along it (m), and how far ahead of the filler.
const PUMP: Vec3 = Vec3::new(0.5, 1.85, 1.05);
const PUMP_AHEAD: f32 = 1.3;
/// The display on the pump's outer face: its size, and how high its middle is over the
/// island (m).
const DISPLAY: Vec2 = Vec2::new(0.66, 0.36);
const DISPLAY_UP: f32 = 1.4;
/// The canopy's underside over the ground (m).
const CANOPY: f32 = 4.8;
/// The lanes between the islands, from island middle to island middle (m).
const LANE: f32 = 5.2;
/// The camera: where it looks (over the island, between the pump and the filler) and from
/// where, how far it may swing round (rad), and how near and far it may zoom.
const LOOK_AT: Vec3 = Vec3::new(-0.6, 1.0, 0.4);
const EYE: Vec3 = Vec3::new(4.0, 0.75, 0.6);
const VIEW_SWING: f32 = 1.5;
const ZOOM: std::ops::RangeInclusive<f32> = 0.3..=1.6;
/// The display's backlit glass and its digits.
const LCD: Color32 = Color32::from_rgb(165, 188, 150);
const LCD_INK: Color32 = Color32::from_rgb(18, 28, 22);

pub struct GasPlugin;

impl Plugin for GasPlugin {
    fn build(&self, app: &mut App) {
        scene::room::<Station>(app)
            .add_systems(
                Update,
                (
                    scene::update::<Station, _>((fill, dress)),
                    tell_server.run_if(resource_exists::<crate::net::Connection>),
                )
                    .chain(),
            )
            .add_systems(
                EguiPrimaryContextPass,
                (shop, (display, window).run_if(scene::inside::<Station>)),
            );
    }
}

/// The forecourt, while the car is at the pump: where it is and the camera, the display,
/// and the pump as set.
#[derive(Resource, Default)]
pub(crate) struct Station {
    scene: Scene,
    /// The display's middle, and its right and up (as seen from in front), in the world.
    display: [Vec3; 3],
    /// The grade (in `GRADES`), as last set (kept between visits), and which this station has.
    grade: usize,
    has: Vec<usize>,
    /// What the car makes of its tank filled up with the grade, and for which grade and how much in
    /// the tank it was worked out (`verdict`).
    verdict: Option<Verdict>,
    /// Pumping (until stopped or full), and how much the pump let through this fill (L).
    pumping: bool,
    pumped: f32,
    /// Of that, what the server hasn't been asked for yet (L): it fills the car
    /// (`ToServer::Fill`), every `ASK` litres and when the pump stops.
    unasked: f32,
    /// What the pump let through that isn't in the server's car yet, as far as we were
    /// told (L; with `unasked`), the car's tank as last seen (L), and for how long what
    /// was asked has been missing from it (s).
    owed: f32,
    seen: f32,
    overdue: f32,
    /// What the pump shows in the tank (L): the server's car's with what's owed it.
    shown: f32,
}

/// What a car makes of a fuel: its share of ethanol, whether to be warned, and in words.
struct Verdict {
    grade: usize,
    litres: f32,
    mix: Grade,
    bad: bool,
    says: String,
}

/// What `car` makes of its tank filled up with `grade`, `litres` being in it now. The engine is run on
/// it (`suits`), so not every frame.
fn verdict(car: &Car, grade: usize, litres: f32) -> Verdict {
    let tank = &car.setup.tank;
    let mut fuel = Fuel::with(litres, car.fuel.grade());
    fuel.fill(tank, tank.litres, GRADES[grade].fuel);
    let mix = fuel.grade();
    let setup = &car.setup.engine;
    let (bad, says) = match setup.can_run() && tank.litres > 0.0 {
        true => suits::say(&setup.build, mix),
        false => (false, "The car doesn't run as it is.".into()),
    };
    Verdict {
        grade,
        litres,
        mix,
        bad,
        says,
    }
}

impl Station {
    /// The pump switched on at a car with `in_tank` litres (the first grade).
    #[cfg(test)]
    pub(crate) fn pumping_at(in_tank: f32) -> Self {
        Self {
            pumping: true,
            ..Self::default().at_tank(in_tank)
        }
    }

    /// Whether it pumps, how much it let through this fill and the tank it shows (L).
    #[cfg(test)]
    pub(crate) fn state(&self) -> (bool, f32, f32) {
        (self.pumping, self.pumped, self.shown)
    }

    /// The pump at a car with `in_tank` litres, as on driving up to it.
    fn at_tank(self, in_tank: f32) -> Self {
        Self {
            seen: in_tank,
            shown: in_tank,
            ..self
        }
    }
}

impl Room for Station {
    const PART: InScene = InScene::Gas;
    fn scene(&self) -> &Scene {
        &self.scene
    }
    fn scene_mut(&mut self) -> &mut Scene {
        &mut self.scene
    }
    /// Away from the pump: it stops (what it let through still asked of the server, by
    /// `tell_server`), the grade kept for the next visit.
    fn left(&mut self) {
        (self.scene.inside, self.pumping) = (false, false);
    }
}

/// The car at the pump, drawn from the driven car's `Looks`.
#[derive(Component)]
struct CarModel;

/// What shows the grade: a grade's button on the pump (lit when it's picked), its nozzle
/// in the holster on the car's side (gone when it's in the car), and the grip of the
/// nozzle in the car (the grade's colour).
#[derive(Component, Clone, Copy)]
enum Shows {
    Button(usize),
    Holster(usize),
    Grip,
}

/// How far a formula car's tub goes out past its cockpit's opening (m).
const TUB_WALL: f32 = 0.04;

/// Where the filler is, on the car's right (in the forecourt's frame, the car's body frame
/// at its origin, facing -z): over the rear wheel, or over the front one when the tank is
/// up front; on a formula car's tub over its tank, behind the cockpit.
fn filler(setup: &CarSetup) -> Vec3 {
    let chassis = setup.build.chassis();
    let (body, wheels) = (&chassis.body, chassis.wheels());
    if body.open_wheels {
        let x = body.front_overhang + chassis.tank.at;
        let top = body.deck_height(x);
        // (The body's outline there is its pods'.)
        let half = body.openings.iter().map(|o| o[2]).fold(0.0, f32::max) + TUB_WALL;
        return Vec3::new(half, top - 0.05, body.z(x, &wheels));
    }
    let front = setup.tank_at.z < (setup.front_z + setup.rear_z) / 2.0;
    let half = wheels.wheelbase / 2.0;
    let z = if front { -half } else { half - 0.05 };
    let x = z + body.front_overhang + half;
    let deck = body.deck_height(x);
    let radius = wheels.radius[usize::from(!front)];
    let y = (deck - 0.1).max(2.0 * radius + 0.1).min(deck - 0.03);
    Vec3::new(body.half_width(x), y, z)
}

/// The middle of the island beside the car, across and along (in the forecourt's frame).
fn island(setup: &CarSetup, filler: Vec3) -> Vec2 {
    let side = setup.hull.half.x.max(filler.x);
    Vec2::new(side + ISLAND_GAP + ISLAND.x / 2.0, filler.z - 0.8)
}

/// Coming into a gas station (`scene::door`): straight up to the pump.
#[allow(clippy::too_many_arguments)]
fn shop(
    mut stage: Stage,
    (shops, mut at): (Res<Shops>, ResMut<AtShop>),
    terrain: Res<Terrain>,
    cars: Query<&Car>,
    mut station: ResMut<Station>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
) -> Result {
    let entering = scene::entering(&*station, &cars, &mut at, &shops, |kind| {
        *kind == ShopKind::Gas
    });
    let Some((car, marker)) = entering else {
        return Ok(());
    };
    let has: Vec<usize> = (0..GRADES.len())
        .filter(|&i| {
            let here = at.shop.and_then(|at| shops.list.get(at));
            here.is_some_and(|placed| GRADES[i].at(&placed.shop))
        })
        .collect();
    let filler = filler(&car.setup);
    let island = island(&car.setup, filler);
    let origin = scene::over(&terrain, marker, ABOVE);
    let pump_at = origin + Vec3::new(island.x, ISLAND.y, filler.z - PUMP_AHEAD);
    let display = pump_at + Vec3::new(PUMP.x / 2.0 + 0.008, DISPLAY_UP, 0.0);
    let orbit = Orbit::new(Vec3::new(island.x, 0.0, filler.z) + LOOK_AT, EYE)
        .swing(Swing::Within(VIEW_SWING))
        .zoom(ZOOM, 1.1);
    *station = Station {
        scene: Scene::at(origin, orbit),
        display: [display, Vec3::NEG_Z, Vec3::Y],
        grade: match has.contains(&station.grade) {
            true => station.grade,
            false => 0,
        },
        has,
        ..default()
    }
    .at_tank(car.fuel.litres());
    stage.enter(0.8);
    build_forecourt(
        &mut stage.commands,
        &station,
        car,
        &mut meshes,
        &mut materials,
    );
    Ok(())
}

/// The materials of the forecourt.
struct Paints {
    pump: Handle<StandardMaterial>,
    accent: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
    steel: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    kerb: Handle<StandardMaterial>,
    hose: Handle<StandardMaterial>,
    /// The grades this station has.
    has: Vec<usize>,
    /// Per grade: the grip, and its button unlit and lit.
    grips: [Handle<StandardMaterial>; GRADES.len()],
    buttons: [[Handle<StandardMaterial>; 2]; GRADES.len()],
}

/// The forecourt: concrete under the canopy, asphalt round it and a meadow with trees out
/// to the haze; three pump islands under the canopy with the car in the middle lane at the
/// right one's pump, the nozzle in its filler; the shop behind them, and lights.
fn build_forecourt(
    commands: &mut Commands,
    station: &Station,
    car: &Car,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let mut material = |color: Color, roughness: f32, metallic: f32| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: roughness,
            metallic,
            ..default()
        })
    };
    let mut lit = Vec::new();
    let rgb = |[r, g, b]: [f32; 3]| Color::srgb(r, g, b);
    let concrete = material(Color::srgb(0.62, 0.62, 0.60), 0.85, 0.0);
    let asphalt = material(Color::srgb(0.17, 0.17, 0.18), 0.9, 0.0);
    let grass = material(Color::srgb(0.25, 0.38, 0.14), 1.0, 0.0);
    let white = material(Color::srgb(0.90, 0.91, 0.92), 0.6, 0.0);
    let line = material(Color::srgb(0.92, 0.92, 0.88), 0.8, 0.0);
    let wall = material(Color::srgb(0.84, 0.82, 0.78), 0.9, 0.0);
    let bark = material(Color::srgb(0.30, 0.22, 0.15), 1.0, 0.0);
    let leaves = material(Color::srgb(0.16, 0.30, 0.10), 1.0, 0.0);
    let flap = material(
        Color::srgb_from_array(car.setup.build.paint().color),
        0.3,
        0.4,
    );
    let mut paints = Paints {
        pump: material(Color::srgb(0.88, 0.89, 0.90), 0.4, 0.1),
        accent: material(Color::srgb(0.02, 0.42, 0.46), 0.5, 0.1),
        dark: material(Color::srgb(0.07, 0.07, 0.08), 0.5, 0.3),
        steel: material(Color::srgb(0.72, 0.73, 0.75), 0.3, 0.9),
        glass: material(Color::srgb(0.03, 0.04, 0.05), 0.15, 0.0),
        kerb: material(Color::srgb(0.95, 0.75, 0.10), 0.6, 0.0),
        has: station.has.clone(),
        hose: material(Color::srgb(0.05, 0.05, 0.05), 0.6, 0.0),
        grips: GRADES.map(|sold| material(rgb(sold.color), 0.5, 0.0)),
        buttons: GRADES.map(|Sold { color, .. }| {
            lit.push(color);
            [
                material(rgb(color.map(|c| c * 0.3)), 0.5, 0.0),
                Handle::default(),
            ]
        }),
    };
    for (buttons, color) in paints.buttons.iter_mut().zip(lit) {
        let glow = LinearRgba::from(rgb(color)) * 6.0;
        buttons[1] = materials.add(StandardMaterial {
            base_color: Color::from(glow),
            emissive: glow,
            unlit: true,
            ..default()
        });
    }
    commands.insert_resource(GradePaints {
        grips: paints.grips.clone(),
        buttons: paints.buttons.clone(),
    });
    let glow = |materials: &mut Assets<StandardMaterial>, color: LinearRgba| {
        materials.add(StandardMaterial {
            base_color: Color::from(color),
            emissive: color,
            unlit: true,
            ..default()
        })
    };
    let lamp = glow(materials, LinearRgba::rgb(6.0, 6.0, 5.6));
    let window = glow(materials, LinearRgba::rgb(1.4, 1.25, 0.9));
    let origin = station.scene.origin;
    let mut b = Builder::new(commands, InScene::Gas, origin, meshes);

    let filler = filler(&car.setup);
    let island = island(&car.setup, filler);
    // Islands across: the car's on its left, one lane further each way.
    let islands = [island.x - 2.0 * LANE, island.x - LANE, island.x];
    let (left, right) = (islands[0] - 5.0, island.x + 5.0);
    let (front, back) = (island.y - 8.0, island.y + 8.0);
    let middle = Vec3::new((left + right) / 2.0, 0.0, (front + back) / 2.0);

    // The ground: a meadow out to the haze, asphalt round the station, concrete under the
    // canopy.
    b.block(
        Vec3::new(0.0, -0.06, 0.0),
        Vec3::new(2400.0, 0.1, 2400.0),
        &grass,
    );
    b.block(
        middle.with_z(island.y - 6.0) + Vec3::Y * -0.02,
        Vec3::new(right - left + 40.0, 0.04, 70.0),
        &asphalt,
    );
    b.block(
        middle + Vec3::Y * -0.01,
        Vec3::new(right - left, 0.04, back - front),
        &concrete,
    );
    // Lines along the asphalt's road side, behind.
    for k in 0..12 {
        let at = Vec3::new(left - 18.0 + 6.0 * k as f32, 0.002, island.y + 26.0);
        b.block(at, Vec3::new(3.0, 0.004, 0.15), &line);
    }

    // The islands, each with a pump (the car's has the hose) and two posts for the canopy.
    for (k, &x) in islands.iter().enumerate() {
        let at = Vec3::new(x, ISLAND.y / 2.0, island.y);
        b.block(at, ISLAND, &paints.kerb);
        let top = Vec3::new(ISLAND.x - 0.12, 0.02, ISLAND.z - 0.12);
        b.block(at.with_y(ISLAND.y + 0.01), top, &concrete);
        let ours = k == islands.len() - 1;
        pump(
            &mut b,
            &paints,
            Vec3::new(x, ISLAND.y, filler.z - PUMP_AHEAD),
            ours,
        );
        for end in [-1.0, 1.0] {
            let z = island.y + end * (ISLAND.z / 2.0 - 0.45);
            let at = Vec3::new(x, (ISLAND.y + CANOPY) / 2.0, z);
            b.block(at, Vec3::new(0.32, CANOPY - ISLAND.y, 0.32), &white);
            b.block(
                Vec3::new(x, ISLAND.y + 0.5, z),
                Vec3::new(0.36, 1.0, 0.36),
                &paints.accent,
            );
        }
    }

    // The canopy: a slab with a band in the station's colour round its edge, lights under
    // it.
    let (span, depth) = (right - left, back - front);
    b.block(
        middle.with_y(CANOPY + 0.35),
        Vec3::new(span, 0.7, depth),
        &white,
    );
    for s in [-1.0, 1.0] {
        let at = middle.with_y(CANOPY + 0.4) + Vec3::Z * s * (depth / 2.0 + 0.02);
        b.block(at, Vec3::new(span + 0.08, 0.5, 0.04), &paints.accent);
        let at = middle.with_y(CANOPY + 0.4) + Vec3::X * s * (span / 2.0 + 0.02);
        b.block(at, Vec3::new(0.04, 0.5, depth + 0.08), &paints.accent);
    }
    for &x in &islands {
        for side in [-1.0, 1.0] {
            for z in [-4.5, 0.0, 4.5] {
                let at = Vec3::new(x + side * LANE / 2.0, CANOPY - 0.02, island.y + z);
                b.block(at, Vec3::new(0.5, 0.04, 1.2), &lamp);
            }
        }
        b.commands.spawn((
            InScene::Gas,
            PointLight {
                intensity: 600_000.0,
                range: 18.0,
                ..default()
            },
            Transform::from_translation(origin + Vec3::new(x, CANOPY - 0.6, island.y)),
        ));
    }

    // The shop ahead: walls, a lit glass front facing the pumps, a band in the station's
    // colour along its top.
    let shop = Vec3::new(middle.x - 3.0, 0.0, front - 9.0);
    let (shop_w, shop_d, shop_h) = (18.0, 9.0, 4.2);
    b.block(
        shop + Vec3::Y * shop_h / 2.0,
        Vec3::new(shop_w, shop_h, shop_d),
        &wall,
    );
    b.block(
        shop + Vec3::new(0.0, shop_h + 0.25, 0.0),
        Vec3::new(shop_w + 0.3, 0.5, shop_d + 0.3),
        &paints.accent,
    );
    let face = shop.z + shop_d / 2.0 + 0.02;
    b.block(
        Vec3::new(shop.x - 1.5, 1.5, face),
        Vec3::new(shop_w - 6.0, 2.6, 0.04),
        &window,
    );
    for k in 0..6 {
        let x = shop.x - 1.5 - (shop_w - 6.0) / 2.0 + (shop_w - 6.0) / 5.0 * k as f32;
        b.block(
            Vec3::new(x, 1.5, face + 0.02),
            Vec3::new(0.08, 2.6, 0.04),
            &paints.dark,
        );
    }
    b.block(
        Vec3::new(shop.x + shop_w / 2.0 - 2.0, 1.15, face),
        Vec3::new(1.6, 2.3, 0.05),
        &paints.glass,
    );

    // Trees round the meadow.
    let trunk = meshes.add(Cylinder::new(0.2, 3.0));
    let crown = meshes.add(Sphere::new(2.4));
    let trees = [
        (-34.0, -30.0, 1.0),
        (-40.0, -12.0, 0.8),
        (-38.0, 8.0, 1.2),
        (-30.0, 30.0, 0.9),
        (30.0, -26.0, 1.1),
        (36.0, -6.0, 0.9),
        (42.0, 14.0, 1.3),
        (26.0, 34.0, 1.0),
        (-8.0, -38.0, 1.2),
        (12.0, -40.0, 0.9),
        (-12.0, 48.0, 1.1),
        (8.0, 52.0, 0.8),
    ];
    for (x, z, size) in trees {
        let at = middle + Vec3::new(x, 0.0, z);
        let trunk_at =
            Transform::from_translation(at + Vec3::Y * 1.5 * size).with_scale(Vec3::splat(size));
        b.put(&trunk, &bark, trunk_at);
        let crown_at = Transform::from_translation(at + Vec3::Y * 4.6 * size)
            .with_scale(Vec3::new(1.0, 1.25, 1.0) * size);
        b.put(&crown, &leaves, crown_at);
    }

    // The car at the pump, the flap open, the nozzle in and the hose from the pump.
    let (looks, motion) = scene::still(car);
    let model = Transform::from_translation(origin - looks.body_offset);
    b.commands
        .spawn((InScene::Gas, CarModel, looks, motion, model));
    let hole = meshes.add(Cylinder::new(0.055, 0.01));
    let side = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    b.put(
        &hole,
        &paints.dark,
        Transform::from_translation(filler + Vec3::X * 0.004).with_rotation(side),
    );
    // The flap, hinged at its front edge and swung open.
    let hinge = filler + Vec3::new(0.0, 0.0, -0.085);
    let swung = Quat::from_rotation_y(1.9);
    b.turned(
        hinge + swung * Vec3::new(0.0, 0.0, 0.085) + Vec3::X * 0.01,
        swung,
        Vec3::new(0.008, 0.16, 0.16),
        &flap,
    );
    // The nozzle: its spout into the filler, the grip angled up and out, a guard under it.
    let tilt = Quat::from_rotation_z(0.45);
    let grip_at = filler + tilt * Vec3::new(0.14, 0.0, 0.0);
    b.turned(
        filler + tilt * Vec3::new(0.02, 0.0, 0.0),
        tilt,
        Vec3::new(0.1, 0.022, 0.022),
        &paints.steel,
    );
    let grip = b.turned(
        grip_at,
        tilt,
        Vec3::new(0.2, 0.055, 0.06),
        &paints.grips[station.grade],
    );
    b.commands.entity(grip).insert(Shows::Grip);
    b.turned(
        grip_at + tilt * Vec3::new(0.0, -0.06, 0.0),
        tilt,
        Vec3::new(0.14, 0.012, 0.04),
        &paints.dark,
    );
    // The hose, hanging between the pump's outlet and the nozzle's back end.
    let pump_at = Vec3::new(island.x, ISLAND.y, filler.z - PUMP_AHEAD);
    let outlet = pump_at + Vec3::new(-PUMP.x / 2.0 - 0.03, PUMP.y - 0.35, PUMP.z / 2.0 - 0.12);
    let end = filler + tilt * Vec3::new(0.25, 0.0, 0.0);
    let low = 0.4;
    let sag = Vec3::new(
        (outlet.x + end.x) / 2.0,
        2.0 * low - (outlet.y + end.y) / 2.0,
        (outlet.z + end.z) / 2.0,
    );
    let hose = meshes.add(Cylinder::new(0.018, 1.0));
    let point = |t: f32| outlet.lerp(sag, t).lerp(sag.lerp(end, t), t);
    const PIECES: usize = 28;
    for k in 0..PIECES {
        let (a, c) = (
            point(k as f32 / PIECES as f32),
            point((k + 1) as f32 / PIECES as f32),
        );
        let length = a.distance(c) + 0.01;
        let turn = Quat::from_rotation_arc(Vec3::Y, (c - a).normalize_or(Vec3::Y));
        b.put(
            &hose,
            &paints.hose,
            Transform::from_translation((a + c) / 2.0)
                .with_rotation(turn)
                .with_scale(Vec3::new(1.0, length, 1.0)),
        );
    }
}

/// A pump on an island, at `at` (on the island's top, in the forecourt's frame): a column
/// with the station's colour on top, the display on its outer face with a button per grade
/// under it, and a nozzle per grade in a holster on each side. On `ours`, the buttons and
/// the car's side's holsters show the grade.
fn pump(b: &mut Builder, paints: &Paints, at: Vec3, ours: bool) {
    b.block(
        at + Vec3::Y * 0.06,
        Vec3::new(PUMP.x + 0.1, 0.12, PUMP.z + 0.1),
        &paints.dark,
    );
    b.block(
        at + Vec3::Y * (PUMP.y - 0.3) / 2.0,
        Vec3::new(PUMP.x, PUMP.y - 0.3, PUMP.z),
        &paints.pump,
    );
    b.block(
        at + Vec3::Y * (PUMP.y - 0.15),
        Vec3::new(PUMP.x + 0.04, 0.3, PUMP.z + 0.04),
        &paints.accent,
    );
    for side in [-1.0, 1.0] {
        let face = at.x + side * PUMP.x / 2.0;
        // The display's glass (painted over on our pump's outer side).
        b.block(
            Vec3::new(face + side * 0.004, at.y + DISPLAY_UP, at.z),
            Vec3::new(0.008, DISPLAY.y + 0.04, DISPLAY.x + 0.04),
            &paints.glass,
        );
        for (place, &grade) in paints.has.iter().enumerate() {
            let along = (place as f32 - (paints.has.len() - 1) as f32 / 2.0) * 0.2 * -side;
            let button = b.block(
                Vec3::new(face + side * 0.008, at.y + 1.12, at.z + along),
                Vec3::new(0.016, 0.06, 0.14),
                &paints.buttons[grade][0],
            );
            // A holster, with the nozzle's grip over it.
            let z = at.z + along * 1.5;
            b.block(
                Vec3::new(face + side * 0.03, at.y + 0.82, z),
                Vec3::new(0.06, 0.16, 0.09),
                &paints.dark,
            );
            let grip = b.block(
                Vec3::new(face + side * 0.07, at.y + 0.95, z),
                Vec3::new(0.06, 0.16, 0.05),
                &paints.grips[grade],
            );
            if ours {
                b.commands.entity(button).insert(Shows::Button(grade));
                if side < 0.0 {
                    b.commands.entity(grip).insert(Shows::Holster(grade));
                }
            }
        }
    }
}

/// The pump for `dt`, at a car whose tank (of `tank` litres) the server last said had
/// `in_tank`. The game fills nothing itself: the pump lets fuel through while it's on,
/// until the tank as shown is full, and that is asked of the server (`tell_server`),
/// whose fill comes back with the car's state. What came (the tank rose) is no longer
/// owed, so the tank shown (`Station::shown`) goes up with the pump, not with the answers.
/// (Shown as of here, not worked out where it's drawn: the car's tank may rise later in
/// the frame.)
/// What was asked and didn't come within `NO_ANSWER` (the server fills only a car
/// stopped at a gas station) never went in: the pump stops and shows so.
fn pump_fuel(station: &mut Station, in_tank: f32, tank: f32, dt: f32) {
    let came = in_tank - station.seen;
    station.seen = in_tank;
    if came > 0.0 {
        station.owed = (station.owed - came).max(station.unasked);
        station.overdue = 0.0;
    }
    if station.owed - station.unasked > 1e-3 {
        station.overdue += dt;
    } else {
        station.overdue = 0.0;
    }
    if station.overdue > NO_ANSWER {
        station.pumped = (station.pumped - station.owed).max(0.0);
        (station.owed, station.unasked, station.overdue) = (0.0, 0.0, 0.0);
        station.pumping = false;
    }
    if station.pumping {
        let room = (tank - in_tank - station.owed).max(0.0);
        let step = (FLOW * dt).min(room).max(0.0);
        station.pumped += step;
        station.unasked += step;
        station.owed += step;
        if room - step < 1e-3 {
            station.pumping = false;
        }
    }
    station.shown = in_tank + station.owed;
}

pub(crate) fn fill(
    time: Res<Time>,
    mut station: ResMut<Station>,
    shops: Option<Res<Shops>>,
    cars: Query<&Car>,
) {
    // (It stops where the wallet does: what's owed isn't paid yet.)
    let money = shops.map_or(0, |shops| shops.money);
    if GRADES[station.grade].affords(money, 0.0) < station.owed + 0.02 {
        station.pumping = false;
    }
    if let Ok(car) = cars.single() {
        let (in_tank, tank) = (car.fuel.litres(), car.setup.tank.litres);
        pump_fuel(&mut station, in_tank, tank, time.delta_secs());
    }
}

/// Asks the server for what the pump let through (it fills its car, ours by its word:
/// `ToServer::Fill`): every `ASK` litres, and the rest once the pump has stopped.
pub(crate) fn tell_server(
    mut station: ResMut<Station>,
    mut connection: ResMut<crate::net::Connection>,
) {
    let due = station.unasked >= ASK || !station.pumping;
    if station.unasked <= 0.0 || !due {
        return;
    }
    connection.say(&crate::net::protocol::ToServer::Fill {
        grade: station.grade as u8,
        litres: station.unasked,
    });
    station.unasked = 0.0;
}

/// The materials that show the grade: per grade, the nozzle's grip, and its button unlit
/// and lit.
#[derive(Resource)]
struct GradePaints {
    grips: [Handle<StandardMaterial>; GRADES.len()],
    buttons: [[Handle<StandardMaterial>; 2]; GRADES.len()],
}

/// The pump shows the grade: its button lit, its nozzle out of the holster and in the car.
fn dress(
    station: Res<Station>,
    paints: Option<Res<GradePaints>>,
    mut things: Query<(
        &Shows,
        &mut MeshMaterial3d<StandardMaterial>,
        &mut Visibility,
    )>,
) {
    let Some(paints) = paints else {
        return;
    };
    let grade = station.grade;
    for (shows, mut material, mut visibility) in &mut things {
        match *shows {
            Shows::Button(k) => {
                let handle = &paints.buttons[k][usize::from(k == grade)];
                if material.0 != *handle {
                    material.0 = handle.clone();
                }
            }
            Shows::Holster(k) => {
                visibility.set_if_neq(if k == grade {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                });
            }
            Shows::Grip => {
                if material.0 != paints.grips[grade] {
                    material.0 = paints.grips[grade].clone();
                }
            }
        }
    }
}

/// The pump's display, painted where it is on the pump's outer face: the grade, the litres
/// of this fill, and the tank.
fn display(
    mut contexts: EguiContexts,
    station: Res<Station>,
    cars: Query<&Car>,
    cameras: Query<(&Camera, &GlobalTransform), With<ChaseCamera>>,
) -> Result {
    let Ok((camera, eye)) = cameras.single() else {
        return Ok(());
    };
    let Ok(car) = cars.single() else {
        return Ok(());
    };
    let [middle, right, up] = station.display;
    // Only from in front (from behind, the pump hides it).
    let facing = right.cross(up);
    if (eye.translation() - middle).normalize().dot(facing) < 0.2 {
        return Ok(());
    }
    // A point on the display, from its top left (0, 0) to its bottom right (1, 1), in the
    // window.
    let ctx = contexts.ctx_mut()?;
    let project = |u: f32, v: f32| {
        let at = middle + right * (u - 0.5) * DISPLAY.x - up * (v - 0.5) * DISPLAY.y;
        camera
            .world_to_viewport(eye, at)
            .ok()
            .map(|p| crate::menu::to_points(ctx, p))
    };
    let Some(corners) = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
        .into_iter()
        .map(|(u, v)| project(u, v))
        .collect::<Option<Vec<_>>>()
    else {
        return Ok(());
    };
    let painter = ctx.layer_painter(egui::LayerId::background());
    painter.add(egui::Shape::convex_polygon(
        corners,
        LCD,
        Stroke::new(1.0, Color32::from_rgb(40, 50, 45)),
    ));
    // Text at a point on the display, as high as `size` of the display's height there.
    let text = |u: f32, v: f32, size: f32, align: Align2, words: &str, color: Color32| {
        let (Some(at), Some(below)) = (project(u, v), project(u, v + size)) else {
            return;
        };
        let height = at.distance(below);
        painter.text(
            at,
            align,
            words,
            FontId::monospace(crate::menu::scene_text(height)),
            color,
        );
    };
    let dim = LCD_INK.gamma_multiply(0.6);
    let Sold { name, fuel, .. } = GRADES[station.grade];
    text(
        0.05,
        0.06,
        0.13,
        Align2::LEFT_TOP,
        &name.to_uppercase(),
        LCD_INK,
    );
    text(
        0.95,
        0.06,
        0.13,
        Align2::RIGHT_TOP,
        &format!("RON {:.0}", fuel.octane),
        dim,
    );
    text(
        0.80,
        0.24,
        0.36,
        Align2::RIGHT_TOP,
        &format!("{:.2}", station.pumped),
        LCD_INK,
    );
    text(0.82, 0.42, 0.12, Align2::LEFT_TOP, "L", dim);
    let (litres, tank) = (station.shown, car.setup.tank.litres);
    let state = if station.pumping {
        "PUMPING"
    } else if tank <= 0.0 {
        "NO TANK"
    } else if tank - litres < 0.05 {
        "FULL"
    } else if station.pumped > 0.0 {
        "DONE"
    } else {
        "READY"
    };
    text(0.05, 0.70, 0.12, Align2::LEFT_TOP, state, LCD_INK);
    text(
        0.95,
        0.70,
        0.11,
        Align2::RIGHT_TOP,
        &format!("{litres:.1}/{tank:.0} L"),
        dim,
    );
    // The tank as a bar along the bottom.
    let share = car.setup.tank.share(litres);
    let bar = [(0.05, 0.86), (0.95, 0.86), (0.95, 0.93), (0.05, 0.93)];
    if let Some(outline) = bar
        .iter()
        .map(|&(u, v)| project(u, v))
        .collect::<Option<Vec<_>>>()
    {
        painter.add(egui::Shape::convex_polygon(
            outline,
            Color32::TRANSPARENT,
            Stroke::new(1.0, dim),
        ));
    }
    let filled = [
        (0.05, 0.86),
        (0.05 + 0.9 * share, 0.86),
        (0.05 + 0.9 * share, 0.93),
        (0.05, 0.93),
    ];
    if share > 0.0
        && let Some(fill) = filled
            .iter()
            .map(|&(u, v)| project(u, v))
            .collect::<Option<Vec<_>>>()
    {
        painter.add(egui::Shape::convex_polygon(fill, LCD_INK, Stroke::NONE));
    }
    Ok(())
}

/// The pump's window, on the right: the grade, pumping (nothing but stopping while it
/// pumps), what's in the tank, the wallet, the trunk and parts, and leaving.
#[allow(clippy::too_many_arguments)]
fn window(
    mut stage: Stage,
    mut contexts: EguiContexts,
    (shops, mut at): (Res<Shops>, ResMut<AtShop>),
    mut station: ResMut<Station>,
    cars: Query<&Car>,
    mut back: ResMut<SceneBack>,
) -> Result {
    let Ok(car) = cars.single() else {
        return Ok(());
    };
    let (litres, tank) = (station.shown, car.setup.tank.litres);
    let room = (tank - litres).max(0.0);
    let out = back.take();
    // (Pumping doesn't change what the tank will hold once it's full.)
    let stale = station.verdict.as_ref().is_none_or(|v| {
        v.grade != station.grade || !station.pumping && (v.litres - litres).abs() > 0.5
    });
    if stale {
        station.verdict = Some(verdict(car, station.grade, litres));
    }
    let sold = GRADES[station.grade];
    let broke = sold.affords(shops.money, 0.0) < 0.1;
    let ctx = contexts.ctx_mut()?;
    let panel = Panel::new("pump", "Pump").width(400.0).back(Some("Leave"));
    let shown = shops::scene_window(ctx, &shops, &mut at, panel, |ui| {
        let pumping = station.pumping;
        ui.add_enabled_ui(!pumping, |ui| {
            let names: Vec<_> = station.has.iter().map(|&i| GRADES[i].name).collect();
            let at = station.has.iter().position(|&i| i == station.grade);
            let mut at = at.unwrap_or(0);
            if kit::choice(ui, "Grade", &mut at, &names).changed() {
                station.grade = station.has[at];
            }
        });
        let price = match sold.price {
            0 => "free".into(),
            cents => format!("{} a litre", crate::trade::euros(cents)),
        };
        kit::info(ui, "Price", &price);
        let label = if pumping {
            match (sold.price as f32 * station.pumped).round() as i64 {
                0 => format!("Stop ({:.1} L in)", station.pumped),
                cents => format!(
                    "Stop ({:.1} L in, {})",
                    station.pumped,
                    crate::trade::euros(cents)
                ),
            }
        } else if room < 0.05 {
            let full = match tank > 0.0 {
                true => "The tank is full",
                false => "The car has no fuel tank",
            };
            full.to_string()
        } else if broke {
            "There's no money for it".into()
        } else {
            format!("Pump {}", sold.name)
        };
        let pump = ui
            .add_enabled_ui(pumping || room >= 0.05 && !broke, |ui| {
                kit::button(ui, &label)
            })
            .inner;
        if pumping {
            // Nothing but stopping while it pumps: the focus stays on the button.
            ui.memory_mut(|m| {
                m.request_focus(pump.id);
                m.set_focus_lock_filter(
                    pump.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        tab: true,
                        escape: true,
                    },
                );
            });
        }
        if pump.clicked() {
            station.pumping = !pumping;
            if !pumping {
                station.pumped = 0.0;
            }
        }
        kit::info(
            ui,
            "In the tank",
            &format!("{litres:.1} of {tank:.0} L, {}", car.fuel.grade().label()),
        );
        let factory = car.setup.engine.parts.octane();
        kit::info(ui, "Its engine is made for", &format!("RON {factory:.0}"));
        if let Some(verdict) = &station.verdict {
            kit::section(
                ui,
                &format!("Filled up with {}", GRADES[verdict.grade].name),
            );
            kit::info(ui, "The tank then holds", &verdict.mix.label());
            match verdict.bad {
                true => kit::warning(ui, &verdict.says),
                false => kit::note(ui, &verdict.says),
            }
        }
        kit::note(
            ui,
            "Grades mix by volume. Higher octane resists knock: a factory tune is for its \
             engine's grade; more spark advance or boost may want more, and lower knocks.",
        );
        if station.has.iter().any(|&i| GRADES[i].fuel.ethanol > 0.0) {
            kit::note(
                ui,
                "E85 is mostly ethanol: it resists knock and cools the charge, but an engine needs \
                 over a third more of it.",
            );
        }
    });
    // Back does nothing while it pumps.
    if shown && out && !station.pumping {
        scene::leave(&mut stage, &mut *station);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pump lets fuel through at its pace and stops when the tank shown is full; the
    /// tank shown goes up with the pump whenever the server's fills land, and what the
    /// server never filled is taken back.
    #[test]
    fn the_pump_fills_at_its_pace_and_stops() {
        let tank = 45.0;
        // The server's tank, which takes what's asked a while later (or never).
        let mut in_tank = 10.0;
        let mut station = Station::default().at_tank(in_tank);
        station.pumping = true;
        let dt = 0.1;
        let mut asked = 0.0;
        for frame in 0..50 {
            let before = station.shown;
            // Asked every litre, landing three frames later.
            if frame % 10 == 0 {
                asked = std::mem::take(&mut station.unasked);
            }
            if frame % 10 == 3 {
                in_tank += std::mem::take(&mut asked);
            }
            pump_fuel(&mut station, in_tank, tank, dt);
            assert!(
                (station.shown - before - FLOW * dt).abs() < 1e-4,
                "frame {frame}"
            );
        }
        assert!((station.pumped - 5.0 * FLOW).abs() < 1e-3);
        assert!((station.shown - (10.0 + 5.0 * FLOW)).abs() < 1e-3);
        // Stopped, it pumps no more; the rest is asked and lands.
        station.pumping = false;
        in_tank += std::mem::take(&mut station.unasked);
        pump_fuel(&mut station, in_tank, tank, dt);
        assert!((station.shown - (10.0 + 5.0 * FLOW)).abs() < 1e-3);
        assert!(station.owed < 1e-3 && (in_tank - station.shown).abs() < 1e-3);
        // It stops by itself when the tank shown is full.
        station.pumping = true;
        for _ in 0..1000 {
            pump_fuel(&mut station, in_tank, tank, dt);
            in_tank += std::mem::take(&mut station.unasked);
        }
        assert!(!station.pumping);
        assert!((in_tank - tank).abs() < 1e-2, "{in_tank} L");
        // What's asked and never comes didn't go in (the engine idles on meanwhile).
        let mut in_tank = 10.0;
        let mut station = Station::default().at_tank(in_tank);
        station.pumping = true;
        for _ in 0..40 {
            pump_fuel(&mut station, in_tank, tank, dt);
            station.unasked = 0.0;
            in_tank -= 1e-5;
        }
        assert!(!station.pumping && station.pumped < 1e-3);
        assert!((station.shown - in_tank).abs() < 1e-4);
    }

    #[test]
    fn every_filler_is_on_the_body_over_a_wheel() {
        for chassis in 0..crate::catalogue::builtin().chassis.len() {
            let setup = CarSetup::factory(chassis, 0);
            let at = filler(&setup);
            let wheels = setup.build.chassis().wheels();
            assert!(
                at.z.abs() <= wheels.wheelbase / 2.0 + 0.01,
                "{}",
                setup.name
            );
            assert!(at.y > 0.4 && at.y < 1.4, "{}: {at}", setup.name);
            // On the body's side (a formula car's narrow tub between the wheels).
            let side = if setup.build.chassis().body.open_wheels {
                0.2
            } else {
                0.4
            };
            assert!(at.x > side && at.x < 1.1, "{}: {at}", setup.name);
        }
    }
}
