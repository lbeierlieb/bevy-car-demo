//! An engine's and a gearbox's rough shape, of their figures: the bore and the stroke, the
//! cylinders and how they stand, the rods' length and a few sizes of the family's block and
//! heads (`Sizes`). `mechanicals` draws them by these and the server's check goes by them
//! (`catalogue`'s `geometry`), so what's drawn is what collides.
//!
//! The engine's frame has its origin on the crankshaft's axis in the middle of the block, x
//! along the crank to the front end (the belts'; the flywheel's is the other), y up, z to an
//! inline engine's exhaust side (`frame`). A gearbox's has its origin where the crankshaft's axis
//! meets the bellhousing's face, x away from the engine.

use bevy::prelude::*;

use super::{Pose, Shape, Solid};
use crate::body::{Body, Wheels};
use crate::chassis::{Case, Chassis, EngineBay, GearboxKind, Orientation};
use crate::maths;
use crate::physics::engine::families::{Family, Layout};
use crate::physics::engine::hardware::{EngineHardware, Made};

/// What a family's block and heads measure besides the bore, the stroke and the rods (m).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sizes {
    /// From one bore's middle to the next one's along a bank.
    pub spacing: f32,
    /// The pistons' height over their pin: with the rod and half the stroke, how high the deck
    /// is over the crankshaft's axis.
    pub piston: f32,
    /// A head with its cams' cover: how wide it is across the bank, and how high over the deck.
    pub head: [f32; 2],
    /// How far under the crankshaft's axis the sump goes (a flat engine's exhaust under it).
    pub sump: f32,
}

/// The block past the outer cylinders' walls, both ends together; how much further along the
/// crank a V's other bank stands (m).
const ENDS: f32 = 0.02;
const BANKS_APART: f32 = 0.02;
/// How long the belts' or the chain's cover at the front is, and the pulley in front of it (m).
const COVER: f32 = 0.05;
const PULLEY: f32 = 0.03;
/// The cylinders' walls with the water round them, each side of a bore; the crankcase's past
/// the crankshaft's throws (m).
const WALL: f32 = 0.04;
const CRANKCASE: f32 = 0.06;
/// The room an exhaust manifold takes from the ports out: cast ones, and bent tubes (m).
const CAST_OUT: f32 = 0.09;
const TUBES_OUT: f32 = 0.13;
/// How far an inline engine's plenum is from the head, by the runners' length (they start in
/// the head and bend), and how thick the plenum is (m).
const RUNNERS_OUT: f32 = 0.2;
const PLENUM: f32 = 0.08;
/// How far a V's plenum stands over the cams' covers (m).
const OVER_COVERS: f32 = 0.02;
/// How far a sump stays over the floor's height (m).
const OVER_FLOOR: f32 = 0.03;
/// How long a transverse gearbox is along the crank as a rule (m): what an engine with one on its
/// end is set across by.
const TRANSVERSE: f32 = 0.36;
/// A transverse gearbox's differential: from its middle to either side's drive shaft, and how big
/// round (m); a transaxle's case, to either side.
const DIFFERENTIAL: [f32; 2] = [0.11, 0.1];
const TRANSAXLE: f32 = 0.115;
/// How far a transverse gearbox's transfer case goes past its prop shaft's flange (m).
const TRANSFER: f32 = 0.08;
/// How near the bonnet and the bay's walls an engine may come, rocking on its mounts (m); its
/// gearbox, bolted to it but hung near its middle, rocks less.
const ROCKS: f32 = 0.01;
const GEARBOX_ROCKS: f32 = 0.005;

/// An engine measured.
#[derive(Clone, Copy, Debug)]
pub struct Measured {
    layout: Layout,
    bore: f32,
    stroke: f32,
    pub sizes: Sizes,
    /// How long the block is, and how high its deck is over the crankshaft's axis (along the
    /// bank).
    pub length: f32,
    pub deck: f32,
}

/// The parts of an engine's shape, each an item of the car's.
#[derive(Clone, Debug, Default)]
pub struct Shapes {
    pub block: Vec<Shape>,
    /// In the frame `Measured::head_at` puts the head at.
    pub head: Vec<Shape>,
}

fn shape(name: &str, solid: Solid, margin: f32) -> Shape {
    Shape {
        name: name.into(),
        solid,
        margin,
    }
}

/// A box from one corner to the other.
fn between(low: Vec3, high: Vec3) -> Solid {
    Solid::cuboid((low + high) / 2.0, high - low)
}

impl Measured {
    /// `family`'s engine with `hardware`'s bore, stroke and rods.
    pub fn of(family: &Family, hardware: &EngineHardware) -> Self {
        let sizes = family.sizes;
        let layout = family.layout;
        let banks = if lean(layout) == 0.0 { 1 } else { 2 };
        let bank = (hardware.cylinders.div_ceil(banks)).max(1) as f32;
        Self {
            layout,
            bore: hardware.bore,
            stroke: hardware.stroke,
            sizes,
            length: bank * sizes.spacing + ENDS + BANKS_APART * (banks - 1) as f32,
            deck: hardware.stroke / 2.0 + hardware.rod_length + sizes.piston,
        }
    }

    /// Each bank's frame about the crankshaft's axis: y up along its cylinders, z out to its
    /// exhaust side; an inline engine's one, else the one on the +z side first.
    pub fn banks(&self) -> Vec<Pose> {
        let lean = lean(self.layout);
        if lean == 0.0 {
            return vec![Pose::HERE];
        }
        [1.0, -1.0]
            .into_iter()
            .map(|side: f32| {
                let (sin, cos) = maths::sin_cos(lean.to_radians());
                let up = Vec3::new(0.0, cos, side * sin);
                // (Out of the V: across the bank, away from the other one.)
                let out = Vec3::new(0.0, -sin, side * cos);
                Pose {
                    at: Vec3::ZERO,
                    axes: Mat3::from_cols(up.cross(out), up, out),
                }
            })
            .collect()
    }

    /// From the crankshaft's axis to the outermost edge of a head, to the side.
    pub fn half_width(&self) -> f32 {
        let [wide, high] = self.sizes.head;
        (self.banks().iter())
            .flat_map(|bank| {
                [-0.5, 0.5].map(|z| bank.point(Vec3::new(0.0, self.deck + high, z * wide)))
            })
            .map(|p| p.z.abs())
            .fold(self.stroke / 2.0 + CRANKCASE, f32::max)
    }

    /// How high over the crankshaft's axis its heads' covers are.
    pub fn top(&self) -> f32 {
        let [wide, high] = self.sizes.head;
        let edge = |bank: &Pose, z: f32| bank.point(Vec3::new(0.0, self.deck + high, z * wide)).y;
        (self.banks().iter())
            .flat_map(|bank| [edge(bank, -0.5), edge(bank, 0.5)])
            .fold(0.0, f32::max)
    }

    /// Where the head goes: on an inline block's deck; a V's or a flat engine's two (one part)
    /// where the crankshaft's axis is, as they're made for one deck height.
    pub fn head_at(&self) -> Pose {
        match self.layout_banks() {
            1 => Pose::shifted(Vec3::Y * self.deck),
            _ => Pose::HERE,
        }
    }

    fn layout_banks(&self) -> usize {
        if lean(self.layout) == 0.0 { 1 } else { 2 }
    }

    /// Where the gearbox bolts on: the flywheel's end of the crank.
    pub fn bell_at(&self) -> Pose {
        let at = Vec3::NEG_X * (self.length / 2.0);
        Pose::new(at, Vec3::NEG_X, Vec3::Y).expect("two axes")
    }

    /// The brackets of its mounts with the rubber at their ends, in turn, in its frame: of an engine
    /// along the car to either side of its crankcase, of one across it past its front end and behind it
    /// (its gearbox's mount holds the other end).
    pub fn mounts(&self, transverse: bool) -> Vec<Solid> {
        let (half, case) = (self.length / 2.0, self.stroke / 2.0 + CRANKCASE);
        let arms = match transverse {
            true => [
                (Vec3::new(half, 0.12, 0.0), Vec3::new(0.13, 0.03, 0.0)),
                (Vec3::new(0.0, -0.04, case), Vec3::new(0.0, -0.06, 0.09)),
            ],
            false => [-1.0, 1.0].map(|side| {
                let out = Vec3::new(0.0, -0.05, side * 0.11);
                (Vec3::new(0.04, -0.03, side * case), out)
            }),
        };
        (arms.into_iter())
            .flat_map(|(from, out)| {
                let to = from + out;
                let arm = Solid::Cylinder {
                    from,
                    to,
                    radius: 0.022,
                };
                [arm, Solid::cuboid(to, Vec3::new(0.07, 0.05, 0.07))]
            })
            .collect()
    }

    pub fn shapes(&self) -> Shapes {
        let Sizes { sump, head, .. } = self.sizes;
        let half = self.length / 2.0;
        let case = self.stroke / 2.0 + CRANKCASE;
        let pan = CRANKCASE;
        let mut block = vec![
            shape(
                "sump",
                between(
                    Vec3::new(-0.42 * self.length, -sump, -0.85 * case),
                    Vec3::new(0.42 * self.length, -pan, 0.85 * case),
                ),
                0.0,
            ),
            shape(
                "engine block",
                between(Vec3::new(-half, -pan, -case), Vec3::new(half, pan, case)),
                ROCKS,
            ),
            shape(
                "front of the engine",
                between(
                    Vec3::new(half, -pan, -0.9 * case),
                    Vec3::new(half + COVER, 0.8 * self.deck, 0.9 * case),
                ),
                ROCKS,
            ),
            shape(
                "crankshaft's pulley",
                Solid::Cylinder {
                    from: Vec3::X * (half + COVER),
                    to: Vec3::X * (half + COVER + PULLEY),
                    radius: 0.075,
                },
                ROCKS,
            ),
        ];
        let walls = (self.bore / 2.0 + WALL).min(head[0] / 2.0);
        let turned = |bank: &Pose, low: Vec3, high: Vec3| between(low, high).placed(bank);
        for bank in &self.banks() {
            let (low, high) = (
                Vec3::new(-half, pan, -walls),
                Vec3::new(half, self.deck, walls),
            );
            block.push(shape("engine block", turned(bank, low, high), ROCKS));
        }
        let back = self.head_at().back();
        let heads = (self.banks().iter())
            .map(|bank| {
                let low = Vec3::new(-half, self.deck, -head[0] / 2.0);
                let high = Vec3::new(half, self.deck + head[1], head[0] / 2.0);
                shape(
                    "cylinder head",
                    turned(bank, low, high).placed(&back),
                    ROCKS,
                )
            })
            .collect();
        Shapes { block, head: heads }
    }

    /// The intake manifold's, in the head's frame: an inline engine's beside the head, its
    /// plenum as far out as its `runners` (m) are long; a V's in and over the valley.
    pub fn intake(&self, runners: f32) -> Shape {
        let [wide, high] = self.sizes.head;
        let half = 0.36 * self.length;
        let solid = if self.layout_banks() == 1 {
            let out = wide / 2.0 + RUNNERS_OUT * runners + PLENUM;
            between(
                Vec3::new(-half, -0.04, -out),
                Vec3::new(half, 0.5 * high, -wide / 2.0),
            )
        } else {
            let [low, top] = self.valley();
            between(
                Vec3::new(-half, low, -self.plenum_half()),
                Vec3::new(half, top, self.plenum_half()),
            )
        };
        shape("intake manifold", solid, ROCKS)
    }

    /// How high over the crankshaft's axis a V's or a flat engine's plenum starts and ends.
    pub fn valley(&self) -> [f32; 2] {
        // (Down to where it meets the heads, or lies on the crankcase.)
        let (sin, cos) = maths::sin_cos(lean(self.layout).to_radians());
        let between_heads = (self.sizes.head[0] / 2.0 + self.plenum_half() * cos) / sin;
        let low = between_heads.max(self.stroke / 2.0 + CRANKCASE);
        [low, (self.top() + OVER_COVERS).max(low + PLENUM)]
    }

    /// Half how wide that plenum is.
    pub fn plenum_half(&self) -> f32 {
        0.14
    }

    /// The exhaust manifold's, in the head's frame: along each bank's ports.
    pub fn exhaust(&self, made: Made) -> Vec<Shape> {
        let [wide, high] = self.sizes.head;
        let half = 0.43 * self.length;
        let out = match made {
            Made::Tubes => TUBES_OUT,
            Made::Cast | Made::CastPaired => CAST_OUT,
        };
        let down = if self.layout_banks() == 1 { 0.12 } else { 0.03 };
        let back = self.head_at().back();
        (self.banks().iter())
            .map(|bank| {
                let low = Vec3::new(-half, self.deck - down, wide / 2.0);
                let high = Vec3::new(half, self.deck + 0.5 * high, wide / 2.0 + out);
                let solid = between(low, high).placed(bank).placed(&back);
                shape("exhaust manifold", solid, ROCKS)
            })
            .collect()
    }
}

/// How far a layout's banks lean out from upright (degrees; 0: one bank, upright).
fn lean(layout: Layout) -> f32 {
    match layout {
        Layout::Flat4 | Layout::Flat6 => 90.0,
        layout if layout.is_vee() => 45.0,
        _ => 0.0,
    }
}

/// A point of a gearbox's case (mm), in its frame.
fn on_case(at: Option<[f32; 3]>) -> Vec3 {
    Vec3::from(at.unwrap_or_default()) / 1000.0
}

/// A gearbox of `kind` in `case`, in its frame.
pub fn gearbox(kind: GearboxKind, case: &Case) -> Vec<Shape> {
    let cylinder = |from: Vec3, to: Vec3, radius: f32| Solid::Cylinder { from, to, radius };
    let mm = |mm: f32| mm / 1000.0;
    let (bell, radius, long) = (mm(case.bell[0]), mm(case.bell[1]) / 2.0, mm(case.long));
    let mut solids = vec![cylinder(Vec3::ZERO, Vec3::X * bell, radius)];
    match kind {
        GearboxKind::Transverse => {
            solids.push(between(
                Vec3::new(bell, -0.15, -0.12),
                Vec3::new(long, 0.1, 0.1),
            ));
            // The differential, on the drive shafts' line behind the crank.
            let [half, round] = DIFFERENTIAL;
            let axle = on_case(case.axle);
            let half = Vec3::X * half;
            solids.push(cylinder(axle - half, axle + half, round));
            // Beside it a transfer case, with a nose back to the prop shaft's flange.
            if case.prop.is_some() {
                let flange = on_case(case.prop);
                let bevel = flange.with_z(axle.z);
                solids.push(cylinder(bevel - Vec3::X * TRANSFER, axle - half, 0.075));
                solids.push(cylinder(bevel, flange, 0.04));
            }
        }
        GearboxKind::Inline => {
            solids.push(between(
                Vec3::new(bell, -0.14, -0.1),
                Vec3::new(long, 0.09, 0.1),
            ));
            solids.push(cylinder(Vec3::X * long, on_case(case.prop), 0.055));
        }
        GearboxKind::Transaxle => {
            solids.push(between(
                Vec3::new(bell, -0.14, -TRANSAXLE),
                Vec3::new(long, 0.1, TRANSAXLE),
            ));
            if case.prop.is_some() {
                let flange = on_case(case.prop);
                solids.push(cylinder(flange.with_x(long), flange, 0.05));
            }
        }
    }
    (solids.into_iter())
        .map(|solid| shape("gearbox", solid, GEARBOX_ROCKS))
        .collect()
}

/// What a gearbox has at its ends, in its frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ends {
    /// Where its drive shafts go in, either side of its differential (none: an inline one).
    pub sides: Option<[Vec3; 2]>,
    /// The flange its prop shaft goes on, if it turns one.
    pub prop: Option<Vec3>,
    /// Its mount.
    pub mount: Vec3,
}

pub fn gearbox_ends(kind: GearboxKind, case: &Case) -> Ends {
    let (long, axle) = (case.long / 1000.0, on_case(case.axle));
    let prop = case.prop.map(|_| on_case(case.prop));
    let (sides, mount) = match kind {
        GearboxKind::Transverse => {
            let half = DIFFERENTIAL[0];
            // (Out of the transfer case's far side, where there's one.)
            let near = prop.map_or(axle.x - half, |flange| flange.x - TRANSFER);
            let sides = [near, axle.x + half].map(|x| axle.with_x(x));
            (Some(sides), Vec3::new(long, -0.02, 0.0))
        }
        GearboxKind::Inline => (None, Vec3::new(long - 0.05, -0.14, 0.0)),
        GearboxKind::Transaxle => {
            let sides = [-TRANSAXLE, TRANSAXLE].map(|z| axle.with_z(z));
            (Some(sides), Vec3::new(long, -0.08, 0.0))
        }
    };
    Ends { sides, prop, mount }
}

/// Where mounts put the crankshaft's middle of an engine of `family` in `bay` of a chassis with
/// `body`, unless they say otherwise (m: behind the front axle, right of the middle, over the
/// ground): as low as its sump goes, the bay's middle along the car; across it, with the
/// gearbox on its end, in the middle.
pub fn seat(body: &Body, bay: &EngineBay, family: &Family) -> [f32; 3] {
    let right = match bay.orientation {
        Orientation::Transverse => (TRANSVERSE - COVER - PULLEY) / 2.0,
        Orientation::Longitudinal => 0.0,
    };
    let up = body.floor + OVER_FLOOR + family.sizes.sump;
    [bay.engine_at, right, up]
}

/// An engine's frame at `seat` in `bay`, in the body's design frame: across the car its front
/// end to the right and its exhaust side to the back; along the car its front end away from the
/// gearbox.
pub fn frame(body: &Body, wheels: &Wheels, bay: &EngineBay, seat: [f32; 3]) -> Pose {
    let [back, right, up] = seat;
    let to = match bay.orientation {
        Orientation::Transverse => Vec3::X,
        Orientation::Longitudinal if bay.gearbox_at < bay.engine_at => Vec3::Z,
        Orientation::Longitudinal => Vec3::NEG_Z,
    };
    let at = Vec3::new(right, up, body.z(body.front_overhang + back, wheels));
    Pose::new(at, to, Vec3::Y).expect("two axes")
}

impl Chassis {
    /// Where the mounts made for `family` (its place in the catalogue's) put its crankshaft's
    /// middle in `bay` (the chassis' own, or an engine subframe's): see `seat`.
    pub fn engine_seat(&self, bay: &EngineBay, family: usize, made: &Family) -> [f32; 3] {
        (self.seats.iter())
            .filter(|_| std::ptr::eq(bay, &self.bay))
            .find_map(|(of, at)| (*of == family).then_some(*at))
            .unwrap_or_else(|| seat(&self.body, bay, made))
    }
}
