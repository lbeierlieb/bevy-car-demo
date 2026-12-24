//! What the panels' files leave to be worked out: a panel `like` another has that one's shape in
//! another sheet, and a part by its own `figures` (a wing, a splitter, a flare…) is laid along
//! the edges and mounts measured off the body it's for (`<car>/space.ron`), which say where it goes,
//! what it weighs and what it does to the air (`body::addons`).

use bevy::math::Vec3;

use super::files::{Contents, Figures, Panel, Product, Space};
use crate::body::addons::Addon;
use crate::items::{Aero, Panel as Piece};

/// A panel's file with everything worked out.
pub struct Made {
    pub product: Product<Panel>,
    pub addon: Option<Addon>,
    /// What it does to the air by its figures.
    pub air: Option<Aero>,
}

/// Every panel of `contents`, in its order, or what's wrong with one.
pub fn all(contents: &Contents) -> Result<Vec<Made>, String> {
    (contents.panels.iter())
        .map(|product| made(contents, product).map_err(|why| format!("{}: {why}", product.file)))
        .collect()
}

fn made(contents: &Contents, product: &Product<Panel>) -> Result<Made, String> {
    let mut product = product.clone();
    let data = product.data.clone();
    if let Some(id) = &data.like {
        let like = (contents.panels.iter())
            .find(|other| other.id == *id && other.data.panel == data.panel)
            .filter(|other| other.data.like.is_none())
            .ok_or_else(|| format!("there's no panel {id} of its kind, with a shape of its own"))?;
        let mass = like.mass.ok_or_else(|| format!("{id} has no mass"))?;
        let lighter = data.made.weighs() / like.data.made.weighs();
        product.mass = Some((mass * lighter * 10.0).round() / 10.0);
        product.interfaces = like.interfaces.clone();
        product.data = Panel {
            made: data.made,
            like: data.like,
            ..like.data.clone()
        };
        return Ok(Made {
            product,
            addon: None,
            air: None,
        });
    }
    let flare = data.panel == Piece::Flare;
    if data.figures.is_none() && !flare {
        return Ok(Made {
            product,
            addon: None,
            air: None,
        });
    }
    let on = (product.interfaces.iter())
        .find_map(|interface| Body::with(contents, interface))
        .ok_or("no body measured (its space.ron) offers its interface")?;
    let addon = match &data.figures {
        Some(figures) => on.laid(figures)?,
        None => Addon::Flare {
            edge: on.edge("wheel arch")?,
            out: f32::from(data.arch.unwrap_or(0)) / 2000.0,
        },
    };
    if !addon.fine() {
        return Err("its figures are out of what such a part can be".into());
    }
    product.mass = Some(addon.mass(data.made));
    let air = (!flare).then(|| addon.air(on.wheelbase));
    Ok(Made {
        product,
        addon: Some(addon),
        air,
    })
}

/// The body a part goes on, as measured, and what on it offers the part's interface.
struct Body<'a> {
    space: &'a Space,
    /// The part of the car (its id) with the place.
    on: &'a str,
    wheelbase: f32,
}

impl<'a> Body<'a> {
    fn with(contents: &'a Contents, interface: &str) -> Option<Self> {
        let offers = |slots: &super::files::Slots| {
            (slots.0.iter()).any(|(_, place)| place.mount.as_deref() == Some(interface))
        };
        // On the shell itself, or on a panel that goes on it.
        contents.chassis.iter().find_map(|shell| {
            let on = if offers(&shell.data.slots) {
                shell.id.as_str()
            } else {
                let goes = |panel: &&Product<Panel>| {
                    (shell.data.slots.0.iter()).any(|(_, place)| {
                        (place.mount.as_ref()).is_some_and(|at| panel.interfaces.contains(at))
                    })
                };
                (contents.panels.iter())
                    .filter(goes)
                    .find(|panel| offers(&panel.data.slots))?
                    .id
                    .as_str()
            };
            let space =
                (contents.spaces.iter()).find(|space| space.parts.contains_key(&shell.id))?;
            Some(Self {
                space,
                on,
                wheelbase: shell.data.axles.wheelbase,
            })
        })
    }

    fn edge(&self, name: &str) -> Result<Vec<Vec3>, String> {
        (self.space.parts.get(self.on))
            .and_then(|part| part.edges.iter().find(|edge| edge.name == name))
            .map(|edge| edge.path.iter().map(|&at| at.into()).collect())
            .ok_or_else(|| format!("{} has no {name:?} on {}", self.space.file, self.on))
    }

    /// Where the part by `figures` goes.
    fn laid(&self, figures: &Figures) -> Result<Addon, String> {
        Ok(match *figures {
            Figures::Wing {
                span,
                chord,
                over,
                back,
                swan,
                ..
            } => {
                let foot = (self.space.parts.values())
                    .flat_map(|part| &part.points)
                    .find(|point| point.name == "wing mount right")
                    .ok_or_else(|| format!("{} has no wing mounts", self.space.file))?;
                Addon::Wing {
                    span,
                    chord,
                    foot: foot.at.into(),
                    over,
                    back,
                    swan,
                }
            }
            Figures::Splitter { reach } => Addon::Splitter {
                edge: self.edge("lower edge")?,
                reach,
            },
            Figures::Canards { plates, out } => Addon::Canards {
                edges: (1..=plates)
                    .map(|n| self.edge(&format!("corner {n}")))
                    .collect::<Result<_, _>>()?,
                out,
            },
            // As wide as the bumper's edge runs across.
            Figures::Diffuser { long, floor } => {
                let edge = self.edge("lower edge")?;
                let end = (edge.iter().rev())
                    .find(|at| edge[0].z - at.z < 0.15)
                    .copied()
                    .unwrap_or(edge[0]);
                Addon::Diffuser {
                    end: end.with_z(edge[0].z - 0.02),
                    floor,
                    long,
                }
            }
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::body::Side;
    use crate::body::addons::{Addon, Sheet};
    use crate::car::CarSetup;
    use crate::catalogue::{Shared, trim, with_every_variant};
    use crate::items::{self, Does, Item, Kind, Panel};

    /// `car` with the part `id` in every place that takes it.
    pub(crate) fn with(catalogue: &Shared, car: &Item, id: &str) -> Item {
        let def = items::by_id(catalogue, id).unwrap_or_else(|| panic!("{id}"));
        fn put(catalogue: &Shared, item: &mut Item, def: usize) -> usize {
            let slots = &item.def(catalogue).slots;
            let mut count = 0;
            for (slot, place) in slots.iter().zip(&mut item.slots) {
                if slot.takes(&catalogue.defs[def]) {
                    let mut new = Item::new(catalogue, def, 0);
                    if let Some(old) = place.take()
                        && old.def(catalogue).slots.len() == new.slots.len()
                    {
                        new.slots = old.slots;
                    }
                    *place = Some(new);
                    count += 1;
                } else if let Some(child) = place {
                    count += put(catalogue, child, def);
                }
            }
            count
        }
        let mut car = car.clone();
        assert!(put(catalogue, &mut car, def) > 0, "{id} goes nowhere");
        assert!(car.fine(catalogue), "{id}");
        car
    }

    fn setup(catalogue: &Shared, car: &Item) -> CarSetup {
        CarSetup::looked_at(catalogue, car, &[]).expect("a car")
    }

    /// Factory cars are drawn of their models' pieces alone, every panel made of something.
    #[test]
    fn factory_panels_are_their_models_pieces() {
        let catalogue = crate::catalogue::builtin();
        for def in &catalogue.defs {
            assert_eq!(
                matches!(def.kind, Kind::Body(_)),
                def.sheet.is_some(),
                "{}",
                def.id
            );
            assert!(def.addon.is_none(), "{}", def.id);
        }
        for trim in &catalogue.trims {
            assert!(
                items::dress(&catalogue, &trim.car).addons.is_empty(),
                "{}",
                trim.id
            );
        }
    }

    /// A bonnet in carbon is the stock one but for its weight: it looks, takes room and lets in air
    /// as that one.
    #[test]
    fn a_carbon_bonnet_is_the_stock_one_but_lighter() {
        let catalogue = with_every_variant();
        let stock = &trim(&catalogue, "vireo.2-0").car;
        let car = with(&catalogue, stock, "vireo.bonnet.carbon");
        let part = |car: &Item| car.find(&catalogue, Kind::Body(Panel::Bonnet)).unwrap().def;
        let [old, new] = [part(stock), part(&car)];
        let (was, is) = (&catalogue.defs[old], &catalogue.defs[new]);
        assert_eq!([was.mass, is.mass], [12.0, 4.0]);
        assert_eq!(
            [was.sheet, is.sheet],
            [Some(Sheet::Steel), Some(Sheet::Carbon)]
        );
        assert_eq!(was.does, is.does);
        assert_eq!(catalogue.geometry.of(old), catalogue.geometry.of(new));
        assert!(catalogue.geometry.of(new).is_some());
        let lighter = setup(&catalogue, stock).sprung_mass - setup(&catalogue, &car).sprung_mass;
        assert!((lighter - 8.0).abs() < 0.01, "{lighter}");
        assert_eq!(
            items::dress(&catalogue, stock).pieces.len(),
            items::dress(&catalogue, &car).pieces.len()
        );
    }

    /// Every aero part made for tests goes on its car, hits nothing, weighs what its sheet says
    /// and pushes on the axle it's at.
    #[test]
    fn aero_parts_push_on_the_axle_theyre_at() {
        let catalogue = with_every_variant();
        for (id, trim_id, axle, least) in [
            ("vireo.rear-spoiler.wing", "vireo.2-0", 1, 0.15),
            ("shrike.rear-spoiler.swan-neck", "shrike.4-0-r", 1, 0.25),
            ("vireo.front-lip", "vireo.2-0", 0, 0.05),
            ("vireo.canards", "vireo.2-0", 0, 0.01),
            ("vireo.diffuser", "vireo.2-0", 1, 0.02),
        ] {
            let stock = &trim(&catalogue, trim_id).car;
            let car = with(&catalogue, stock, id);
            let def = &catalogue.defs[items::by_id(&catalogue, id).unwrap()];
            let Does::Body(air) = def.does else {
                panic!("{id}: {:?}", def.does)
            };
            println!(
                "{id}: {:.1} kg, drag {:.4} m², downforce {:.3?} m², ground {}",
                def.mass, air.drag, air.downforce, air.ground
            );
            assert!((0.2..12.0).contains(&def.mass), "{id}: {}", def.mass);
            assert!(air.downforce[axle] > least, "{id}: {air:?}");
            assert!(air.drag < 0.12, "{id}: {air:?}");
            let hits = crate::geometry::fit::check(&catalogue, &car);
            assert!(
                hits.is_empty(),
                "{id}: {:?}",
                crate::geometry::fit::line(&hits)
            );
            let dress = items::dress(&catalogue, &car);
            assert_eq!(dress.addons.len(), 1, "{id}");
            assert_ne!(dress.key(), items::dress(&catalogue, stock).key(), "{id}");
            // What the simulation is given is the car's and the part's.
            let [was, is] = [stock, &car].map(|car| setup(&catalogue, car));
            let more = is.downforce_area[axle] - was.downforce_area[axle];
            assert!(more > 0.0, "{id}: {more}");
            // And with the car down on its springs, more yet.
            let low = [0.03; 2];
            let down = is.downforce(low)[axle] - was.downforce(low)[axle];
            assert!(down >= more - 1e-6, "{id}: {down} {more}");
        }
    }

    /// Flares bolted on make room for wider tires once both sides have one, and move the wing's
    /// edge out for the check, front and rear.
    #[test]
    fn bolt_on_flares_make_room_on_both_sides() {
        let catalogue = with_every_variant();
        let stock = &trim(&catalogue, "vireo.2-0").car;
        for (axle, id) in ["vireo.arch-flare-front", "vireo.arch-flare-rear"]
            .into_iter()
            .enumerate()
        {
            let car = with(&catalogue, stock, id);
            let room = |car: &Item, axle| items::wheel_room(&catalogue, car, axle).width;
            assert_eq!(room(&car, axle), room(stock, axle) + 60, "{id}");
            assert_eq!(room(&car, 1 - axle), room(stock, 1 - axle), "{id}");
            let dress = items::dress(&catalogue, &car);
            let sides: Vec<Side> = dress.addons.iter().map(|addon| addon.side).collect();
            assert_eq!(sides, [Side::Left, Side::Right], "{id}");
            assert!(matches!(dress.addons[0].addon, Addon::Flare { .. }));
            assert!(
                crate::geometry::fit::check(&catalogue, &car).is_empty(),
                "{id}"
            );
            // One of them off, and there's no more room than before.
            let mut one = car.clone();
            fn drop_one(catalogue: &Shared, item: &mut Item) -> bool {
                for place in &mut item.slots {
                    let flare = (place.as_ref())
                        .is_some_and(|on| on.def(catalogue).kind == Kind::Body(Panel::Flare));
                    if flare {
                        *place = None;
                        return true;
                    }
                    if place.as_mut().is_some_and(|on| drop_one(catalogue, on)) {
                        return true;
                    }
                }
                false
            }
            assert!(drop_one(&catalogue, &mut one));
            assert_eq!(room(&one, axle), room(stock, axle), "{id}");
        }
    }
}
