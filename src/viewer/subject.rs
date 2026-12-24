//! What the picture shows for a page, by what the game draws today: a whole car, a body
//! panel cut out of its car's model, a wheel, an engine. A part the game has no drawing of
//! gets none, and a word why.

use super::fits;
use super::library::Library;
use crate::catalogue::Catalogue;
use crate::items::{Does, Item, Kind, Panel, Size};
use crate::wheels::{Rim, TireSize};

#[derive(Clone, Debug, PartialEq)]
pub enum Subject {
    /// Nothing, and why.
    None(String),
    /// A trim, with its body's panels on or off (its place in `trims`).
    Car { trim: usize, panels: bool },
    /// A body panel (the rear flares without one) where it sits on this trim.
    Panel { trim: usize, panel: Option<Panel> },
    /// A rim of a design (its place in `designs`), with a tire on it or bare.
    Wheel {
        design: usize,
        rim: Rim,
        tire: Option<TireSize>,
    },
    /// A brake's caliper (a drum's plate) or disc (a drum), as it's seen behind the wheels.
    Brake { def: usize },
    /// A wing, a splitter, canards, a diffuser or a flare: drawn by its own figures.
    Addon { def: usize },
    /// A spring in its size with nothing on it, or a damper pulled halfway out.
    Spring { def: usize, variant: usize },
    /// A gearbox, a clutch, an axle drive, shafts, engine mounts, as they're drawn under a car.
    Drive { def: usize },
    /// An exhaust part, as it's drawn under a car.
    Exhaust { def: usize },
    /// A factory engine (its place in `assemblies`) as this trim has it.
    Engine { trim: usize },
    /// The room this part takes and where things connect to it (`geometry`), without a picture.
    Room { def: usize, variant: usize },
    /// A car without its panels, called `name`: the room taken in and under its body, what its
    /// parts take, and in red what hits what.
    Bay { name: String, car: Box<Item> },
}

/// The trims that have part `def` from the factory, those with it in `variant` first.
fn trims_with(library: &Library, def: usize, variant: usize) -> Option<usize> {
    let trims = &library.uses[def].trims;
    (trims.iter())
        .find(|(_, sizes)| sizes.contains(&variant))
        .or(trims.iter().next())
        .map(|(&trim, _)| trim)
}

/// A rim that takes `tire`, and its design: one it's on from the factory, else any made.
fn rim_for(catalogue: &Catalogue, tire: TireSize) -> Option<(usize, Rim)> {
    fn wheels<'a>(catalogue: &'a Catalogue, car: &'a Item) -> Vec<&'a Item> {
        car.find_all(catalogue, Kind::Wheel)
    }
    (catalogue.trims.iter())
        .flat_map(|trim| wheels(catalogue, &trim.car))
        .find_map(|wheel| {
            let made = crate::fitting::wheel_of(catalogue, wheel)?;
            (made.tire == tire).then_some((made.design, made.rim))
        })
        .or_else(|| {
            (catalogue.defs.iter()).find_map(|def| match def.does {
                Does::Rim(design) => (def.rims())
                    .find(|(_, rim)| tire.fits(rim))
                    .map(|(_, rim)| (design, rim)),
                _ => None,
            })
        })
}

/// Whether part `def` has a geometry with something to see.
pub fn has_room(library: &Library, def: usize) -> bool {
    let geometry = library.catalogue().geometry.of(def);
    geometry.is_some_and(|of| !of.shapes.is_empty() || !of.points.is_empty())
}

/// What's shown for part `def` in its size `variant`: the room it takes where there's no picture
/// of it.
pub fn of_part(library: &Library, def: usize, variant: usize) -> Subject {
    match picture(library, def, variant) {
        Subject::None(_) if has_room(library, def) => Subject::Room { def, variant },
        subject => subject,
    }
}

fn picture(library: &Library, def: usize, variant: usize) -> Subject {
    let catalogue = library.catalogue();
    let part = &catalogue.defs[def];
    let none = |why: &str| Subject::None(why.into());
    let trim = trims_with(library, def, variant);
    let size = part.variants.get(variant).map(|variant| variant.size);
    if part.addon.is_some() {
        return Subject::Addon { def };
    }
    match (part.kind, size) {
        (Kind::Body(panel), _) => trim.map_or(
            none("No factory car has it, so there's no model it's part of."),
            |trim| Subject::Panel {
                trim,
                panel: Some(panel),
            },
        ),
        (Kind::Flares, _) => trim.map_or(
            none("No factory car has them, so there's no model they're part of."),
            |trim| Subject::Panel { trim, panel: None },
        ),
        (Kind::Rim, Some(Size::Rim(rim))) => match part.does {
            Does::Rim(design) => Subject::Wheel {
                design,
                rim,
                tire: None,
            },
            _ => none("It's no rim."),
        },
        (Kind::Tire, Some(Size::Tire(tire))) => match rim_for(catalogue, tire) {
            Some((design, rim)) => Subject::Wheel {
                design,
                rim,
                tire: Some(tire),
            },
            _ => none("No rim is made that takes this size."),
        },
        (Kind::Caliper | Kind::Disc, _) => Subject::Brake { def },
        (Kind::Spring | Kind::Damper, _) => Subject::Spring { def, variant },
        (
            Kind::Gearbox
            | Kind::Clutch
            | Kind::AxleDrive
            | Kind::DriveShafts
            | Kind::PropShaft
            | Kind::EngineMounts,
            _,
        ) => Subject::Drive { def },
        (Kind::Piping(_), _) => Subject::Exhaust { def },
        (Kind::Chassis, _) => trim.map_or(none("It has no trims."), |trim| Subject::Car {
            trim,
            panels: true,
        }),
        (kind, _) => none(undrawn(catalogue, kind)),
    }
}

/// Why there's no picture of parts of `kind`.
fn undrawn(catalogue: &Catalogue, kind: Kind) -> &'static str {
    use crate::catalogue::{INTERCOOLER, RADIATOR};
    match kind {
        Kind::Knuckle => {
            "It has no drawing of its own yet: every car's knuckles are the same plain bar, seen \
             on the car."
        }
        Kind::LongBlock => "The bare block has no drawing of its own yet: see the whole engine.",
        Kind::Head | Kind::Manifold | Kind::Turbo => {
            "It has no drawing of its own yet: it's drawn as a piece of the whole engine."
        }
        Kind::EnginePart(slot) if slot == INTERCOOLER || slot == RADIATOR => {
            "It has no drawing of its own yet: the game draws a plain one in the car."
        }
        Kind::EnginePart(slot) => {
            // (What `mechanicals` draws of an engine by what's fitted.)
            let drawn = [
                "intake-manifold",
                "throttle-body",
                "supercharger",
                "direct-injectors",
                "high-pressure-pump",
            ];
            let role = catalogue.slots.get(slot).map(|slot| slot.role.as_str());
            match role.is_some_and(|role| drawn.contains(&role)) {
                true => {
                    "It has no drawing of its own yet: it's drawn as a piece of the whole engine."
                }
                false => "The game doesn't draw it.",
            }
        }
        Kind::Differential | Kind::Centre => {
            "It has no drawing of its own: it's inside its gearbox or axle drive."
        }
        Kind::Pads => "It has no drawing of its own yet: it's seen in its caliper, on a car.",
        Kind::Seat(_) => "It has no drawing of its own yet: the game draws plain seats in the car.",
        Kind::Cluster => "It's drawn only from the driver's seat, in the game.",
        _ => "The game doesn't draw it.",
    }
}

/// The factory engine with the code `code`, in the first trim that has it.
pub fn of_engine(library: &Library, code: &str) -> Subject {
    let catalogue = library.catalogue();
    let trim = crate::swaps::whole_engine(catalogue, code)
        .and_then(|engine| fits::trim_with(catalogue, engine));
    trim.map_or(
        Subject::None("No factory car has it, so there's nowhere to draw it in.".into()),
        |trim| Subject::Engine { trim },
    )
}

/// The trim `id`, or of the car (its shell's id) its base one.
pub fn of_car(library: &Library, id: &str, panels: bool) -> Subject {
    let catalogue = library.catalogue();
    let trim = (catalogue.trims.iter())
        .position(|trim| trim.id == id)
        .or_else(|| {
            let shell = crate::items::by_id(catalogue, id)?;
            let Does::Chassis(_) = catalogue.defs[shell].does else {
                return None;
            };
            (catalogue.trims.iter()).position(|trim| trim.car.def == shell && trim.base)
        });
    trim.map_or(Subject::None("There's no such car.".into()), |trim| {
        Subject::Car { trim, panels }
    })
}

/// What's shown, in words.
pub fn words(library: &Library, subject: &Subject) -> String {
    let catalogue = library.catalogue();
    let name = |trim: usize| catalogue.trims[trim].name.clone();
    match subject {
        Subject::None(_) => String::new(),
        Subject::Car { trim, .. } => format!("The {} as the game draws it", name(*trim)),
        Subject::Room { def, .. } => format!(
            "{}: the room it takes, and where things connect to it",
            catalogue.defs[*def].name
        ),
        Subject::Bay { name, .. } => format!(
            "{name}, without its panels: blue the room taken in and under the body, yellow what \
             the parts take, red what hits something"
        ),
        Subject::Panel { trim, .. } => format!("As it sits on the {}", name(*trim)),
        Subject::Wheel { rim, tire, .. } => match tire {
            Some(tire) => format!("{} on a {} rim", tire.label(), rim.label()),
            None => format!("{}, bare", rim.label()),
        },
        Subject::Addon { def } => {
            format!("{}, as it's laid on its car", catalogue.defs[*def].name)
        }
        Subject::Brake { def } => format!(
            "{}, as it's seen behind the wheel",
            catalogue.defs[*def].name
        ),
        Subject::Exhaust { def } if matches!(catalogue.defs[*def].kind, Kind::Piping(stage) if stage.takes_air()) =>
        {
            format!("{}, turned as it is in the car", catalogue.defs[*def].name)
        }
        Subject::Drive { def } | Subject::Exhaust { def } => {
            format!("{}, as it's seen under a car", catalogue.defs[*def].name)
        }
        Subject::Spring { def, .. } => {
            let how = match catalogue.defs[*def].kind {
                Kind::Spring => "with nothing on it",
                _ => "pulled halfway out",
            };
            format!("{}, {how}", catalogue.defs[*def].name)
        }
        Subject::Engine { trim } => {
            // (It's drawn where it sits: low behind the front bumper.)
            let cooler = Kind::EnginePart(crate::catalogue::INTERCOOLER);
            let cooled = (catalogue.trims[*trim].car.find(catalogue, cooler))
                .is_some_and(|cooler| !cooler.def(catalogue).absent);
            let also = if cooled { " and intercooler" } else { "" };
            format!("As it sits in the {}, with its gearbox{also}", name(*trim))
        }
    }
}
