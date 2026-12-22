//! Springs and dampers as parts: what a spring's file and a damper's say (`Spring`, `Damper`), and
//! where the two have the car stand (`rest_length`; `AxleSetup::stand` solves it).
//!
//! A corner's spring sits between a seat on the damper (or, a leaf, the axle) and the car's body,
//! `TOP` under where the linkage's line ends. A spring is as stiff as it's made and as long as it's
//! made, whatever the car weighs: a softer or a shorter one lets the car down, a heavier engine
//! too. A damper with a threaded body has its seat on a perch that turns up and down (a coilover):
//! it takes any spring of its diameter, and sets the height.

/// How far under the upper end of a corner's spring line (`ArmGeometry::spring_top`) the spring's
/// upper seat is: the top mount and what holds it (m).
pub const TOP: f32 = 0.03;
/// Spring steel's shear modulus (Pa).
const STEEL: f32 = 79.3e9;

/// How a spring is made (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub enum Spring {
    /// Wound of wire this thick, this wide inside: of as many turns as make its rate (`turns`).
    Coil { inner: f32, wire: f32 },
    /// A pack of so many leaves: how wide and how thick each is, and how far ahead of the axle and
    /// behind it the main one's eyes are.
    Leaf {
        leaves: u8,
        width: f32,
        thick: f32,
        eyes: [f32; 2],
    },
}

/// A size a spring is made in: how stiff it is (N/m along it), and how long with nothing on it
/// (m): a coil from end to end, a leaf's camber (how far its middle hangs under its eyes).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Sprung {
    pub rate: f32,
    pub free: f32,
}

impl Sprung {
    pub fn fine(&self) -> bool {
        (1_000.0..=1_000_000.0).contains(&self.rate) && (0.02..=1.0).contains(&self.free)
    }

    /// How it's written: "55.6 N/mm × 374 mm".
    pub fn label(&self) -> String {
        format!("{:.1} N/mm × {:.0} mm", self.rate / 1e3, self.free * 1e3)
    }
}

impl Spring {
    pub fn fine(&self) -> bool {
        match *self {
            Spring::Coil { inner, wire } => {
                (30.0..=250.0).contains(&inner) && (4.0..=30.0).contains(&wire)
            }
            Spring::Leaf {
                leaves,
                width,
                thick,
                eyes,
            } => {
                (1..=12).contains(&leaves)
                    && (30.0..=120.0).contains(&width)
                    && (3.0..=20.0).contains(&thick)
                    && eyes.iter().all(|eye| (300.0..=1200.0).contains(eye))
            }
        }
    }

    /// How many turns a coil of `rate` (N/m) has: the fewer the stiffer (none in a leaf).
    pub fn turns(&self, rate: f32) -> f32 {
        let Spring::Coil { inner, wire } = *self else {
            return 0.0;
        };
        let (wire, across) = (wire / 1000.0, (inner + wire) / 1000.0);
        STEEL * wire * wire * wire * wire / (8.0 * across * across * across * rate)
    }

    /// How short one of `rate` is with its turns on each other (m; a leaf never is).
    pub fn solid(&self, rate: f32) -> f32 {
        match *self {
            Spring::Coil { wire, .. } => self.turns(rate) * wire / 1000.0,
            Spring::Leaf { .. } => 0.0,
        }
    }
}

/// A damper, a strut's or a shock absorber: how it's valved (`suspension::Valving`; how stiff is
/// its size's) and how it's built (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Damper {
    /// `Valving`'s: rebound's rate over bump's, the shaft speed (m/s) past which the rate falls,
    /// and to what share.
    pub rebound: f32,
    pub knee: f32,
    pub past_knee: f32,
    /// The bump rubber on its shaft (mm of wheel travel to the hard stop).
    pub bumper: f32,
    /// Its bump and rebound are set in clicks (`chassis::CLICKS`).
    #[cfg_attr(any(test, server), serde(default))]
    pub clicks: bool,
    /// How far over its lower end the spring's lower seat is.
    pub seat: f32,
    /// A threaded body's: the seat is a perch on it. None: a seat welded on, for the car's own
    /// springs.
    #[cfg_attr(any(test, server), serde(default))]
    pub thread: Option<Thread>,
    /// A strut's: where its knuckle clamps it, out and up of the hub's bearing. (A shock absorber's
    /// lower end is on the arm, or the axle.)
    #[cfg_attr(any(test, server), serde(default))]
    pub foot: Option<[f32; 2]>,
    /// How far behind the axle a shock absorber stands, its spring with it (less than nothing: ahead):
    /// beside a drive shaft, which goes to the hub over the axle.
    #[cfg_attr(any(test, server), serde(default))]
    pub beside: f32,
    /// Between its ends closed and pulled out: its travel is the difference.
    pub long: [f32; 2],
    /// Its body's length and diameter, and its rod's diameter.
    pub body: [f32; 2],
    pub rod: f32,
    /// sRGB.
    pub color: [f32; 3],
}

/// A damper's threaded body: the springs its perch takes, by their inside (mm), and how far it
/// turns down and up from where it's delivered (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Thread {
    pub inner: f32,
    pub perch: [f32; 2],
}

impl Damper {
    pub fn fine(&self) -> bool {
        let [closed, open] = self.long;
        let [body, wide] = self.body;
        (0.5..=4.0).contains(&self.rebound)
            && (0.01..=1.0).contains(&self.knee)
            && (0.05..=1.0).contains(&self.past_knee)
            && (5.0..=120.0).contains(&self.bumper)
            && (0.0..=300.0).contains(&self.seat)
            && (50.0..=1000.0).contains(&closed)
            && (closed..=1500.0).contains(&open)
            && (30.0..=closed + 0.5).contains(&body)
            && (15.0..=120.0).contains(&wide)
            && (4.0..=wide).contains(&self.rod)
            && self
                .foot
                .is_none_or(|foot| foot.iter().all(|mm| mm.abs() <= 500.0))
            && self.thread.is_none_or(|thread| {
                let [low, high] = thread.perch;
                (wide..=250.0).contains(&thread.inner)
                    && (-150.0..=0.0).contains(&low)
                    && (0.0..=150.0).contains(&high)
            })
    }

    /// How far it goes from closed to open (mm).
    pub fn travel(&self) -> f32 {
        self.long[1] - self.long[0]
    }

    /// How hard it holds at the body's slow motions (N·s/m), getting shorter (bump) and longer
    /// (rebound), of the stiffness `damping`.
    pub fn slow(&self, damping: f32) -> [f32; 2] {
        let valving = super::suspension::Valving {
            rebound: self.rebound,
            knee: self.knee,
            past_knee: self.past_knee,
            ..Default::default()
        };
        let slow = self.knee / 2.0;
        [-slow, slow].map(|speed| (valving.force(damping, speed) / speed).abs())
    }

    /// Why a spring of this make doesn't go on it, if it doesn't. `anywhere`: the spring isn't
    /// made for one car.
    pub fn misfit(&self, spring: &Spring, anywhere: bool) -> Option<String> {
        let Spring::Coil { inner, .. } = *spring else {
            return None;
        };
        match (self.thread, anywhere) {
            (Some(thread), true) if thread.inner != inner => Some(format!(
                "the coilover's perch takes springs {:.0} mm wide inside, and this one is {inner:.0} mm",
                thread.inner
            )),
            (Some(_), false) => Some(
                "the coilover takes coilover springs, and this one is made for the car's own dampers"
                    .into(),
            ),
            (None, true) => Some(
                "a coilover spring needs a damper with a threaded body, and this one's seat is welded on"
                    .into(),
            ),
            _ => None,
        }
    }
}

/// How long the spring's line (`CornerPose::spring_length`) is with nothing on `spring` in the size
/// `size`: a coil on `damper`'s seat with its perch at `perch` (mm), or a leaf whose eyes are
/// `eyes` (m) under the line's top.
pub fn rest_length(spring: &Spring, size: &Sprung, damper: &Damper, perch: f32, eyes: f32) -> f32 {
    match spring {
        Spring::Coil { .. } => size.free + (damper.seat / 1000.0 + TOP) + perch / 1000.0,
        Spring::Leaf { .. } => eyes + size.free,
    }
}
