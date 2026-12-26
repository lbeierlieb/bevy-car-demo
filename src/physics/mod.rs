//! Vehicle physics, independent of Bevy's ECS: a rigid-body chassis, corners on wishbones,
//! struts, single arms or a live axle, a Magic Formula tire, and a mean-value engine with its
//! ECU, clutch and gearbox.

pub mod brakes;
pub mod collision;
pub mod cooling;
pub mod drivetrain;
pub mod engine;
pub mod exhaust;
pub mod fuel;
pub mod intake;
pub mod rigid_body;
pub mod shafts;
pub mod springs;
pub mod surface;
pub mod suspension;
pub mod tire;
pub mod tubes;

/// Gravity's acceleration (m/s²), and as a vector (y up).
pub const G: f32 = 9.81;
pub const GRAVITY: bevy::math::Vec3 = bevy::math::Vec3::new(0.0, -G, 0.0);

/// The weather a car meets in a step: the air's temperature and how wet the road is. A
/// car in a climate (`Car::climate`, see `crate::weather::Climate`) takes it from its
/// world's weather at the step's game time; one without (tests, the shops' and tools'
/// cars) meets `REFERENCE`, the conditions the models were tuned at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ambient {
    /// The air as the tires meet it (°C): what they cool towards and the temperature
    /// their cold pressures are set at.
    pub tires: f32,
    /// The air as the engine, its coolant and the brakes meet it (K).
    pub air: f32,
    /// How wet the road is (0 dry, 1 soaked).
    pub wet: f32,
}

impl Ambient {
    /// Dry, the tires at `tire::AMBIENT` and the engine at `engine::AMBIENT_TEMPERATURE`
    /// (the maps' bake and the factory calibration's), as the models were tuned: the two
    /// stay apart there so a car without a climate drives to the bit as before the
    /// weather came. In a climate both are the one air.
    pub const REFERENCE: Self = Self {
        tires: tire::AMBIENT,
        air: engine::AMBIENT_TEMPERATURE,
        wet: 0.0,
    };

    /// The air at `celsius` and the road `wet`.
    pub fn of(celsius: f32, wet: f32) -> Self {
        Self {
            tires: celsius,
            air: celsius + 273.15,
            wet: wet.clamp(0.0, 1.0),
        }
    }
}
