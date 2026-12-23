//! A part made of tube for a place of the exhaust or the intake, or a header: the server lays it (`Connection::lay`),
//! and the player turns a few figures of the plan (`making::Plan`), seeing it in the car, what it
//! would hit in red, and what it comes to. No coordinates.

use bevy::math::Vec3;

use super::*;
use crate::geometry::Collision;
use crate::geometry::exhaust::making::{HeaderPlan, PipePlan, Plan, Wanted, engine_pose};
use crate::geometry::exhaust::{carried, solid};
use crate::geometry::{Pose, Solid};
use crate::physics::exhaust::Stage;
use crate::physics::tubes::{Metal, Shape};

/// How far a bend or a collector is moved from where it was laid (mm).
const MOVES: f32 = 300.0;

/// What's being made.
pub struct Making {
    path: Path,
    /// The car it's for as it is (another: laid afresh).
    car: Item,
    /// As the server laid it, and as it's been turned since.
    laid: Option<Plan>,
    plan: Option<Plan>,
    /// Why there's none.
    none: Option<String>,
    /// The bend moved.
    bend: usize,
    /// What the server said last of fitting it: why not, and what it would hit.
    said: (Option<String>, Vec<Collision>),
}

impl Making {
    pub(super) fn new(path: &Path, car: &Item) -> Self {
        Self {
            path: path.clone(),
            car: car.clone(),
            laid: None,
            plan: None,
            none: None,
            bend: 0,
            said: (None, Vec::new()),
        }
    }

    /// Whether it's still for that place of `car`.
    pub(super) fn is_for(&self, path: &Path, car: &Item) -> bool {
        self.path == *path && self.car == *car
    }
}

/// Whether the part in a place of `kind` can be made of tube.
pub(super) fn of_tube(kind: Kind) -> bool {
    match kind {
        // (Nobody bends a filter.)
        Kind::Piping(stage) => stage != Stage::Filter,
        kind => kind == Kind::Manifold,
    }
}

/// The definition of what's made for the slot at `path`.
fn made_def(bench: &Bench, path: &Path) -> Option<usize> {
    let catalogue = bench.catalogue;
    let (&last, holder) = path.split_last()?;
    let holder = bench.at(holder)?.def(catalogue);
    let slot = holder.slots.get(usize::from(last))?;
    (catalogue.defs.iter()).position(|def| def.made() && slot.takes(def))
}

fn cm(mm: f32) -> String {
    match (mm / 10.0).round() {
        0.0 => "as laid".into(),
        cm => format!("{cm:+.0} cm"),
    }
}

/// A slider of how far something is from where it was `laid`.
fn moved(ui: &mut egui::Ui, label: &str, at: &mut f32, laid: f32) {
    let mut by = *at - laid;
    if kit::slider(ui, label, &mut by, -MOVES..=MOVES, 10.0, cm).changed() {
        *at = laid + by;
    }
}

fn mm(mm: f32) -> String {
    format!("{mm:.0} mm")
}

pub(super) fn tube_screen(
    ui: &mut egui::Ui,
    fitter: &mut Fitter,
    bench: &mut Bench,
    path: &Path,
    asks: &mut Option<Vec<Work>>,
) {
    let catalogue = bench.catalogue;
    let car = &bench.car.setup.car;
    let (Some((kind, _)), Some(def)) = (bench.kinds(path), made_def(bench, path)) else {
        kit::note(ui, "Nothing for this place is made of tube.");
        return;
    };
    kit::section(
        ui,
        &format!("{} made of tube", slot_title(catalogue, bench.tree(), path)),
    );
    let place = (kind != Kind::Manifold).then(|| path[0]);
    let wanted = |bore: f32, length: f32| Wanted {
        place,
        bore,
        length,
    };
    if !(fitter.making.as_ref()).is_some_and(|making| making.is_for(path, car)) {
        fitter.making = Some(Making::new(path, car));
        bench.connection.lay(wanted(0.0, 0.0));
    }
    let Some(making) = fitter.making.as_mut() else {
        return;
    };
    match bench.connection.laid() {
        Some(Ok(plan)) => {
            making.laid = Some(plan.clone());
            making.plan = Some(plan);
            making.none = None;
            making.bend = 0;
        }
        Some(Err(why)) => making.none = Some(why),
        None => {}
    }
    let searching = bench.connection.laying();
    if searching {
        kit::note(ui, "Finding a way for it through the car…");
    } else if let Some(why) = &making.none {
        kit::warning(ui, &format!("{why}."));
    }
    let (Some(plan), Some(laid)) = (&mut making.plan, &making.laid) else {
        if !searching && kit::button(ui, "Look again").clicked() {
            bench.connection.lay(wanted(0.0, 0.0));
        }
        return;
    };
    // (Over the figures: what it comes to is further down than the window.)
    if let Some(why) = &making.said.0 {
        kit::warning(ui, &format!("As the car is, it won't go on. {why}."));
    }
    // (Scoped, so that the focus stays put as what's over the rows comes and goes.)
    let again = kit::scoped(ui, "figures", |ui| {
        let again = match (&mut *plan, laid) {
            (Plan::Pipe(plan), Plan::Pipe(laid)) => {
                pipe_rows(ui, plan, laid, &mut making.bend);
                wanted(plan.bore, 0.0)
            }
            (Plan::Header(plan), Plan::Header(laid)) => {
                header_rows(ui, plan, laid);
                wanted(plan.bore, plan.length)
            }
            _ => return None,
        };
        let metal = match &mut *plan {
            Plan::Pipe(plan) => &mut plan.metal,
            Plan::Header(plan) => &mut plan.metal,
        };
        kit::pick(ui, "Made of", metal, &Metal::ALL, |metal| {
            metal.name().into()
        });
        Some(again)
    });
    let Some(again) = again else {
        return;
    };
    if !searching {
        kit::scoped(ui, "back", |ui| {
            if plan != laid && kit::button(ui, "Back to how it was laid").clicked() {
                *plan = laid.clone();
            }
        });
        let label = "Find another way for this bore";
        kit::scoped(ui, "again", |ui| {
            if kit::button_with(ui, label, &mm(again.bore)).clicked() {
                bench.connection.lay(again);
            }
        });
    }

    kit::section(ui, "What it comes to");
    let shape = plan.shape();
    let item = Item::made(catalogue, def, shape.clone());
    for (what, value) in crate::owned::facts(catalogue, &item) {
        kit::info(ui, what, &value);
    }
    let long: f32 = shape.part.pipes.iter().map(|pipe| pipe.length()).sum();
    kit::info(ui, "Tube", &format!("{:.2} m in all", long / 1000.0));
    let mass = crate::cargo::mass(catalogue, &item);
    kit::info(ui, "Mass", &format!("{mass:.1} kg"));
    fitter.drawn = drawn(bench, &shape, plan, making.bend);
    if !item.shape_fits(catalogue) {
        kit::warning(ui, "That can't be bent and welded of tube.");
        return;
    }
    let works = vec![Work::Fit {
        slots: vec![path.clone()],
        supply: Supply::Made {
            def: def as u16,
            shape: Box::new(shape),
        },
        keep: Vec::new(),
    }];
    let after = with_fitted(catalogue, bench.worn, path, item, &bench.shop.kind, &[]);
    kit::scoped(ui, "bolting", |ui| {
        bolting_rows(ui, bench, path, after.as_ref())
    });
    if let Some(old) = bench.at(path).filter(|old| !old.def(catalogue).absent) {
        kit::note(ui, &format!("The {} comes off.", name(catalogue, old)));
    }
    // (While the server looks at the last change, what it said of the one before stays.)
    if let Some(said) = bench.connection.try_out(&works)
        && making.said != *said
    {
        making.said.clone_from(said);
    }
    fitter.would.clone_from(&making.said.1);
    price_row(ui, bench, &works);
    kit::scoped(ui, "make", |ui| {
        if kit::button(ui, "Make it and fit it").clicked() {
            *asks = Some(works);
        }
    });
}

/// A pipe's figures.
fn pipe_rows(ui: &mut egui::Ui, plan: &mut PipePlan, laid: &PipePlan, bend: &mut usize) {
    kit::slider(ui, "Bore", &mut plan.bore, 30.0..=110.0, 1.0, mm);
    let count = plan.bends();
    if count > 0 {
        *bend = (*bend).min(count - 1);
        let bends: Vec<usize> = (0..count).collect();
        kit::pick(ui, "Bend to move", bend, &bends, |n| {
            format!("{} of {count}", n + 1)
        });
        let was = laid.clone().bend_mut(*bend).copied();
        if let (Some(at), Some(was)) = (plan.bend_mut(*bend), was) {
            // (x to the right, y up, z back.)
            moved(ui, "To the right", &mut at[0], was[0]);
            moved(ui, "Up", &mut at[1], was[1]);
            moved(ui, "Back", &mut at[2], was[2]);
        }
    }
    if plan.valve || laid.valve {
        kit::toggle(ui, "Flange for a diverter valve", &mut plan.valve);
    }
    if let Some(joins) = &mut plan.joins {
        let first = plan.tubes[0].bends.len() as u8;
        let bends: Vec<u8> = (0..first).collect();
        let label = if joins.parts {
            "Parts at bend"
        } else {
            "Merges at bend"
        };
        kit::pick(ui, label, &mut joins.bend, &bends, |n| format!("{}", n + 1));
    }
}

/// A header's figures.
fn header_rows(ui: &mut egui::Ui, plan: &mut HeaderPlan, laid: &HeaderPlan) {
    kit::slider(
        ui,
        "Primaries' length",
        &mut plan.length,
        200.0..=1200.0,
        10.0,
        mm,
    );
    kit::slider(
        ui,
        "Primaries' bore",
        &mut plan.bore,
        24.0..=60.0,
        0.5,
        |mm| format!("{mm:.1} mm"),
    );
    kit::slider(
        ui,
        "Collector's bore",
        &mut plan.collector,
        38.0..=110.0,
        1.0,
        mm,
    );
    let [along, up, out] = &mut plan.moved;
    moved(ui, "Collector to the crank's front", along, laid.moved[0]);
    moved(ui, "Collector up", up, laid.moved[1]);
    moved(ui, "Collector away from the engine", out, laid.moved[2]);
    let share = |x: f32| format!("{x:+.1}");
    kit::slider(
        ui,
        "Primaries go down",
        &mut plan.down,
        -1.0..=4.0,
        0.1,
        share,
    );
    kit::slider(
        ui,
        "Primaries go along the crank",
        &mut plan.along,
        -2.5..=2.5,
        0.1,
        share,
    );
    kit::slider(ui, "Turn in", &mut plan.turn, 0.0..=1.0, 0.05, |x| {
        format!("{:.0} % out", 100.0 * x)
    });
    kit::toggle(ui, "Boss for an EGT probe", &mut plan.egt);
}

/// What's drawn of it in the car: its pipes, and a block at the bend that's moved.
fn drawn(bench: &Bench, shape: &Shape, plan: &Plan, bend: usize) -> Vec<Solid> {
    let build = &bench.car.setup.build;
    let placed = match plan {
        Plan::Header(_) => engine_pose(bench.catalogue, build.chassis(), &bench.car.setup.car),
        Plan::Pipe(_) => Some(Pose::HERE),
    };
    let Some(placed) = placed else {
        return Vec::new();
    };
    let part = carried(shape, &placed);
    let mut solids: Vec<Solid> = part.pipes.iter().map(solid).collect();
    if let Plan::Pipe(plan) = plan
        && let Some(at) = plan.clone().bend_mut(bend)
    {
        let size = Vec3::splat(1.6 * plan.bore / 1000.0);
        solids.push(Solid::cuboid(Vec3::from(*at) / 1000.0, size));
    }
    solids
}
