//! Suspension (double wishbone, MacPherson strut, single-pivot arm, live axle: `Linkage`)
//! as a 1-DOF kinematic linkage per corner.
//!
//! Seen from the front, chassis, lower arm, upright and upper arm form a four-bar linkage:
//! the lower arm angle θ fixes everything else. Each corner integrates θ (and the wheel's
//! spin) at a high rate against a frozen chassis, and reports the force it exerts on the
//! chassis back to the caller.
//!
//! Seen from the side (wishbones and struts), the steering axis leans back by its caster,
//! and the upright pitches about a side-view centre as the wheel travels
//! (`ArmGeometry::side_swing`): the patch and the hub move fore and aft, so braking at the
//! patch and driving through the shaft hold the body up (anti-dive, anti-lift,
//! anti-squat) through the generalised force alone.
//!
//! The bushings give (`ArmGeometry::compliance_steer` and the rest): the tire's force, a
//! little late (`BUSHING_LAG`), toes, cambers and moves the upright back from where the
//! linkage puts it (`Give`, `CornerPose::given`), quasi-statically: a pose offset, no
//! degree of freedom of its own.
//!
//! A live axle's two wheels sit on one beam: each corner's θ is its end's travel, and its
//! pose takes the other end's too (`Partner`): the beam's tilt is both wheels' camber, it
//! shifts sideways about its location (the roll centre) and yaws as the leaf springs move
//! its ends fore and aft (roll steer). The forces of the other end's tire and spring that
//! move this end come into its generalised force.

use crate::maths;
use bevy::prelude::*;

use super::GRAVITY;
use super::surface::Surface;
use super::tire::{Patch, RIB_AT, RIBS, TireForce, TireParams, Tread};
use crate::terrain::Terrain;

/// Wheel travel either side of the design ride height to the hard stops (m), whatever the
/// linkage: up, the bump rubber squashed solid (`bump_stop`); down, the damper at its full
/// length (the droop stop).
pub const TRAVEL_LIMIT: f32 = 0.12;
/// The hard stops' stiffness, in N per metre of wheel travel past the limit: the droop
/// stop's all of it; up, on top of the squashed rubber's own (its force there and its rate
/// carried on).
const BUMP_STOP: f32 = 250_000.0;
/// The bump rubber (a microcellular polyurethane jounce bumper on the damper's shaft): it
/// touches `AxleSetup::bumper` (m of wheel travel) short of the hard stop and squashes
/// over that, its force at the wheel growing from nothing, at first gently, then steeply
/// (a cube): `BUMPER_SOLID` (N) squashed solid, `BUMPER_LINEAR` of it from the linear
/// term. So a strike past the spring's reach is taken up over centimetres rather than at
/// the hard stop's edge, and a shorter rubber is the stiffer. Claude's numbers, to tune by
/// driving: solid about four corners' weights of a road car, the rate there a few times
/// the hard stop's.
const BUMPER_SOLID: f32 = 20_000.0;
const BUMPER_LINEAR: f32 = 0.2;
/// A corner without a damper: its stops' rubber damps the wheel while it's on the bump
/// rubber or past a stop (N·s per metre of wheel travel; about half critical for a hub's
/// mass on the stop). Undamped, a hub hanging on its droop stop (no spring, no wheel) rang
/// there for good and shook a light shell lying on the ground. Corners with a damper don't
/// count it (stock cars drive as before).
const BUMP_DAMPING: f32 = 2_000.0;
/// A live axle's leaf winding up under the axle's torque (per side): its stiffness
/// (N·m/rad), the housing's half's pitch inertia (kg·m²) and the leaf's damping (N·m·s,
/// ~0.15 of critical): wound and let go it rings at ~16 Hz, the frequency of axle tramp.
const LEAF_WINDUP: f32 = 12_000.0;
const HOUSING_INERTIA: f32 = 1.2;
const LEAF_DAMPING: f32 = 36.0;
/// How far a trailing arm's pivot axis is swept from across the car (radians, about 6°:
/// at the classic semi-trailing 20° the Bothy's inside rear wheel unloaded and locked
/// braking hard while turning, `brakes_without_rear_lock_or_spinning`).
const SEMI_TRAILING_SWEEP: f32 = 0.1;
/// How long the bushings take to take up a changed tire force (s, a first-order lag; the
/// time constant). Quick against anything one feels, yet several substeps long, so the
/// give can't chatter against the tire's force from one substep to the next. The loop it
/// closes with the tire's relaxation (force, toe, slip, force) has a gain well under one
/// at the bushings' rates (a tire's cornering stiffness times the compliance steer: a
/// tenth to a third), so it settles without ringing whatever the speed.
pub const BUSHING_LAG: f32 = 0.005;
/// The shaft speed (m/s) at which a damper's mean of bump and rebound is its axle's
/// linear `damping`'s (`Valving`): a brisk road input's, past the knees, short of a kerb's
/// strike.
pub const REFERENCE_SPEED: f32 = 0.25;

/// How a corner's wheel is located: what moves it as the suspension travels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Linkage {
    /// Double wishbone (a multi-link is one with virtual points): lower and upper arm,
    /// the upright between their ball joints, the coilover on the lower arm.
    #[default]
    Wishbone,
    /// MacPherson strut: a lower arm, and the strut rigid with the upright, sliding
    /// through its top mount (`upper_ball`, fixed to the body); the spring sits on the
    /// strut (`spring_arm_fraction` of the way from the lower ball joint to the top).
    Strut,
    /// One arm on a single pivot axis (`arm_axis` through `lower_pivot`, `arm_pivot_z`
    /// along the car from the axle): trailing (the axis across the car), semi-trailing
    /// (swept) or a swing axle (along it). The hub at `lower_ball`, the spring on the arm.
    Arm,
    /// A live axle on leaf springs: both wheels on one beam, θ each end's travel (m). The
    /// leaf's front eye at `lower_pivot` (`arm_pivot_z` ahead of the axle), its seat on the
    /// beam at `lower_ball`, the spring's top at `spring_top`; the beam held sideways at
    /// `upper_pivot`'s height (the roll centre). See `ArmGeometry::axle_pose`.
    LiveAxle,
}

impl Linkage {
    pub const ALL: [Linkage; 4] = [
        Linkage::Wishbone,
        Linkage::Strut,
        Linkage::Arm,
        Linkage::LiveAxle,
    ];

    /// What it's called, for people.
    pub fn name(self) -> &'static str {
        match self {
            Linkage::Wishbone => "double wishbone",
            Linkage::Strut => "MacPherson strut",
            Linkage::Arm => "trailing arm",
            Linkage::LiveAxle => "live axle",
        }
    }
}

/// Linkage points in the front-view plane of a right-hand corner (x outward from the car's
/// centreline, y up from the centre of mass), at the design ride height.
/// Left corners are mirrored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmGeometry {
    pub linkage: Linkage,
    pub lower_pivot: Vec2,
    pub lower_ball: Vec2,
    pub upper_pivot: Vec2,
    pub upper_ball: Vec2,
    pub wheel_center: Vec2,
    /// Coilover top mount on the chassis.
    pub spring_top: Vec2,
    /// Where the coilover attaches to the lower arm, as a fraction from pivot to ball joint
    /// (a strut's spring seat: from the lower ball joint to the top mount).
    pub spring_arm_fraction: f32,
    /// Camber at design ride height, in radians (negative: top of the wheel leans inward).
    pub static_camber: f32,
    /// Toe of each wheel, in radians (positive: toe-in, the front of the wheel points
    /// inward).
    pub static_toe: f32,
    /// A single-pivot arm's axis (a unit vector in a right-hand corner's frame: x out, y
    /// up, z back) and how far its pivot is along the car from the axle (m; ahead: less
    /// than nothing).
    pub arm_axis: Vec3,
    pub arm_pivot_z: f32,
    /// A wishbone's or strut's steering axis leaning back (radians: its top behind its
    /// foot), and how far its foot, the lower ball joint, sits behind the axle (m; ahead:
    /// less than nothing). Seen from the side only: the front-view linkage is the same.
    /// Steered about it, the outside wheel leans in and the inside one out, and the
    /// wheels rise and fall.
    pub caster: f32,
    pub kingpin_z: f32,
    /// A wishbone's or strut's side view (a trailing arm and a live axle have their own):
    /// the upright pitches about a side-view instant centre as the wheel travels, so the
    /// hub and the patch move fore and aft and the caster changes. `side_swing` is the
    /// pitch per metre of travel (rad/m, the top going back for more: one over how far
    /// the centre is behind the axle, ahead of it less than nothing; 0 none), and
    /// `side_centre` the centre's height (m, in this frame). The braking force at the
    /// patch pushes along the patch's path (anti-dive, anti-lift), the drive through the
    /// shafts along the hub's (anti-squat), see `Corner::step`.
    pub side_swing: f32,
    pub side_centre: f32,
    /// The travel at the car's ride height (m, up): the side view and the bump steer count
    /// from there.
    pub ride: f32,
    /// A wishbone's or strut's bump steer: its toe-in per metre of travel from the ride
    /// height (rad/m; toe-out: less than nothing). In roll the outside wheel goes up and
    /// the inside one down, so it is roll steer too.
    pub toe_gain: f32,
    /// What the bushings give, any linkage (see `Give`): the toe-in (rad) and the camber
    /// (rad, the top out) per newton of the tire's force towards the car's middle
    /// (compliance steer and camber), and how far the upright moves back (m) and toes in
    /// (rad) per newton of it backwards (recession, and the toe change that comes with it).
    pub compliance_steer: f32,
    pub compliance_camber: f32,
    pub recession: f32,
    pub recession_steer: f32,
}

impl Default for ArmGeometry {
    fn default() -> Self {
        Self {
            linkage: Linkage::Wishbone,
            lower_pivot: Vec2::new(0.30, -0.22),
            lower_ball: Vec2::new(0.78, -0.22),
            // A shorter upper arm, angled so the arms converge inboard: negative camber gain
            // in bump and a roll centre a little above the ground.
            upper_pivot: Vec2::new(0.42, 0.03),
            upper_ball: Vec2::new(0.72, 0.08),
            wheel_center: Vec2::new(0.84, -0.09),
            spring_top: Vec2::new(0.55, 0.20),
            spring_arm_fraction: 0.7,
            static_camber: -0.02,
            static_toe: 0.0,
            arm_axis: Vec3::X,
            arm_pivot_z: 0.0,
            caster: 0.0,
            kingpin_z: 0.0,
            side_swing: 0.0,
            side_centre: 0.0,
            ride: 0.0,
            toe_gain: 0.0,
            compliance_steer: 0.0,
            compliance_camber: 0.0,
            recession: 0.0,
            recession_steer: 0.0,
        }
    }
}

impl ArmGeometry {
    /// A MacPherson strut corner of the default's proportions: the default's lower arm,
    /// the strut from its ball joint up to a top mount high in the tower, the spring on
    /// the strut.
    pub fn strut() -> Self {
        Self {
            linkage: Linkage::Strut,
            lower_pivot: Vec2::new(0.32, -0.22),
            lower_ball: Vec2::new(0.78, -0.22),
            // The top mount, leaning in (kingpin inclination ~12°).
            upper_pivot: Vec2::new(0.65, 0.40),
            upper_ball: Vec2::new(0.65, 0.40),
            wheel_center: Vec2::new(0.84, -0.09),
            spring_top: Vec2::new(0.65, 0.40),
            spring_arm_fraction: 0.55,
            ..Self::default()
        }
    }
    /// A semi-trailing arm: the pivot ahead of and inboard of the hub, a little above it
    /// (braking presses the rear down rather than lifting it), its axis swept `sweep`
    /// (radians; 0 a pure trailing arm) from across the car.
    pub fn semi_trailing(sweep: f32) -> Self {
        Self {
            linkage: Linkage::Arm,
            lower_pivot: Vec2::new(0.40, -0.05),
            lower_ball: Vec2::new(0.80, -0.09),
            upper_pivot: Vec2::new(0.40, -0.05),
            upper_ball: Vec2::new(0.80, 0.11),
            wheel_center: Vec2::new(0.84, -0.09),
            spring_top: Vec2::new(0.62, 0.22),
            spring_arm_fraction: 0.75,
            arm_axis: Vec3::new(maths::cos(sweep), 0.0, -maths::sin(sweep)),
            arm_pivot_z: -0.38,
            ..Self::default()
        }
    }

    /// A live axle on leaf springs (a sixties pony car's): the leaves' seats 0.18 m in
    /// from the wheels and a little under the beam, their front eyes 0.65 m ahead and 4 cm
    /// under the axle (each end moves forward as it rises: a little roll understeer), the
    /// beam held sideways at the seats' height (the roll centre ~0.3 m up).
    pub fn live_axle() -> Self {
        Self {
            linkage: Linkage::LiveAxle,
            lower_pivot: Vec2::new(0.66, -0.13),
            lower_ball: Vec2::new(0.66, -0.15),
            upper_pivot: Vec2::new(0.0, -0.12),
            upper_ball: Vec2::new(0.0, -0.12),
            wheel_center: Vec2::new(0.84, -0.09),
            spring_top: Vec2::new(0.66, 0.15),
            spring_arm_fraction: 0.0,
            static_camber: 0.0,
            static_toe: 0.0,
            arm_axis: Vec3::X,
            arm_pivot_z: -0.65,
            caster: 0.0,
            kingpin_z: 0.0,
            side_swing: 0.0,
            side_centre: 0.0,
            ride: 0.0,
            toe_gain: 0.0,
            compliance_steer: 0.0,
            compliance_camber: 0.0,
            recession: 0.0,
            recession_steer: 0.0,
        }
    }

    /// The stock geometry of a `linkage` (a semi-trailing arm swept `SEMI_TRAILING_SWEEP`).
    pub fn of(linkage: Linkage) -> Self {
        match linkage {
            Linkage::Wishbone => Self::default(),
            Linkage::Strut => Self::strut(),
            Linkage::Arm => Self::semi_trailing(SEMI_TRAILING_SWEEP),
            Linkage::LiveAxle => Self::live_axle(),
        }
    }

    /// The mechanical trail standing at the design height, unsteered, on a wheel of
    /// `radius` (m): how far ahead of the patch the steering axis meets the road. The
    /// axis leans back by `caster` from the lower ball joint (`kingpin_z` behind the
    /// axle), so more caster about the same joint is more trail.
    pub fn trail(&self, radius: f32) -> f32 {
        let above_road = self.lower_ball.y - (self.wheel_center.y - radius);
        above_road * maths::tan(self.caster) - self.kingpin_z
    }

    /// Every point of it moved by `shift` (to a car's track and wheel height).
    pub fn moved(mut self, shift: Vec2) -> Self {
        for point in [
            &mut self.lower_pivot,
            &mut self.lower_ball,
            &mut self.upper_pivot,
            &mut self.upper_ball,
            &mut self.wheel_center,
            &mut self.spring_top,
        ] {
            *point += shift;
        }
        self
    }
}

/// Solved linkage in the 2D front-view plane.
#[derive(Clone, Copy)]
struct Solved {
    lower_ball: Vec2,
    upper_ball: Vec2,
    wheel_center: Vec2,
    spring_bottom: Vec2,
    /// Upright rotation relative to the design pose (counter-clockwise from the front).
    upright_angle: f32,
}

impl ArmGeometry {
    /// Lower arm angle at design ride height (a live axle's end: no travel).
    pub fn design_angle(&self) -> f32 {
        if self.linkage == Linkage::LiveAxle {
            return 0.0;
        }
        (self.lower_ball - self.lower_pivot).to_angle()
    }

    /// The lower arm's angle (a live axle's travel) with the wheel `up` (m) from the design ride
    /// height.
    pub fn angle_at(&self, up: f32) -> f32 {
        let rise = |theta: f32| self.pose(theta, 0.0, 1.0, 0.0).wheel_center.y;
        let design = self.design_angle();
        let level = rise(design);
        let (mut low, mut high) = (design - 0.6, design + 0.6);
        for _ in 0..20 {
            let middle = (low + high) / 2.0;
            match rise(middle) - level < up {
                true => low = middle,
                false => high = middle,
            }
        }
        (low + high) / 2.0
    }

    /// What its poses share at any travel and steer (`Fixed`).
    fn fixed(&self) -> Fixed {
        match self.linkage {
            Linkage::Wishbone => Fixed {
                lower_len: self.lower_pivot.distance(self.lower_ball),
                upper_len: self.upper_pivot.distance(self.upper_ball),
                upright_len: self.lower_ball.distance(self.upper_ball),
                seat: 0.0,
                lean: maths::tan(self.caster),
            },
            Linkage::Strut => Fixed {
                lower_len: self.lower_pivot.distance(self.lower_ball),
                upper_len: 0.0,
                upright_len: 0.0,
                seat: (self.upper_ball - self.lower_ball).length() * self.spring_arm_fraction,
                lean: maths::tan(self.caster),
            },
            Linkage::Arm | Linkage::LiveAxle => Fixed::default(),
        }
    }

    /// The front-view linkage with the lower arm at `theta` (a wishbone's or a strut's).
    fn solve(&self, theta: f32, f: &Fixed) -> Solved {
        let lower_ball = self.lower_pivot + Vec2::from_angle(theta) * f.lower_len;
        let (upper_ball, upright_angle, spring_bottom) = match self.linkage {
            Linkage::Strut => {
                // The strut runs from the ball joint through the fixed top mount.
                let design = self.upper_ball - self.lower_ball;
                let now = self.upper_ball - lower_ball;
                let angle = design.angle_to(now);
                (
                    self.upper_ball,
                    angle,
                    lower_ball + now.normalize() * f.seat,
                )
            }
            _ => {
                let upper_ball =
                    circle_intersection(lower_ball, f.upright_len, self.upper_pivot, f.upper_len);
                let angle = (self.upper_ball - self.lower_ball).angle_to(upper_ball - lower_ball);
                let bottom = self.lower_pivot.lerp(lower_ball, self.spring_arm_fraction);
                (upper_ball, angle, bottom)
            }
        };
        Solved {
            lower_ball,
            upper_ball,
            wheel_center: lower_ball
                + Vec2::from_angle(upright_angle).rotate(self.wheel_center - self.lower_ball),
            spring_bottom,
            upright_angle,
        }
    }
}

/// Of the two intersections of circles (a, ra) and (b, rb), the one that lies outboard
/// of the line a→b (which is how the upper ball joint sits relative to the lower one).
fn circle_intersection(a: Vec2, ra: f32, b: Vec2, rb: f32) -> Vec2 {
    let d = a.distance(b);
    let dir = (b - a) / d;
    let along = (ra * ra - rb * rb + d * d) / (2.0 * d);
    let across = (ra * ra - along * along).max(0.0).sqrt();
    a + dir * along - dir.perp() * across
}

/// What a linkage's poses share at any travel and steer, worked out once (a corner's
/// substeps take it from `Kept`): a wishbone's arms' and upright's lengths, a strut's
/// spring seat's distance from the ball joint, and the steering axis' lean (the caster's
/// tangent). Nothing for an arm or a live axle.
#[derive(Clone, Copy, Debug, Default)]
struct Fixed {
    lower_len: f32,
    upper_len: f32,
    upright_len: f32,
    seat: f32,
    lean: f32,
}

/// A corner's linkage at one travel, as poses at any steer share it (`ArmGeometry::at`):
/// a wishbone's or a strut's front view solved; an arm's travel, a live axle's ends'.
#[derive(Clone, Copy)]
enum Travel {
    Solved(Solved),
    Arm(f32),
    Axle(f32, f32),
}

/// The linkage placed in the chassis frame for one corner.
#[derive(Clone, Copy, Debug, Default)]
pub struct CornerPose {
    pub lower_pivot: Vec3,
    pub upper_pivot: Vec3,
    pub lower_ball: Vec3,
    pub upper_ball: Vec3,
    pub wheel_center: Vec3,
    pub spring_top: Vec3,
    pub spring_bottom: Vec3,
    /// Orientation of the upright and wheel relative to the chassis (camber, then steer).
    pub upright: Quat,
    /// Camber relative to the chassis, in radians.
    pub camber: f32,
    /// How far the upright has pitched in the side view (rad, about the chassis' x: its
    /// top going back for more; see `ArmGeometry::side_swing`).
    pub pitch: f32,
}

/// What the bushings give under the tire's force: the upright toed in (rad), cambered (rad,
/// the top out) and moved back (m) from where the linkage puts it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Give {
    pub toe: f32,
    pub camber: f32,
    pub back: f32,
}

impl ArmGeometry {
    /// What the bushings give under `force` (N): towards the car's middle, and backwards
    /// (see `Corner::bushed`).
    pub fn give(&self, [inward, back]: [f32; 2]) -> Give {
        Give {
            toe: self.compliance_steer * inward + self.recession_steer * back,
            camber: self.compliance_camber * inward,
            back: self.recession * back,
        }
    }
}

/// What a `Give` does to a pose on one side, worked out once for all the poses it's put
/// on: the upright's turn, how far back it moves, and the camber it adds.
#[derive(Clone, Copy)]
struct Turned {
    turn: Quat,
    back: Vec3,
    camber: f32,
}

impl Give {
    /// What it does on the `side` (+1 right, -1 left): none when nothing gives.
    fn on(&self, side: f32) -> Option<Turned> {
        (*self != Give::default()).then(|| Turned {
            turn: Quat::from_rotation_y(side * self.toe)
                * Quat::from_rotation_z(-side * self.camber),
            back: Vec3::Z * self.back,
            camber: self.camber,
        })
    }
}

impl CornerPose {
    /// The pose with the upright where the bushings' `give` puts it, on the `side` (+1
    /// right, -1 left): turned about the hub (toe about the chassis' vertical, camber about
    /// its length) and moved back with its ball joints. The arms' inner ends stay.
    pub fn given(self, give: Give, side: f32) -> Self {
        self.turned(give.on(side))
    }

    /// `given` with the give's `Turned` worked out.
    fn turned(mut self, turned: Option<Turned>) -> Self {
        let Some(Turned { turn, back, camber }) = turned else {
            return self;
        };
        self.upright = turn * self.upright;
        self.wheel_center += back;
        self.lower_ball += back;
        self.upper_ball += back;
        self.camber += camber;
        self
    }

    /// The point on the upright that sits at the bottom of the tire.
    pub fn contact_point(&self, radius: f32) -> Vec3 {
        self.wheel_center + self.upright * Vec3::new(0.0, -radius, 0.0)
    }

    pub fn spring_length(&self) -> f32 {
        self.spring_top.distance(self.spring_bottom)
    }
}

/// What the stops push the wheel down with (N at the wheel, negative: up) `travel` m up
/// from the design ride height, on a bump rubber `bumper` m long: nothing between the droop
/// stop and the rubber; on the rubber, growing as `BUMPER_LINEAR` of its compression and
/// the rest as its cube to `BUMPER_SOLID` squashed solid at `TRAVEL_LIMIT`; past that its
/// force and rate carry on, the hard stop's `BUMP_STOP` on top. Down past `TRAVEL_LIMIT`,
/// the droop stop's `BUMP_STOP`.
pub fn bump_stop(travel: f32, bumper: f32) -> f32 {
    if travel < -TRAVEL_LIMIT {
        return BUMP_STOP * (travel + TRAVEL_LIMIT);
    }
    let bumper = bumper.clamp(1e-3, TRAVEL_LIMIT);
    let squashed = travel - (TRAVEL_LIMIT - bumper);
    if squashed <= 0.0 {
        return 0.0;
    }
    let (a, b) = (BUMPER_LINEAR, 1.0 - BUMPER_LINEAR);
    let x = squashed / bumper;
    if x <= 1.0 {
        return BUMPER_SOLID * (a * x + b * maths::powi(x, 3));
    }
    let rate = BUMPER_SOLID * (a + 3.0 * b) / bumper;
    BUMPER_SOLID + (rate + BUMP_STOP) * (squashed - bumper)
}

/// Suspension and wheel parameters shared by the corners of one axle.
#[derive(Clone, Copy, Debug)]
pub struct AxleSetup {
    pub geometry: ArmGeometry,
    /// How far under the design ride height the body stands on its springs (m; `stand`).
    pub stands: f32,
    /// Coilover spring rate (N/m) and damping (N·s/m), measured along the coilover: the
    /// damper's mean of its bump and rebound rates below the knee (`Valving`).
    pub spring_rate: f32,
    /// How long the coilover is with nothing on the spring (m; `springs::rest_length`).
    pub rest_length: f32,
    pub damping: f32,
    /// How the damper's force goes with its shaft's speed about `damping`.
    pub valving: Valving,
    /// The bump rubber's length (m of wheel travel from where it touches to the hard stop
    /// at `TRAVEL_LIMIT`; the damper's, `springs::Damper::bumper`), see `bump_stop`.
    pub bumper: f32,
    /// The anti-roll bar's rate at the wheels (N/m): the force on each wheel per metre one
    /// wheel has moved up relative to the other. 0 without a bar.
    pub roll_bar: f32,
    pub unsprung_mass: f32,
    pub wheel_inertia: f32,
    pub tire: TireParams,
    /// Whether the wheel touches the ground at all (false: no wheel, or nothing for it to
    /// hang on; the hub spins as a wheel in the air does) and whether it brakes (it has a
    /// brake). A corner without a spring has `spring_rate` 0 (only the bump stop holds
    /// it, on its bump rubber), without a damper `damping` 0, an axle without a bar
    /// `roll_bar` 0.
    pub contact: bool,
    pub braked: bool,
}

/// A damper's valving: how its force grows with the shaft's speed either way, about its
/// axle's `damping`. Rebound is stiffer than bump, as on road cars, so the body is held
/// down over a crest and a bump comes through softer. Past the knee the rate falls away
/// (digressive): a pothole's or a kerb's quick strike passes less force than the low
/// speeds' rate, which holds the body's slow motions (roll, pitch, heave), would.
///
/// `damping` (and the damping ratio `AxleSetup::tune` sets it from) is the linear damper
/// with the same mean force of bump and rebound at `REFERENCE_SPEED`: below the knee the
/// mean rate is higher by `scale`, past it lower. Holding the low speeds' mean to
/// `damping` instead softened every damper at a road's shaft speeds, and the wheels
/// travelled further into their bump stops over a kerb.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Valving {
    /// Rebound's rate over bump's below the knee.
    pub rebound: f32,
    /// The shaft speed (m/s) past which the rate falls to `past_knee` of itself.
    pub knee: f32,
    pub past_knee: f32,
    /// The clicks' factors on bump's and rebound's rate (1: as valved; an adjustable
    /// damper's `CarBuild::dampers`).
    pub bump_click: f32,
    pub rebound_click: f32,
}

impl Default for Valving {
    fn default() -> Self {
        Self::LINEAR
    }
}

impl Valving {
    /// The same both ways, linear (tests).
    pub const LINEAR: Self = Self {
        rebound: 1.0,
        knee: f32::INFINITY,
        past_knee: 1.0,
        bump_click: 1.0,
        rebound_click: 1.0,
    };

    /// The damper's force along the coilover (N, positive pushing it longer) at shaft
    /// speed `speed` (m/s, positive getting longer: rebound; negative: bump), with
    /// `damping` the mean rate below the knee (N·s/m). Continuous through the knee, so
    /// the corner's explicit step sees no jump.
    pub fn force(&self, damping: f32, speed: f32) -> f32 {
        let (share, click) = if speed > 0.0 {
            (
                2.0 * self.rebound / (1.0 + self.rebound),
                self.rebound_click,
            )
        } else {
            (2.0 / (1.0 + self.rebound), self.bump_click)
        };
        let fast = speed.abs();
        let past = (fast - self.knee).max(0.0);
        -speed.signum()
            * damping
            * self.scale()
            * share
            * click
            * (fast - past * (1.0 - self.past_knee))
    }

    /// The factor on `damping` below the knee that makes the mean of bump and rebound
    /// at `REFERENCE_SPEED` what a linear damper of `damping` gives there.
    pub fn scale(&self) -> f32 {
        let past = (REFERENCE_SPEED - self.knee).max(0.0);
        REFERENCE_SPEED / (REFERENCE_SPEED - past * (1.0 - self.past_knee))
    }
}

impl ArmGeometry {
    /// The corner's pose with the lower arm at `theta` and the upright steered by `steer`,
    /// on the `side` (+1 right, -1 left) of an axle at `axle_z`.
    /// (A live axle's other end at the same travel: the beam moving up and down level.)
    pub fn pose(&self, theta: f32, steer: f32, side: f32, axle_z: f32) -> CornerPose {
        self.pose_with(theta, theta, steer, side, axle_z)
    }

    /// The corner's pose, a live axle's with its other end at `other` (any other linkage
    /// ignores it).
    pub fn pose_with(
        &self,
        theta: f32,
        other: f32,
        steer: f32,
        side: f32,
        axle_z: f32,
    ) -> CornerPose {
        let f = self.fixed();
        self.placed(&self.at(theta, other, &f), steer, side, axle_z, &f)
    }

    /// The linkage at the travel `theta` (a live axle's other end at `other`), for poses
    /// at any steer (`placed`).
    fn at(&self, theta: f32, other: f32, f: &Fixed) -> Travel {
        match self.linkage {
            Linkage::Arm => Travel::Arm(theta),
            Linkage::LiveAxle => Travel::Axle(theta, other),
            Linkage::Wishbone | Linkage::Strut => Travel::Solved(self.solve(theta, f)),
        }
    }

    /// The corner's pose at `travel`, steered by `steer` (see `pose_with`).
    fn placed(&self, travel: &Travel, steer: f32, side: f32, axle_z: f32, f: &Fixed) -> CornerPose {
        let g = self;
        let l = match *travel {
            Travel::Arm(theta) => return g.arm_pose(theta, steer, side, axle_z),
            Travel::Axle(theta, other) => return g.axle_pose(theta, other, steer, side, axle_z),
            Travel::Solved(l) => l,
        };
        let to_3d = |p: Vec2| Vec3::new(side * p.x, p.y, axle_z);
        let camber = g.static_camber - l.upright_angle;
        // The upright pitches about the side view's centre as the wheel travels from the
        // ride height (to first order: each point on it moves only fore and aft, its
        // height the front view's).
        let travel = l.wheel_center.y - g.wheel_center.y - g.ride;
        let pitch = g.side_swing * travel;
        let pitched = |p: Vec3| p + Vec3::Z * (pitch * (p.y - g.side_centre));
        // The ball joints on the steering axis, leaning back by the caster from the lower
        // one, `kingpin_z` behind the axle.
        let on_axis = |p: Vec2| {
            let back = g.kingpin_z + (p.y - l.lower_ball.y) * f.lean;
            pitched(Vec3::new(side * p.x, p.y, axle_z + back))
        };
        let (lower_ball, upper_ball) = (on_axis(l.lower_ball), on_axis(l.upper_ball));
        // Steering turns the upright about the kingpin axis through both ball joints, from
        // its toe angle, which bump steer changes with the travel (positive steer turns left,
        // towards -x, the left side).
        let steer = steer + side * (g.static_toe + g.toe_gain * travel);
        let steer = Quat::from_axis_angle((upper_ball - lower_ball).normalize(), steer);
        let wheel_center = pitched(to_3d(l.wheel_center));
        CornerPose {
            lower_pivot: to_3d(g.lower_pivot),
            upper_pivot: to_3d(g.upper_pivot),
            lower_ball,
            upper_ball,
            wheel_center: lower_ball + steer * (wheel_center - lower_ball),
            spring_top: to_3d(g.spring_top),
            spring_bottom: to_3d(l.spring_bottom),
            upright: steer * Quat::from_rotation_x(pitch) * Quat::from_rotation_z(-side * camber),
            camber,
            pitch,
        }
    }
}

impl ArmGeometry {
    /// A single-pivot arm's pose: everything on the arm turned about its axis by `theta`
    /// past the design angle (up for more), the hub steered (and toed) about the vertical.
    fn arm_pose(&self, theta: f32, steer: f32, side: f32, axle_z: f32) -> CornerPose {
        let g = self;
        let to_3d = |p: Vec2| Vec3::new(side * p.x, p.y, axle_z);
        let pivot = Vec3::new(
            side * g.lower_pivot.x,
            g.lower_pivot.y,
            axle_z + g.arm_pivot_z,
        );
        // Mirrored to the left: the axis's x flips, and so does the way it turns.
        let axis = Vec3::new(side * g.arm_axis.x, g.arm_axis.y, g.arm_axis.z).normalize();
        let turn = Quat::from_axis_angle(axis, -side * (theta - g.design_angle()));
        let on_arm = |p: Vec3| pivot + turn * (p - pivot);
        let hub = on_arm(to_3d(g.lower_ball));
        let spring_bottom = on_arm(pivot.lerp(to_3d(g.lower_ball), g.spring_arm_fraction));
        let steer = Quat::from_rotation_y(steer + side * g.static_toe);
        // The hub turns with the arm, but a wheel is round: only the axle's direction
        // counts (no pitch about it), so the patch stays below the centre.
        let axle = turn * steer * Quat::from_rotation_z(-side * g.static_camber) * Vec3::X;
        let upright = Quat::from_rotation_arc(Vec3::X, axle.normalize());
        // The camber the turned upright has (its axle's lean).
        let camber = -side * maths::asin(axle.y.clamp(-1.0, 1.0));
        let wheel_center = on_arm(to_3d(g.wheel_center));
        CornerPose {
            lower_pivot: pivot,
            upper_pivot: pivot,
            lower_ball: hub,
            upper_ball: hub + upright * Vec3::new(0.0, 0.3, 0.0),
            wheel_center,
            spring_top: to_3d(g.spring_top),
            spring_bottom,
            upright,
            camber,
            pitch: 0.0,
        }
    }
}

impl ArmGeometry {
    /// A live axle's end with its own travel `theta` and the other end's `other` (m): the
    /// beam tilts by their difference over the track (both wheels' camber against the
    /// body), shifts sideways as it turns about where it's held (`upper_pivot`'s height),
    /// and yaws as the leaves' front halves swing each end fore and aft (from their eyes,
    /// `lower_pivot`, `arm_pivot_z` ahead). The leaf's seat (where its spring acts) is on
    /// the beam, so the other end's travel moves it too.
    fn axle_pose(&self, theta: f32, other: f32, steer: f32, side: f32, axle_z: f32) -> CornerPose {
        let g = self;
        let half = g.wheel_center.x;
        let track = 2.0 * half;
        // The beam's tilt (this end up), and how far it moves out sideways for it.
        let tilt = (theta - other) / track;
        let out = (g.upper_pivot.y - g.wheel_center.y) * tilt;
        // Each end goes back by this much as it rises (forward: less than nothing).
        let swing = (g.lower_pivot.y - g.wheel_center.y) / -g.arm_pivot_z;
        let (back, other_back) = (swing * theta, swing * other);
        // The beam's height and its ends' fore and aft at `x` out from the middle.
        let along = |x: f32| (x + half) / track;
        let height = |x: f32| g.wheel_center.y + other + (theta - other) * along(x);
        let behind = |x: f32| other_back + (back - other_back) * along(x);
        let to_3d = |x: f32, y: f32, z: f32| Vec3::new(side * x, y, axle_z + z);
        let wheel_center = to_3d(half + out, g.wheel_center.y + theta, back);
        let seat = g.lower_ball.x;
        let spring_bottom = to_3d(
            seat + out,
            height(seat) + g.lower_ball.y - g.wheel_center.y,
            behind(seat),
        );
        // The ends' fore and aft yaw the beam: this end back turns the wheels away from
        // its side (positive steer turns left).
        let yaw = side * (other_back - back) / track;
        let camber = g.static_camber - tilt;
        let steer = Quat::from_rotation_y(steer + side * g.static_toe + yaw);
        let upright = steer * Quat::from_rotation_z(-side * camber);
        CornerPose {
            lower_pivot: to_3d(seat, g.lower_pivot.y, g.arm_pivot_z),
            upper_pivot: to_3d(out, height(0.0), behind(0.0)),
            lower_ball: spring_bottom,
            upper_ball: wheel_center,
            wheel_center,
            spring_top: to_3d(g.spring_top.x, g.spring_top.y, 0.0),
            spring_bottom,
            upright,
            camber,
            pitch: 0.0,
        }
    }
}

/// What a corner's linkage does, for people: the roll centre's height over the ground
/// (m) and how much negative camber it gains in 10 mm of bump (degrees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Character {
    pub roll_centre: f32,
    pub camber_gain: f32,
}

impl ArmGeometry {
    /// Its `Character` on a wheel of `radius` (worked out from the moving contact patch:
    /// the roll centre is where the line from the patch square to its path meets the
    /// car's middle).
    pub fn character(&self, radius: f32) -> Character {
        const EPS: f32 = 1e-3;
        let theta = self.design_angle();
        let contact = |pose: &CornerPose| pose.contact_point(radius);
        // (A live axle's in roll: its other end going the other way.)
        let other = |d: f32| match self.linkage {
            Linkage::LiveAxle => theta - d,
            _ => theta + d,
        };
        let [minus, now, plus] =
            [-EPS, 0.0, EPS].map(|d| self.pose_with(theta + d, other(d), 0.0, 1.0, 0.0));
        let (low, high) = (contact(&minus), contact(&plus));
        let moved = high - low;
        let at = contact(&now);
        // Across the path, towards the middle of the car.
        let across = Vec2::new(moved.y, -moved.x);
        let reach = if across.x.abs() > 1e-9 {
            -at.x / across.x
        } else {
            0.0
        };
        let roll_centre = (at.y + reach * across.y - at.y).clamp(-1.0, 2.0);
        let rise = plus.wheel_center.y - minus.wheel_center.y;
        let camber_gain = if rise.abs() > 1e-9 {
            (minus.camber - plus.camber).to_degrees() / rise * 0.01
        } else {
            0.0
        };
        Character {
            roll_centre,
            camber_gain,
        }
    }
}

impl AxleSetup {
    /// Sets the spring and damper for a ride `frequency` (Hz) and damping ratio of
    /// `corner_mass` of sprung mass on the wheel, through the linkage's motion ratio.
    #[cfg(test)]
    pub fn tune(&mut self, frequency: f32, damping_ratio: f32, corner_mass: f32) {
        let d = Derivatives::at(self, self.geometry.design_angle(), 0.0, 1.0, 0.0);
        // Spring travel per wheel travel.
        let ratio = maths::powi(d.length / d.contact.y, 2);
        let wheel_rate = corner_mass * maths::powi(std::f32::consts::TAU * frequency, 2);
        self.spring_rate = wheel_rate / ratio;
        self.damping = 2.0 * damping_ratio * (wheel_rate * corner_mass).sqrt() / ratio;
    }

    /// The spring's rate at the wheel (N/m of wheel travel), through the linkage's motion
    /// ratio at the design ride height.
    pub fn wheel_rate(&self) -> f32 {
        let d = Derivatives::at(self, self.geometry.design_angle(), 0.0, 1.0, 0.0);
        self.spring_rate * maths::powi(d.length / d.contact.y, 2)
    }

    /// The coilover's `rest_length` that has the body stand `lower` (m) under the design ride
    /// height with `corner_mass` of sprung mass on the wheel: the spring's generalised force (and
    /// the bump rubber's, that low) balances the tire load at that angle.
    #[cfg(test)]
    pub fn rest_for(&self, lower: f32, corner_mass: f32) -> f32 {
        self.held(lower, self.standing_load(corner_mass))
    }

    /// What the ground pushes a wheel up with, standing with `corner_mass` of sprung mass on it (N).
    fn standing_load(&self, corner_mass: f32) -> f32 {
        (corner_mass + self.unsprung_mass) * -GRAVITY.y
    }

    /// How long the spring has to be with nothing on it (`rest_length`) for the wheel to be `up` (m)
    /// from the design ride height with the ground pushing it with `load` (N).
    fn held(&self, up: f32, load: f32) -> f32 {
        // (Over a wide step: the poses' angles are too coarse for a fine one, `Vec2::angle_to`.)
        const WIDE: f32 = 0.03;
        let g = &self.geometry;
        let r = self.tire.radius;
        let pose = |theta: f32| g.pose(theta, 0.0, 1.0, 0.0);
        let design = g.design_angle();
        let rise = |theta: f32| {
            let (plus, minus) = (pose(theta + WIDE), pose(theta - WIDE));
            let per = |a: f32, b: f32| (a - b) / (2.0 * WIDE);
            [
                per(plus.wheel_center.y, minus.wheel_center.y),
                per(plus.contact_point(r).y, minus.contact_point(r).y),
                per(plus.spring_length(), minus.spring_length()),
            ]
        };
        let theta = design + up / rise(design)[0];
        let [center, contact, length] = rise(theta);
        let push = load * contact + self.unsprung_mass * GRAVITY.y * center;
        let stop = bump_stop(up, self.bumper) * center;
        pose(theta).spring_length() - (push - stop) / length / self.spring_rate
    }

    /// Sets how the body stands on the springs with `corner_mass` of sprung mass on the wheel:
    /// `stands` (to a tenth of a millimetre), and the height the linkage's side view and bump steer
    /// count from (`ArmGeometry::ride`), in steps of half a centimetre: the one there where the
    /// corner's own step (`Derivatives`, coarser) balances best.
    pub fn stand(&mut self, corner_mass: f32) {
        const STEPS: f32 = 200.0;
        let load = self.standing_load(corner_mass);
        let up = self.travel_under(load);
        // (Never a nothing with a sign.)
        self.stands = (up * 1e4).round() / 1e4 + 0.0;
        let off = |step: f32| {
            let mut theta = self.geometry.design_angle();
            let mut d = Derivatives::at(self, theta, 0.0, 1.0, 0.0);
            let up = step / STEPS;
            if up != 0.0 {
                theta += up / d.center.y;
                d = Derivatives::at(self, theta, 0.0, 1.0, 0.0);
            }
            let push = load * d.contact.y + self.unsprung_mass * GRAVITY.y * d.center.y;
            let preload = -(push - bump_stop(up, self.bumper) * d.center.y) / d.length;
            (d.pose.spring_length() + preload / self.spring_rate - self.rest_length).abs()
        };
        let near = (up * STEPS).round();
        let steps = [0.0, -1.0, 1.0, -2.0, 2.0].map(|by| near + by);
        let best = steps.into_iter().min_by(|a, b| off(*a).total_cmp(&off(*b)));
        self.geometry.ride = best.unwrap_or(near) / STEPS + 0.0;
    }

    /// How far up from the design ride height (m) a hard bump sends the wheel, the ground pushing it
    /// with three times what it does standing, `corner_mass` of sprung mass on it: some way into the
    /// bump rubber, further with a softer or a shorter spring.
    pub fn bumped(&self, corner_mass: f32) -> f32 {
        const HARD: f32 = 3.0;
        self.travel_under(HARD * self.standing_load(corner_mass))
    }

    /// How far up from the design ride height the wheel is with the ground pushing it with `load`
    /// (N), at rest: between the stops.
    pub fn travel_under(&self, load: f32) -> f32 {
        // (The further up, the shorter the spring that holds it there.)
        let (mut low, mut high) = (-TRAVEL_LIMIT, TRAVEL_LIMIT);
        for _ in 0..20 {
            let middle = (low + high) / 2.0;
            match self.held(middle, load) > self.rest_length {
                true => low = middle,
                false => high = middle,
            }
        }
        (low + high) / 2.0
    }
}

/// The pose plus derivatives of the key points with respect to θ (by central differences).
struct Derivatives {
    pose: CornerPose,
    /// The linkage at the pose's travel (a live axle's other end where it is).
    travel: Travel,
    center: Vec3,
    contact: Vec3,
    length: f32,
    /// The upright's pitch (rad per rad of θ, see `CornerPose::pitch`).
    pitch: f32,
}

/// Step for the central differences of a linkage's points (rad, or a live axle's m).
const EPS: f32 = 1e-4;

impl Derivatives {
    fn at(axle: &AxleSetup, theta: f32, steer: f32, side: f32, axle_z: f32) -> Self {
        let f = axle.geometry.fixed();
        Self::with(axle, theta, None, steer, side, axle_z, Give::default(), &f)
    }

    /// With the bushings' `give`; a live axle's end's with its other end held at `other`,
    /// or with none moving with it (the beam level, as `ArmGeometry::pose` has it).
    #[allow(clippy::too_many_arguments)]
    fn with(
        axle: &AxleSetup,
        theta: f32,
        other: Option<f32>,
        steer: f32,
        side: f32,
        axle_z: f32,
        give: Give,
        f: &Fixed,
    ) -> Self {
        let (g, r, turned) = (&axle.geometry, axle.tire.radius, give.on(side));
        let at = |t: f32| g.at(t, other.unwrap_or(t), f);
        let travel = at(theta);
        let pose = |t: f32| g.placed(&at(t), steer, side, axle_z, f).turned(turned);
        let (plus, minus) = (pose(theta + EPS), pose(theta - EPS));
        Self {
            center: (plus.wheel_center - minus.wheel_center) / (2.0 * EPS),
            contact: (plus.contact_point(r) - minus.contact_point(r)) / (2.0 * EPS),
            length: (plus.spring_length() - minus.spring_length()) / (2.0 * EPS),
            pitch: (plus.pitch - minus.pitch) / (2.0 * EPS),
            pose: g.placed(&travel, steer, side, axle_z, f).turned(turned),
            travel,
        }
    }
}

/// What a corner's substeps share, worked out once a chassis step from its `AxleSetup`:
/// its linkage's `Fixed` and its tire's `TireParams::shapes` (a popped tire's are its
/// own: `TireParams::flat` keeps the compound's shapes).
pub struct Kept {
    fixed: Fixed,
    shapes: [f32; 2],
}

impl Kept {
    pub fn of(axle: &AxleSetup) -> Self {
        Self {
            fixed: axle.geometry.fixed(),
            shapes: axle.tire.shapes(),
        }
    }
}

/// The other end of a live axle's beam as it was when the substep began: its travel and
/// its rate, and its tire's force on the chassis (world frame, from the substep before).
#[derive(Clone, Copy, Debug, Default)]
pub struct Partner {
    pub theta: f32,
    pub theta_dot: f32,
    pub force: Vec3,
    /// Its spring's rate and its damper's damping and valving (its corner's
    /// `AxleSetup`'s: `damping` 0 where it has none).
    pub spring_rate: f32,
    pub damping: f32,
    pub valving: Valving,
}

/// How a live axle's two ends move each other: this end's hub with the other end's
/// travel, the other end's patch and spring with this end's, and that spring's length and
/// rate.
struct Coupling {
    partner: Partner,
    /// This hub's and this spring's motion per metre of the other end's travel.
    center: Vec3,
    own_length: f32,
    /// The other end's patch and spring length per metre of this end's travel.
    contact: Vec3,
    length: f32,
    /// The other end's spring: how long, and how fast it's getting longer.
    spring_length: f32,
    spring_rate: f32,
}

impl Coupling {
    fn of(
        axle: &AxleSetup,
        theta: f32,
        theta_dot: f32,
        partner: Partner,
        steer: f32,
        side: f32,
        axle_z: f32,
    ) -> Self {
        let (g, r, other) = (&axle.geometry, axle.tire.radius, partner.theta);
        let own = |t: f32, o: f32| g.pose_with(t, o, steer, side, axle_z);
        let theirs = |t: f32, o: f32| g.pose_with(o, t, steer, -side, axle_z);
        let per = |a: f32, b: f32| (a - b) / (2.0 * EPS);
        let (up, down) = (own(theta, other + EPS), own(theta, other - EPS));
        let (lifted, dropped) = (theirs(theta + EPS, other), theirs(theta - EPS, other));
        let (rising, falling) = (theirs(theta, other + EPS), theirs(theta, other - EPS));
        let length = per(lifted.spring_length(), dropped.spring_length());
        let their_own = per(rising.spring_length(), falling.spring_length());
        Self {
            partner,
            center: (up.wheel_center - down.wheel_center) / (2.0 * EPS),
            own_length: per(up.spring_length(), down.spring_length()),
            contact: (lifted.contact_point(r) - dropped.contact_point(r)) / (2.0 * EPS),
            length,
            spring_length: theirs(theta, other).spring_length(),
            spring_rate: their_own * partner.theta_dot + length * theta_dot,
        }
    }
}

/// The chassis state a corner integrates against during its substeps.
pub struct ChassisFrame {
    pub position: Vec3,
    pub rotation: Quat,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
}

impl ChassisFrame {
    fn point_velocity(&self, point: Vec3) -> Vec3 {
        self.velocity + self.angular_velocity.cross(point - self.position)
    }
}

/// Where and how the tire touches the ground, for telemetry and debug drawing.
#[derive(Clone, Copy, Debug, Default)]
pub struct Contact {
    pub point: Vec3,
    pub normal: Vec3,
    pub load: f32,
    /// What the ground is.
    pub surface: Surface,
    /// What each rib carries and grips.
    pub patch: Patch,
    pub tire: TireForce,
    /// Total tire force in world space.
    pub force: Vec3,
}

#[derive(Clone, Debug)]
pub struct Corner {
    /// +1 for right-hand corners, -1 for left.
    pub side: f32,
    /// Longitudinal position of the axle in the chassis frame.
    pub axle_z: f32,
    pub front: bool,
    /// Lower arm angle and its rate.
    pub theta: f32,
    pub theta_dot: f32,
    /// Wheel spin rate (rad/s, positive rolls forward) and accumulated angle for rendering.
    pub omega: f32,
    pub spin: f32,
    /// The tire's rubber: temperatures and wear.
    pub tread: Tread,
    /// The brake: its temperature and pads.
    pub brake: crate::physics::brakes::BrakeState,
    /// The slips the tire acts on (the slip ratio, and the slip angle's tangent): they lag
    /// the patch's motion as the carcass flexes, see `TireParams::rolling`.
    pub slips: [f32; 2],
    // Inputs, set by the car before each step.
    pub steer: f32,
    /// How fast `steer` is turning (rad/s): the patch sweeps across the road as the wheel
    /// turns about its axis, and the tire feels it.
    pub steer_rate: f32,
    pub drive_torque: f32,
    /// What the anti-roll bar pushes the wheel up with (N, in the chassis frame), from how
    /// far this wheel is up relative to the other one on the axle.
    pub bar_force: f32,
    /// Extra inertia coupled to the wheel by the drivetrain (the engine, through the gears).
    pub drive_inertia: f32,
    /// How much the drive torque falls per rad/s the wheel turns faster than
    /// `drive_omega` (N·m·s; a torque converter's, 0 otherwise): the wheel's spin takes it
    /// implicitly, as the drive is stiff against a spinning wheel's small inertia.
    pub drive_damping: f32,
    pub drive_omega: f32,
    pub brake_torque: f32,
    // Outputs of the last substep.
    pub pose: CornerPose,
    pub contact: Option<Contact>,
    pub travel: f32,
    /// A live axle's housing (this end's half), turned by the axle's torque against its
    /// leaf (rad, positive turned by the drive) and how fast.
    pub windup: f32,
    pub windup_rate: f32,
    /// The tire's force the bushings have taken up (N, in the chassis' frame: towards the
    /// car's middle, and backwards), lagging the tire's by `BUSHING_LAG`; what they give
    /// for it is `ArmGeometry::give`.
    pub bushed: [f32; 2],
}

impl Corner {
    pub fn new(axle: &AxleSetup, side: f32, axle_z: f32, front: bool) -> Self {
        let theta = axle.geometry.design_angle();
        Self {
            side,
            axle_z,
            front,
            theta,
            theta_dot: 0.0,
            omega: 0.0,
            spin: 0.0,
            tread: Tread::default(),
            brake: Default::default(),
            slips: [0.0; 2],
            steer: 0.0,
            steer_rate: 0.0,
            drive_torque: 0.0,
            bar_force: 0.0,
            drive_inertia: 0.0,
            drive_damping: 0.0,
            drive_omega: 0.0,
            brake_torque: 0.0,
            pose: axle.geometry.pose(theta, 0.0, side, axle_z),
            contact: None,
            travel: 0.0,
            windup: 0.0,
            windup_rate: 0.0,
            bushed: [0.0; 2],
        }
    }

    /// The tire the corner rolls on (`tire` its axle's) and the tread it rolls on: its own,
    /// or once popped flat (`TireParams::flat`) on a tread whose state doesn't count.
    pub fn rolls_on(&self, tire: &TireParams) -> (TireParams, Tread) {
        if self.tread.popped() {
            (tire.flat(), Tread::default())
        } else {
            (*tire, self.tread)
        }
    }

    /// Advances the corner by `dt` against a frozen chassis (its ground found among
    /// `near`'s, whose box holds every point it looks at), adding the force it exerts on the
    /// chassis (and the torque of that force about `chassis.position`) to `force`/`torque`.
    /// A live axle's end takes the other end (`partner`) as it was when the substep began.
    /// `kept` is `Kept::of(axle)`. The road is `wet` (0 dry, 1 soaked): less grip, and the
    /// tread cooled by the water.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        dt: f32,
        axle: &AxleSetup,
        kept: &Kept,
        spring_rest_length: f32,
        chassis: &ChassisFrame,
        terrain: &Terrain,
        near: &crate::terrain::GroundNear,
        partner: Option<Partner>,
        wet: f32,
        force: &mut Vec3,
        torque: &mut Vec3,
    ) {
        // A popped tire rolls flat, on a tread whose state doesn't count; its own tread
        // only cools.
        let own = axle.tire;
        let popped = self.tread.popped();
        let (tire, tread) = self.rolls_on(&own);
        let flat;
        let axle = if popped {
            flat = AxleSetup { tire, ..*axle };
            &flat
        } else {
            axle
        };
        let tire = &axle.tire;
        let (theta, steer, side, z) = (self.theta, self.steer, self.side, self.axle_z);
        // The upright where the bushings have it under the tire's force so far.
        let give = axle.geometry.give(self.bushed);
        let (g, f) = (&axle.geometry, &kept.fixed);
        let d = Derivatives::with(
            axle,
            theta,
            partner.map(|p| p.theta),
            steer,
            side,
            z,
            give,
            f,
        );
        let coupling =
            partner.map(|p| Coupling::of(axle, theta, self.theta_dot, p, steer, side, z));
        let pose = d.pose;
        let to_world = |p: Vec3| chassis.position + chassis.rotation * p;

        let center = to_world(pose.wheel_center);
        let axle_dir = chassis.rotation * (pose.upright * Vec3::X);
        let mut hub_velocity =
            chassis.point_velocity(center) + chassis.rotation * (d.center * self.theta_dot);
        // A live axle's hub moves with its other end too.
        if let Some(c) = &coupling {
            hub_velocity += chassis.rotation * (c.center * c.partner.theta_dot);
        }
        // A steered wheel's patch sweeps as it turns about the steering axis (its trail
        // behind where the axis meets the road).
        // (The linkage at this travel as the pose has it; a live axle's beam level.)
        if self.steer_rate != 0.0 {
            let travel = match d.travel {
                Travel::Axle(theta, _) => Travel::Axle(theta, theta),
                travel => travel,
            };
            let at = |steer: f32| {
                let pose = g.placed(&travel, steer, side, z, f);
                pose.contact_point(tire.radius)
            };
            let swept = (at(steer + EPS) - at(steer - EPS)) / (2.0 * EPS);
            hub_velocity += chassis.rotation * (swept * self.steer_rate);
        }

        // Each rib's lowest point (perpendicular to the axle, towards the road), and how far
        // it reaches into the ground below it along the road's normal.
        let up = chassis.rotation * Vec3::Y;
        let below = center - (up - axle_dir * axle_dir.dot(up)).normalize() * tire.radius;
        let ground = terrain.ground_in(near, below.x, below.z, below.y);
        let (n, surface) = (ground.normal, ground.surface);
        let down = -(n - axle_dir * axle_dir.dot(n)).normalize();
        let outside = axle_dir * self.side;
        let ribs = RIB_AT.map(|u| center + outside * (u * tire.width / 2.0) + down * tire.radius);
        let depth = ribs.map(|q| ((terrain.height_under_in(near, q) - q.y) * n.y).min(tire.radius));

        // Without ground contact the wheel just spins up under drive torque.
        let inertia = axle.wheel_inertia + self.drive_inertia;
        // A converter's drive, falling as the wheel turns faster, taken implicitly.
        let (drive, damped) = if self.drive_damping > 0.0 {
            (
                self.drive_torque - self.drive_damping * (self.omega - self.drive_omega),
                dt * self.drive_damping,
            )
        } else {
            (self.drive_torque, 0.0)
        };
        let mut omega = if damped > 0.0 {
            self.omega + drive / (inertia + damped) * dt
        } else {
            self.omega + self.drive_torque / inertia * dt
        };
        let touching = axle.contact && depth.iter().any(|&d| d > 0.0);
        let patch = touching.then(|| {
            let outward = self.contact.map_or(0.0, |c| c.tire.fy) * self.side;
            let camber = -maths::asin(axle_dir.dot(n).clamp(-1.0, 1.0));
            let mut patch = tire.patch(depth, -hub_velocity.dot(n), outward, camber, &tread);
            let ground = surface.grip_in(wet, tire.compound.wet);
            patch.grip = patch.grip.map(|g| g * ground);
            let forward = n.cross(axle_dir).normalize();
            let right = forward.cross(n);
            let (vx, vy) = (hub_velocity.dot(forward), hub_velocity.dot(right));
            // The carcass flexes and the patch takes up the slips as it rolls (all but the
            // slip ratio's the same at any spin).
            let relaxation = tire.relaxation(&patch, &tread, self.slips, kept.shapes);
            let rolling = tire.rolling(self.slips, vx, vy, &relaxation, &patch, dt);
            let force = |omega| tire.rolled(&rolling, omega, &patch).1;

            // Wheel spin is the stiffest part of the system: update it implicitly by
            // linearising the longitudinal force (through the slip it takes up this step)
            // around the current spin rate.
            let f0 = force(self.omega);
            let nudged = force(self.omega + 0.01);
            let df_domega = (nudged.fx - f0.fx) / 0.01;
            omega = if damped > 0.0 {
                self.omega
                    + dt * (drive - tire.radius * f0.fx)
                        / (inertia + dt * tire.radius * df_domega.max(0.0) + damped)
            } else {
                self.omega
                    + dt * (self.drive_torque - tire.radius * f0.fx)
                        / (inertia + dt * tire.radius * df_domega.max(0.0))
            };
            (patch, n, forward, right, vx, vy, rolling)
        });
        let spun = self.omega;
        self.omega = apply_brake(omega, self.brake_torque, inertia, dt);
        self.spin += self.omega * dt;
        // What the drive shaft turns the wheel with: the drive, less what spins up the
        // engine's side (the brakes and the tire act on the upright, the shaft from the
        // body).
        let shaft = drive - self.drive_inertia * (self.omega - spun) / dt;

        let omega = self.omega;
        let speed = hub_velocity.length();
        let Some((patch, normal, forward, right, vx, vy, rolling)) =
            patch.filter(|p| p.0.load() > 0.0)
        else {
            // Off the ground, the carcass springs back.
            self.slips = [0.0; 2];
            own.heat(&mut self.tread, None, 0.0, 0.0, speed, wet, dt);
            self.contact = None;
            return self.finish(
                dt,
                axle,
                spring_rest_length,
                chassis,
                (&d, coupling.as_ref()),
                None,
                shaft,
                force,
                torque,
            );
        };
        let (slips, tire_force) = tire.rolled(&rolling, omega, &patch);
        self.slips = slips;
        // The rubber slides at the difference between the wheel's rim and the road along,
        // and at the sideways speed across.
        let slide_x = omega * tire.radius - vx;
        if popped {
            own.heat(&mut self.tread, None, 0.0, 0.0, speed, wet, dt);
        } else {
            tire.heat(
                &mut self.tread,
                Some((&tire_force, &patch)),
                slide_x,
                vy,
                vx,
                wet,
                dt,
            );
            // Too much pressure, or the cords worn through: it pops.
            if tire.bursts(&self.tread) {
                self.tread.cords = 1.0;
            }
        }
        let load = patch.load();
        // The patch's centre: the ribs' points on the road, by their load.
        let point = (0..RIBS)
            .map(|rib| (ribs[rib] + normal * depth[rib]) * patch.loads[rib])
            .sum::<Vec3>()
            / load;
        let contact = Contact {
            point,
            normal,
            load,
            surface,
            patch,
            tire: tire_force,
            force: normal * load + forward * tire_force.fx + right * tire_force.fy,
        };
        self.contact = Some(contact);
        self.finish(
            dt,
            axle,
            spring_rest_length,
            chassis,
            (&d, coupling.as_ref()),
            Some(contact),
            shaft,
            force,
            torque,
        );
    }

    /// The rest of a step once the tire's force is known: the linkage moves under it, the
    /// spring, the damper and gravity, and passes it on to the chassis.
    #[allow(clippy::too_many_arguments)]
    fn finish(
        &mut self,
        dt: f32,
        axle: &AxleSetup,
        spring_rest_length: f32,
        chassis: &ChassisFrame,
        (d, coupling): (&Derivatives, Option<&Coupling>),
        contact: Option<Contact>,
        shaft: f32,
        force: &mut Vec3,
        torque: &mut Vec3,
    ) {
        let pose = d.pose;
        let to_world = |p: Vec3| chassis.position + chassis.rotation * p;
        let center = to_world(pose.wheel_center);
        let tire_force = contact.map_or(Vec3::ZERO, |c| c.force);

        // Generalised force on θ by virtual work: each force times the θ-derivative of the
        // point it acts on. The spring/damper act along the coilover.
        let to_local = chassis.rotation.inverse();
        let spring = axle.spring_rate * (spring_rest_length - pose.spring_length());
        let travel = pose.wheel_center.y - axle.geometry.wheel_center.y;
        let stopped = bump_stop(travel, axle.bumper);
        let mut bump_stop = -stopped * d.center.y;
        if axle.damping == 0.0 && stopped != 0.0 {
            bump_stop -= BUMP_DAMPING * d.center.y * d.center.y * self.theta_dot;
        }
        let mut q = (to_local * tire_force).dot(d.contact)
            + (to_local * GRAVITY * axle.unsprung_mass).dot(d.center)
            + spring * d.length
            + self.bar_force * d.center.y
            + bump_stop
            // The drive shaft's torque (from the body, rolling the wheel forward: about
            // -x) works on the upright as it pitches. With the tire's force at the patch
            // that is the drive's share of it pushing along the hub's path, not the
            // patch's: the brakes are on the upright, the shaft's other end on the body.
            - shaft * d.pitch;
        match coupling {
            None => q += axle.valving.force(axle.damping, d.length * self.theta_dot) * d.length,
            // A live axle's end: its damper also moves with the other end, and the other
            // end's tire, spring and damper push this one through the beam.
            Some(c) => {
                let rate = d.length * self.theta_dot + c.own_length * c.partner.theta_dot;
                let theirs = c.partner.spring_rate * (spring_rest_length - c.spring_length)
                    + (c.partner.valving).force(c.partner.damping, c.spring_rate);
                q += axle.valving.force(axle.damping, rate) * d.length
                    + theirs * c.length
                    + (to_local * c.partner.force).dot(c.contact);
            }
        }
        // A live axle's housing takes the axle's torque (the tire's drive or the drums'
        // hold), winding its leaf up; the wound leaf pushes the axle down and lifts the
        // body at its front eye. So the torque reaches the body through the leaf, late and
        // springy: the tire's longitudinal force acts on the body at the hub, not at its
        // patch, and the leaf's pull at the eye (in steady state the same moment).
        let mut couple = Vec3::ZERO;
        if coupling.is_some() {
            let (fx, forward) = contact.map_or((0.0, Vec3::ZERO), |c| {
                let axle_dir = chassis.rotation * (pose.upright * Vec3::X);
                (c.tire.fx, c.normal.cross(axle_dir).normalize_or_zero())
            });
            let wound =
                fx * axle.tire.radius - LEAF_WINDUP * self.windup - LEAF_DAMPING * self.windup_rate;
            self.windup_rate += wound / HOUSING_INERTIA * dt;
            self.windup += self.windup_rate * dt;
            let pull = LEAF_WINDUP * self.windup / -axle.geometry.arm_pivot_z;
            q -= pull * d.center.y;
            let patch = contact.map_or(center, |c| c.point);
            let eye = to_world(pose.lower_pivot);
            let up = chassis.rotation * Vec3::Y;
            couple = (eye - center).cross(up * pull) - (patch - center).cross(forward * fx);
        }
        let inertia = axle.unsprung_mass * d.center.length_squared();
        let theta_ddot = q / inertia;
        self.theta_dot += theta_ddot * dt;
        self.theta += self.theta_dot * dt;

        // Everything acting on the unsprung mass that doesn't accelerate it goes into the
        // chassis: the tire force at the contact patch, plus gravity minus inertia at the hub.
        let hub_force = GRAVITY * axle.unsprung_mass
            - chassis.rotation * (d.center * theta_ddot) * axle.unsprung_mass;
        let contact_point = contact.map_or(center, |c| c.point);
        *force += tire_force + hub_force;
        *torque += (contact_point - chassis.position).cross(tire_force)
            + (center - chassis.position).cross(hub_force)
            + couple;

        self.pose = pose;
        self.travel = travel;
        self.take_up(to_local * tire_force, dt);
    }

    /// The bushings take up the tire's force `local` (N, in the chassis' frame) over `dt`,
    /// `BUSHING_LAG` late (stepped implicitly: steady for any step).
    pub fn take_up(&mut self, local: Vec3, dt: f32) {
        let share = dt / (BUSHING_LAG + dt);
        let now = [-self.side * local.x, local.z];
        for (bushed, now) in self.bushed.iter_mut().zip(now) {
            *bushed += (now - *bushed) * share;
        }
    }
}

/// Brakes act as friction: they slow the wheel down but never reverse it.
fn apply_brake(omega: f32, brake_torque: f32, inertia: f32, dt: f32) -> f32 {
    let dw = brake_torque / inertia * dt;
    omega.signum() * (omega.abs() - dw).max(0.0)
}

crate::snapshot::snapshot!(Corner {
    theta,
    theta_dot,
    omega,
    spin,
    tread,
    brake,
    slips,
    steer,
    steer_rate,
    drive_torque,
    bar_force,
    drive_inertia,
    drive_damping,
    drive_omega,
    brake_torque,
    contact,
    travel,
    windup,
    windup_rate,
    bushed,
});

crate::snapshot::snapshot!(Contact {
    point,
    normal,
    load,
    surface,
    patch,
    tire,
    force
});

#[cfg(test)]
mod tests {
    use super::*;

    fn axle() -> AxleSetup {
        AxleSetup {
            geometry: ArmGeometry::default(),
            stands: 0.0,
            spring_rate: 80_000.0,
            rest_length: 0.5,
            damping: 5_000.0,
            valving: Valving::LINEAR,
            bumper: 0.05,
            roll_bar: 0.0,
            unsprung_mass: 40.0,
            wheel_inertia: 1.2,
            tire: TireParams::default(),
            contact: true,
            braked: true,
        }
    }

    #[test]
    fn solve_reproduces_design_pose() {
        let g = ArmGeometry::default();
        let l = g.solve(g.design_angle(), &g.fixed());
        assert!(l.upper_ball.distance(g.upper_ball) < 1e-5);
        assert!(l.wheel_center.distance(g.wheel_center) < 1e-5);
        assert!(l.upright_angle.abs() < 1e-5);
    }

    #[test]
    fn toe_in_points_both_wheels_inward() {
        let mut a = axle();
        a.geometry.static_toe = 1f32.to_radians();
        let theta = a.geometry.design_angle();
        for side in [-1.0, 1.0] {
            let forward = a.geometry.pose(theta, 0.0, side, 0.0).upright * Vec3::NEG_Z;
            // Forward is -z; the wheel on the +x side points a little towards -x.
            assert!(forward.x * side < -0.01, "side {side}: {forward}");
        }
    }

    #[test]
    fn short_upper_arm_gains_negative_camber_in_bump() {
        let a = axle();
        let theta = a.geometry.design_angle();
        let bump = a.geometry.pose(theta + 0.1, 0.0, 1.0, 0.0);
        assert!(bump.camber < a.geometry.static_camber);
        assert!(bump.wheel_center.y > a.geometry.wheel_center.y);
    }

    /// Every kind of linkage moves the wheel up as θ grows, holds its design pose at the
    /// design angle, and has a plausible roll centre and camber gain: a strut gains less
    /// camber than the wishbones and has its roll centre lower down, a semi-trailing arm
    /// gains camber, a pure trailing arm none.
    #[test]
    fn every_linkage_moves_up_and_says_what_it_does() {
        let radius = 0.3;
        let kinds = [
            ("wishbone", ArmGeometry::default()),
            ("strut", ArmGeometry::strut()),
            ("semi-trailing", ArmGeometry::semi_trailing(0.35)),
            ("trailing", ArmGeometry::semi_trailing(0.0)),
        ];
        let mut seen = Vec::new();
        for (name, g) in kinds {
            let theta = g.design_angle();
            let design = g.pose(theta, 0.0, 1.0, 0.0);
            assert!(
                design
                    .wheel_center
                    .distance(Vec3::new(g.wheel_center.x, g.wheel_center.y, 0.0))
                    < 1e-4,
                "{name}"
            );
            assert!((design.camber - g.static_camber).abs() < 1e-4, "{name}");
            let up = g.pose(theta + 0.05, 0.0, 1.0, 0.0);
            assert!(up.wheel_center.y > design.wheel_center.y, "{name}");
            // The left is the right mirrored.
            let left = g.pose(theta + 0.05, 0.0, -1.0, 0.0);
            assert!(
                (left.wheel_center.x + up.wheel_center.x).abs() < 1e-4,
                "{name}"
            );
            assert!((left.camber - up.camber).abs() < 1e-4, "{name}");
            let c = g.character(radius);
            println!(
                "{name}: roll centre {:.0} mm, camber gain {:.2}°/10 mm",
                c.roll_centre * 1000.0,
                c.camber_gain
            );
            seen.push(c);
        }
        let [wishbone, strut, semi, trailing] = [seen[0], seen[1], seen[2], seen[3]];
        assert!(wishbone.camber_gain > strut.camber_gain && strut.camber_gain > 0.0);
        assert!(semi.camber_gain > 0.05 && trailing.camber_gain.abs() < 0.01);
        assert!((-0.05..0.25).contains(&wishbone.roll_centre));
        assert!((-0.05..0.25).contains(&strut.roll_centre));
    }

    /// A damper's force against its shaft's speed: rebound `rebound` times bump's below
    /// the knee, linear up to it, `past_knee` of the rate past it, continuous through it,
    /// and the mean of bump and rebound at `REFERENCE_SPEED` the linear damper's.
    #[test]
    fn dampers_are_stiffer_in_rebound_and_digressive() {
        let damping = 3_000.0;
        let v = Valving {
            rebound: 1.8,
            knee: 0.1,
            past_knee: 0.4,
            ..Valving::LINEAR
        };
        let force = |speed: f32| v.force(damping, speed);
        // Resisting either way, rebound the stiffer.
        assert!(force(0.05) < 0.0 && force(-0.05) > 0.0);
        assert!((force(0.05) / force(-0.05) + 1.8).abs() < 1e-4);
        assert!((force(0.6) / force(-0.6) + 1.8).abs() < 1e-4);
        // Linear below the knee, the rate past it `past_knee` of that.
        let low = force(0.08) - force(0.04);
        assert!((low / (force(0.04) - force(0.0)) - 1.0).abs() < 1e-4);
        let high = (force(0.5) - force(0.3)) / 0.2;
        assert!((high / (low / 0.04) - 0.4).abs() < 1e-3, "{high} {low}");
        let knee = v.knee;
        assert!((force(knee + 1e-4) - force(knee - 1e-4)).abs() < 1.0);
        // The mean at the reference speed.
        let mean = (force(-REFERENCE_SPEED) - force(REFERENCE_SPEED)) / 2.0;
        assert!(
            (mean / (damping * REFERENCE_SPEED) - 1.0).abs() < 1e-4,
            "{mean}"
        );
        // So below the knee it's stiffer than the linear damper, well past it softer.
        let mean_at = |speed: f32| (force(-speed) - force(speed)) / 2.0 / speed;
        assert!(mean_at(0.05) > damping && mean_at(1.0) < 0.75 * damping);
        // Linear valving is the plain damper.
        let linear = Valving::LINEAR.force(damping, 0.7);
        assert!((linear + damping * 0.7).abs() < 1e-2);
    }

    /// The bump rubber: nothing until it touches its length short of the hard stop, then
    /// gently, then steeply (its rate rising all the way), solid at the hard stop with
    /// the hard stop's rate on top past it; a shorter rubber (the lowered cars') is the
    /// stiffer. Down, nothing until the droop stop.
    #[test]
    fn bump_rubbers_are_progressive_with_a_gap() {
        let [stock, sport, track] = ["harlow.2-3t", "harlow.5-0", "harlow.5-0-drift"]
            .map(|trim| crate::car::CarSetup::named(trim).front.bumper);
        assert!(stock > sport && sport > track, "{stock} {sport} {track}");
        for bumper in [stock, sport, track] {
            let touch = TRAVEL_LIMIT - bumper;
            assert_eq!(bump_stop(touch - 0.001, bumper), 0.0);
            assert_eq!(bump_stop(0.0, bumper), 0.0);
            assert!(bump_stop(touch + 0.001, bumper) > 0.0);
            // Its rate rises across it: each step squashes it harder than the one before.
            let steps: Vec<f32> = (0..=10)
                .map(|i| bump_stop(touch + bumper * i as f32 / 10.0, bumper))
                .collect();
            let rates: Vec<f32> = steps.windows(2).map(|w| w[1] - w[0]).collect();
            assert!(rates.windows(2).all(|r| r[1] > r[0]), "{rates:?}");
            // Half squashed it carries a fifth of what it does solid; the last tenth's
            // rate is many times the first's.
            let half = bump_stop(touch + bumper / 2.0, bumper);
            assert!((0.15..0.25).contains(&(half / BUMPER_SOLID)), "{half}");
            assert!(rates[9] > 8.0 * rates[0], "{rates:?}");
            assert!((bump_stop(TRAVEL_LIMIT, bumper) - BUMPER_SOLID).abs() < 1.0);
            // Past solid, its rate and the hard stop's.
            let past = bump_stop(TRAVEL_LIMIT + 0.01, bumper) - BUMPER_SOLID;
            assert!(past > 0.01 * BUMP_STOP + rates[9], "{past}");
        }
        // The same travel into the rubber: the shorter one pushes harder.
        let into = |bumper: f32| bump_stop(TRAVEL_LIMIT - bumper + 0.02, bumper);
        assert!(into(track) > into(sport) && into(sport) > into(stock));
        // Down: nothing until the droop stop, then linear.
        assert_eq!(bump_stop(-TRAVEL_LIMIT + 0.001, stock), 0.0);
        let droop = bump_stop(-TRAVEL_LIMIT - 0.01, stock);
        assert!((droop + 0.01 * BUMP_STOP).abs() < 1.0, "{droop}");
    }

    #[test]
    fn tuned_springs_hold_the_ride_frequency() {
        // The stock four-bar: 275 kg a corner at about 1.7 Hz takes a spring a little
        // softer than the 90 kN/m it used to have, and four times the mass needs four
        // times the spring.
        let mut a = axle();
        a.tune(1.7, 0.3, 275.0);
        assert!(
            (55_000.0..80_000.0).contains(&a.spring_rate),
            "{}",
            a.spring_rate
        );
        assert!((2_500.0..5_000.0).contains(&a.damping), "{}", a.damping);
        let spring = a.spring_rate;
        a.tune(1.7, 0.3, 1100.0);
        assert!((a.spring_rate / spring - 4.0).abs() < 1e-3);
    }

    /// The side view: the upright pitches about its centre as the wheel travels, so the
    /// patch moves along the line square to the one up to the centre (forward in bump at
    /// the front for anti-dive, back at the rear) and the hub along its own, flatter by the
    /// wheel's radius over the arm; the caster grows in bump at the front. It counts from
    /// the ride height.
    #[test]
    fn the_side_view_moves_patch_and_hub_fore_and_aft() {
        let radius = 0.3;
        let (angle, arm) = (6f32.to_radians(), 3.0);
        for front in [true, false] {
            let mut g = ArmGeometry::default();
            g.side_swing = if front { 1.0 / arm } else { -1.0 / arm };
            g.side_centre = g.wheel_center.y - radius + arm * maths::tan(angle);
            let theta = g.design_angle();
            let design = g.pose(theta, 0.0, 1.0, 0.0);
            assert!(design.pitch.abs() < 1e-6 && design.wheel_center.z.abs() < 1e-6);
            let (low, high) = (
                g.pose(theta - 0.01, 0.0, 1.0, 0.0),
                g.pose(theta + 0.01, 0.0, 1.0, 0.0),
            );
            let rise = high.wheel_center.y - low.wheel_center.y;
            let back = |p: Vec3, q: Vec3| (q.z - p.z) / rise;
            let patch = back(low.contact_point(radius), high.contact_point(radius));
            let hub = back(low.wheel_center, high.wheel_center);
            let ahead = if front { -1.0 } else { 1.0 };
            assert!(
                (patch - ahead * maths::tan(angle)).abs() < 1e-3,
                "{front}: {patch}"
            );
            assert!(
                (hub - ahead * (maths::tan(angle) - radius / arm)).abs() < 1e-3,
                "{front}: {hub}"
            );
            let pitch = (high.pitch - low.pitch) / rise;
            assert!((pitch - g.side_swing).abs() < 1e-3, "{front}: {pitch}");
            // The steering axis leans back further in bump at the front.
            let caster = |p: &CornerPose| {
                maths::atan2(
                    p.upper_ball.z - p.lower_ball.z,
                    p.upper_ball.y - p.lower_ball.y,
                )
            };
            assert!((caster(&high) > caster(&low)) == front);
            // Lowered 2 cm, it stands unpitched 2 cm up.
            g.ride = 0.02;
            let lifted = g.pose(theta + 0.02 / (rise / 0.02), 0.0, 1.0, 0.0);
            assert!(lifted.pitch.abs() < 1e-4, "{}", lifted.pitch);
        }
    }

    /// Bump steer: each wheel toes in by its gain per metre it goes up from the ride
    /// height (both sides alike, mirrored), on top of its static toe.
    #[test]
    fn bump_steer_toes_the_wheels_by_the_travel() {
        let mut g = ArmGeometry::strut();
        g.static_toe = 0.2f32.to_radians();
        g.toe_gain = 4f32.to_radians();
        g.ride = 0.01;
        let theta = g.design_angle();
        let rise = |t: f32| g.pose(t, 0.0, 1.0, 0.0).wheel_center.y - g.wheel_center.y;
        for side in [-1.0, 1.0] {
            // A wheel's toe-in: its heading towards the car's middle.
            let toe = |t: f32| {
                let forward = g.pose(t, 0.0, side, 0.0).upright * Vec3::NEG_Z;
                maths::atan2(-side * forward.x, -forward.z)
            };
            for t in [theta - 0.05, theta, theta + 0.05] {
                let wanted = g.static_toe + g.toe_gain * (rise(t) - g.ride);
                // (Turned about the leaning steering axis, the heading turns a little less.)
                let off = (toe(t) - wanted).abs();
                assert!(
                    off < 0.03 * wanted.abs() + 1e-5,
                    "{side}: {} {wanted}",
                    toe(t)
                );
            }
        }
    }

    /// The bushings: under a steady tire force each corner toes, cambers and moves back by
    /// its coefficients times the force (both sides alike, mirrored), and takes the force
    /// up `BUSHING_LAG` late. Fed a force at a factor, it gives that factor of it.
    #[test]
    fn the_bushings_give_by_the_tires_force() {
        let mut g = ArmGeometry::strut();
        let per_kn = |degrees: f32| degrees.to_radians() / 1000.0;
        g.compliance_steer = per_kn(-0.15);
        g.compliance_camber = per_kn(0.15);
        g.recession = 2.0e-6;
        g.recession_steer = per_kn(0.03);
        let a = AxleSetup {
            geometry: g,
            ..axle()
        };
        let theta = g.design_angle();
        let dt = 1.0 / 1200.0;
        // 4 kN towards the car's middle, 3 kN back (braking).
        let (inward, back) = (4000.0, 3000.0);
        for side in [-1.0, 1.0] {
            let mut corner = Corner::new(&a, side, 0.0, true);
            let force = Vec3::new(-side * inward, 0.0, back);
            // One lag's time in: about 60 % taken up (stepped implicitly).
            let lag = (BUSHING_LAG / dt).round() as usize;
            for _ in 0..lag {
                corner.take_up(force, dt);
            }
            let share = corner.bushed[0] / inward;
            assert!((0.55..0.7).contains(&share), "{share}");
            for _ in 0..200 {
                corner.take_up(force, dt);
            }
            assert!(
                (corner.bushed[0] - inward).abs() < 1.0,
                "{:?}",
                corner.bushed
            );
            assert!((corner.bushed[1] - back).abs() < 1.0, "{:?}", corner.bushed);
            let rigid = g.pose(theta, 0.0, side, 0.0);
            let given = rigid.given(g.give(corner.bushed), side);
            // Toe-in: the heading towards the car's middle; camber: the axle's lean up
            // outwards.
            let toe = |p: &CornerPose| {
                let forward = p.upright * Vec3::NEG_Z;
                maths::atan2(-side * forward.x, -forward.z)
            };
            let camber = |p: &CornerPose| -side * maths::asin((p.upright * Vec3::X).y);
            let toed = toe(&given) - toe(&rigid);
            let wanted = g.compliance_steer * inward + g.recession_steer * back;
            assert!(
                (toed - wanted).abs() < 0.02 * wanted.abs(),
                "{side}: {toed} {wanted}"
            );
            let cambered = camber(&given) - camber(&rigid);
            let wanted = g.compliance_camber * inward;
            assert!(
                (cambered - wanted).abs() < 0.02 * wanted.abs(),
                "{side}: {cambered} {wanted}"
            );
            assert!((given.camber - rigid.camber - wanted).abs() < 1e-6);
            let moved = given.wheel_center - rigid.wheel_center;
            assert!(
                (moved - Vec3::Z * g.recession * back).length() < 1e-6,
                "{moved}"
            );
            // At a factor (a stiffer part's), that factor of it.
            let mut stiff = g;
            for coefficient in [
                &mut stiff.compliance_steer,
                &mut stiff.compliance_camber,
                &mut stiff.recession,
                &mut stiff.recession_steer,
            ] {
                *coefficient *= 0.4;
            }
            let (all, part) = (g.give(corner.bushed), stiff.give(corner.bushed));
            assert!((part.toe - 0.4 * all.toe).abs() < 1e-9);
            assert!((part.camber - 0.4 * all.camber).abs() < 1e-9);
            assert!((part.back - 0.4 * all.back).abs() < 1e-9);
        }
    }

    #[test]
    fn preload_compresses_spring() {
        let a = axle();
        let pose = a.geometry.pose(a.geometry.design_angle(), 0.0, 1.0, 0.0);
        assert!(a.rest_for(0.0, 300.0) > pose.spring_length());
    }

    /// A live axle (at the Corwin's track and wheels): both wheels on one beam. Up and down
    /// together they keep their camber; one end up tilts both alike (the other wheel's top
    /// out, this one's in, their axles in one line), shifts the beam sideways and yaws it a
    /// little the way that steers the car out of a bend (roll understeer); its roll centre
    /// sits about at the leaves' seats, near 0.3 m up.
    #[test]
    fn a_live_axle_tilts_both_wheels_together() {
        let radius = 0.3213;
        let g = ArmGeometry::live_axle().moved(Vec2::new(0.715 - 0.84, radius - 0.52 + 0.09));
        let half = g.wheel_center.x;
        let (right, left) = (1.0, -1.0);
        let level = g.pose(0.05, 0.0, right, 1.0);
        assert!(level.camber.abs() < 1e-6, "{}", level.camber);
        assert!((level.wheel_center.y - g.wheel_center.y - 0.05).abs() < 1e-5);
        // The right end 5 cm up, the left where it was.
        let bumped = g.pose_with(0.05, 0.0, 0.0, right, 1.0);
        let other = g.pose_with(0.0, 0.05, 0.0, left, 1.0);
        let tilt = 0.05 / (2.0 * half);
        assert!((bumped.camber + tilt).abs() < 1e-5, "{}", bumped.camber);
        assert!((other.camber - tilt).abs() < 1e-5, "{}", other.camber);
        let axis = |pose: &CornerPose| pose.upright * Vec3::X;
        assert!(axis(&bumped).cross(axis(&other)).length() < 1e-4);
        // The left wheel's centre stays at its height but moves sideways with the beam.
        assert!((other.wheel_center.y - g.wheel_center.y).abs() < 1e-6);
        let moved = (other.wheel_center.x - level.wheel_center.x * left).abs();
        assert!(moved > 1e-4, "{moved}");
        // Roll understeer: the raised end comes forward, steering both wheels left.
        let forward = Vec3::Y.cross(axis(&bumped));
        assert!(bumped.wheel_center.z < g.pose(0.0, 0.0, right, 1.0).wheel_center.z);
        assert!(forward.x < 0.0, "{forward}");
        let c = g.character(radius);
        println!("live axle: roll centre {:.0} mm", c.roll_centre * 1000.0);
        assert!((0.25..0.35).contains(&c.roll_centre), "{}", c.roll_centre);
        // The spring on the beam sits in from the wheel: the other end's travel moves it
        // too, by its share across.
        let spring =
            |theta: f32, other: f32| g.pose_with(theta, other, 0.0, right, 1.0).spring_length();
        let own = (spring(0.0, 0.0) - spring(0.01, 0.0)) / 0.01;
        let theirs = (spring(0.0, 0.0) - spring(0.0, 0.01)) / 0.01;
        assert!(
            (own + theirs - 1.0).abs() < 1e-3 && theirs > 0.05,
            "{own} {theirs}"
        );
    }
}
