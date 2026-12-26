//! Making the catalogue from its files (`files`), in stages: the hardware, then the engines' maps, then the ECUs (their factory tunes are
//! worked out from the maps), then the items and the stock cars.

use std::sync::Arc;

#[cfg(test)]
use super::files::File;
use super::files::{self, Contents, Product};
use super::{
    Catalogue, Clutch, Paint, Shared, TireCompound, WheelDesign, chassis, engines, geometry, items,
};
use crate::chassis::Gearbox;
use crate::shops::Trades;

/// The catalogue's folder, in the repo and in the packaged server's `share/car-sim`.
#[cfg(not(target_arch = "wasm32"))]
const FOLDER: &str = "catalogue";

/// The catalogue the server runs on: from `dir`, else from its own folder (`folder`). An
/// error says which file is wrong, and how.
#[cfg(not(target_arch = "wasm32"))]
pub fn load(dir: Option<&std::path::Path>) -> Result<Shared, String> {
    let dir = match dir {
        Some(dir) => dir.to_path_buf(),
        None => folder()?,
    };
    Ok(read(&dir)?.2)
}

/// The catalogue in `dir`, as `load` has it, with its files and what they say.
#[cfg(not(target_arch = "wasm32"))]
fn read(dir: &std::path::Path) -> Result<(Vec<files::File>, Contents, Shared), String> {
    let within = |why: String| format!("The catalogue in {}: {why}", dir.display());
    let files = files::read(dir)?;
    let contents = files::parse(&files).map_err(within)?;
    let hardware = hardware(&contents, false).map_err(within)?;
    shipped(&hardware).map_err(within)?;
    let catalogue = Arc::new(finished(hardware, &contents, false).map_err(within)?);
    sendable(&catalogue).map_err(within)?;
    Ok((files, contents, catalogue))
}

/// A catalogue with the files it was made from (the catalogue viewer's).
#[cfg(editors)]
pub struct Opened {
    pub catalogue: Shared,
    /// Every file, in the order of their paths.
    pub files: Vec<files::File>,
    /// The file (its path in the folder) of every product, trim and engine family, by id.
    pub paths: std::collections::BTreeMap<String, String>,
}

/// The catalogue in `dir`, read as the server reads it (`load`), with its files.
#[cfg(editors)]
pub fn open(dir: &std::path::Path) -> Result<Opened, String> {
    let (files, contents, catalogue) = read(dir)?;
    let paths = (contents.ids().into_iter())
        .map(|(id, file)| (id.to_string(), file.to_string()))
        .collect();
    Ok(Opened {
        catalogue,
        files,
        paths,
    })
}

/// Where the catalogue's files are: beside the packaged server
/// (`<package>/share/car-sim/catalogue`), else in the working directory, else in the source
/// tree this was built from (as `Terrain::file` looks for the map).
#[cfg(not(target_arch = "wasm32"))]
pub fn folder() -> Result<std::path::PathBuf, String> {
    let packaged = (std::env::current_exe().ok()).and_then(|exe| {
        let package = exe.parent()?.parent()?;
        Some(package.join("share/car-sim").join(FOLDER))
    });
    let places = [
        packaged,
        Some(FOLDER.into()),
        Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(FOLDER)),
    ];
    (places.into_iter().flatten())
        .find(|dir| dir.is_dir())
        .ok_or_else(|| {
            format!("No {FOLDER} folder here: run in the repo, or give one (--catalogue DIR)")
        })
}

/// The repo's catalogue for the tests: read once, and never refused for engine maps that
/// are out of date (`store`'s tests find those, and its `bake_stock_maps` needs the
/// catalogue to bake them again).
#[cfg(test)]
pub fn repo() -> Catalogue {
    let contents = files::parse(&repo_files()).unwrap_or_else(|why| panic!("{why}"));
    made(&contents, false).unwrap_or_else(|why| panic!("{why}"))
}

/// The repo's catalogue with parts for every entry of its lists of hardware, tires in every
/// size, and the parts made for tests (`testdata/parts`), after its own.
#[cfg(test)]
pub fn repo_with_every_variant() -> Catalogue {
    let mut files = repo_files();
    files.extend(test_files());
    let contents = files::parse(&files).unwrap_or_else(|why| panic!("{why}"));
    made(&contents, true).unwrap_or_else(|why| panic!("{why}"))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub fn repo_files() -> Vec<File> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    files::read(&dir.join(FOLDER)).expect("the repo's catalogue")
}

#[cfg(all(test, not(target_arch = "wasm32")))]
fn test_files() -> Vec<File> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    files::read(&dir.join("src/catalogue/testdata/parts")).expect("the tests' parts")
}

/// The files as `build.rs` put them into the web's build: its tests have no folders to
/// read (`sim::same_bits` under node).
#[cfg(all(test, target_arch = "wasm32"))]
mod embedded {
    include!(concat!(env!("OUT_DIR"), "/catalogue_files.rs"));
}

#[cfg(all(test, target_arch = "wasm32"))]
fn embedded(files: &[(&str, &str)]) -> Vec<File> {
    let file = |&(path, text): &(&str, &str)| File {
        path: path.into(),
        text: text.into(),
    };
    files.iter().map(file).collect()
}

#[cfg(all(test, target_arch = "wasm32"))]
pub fn repo_files() -> Vec<File> {
    embedded(embedded::CATALOGUE)
}

#[cfg(all(test, target_arch = "wasm32"))]
fn test_files() -> Vec<File> {
    embedded(embedded::TEST_PARTS)
}

/// The catalogue `contents` make, with whatever engine maps there are.
#[cfg(test)]
pub fn made(contents: &Contents, every_item: bool) -> Result<Catalogue, String> {
    finished(hardware(contents, every_item)?, contents, every_item)
}

/// The first stage: the cars, engines, gearboxes, rubbers and the rest, and the makers; `all`:
/// with the engine parts made for tests.
fn hardware(contents: &Contents, all: bool) -> Result<Catalogue, String> {
    let slots = engines::slots(contents, all);
    let compounds: Vec<TireCompound> = (contents.tires.iter())
        .map(|tire| TireCompound {
            id: tire.id.clone(),
            name: tire.data.compound.clone(),
            about: tire.data.about.clone(),
            category: tire.data.category,
            construction: tire.data.construction,
            rubber: tire.data.rubber,
        })
        .collect();
    let mut catalogue = Catalogue {
        designs: (contents.rims.iter())
            .map(|rim| WheelDesign {
                id: rim.id.clone(),
                name: rim.name.clone(),
                material: rim.data.material,
                look: rim.data.look,
            })
            .collect(),
        makers: contents.makers.clone(),
        chassis: chassis::all(contents)?,
        gearboxes: (contents.gearboxes.iter()).map(gearbox).collect(),
        clutches: (contents.clutches.iter())
            .map(|clutch| Clutch {
                id: clutch.id.clone(),
                name: clutch.name.clone(),
                splines: clutch.data.splines.clone(),
                diameter: clutch.data.diameter,
                does: clutch.data.does,
            })
            .collect(),
        paints: (contents.paints.iter())
            .map(|paint| Paint {
                id: paint.id.clone(),
                name: paint.name.clone(),
                color: paint.color,
                shop: paint.shop,
            })
            .collect(),
        compounds,
        shops: contents.shops.iter().cloned().map(Arc::new).collect(),
        families: engines::families(contents, &slots)?,
        slots,
        ..Catalogue::default()
    };
    geometry::seats(&mut catalogue, contents);
    Ok(catalogue)
}

/// The gearbox a product is.
fn gearbox(product: &Product<files::Gearbox>) -> Gearbox {
    let data = product.data.clone();
    Gearbox {
        id: product.id.clone(),
        name: product.name.clone(),
        kind: data.kind,
        bellhousing: data.bellhousing,
        shifts: data.shifts,
        splines: data.clutch.splines,
        clutch_room: data.clutch.room,
        gears: data.gears,
        reverse: data.reverse,
        final_drive: data.final_drive,
        mass: product.mass.unwrap_or(0.0),
        drive_shafts: data.drive_shafts,
        prop_shaft: data.prop_shaft,
        case: data.case,
        torque: data.torque,
        shift_time: data.shift_time,
        engage_time: data.engage_time,
        dogs: data.dogs,
    }
}

/// The second stage: every engine's maps come with the game, or the catalogue is refused,
/// naming the engine (the server doesn't bake a catalogue's engines).
fn shipped(hardware: &Catalogue) -> Result<(), String> {
    use crate::physics::engine::parts::Parts;
    use crate::physics::engine::store::is_stock;
    let catalogue: Shared = Arc::new(hardware.clone());
    for (f, family) in catalogue.families.iter().enumerate() {
        for (v, version) in family.versions.iter().enumerate() {
            if !is_stock(&Parts::of_version(&catalogue, f, v).hardware()) {
                return Err(format!(
                    "the engine {} has no maps shipped with the game (or they're out of date)",
                    version.code
                ));
            }
        }
    }
    Ok(())
}

/// The last stages: the ECUs, tuned on the engines' maps, then the items, the stock cars
/// and the engines sold whole.
fn finished(
    hardware: Catalogue,
    contents: &Contents,
    every_item: bool,
) -> Result<Catalogue, String> {
    let mut catalogue = hardware;
    catalogue.ecus = engines::ecus(&catalogue, contents)?;
    let mut catalogue = items::with_items(catalogue, contents, every_item)?;
    catalogue.start = (catalogue.trims.iter())
        .position(|trim| trim.id == contents.start)
        .ok_or_else(|| {
            format!(
                "catalogue.ron: there's no trim {:?} to start in",
                contents.start
            )
        })?;
    // Whatever a part has a place for is some shop's work.
    let mut slots = catalogue.defs.iter().flat_map(|def| &def.slots);
    if let Some(slot) = slots.find(|slot| {
        !(catalogue.shops.iter())
            .any(|shop| matches!(&shop.trades, Trades::Fits(all) if all.contains(&slot.craft)))
    }) {
        return Err(format!(
            "shops/: no kind of shop fits {:?} (the {})",
            slot.craft,
            slot.name.to_lowercase()
        ));
    }
    catalogue.geometry = geometry::all(&catalogue, contents)?;
    catalogue.rehash();
    if !catalogue.holds_together() {
        return Err(
            "it doesn't hold together (a figure out of range, a place that isn't there)".into(),
        );
    }
    Ok(catalogue)
}

/// Checks that every game can take `catalogue`: its message is no longer than the receivers
/// take, and reads back as it was.
#[cfg(not(target_arch = "wasm32"))]
fn sendable(catalogue: &Shared) -> Result<(), String> {
    use crate::net::{MAX_MESSAGE, wire};
    let bytes = message(catalogue);
    if bytes.len() > MAX_MESSAGE {
        return Err(format!(
            "it takes {} bytes to send, and a game takes {MAX_MESSAGE} at most",
            bytes.len()
        ));
    }
    match wire::decode::<crate::net::protocol::ToClient>(&bytes) {
        Some(crate::net::protocol::ToClient::Catalogue(read)) if read == *catalogue => Ok(()),
        _ => {
            Err("a game wouldn't read it as it is (a text too long, a figure out of range)".into())
        }
    }
}

/// `catalogue` as it's sent to a player who joins.
#[cfg(not(target_arch = "wasm32"))]
pub fn message(catalogue: &Shared) -> Vec<u8> {
    crate::net::wire::encode(&crate::net::protocol::ToClient::Catalogue(
        catalogue.clone(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarSetup;
    use crate::catalogue::builtin;

    /// The repo's files with `change` made to the one at `path` (a new one where there's
    /// none).
    fn with(path: &str, change: impl Fn(&str) -> String) -> Vec<File> {
        let mut files = repo_files();
        match files.iter_mut().find(|file| file.path == path) {
            Some(file) => file.text = change(&file.text),
            None => files.push(File {
                path: path.into(),
                text: change(""),
            }),
        }
        files
    }

    fn refused(files: &[File]) -> String {
        (files::parse(files).and_then(|contents| made(&contents, false)))
            .expect_err("a mistake is refused")
    }

    /// The server's way of loading finds the repo's folder and makes the tests' catalogue,
    /// whose engines all have their maps; it's no longer than a game takes.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_server_loads_the_repos_catalogue() {
        let catalogue = load(None).unwrap_or_else(|why| panic!("{why}"));
        assert_eq!(catalogue, builtin());
        let bytes = message(&catalogue).len();
        println!("the catalogue takes {bytes} bytes to send");
        assert!(bytes <= crate::net::MAX_MESSAGE);
        let nowhere = std::path::Path::new("no/such/folder");
        assert!(load(Some(nowhere)).unwrap_err().contains("no/such/folder"));
    }

    /// No order of the files means anything: the other way round, every stock car is the
    /// same, and so is the start car.
    #[test]
    fn the_files_order_means_nothing() {
        let mut files = repo_files();
        files.reverse();
        let contents = files::parse(&files).unwrap();
        let turned = Arc::new(made(&contents, false).unwrap());
        let catalogue = builtin();
        assert_ne!(turned.compounds, catalogue.compounds);
        // The showrooms' order and the paint shops' are stated.
        let ids = |c: &Shared| -> Vec<String> { c.trims.iter().map(|t| t.id.clone()).collect() };
        assert_eq!(ids(&turned), ids(&catalogue));
        assert_eq!(turned.paints, catalogue.paints);
        let start = |c: &Shared| c.trims[c.start].id.clone();
        assert_eq!(start(&turned), start(&catalogue));
        for trim in &catalogue.trims {
            let figures = |c| {
                let setup = CarSetup::of_trim(c, &trim.id).expect("the trim");
                super::super::fixtures::fingerprint(&setup)
            };
            assert_eq!(figures(&turned), figures(&catalogue), "{}", trim.id);
        }
    }

    /// A mistake is refused with the file it's in and what's wrong.
    #[test]
    fn a_mistake_names_its_file() {
        const STREET: &str = "tire/street.ron";
        const SHELL: &str = "vireo/chassis.ron";
        const TRIM: &str = "vireo/trim/1-6.ron";
        const BLOCK: &str = "b-series/block/b16.ron";
        const HEAD: &str = "b-series/head/b16.ron";
        const SPACE: &str = "vireo/space.ron";
        const TIRES: &str = "shops/tire.ron";
        const BAR: &str = "vireo/anti-roll-bar/front.ron";
        // The block with a geometry in its file.
        let geometry = |text: &str, says: &str| {
            text.replacen(
                "    data:",
                &format!("    geometry: ({says}),\n    data:"),
                1,
            )
        };
        let edit = |from: &'static str, to: &'static str| {
            move |text: &str| {
                assert!(text.contains(from), "{from}");
                text.replacen(from, to, 1)
            }
        };
        let gone = |path: &str| {
            let mut files = repo_files();
            files.retain(|file| file.path != path);
            files
        };
        let street = |text: &str| -> String {
            let file = repo_files().into_iter().find(|f| f.path == STREET).unwrap();
            assert!(text.is_empty());
            file.text
        };
        let mut wrong = Vec::new();
        for (files, words) in [
            (
                with(BAR, edit("size: 20", "size: 0")),
                [BAR, "a bar of 0 mm"],
            ),
            (
                with(STREET, edit("tires-road", "nobody")),
                [STREET, "maker \"nobody\""],
            ),
            (
                with(STREET, edit("    data:", "    colour: 3, data:")),
                [STREET, "colour"],
            ),
            (
                with(STREET, edit("grip: 1.0", "grip: 0.0")),
                [STREET, "rubber"],
            ),
            (
                with(STREET, edit("variants: [", "variants: [[")),
                [STREET, ":"],
            ),
            (
                with(
                    STREET,
                    edit("    data:", "    interfaces: [\"bolts.5x100\"], data:"),
                ),
                [STREET, "\"bolts.5x100\" isn't declared"],
            ),
            (
                with(
                    STREET,
                    edit(
                        "    data:",
                        "    geometry: (points: [(name: \"in\", at: (0, 0, 0), interface: \"flange\")]), data:",
                    ),
                ),
                [STREET, "\"flange\" isn't declared"],
            ),
            (
                with("interfaces/beads.ron", edit("diameter: 15", "diameter: 16")),
                ["pipit/rim/steel.ron", "bead.15"],
            ),
            (
                with("interfaces/beads.ron", edit("bead.14", "bead.13")),
                ["interfaces/beads.ron", "bead.13 is declared twice"],
            ),
            (
                with(
                    STREET,
                    edit(
                        "(size: (width: 185, aspect: 60, rim: 14,",
                        "(size: (width: 185, aspect: 65, rim: 14,",
                    ),
                ),
                [STREET, "185/65 R14 is there twice"],
            ),
            (
                with(
                    STREET,
                    edit(
                        "(width: 185, aspect: 60, rim: 14,",
                        "(width: 185, aspect: 50, rim: 14,",
                    ),
                ),
                [STREET, "the Vireo has it in 185/60 R14"],
            ),
            (
                with(STREET, edit("speed: \"H\"", "speed: \"Q\"")),
                [STREET, "\"Q\" is no speed index"],
            ),
            (
                with(STREET, edit("stiffness: 1.0", "stiffness: 9.0")),
                [STREET, "construction"],
            ),
            (
                with("vireo/rim/steel.ron", edit("et: 45", "et: 40")),
                ["vireo/rim/steel.ron", "the Vireo has it in 14×5.5 ET45"],
            ),
            (
                with("vireo/rim/alloy.ron", edit("width: 60", "width: 65")),
                [
                    "vireo/trim/2-0.ron",
                    "the Vireo 2.0 has it in 15×6.0 ET45 4×100, which isn't a variant of \
                     vireo/rim/alloy.ron",
                ],
            ),
            (
                with("vireo/rim/alloy.ron", edit("\"4x100\"", "\"4 of them\"")),
                ["vireo/rim/alloy.ron", "\"4 of them\" is no bolt pattern"],
            ),
            (
                with("vireo/rim/alloy.ron", edit("\"4x100\"", "\"4x108\"")),
                ["vireo/rim/alloy.ron", "\"bolts.4x108\""],
            ),
            (
                with("vireo/hub/rear.ron", edit("\"4x100\"", "\"5x130\"")),
                [
                    TRIM,
                    "goes on bolts.4x100, and there's \"bolts.5x130\" there",
                ],
            ),
            (
                with("vireo/hub/rear.ron", edit("bore: 56.1", "bore: 60.1")),
                [TRIM, "56.1 mm bore"],
            ),
            (
                with("vireo/knuckle/front.ron", |text| {
                    let steering = text.find("        steering:").unwrap();
                    format!("{}    ),\n)\n", &text[..steering])
                }),
                ["vireo/knuckle/front.ron", "a front knuckle steers"],
            ),
            (
                with(TRIM, edit("vireo.knuckle.front", "tessel.knuckle.front")),
                [
                    TRIM,
                    "FrontKnuckles: the tessel.knuckle.front goes on tessel",
                ],
            ),
            (
                with(TRIM, edit("RearHubs: \"vireo.hub.rear\",", "")),
                [TRIM, "it says nothing for RearHubs"],
            ),
            (
                with("tire/Street 2.ron", street),
                ["tire/Street 2.ron", "id"],
            ),
            (
                with("tire/other.ron", |text| {
                    street(text).replacen("maker:", "id: \"tire.street\", maker:", 1)
                }),
                [STREET, "same id"],
            ),
            (
                with("tire/other.ron", |text| {
                    street(text).replacen("maker:", "id: \"vireo.bonnet\", maker:", 1)
                }),
                ["tire/other.ron", "the same id as vireo/bonnet.ron"],
            ),
            (
                // (The wheel is made in the code.)
                with("tire/other.ron", |text| {
                    street(text).replacen("maker:", "id: \"wheel\", maker:", 1)
                }),
                ["tire/other.ron", "another part wheel"],
            ),
            // Kinds of shop.
            (
                with(TIRES, edit("Fits([Wheels])", "Fits([Wheel])")),
                [TIRES, "Wheel"],
            ),
            (
                with(TIRES, edit("Fits([Wheels])", "Fits([])")),
                [TIRES, "a shop has a trade"],
            ),
            (
                with(TIRES, edit("scene: Lift", "scene: Cave")),
                [TIRES, "Cave"],
            ),
            (
                with(TIRES, edit("fitting: 0", "fitting: -5")),
                [TIRES, "out of bounds"],
            ),
            (
                with(
                    "shops/tuning.ron",
                    edit("prices:", "jobs: [Rebores], prices:"),
                ),
                ["shops/tuning.ron", "only sells"],
            ),
            (
                with("shops/gas.ron", |_| {
                    let files = repo_files();
                    let tires = files.iter().find(|file| file.path == TIRES);
                    tires.expect("the tire shop").text.clone()
                }),
                ["shops/gas.ron", "gas is a kind of the game's own"],
            ),
            (gone(TIRES), ["shops/", "no kind of shop fits Wheels"]),
            // Engines that can't be put together.
            (
                with(HEAD, edit("\"b-series\"", "\"q-series\"")),
                [HEAD, "q-series head"],
            ),
            (
                with(
                    "vireo/engine-mounts/b-series.ron",
                    edit("b-series", "q-series"),
                ),
                ["vireo/engine-mounts/b-series.ron", "q-series engine"],
            ),
            (gone(HEAD), [BLOCK, "no head b-series.head.b16"]),
            (
                gone("b-series/camshafts/b16.ron"),
                [
                    BLOCK,
                    "no b-series.camshafts.b16 among the parts for its camshafts",
                ],
            ),
            (
                with(
                    BLOCK,
                    edit("b-series.camshafts.b16", "b-series.pistons.b16"),
                ),
                [
                    BLOCK,
                    "no b-series.pistons.b16 among the parts for its camshafts",
                ],
            ),
            (
                with(
                    BLOCK,
                    edit("b-series.camshafts.b16", "k-series.camshafts.k20"),
                ),
                [BLOCK, "made for a k-series camshafts, which the B16 hasn't"],
            ),
            (
                with(
                    BLOCK,
                    edit("b-series.crankshaft.b16", "b-series.crankshaft.b20"),
                ),
                [BLOCK, "made for a b-series crankshaft, 89.0 mm stroke"],
            ),
            (
                with(BLOCK, edit("ecu: \"ecu.b16\"", "ecu: \"ecu.b20\"")),
                [BLOCK, "ecu.b20 isn't tuned for the B16"],
            ),
            (
                with(
                    BLOCK,
                    edit("lambda_sensor:", "turbo: \"turbo.45-mm\", lambda_sensor:"),
                ),
                [
                    BLOCK,
                    "its b-series.exhaust-manifold.cast-4-into-1 has no mounts for turbos",
                ],
            ),
            (
                with("b-series/block/b20.ron", edit("\"B20\"", "\"B16\"")),
                [BLOCK, "b-series/block/b20.ron is a B16 too"],
            ),
            (
                with("b-series/block/b20.ron", edit("bore: 84.0", "bore: 85.0")),
                ["b-series/block/b20.ron", "85.0 mm bore\", declared"],
            ),
            (
                with("ecu/b16.ron", edit("\"B16\"", "\"B17\"")),
                [BLOCK, "ecu.b16 isn't tuned for the B16"],
            ),
            (
                with(
                    "b-series/pistons/b16.ron",
                    edit("compression: 9.4", "compression: 94"),
                ),
                ["b-series/pistons/b16.ron", "5 to 20:1"],
            ),
            (
                gone("harlow/knuckle/front-modified.ron"),
                ["harlow.knuckle.front-modified", "the Harlow 5.0 Drift has"],
            ),
            (
                gone("coilover-spring/linear.ron"),
                ["coilover-spring.linear", "the Harlow 5.0 Drift has"],
            ),
            (
                gone("vireo/brake/rear-drum/drum.ron"),
                ["vireo.brake.rear-drum.drum", "the Vireo 1.6 has"],
            ),
            (
                with(
                    "vireo/anti-roll-bar/front.ron",
                    edit("(size: 20),", "(size: 21),"),
                ),
                ["vireo/anti-roll-bar/front.ron", "in 20 mm"],
            ),
            (
                gone("centre/k-series.ron"),
                ["gearbox/k-5-speed-awd-transverse.ron", "centre.k-series"],
            ),
            (
                with(
                    "gearbox/5-speed-transverse.ron",
                    edit("B-series", "Q-series"),
                ),
                ["gearbox/5-speed-transverse.ron", "Q-series bellhousing"],
            ),
            (
                gone("vireo/drive-shafts.ron"),
                ["vireo.drive-shafts", "the Vireo 1.6 has"],
            ),
            (
                gone("dials/standard.ron"),
                ["cluster/standard/", "no dials \"standard\""],
            ),
            (
                with(
                    "seat/bucket.ron",
                    edit("    data:", "    variants: [(size: 1)], data:"),
                ),
                ["seat/bucket.ron", ":"],
            ),
            (
                with("catalogue.ron", edit("vireo.1-6", "vireo.9-9")),
                ["catalogue.ron", "vireo.9-9"],
            ),
            (gone("catalogue.ron"), ["catalogue.ron", "no"]),
            (gone("tire/race.ron"), ["tire.race", "no"]),
            (gone("vireo/rim/steel.ron"), ["vireo.rim.steel", "Vireo"]),
            (gone("makers/cars-muscle.ron"), ["corwin/", "cars-muscle"]),
            (
                with(SHELL, edit("model: \"vireo\"", "model: \"virago\"")),
                [SHELL, "no body model \"virago\""],
            ),
            (
                with(
                    SHELL,
                    edit("mount: \"vireo.door\"", "mount: \"vireo.gate\""),
                ),
                [SHELL, "\"vireo.gate\""],
            ),
            (with(SHELL, edit("Doors:", "Gates:")), [SHELL, "Gates"]),
            (
                with(SHELL, edit("Doors:", "Bonnet: (), Doors:")),
                [SHELL, "Bonnet is there twice"],
            ),
            (
                with(BLOCK, |text| {
                    geometry(
                        text,
                        "shapes: [(name: \"sump\", solid: Box(at: (0, 0, 0), size: (0.1, 0, 0.1)))]",
                    )
                }),
                [BLOCK, "the shape \"sump\" needs"],
            ),
            (
                with(BLOCK, |text| {
                    geometry(
                        text,
                        "shapes: [(name: \"pipe\", solid: Tube(path: [(0, 0, 0)], radius: 0.1))]",
                    )
                }),
                [BLOCK, "the shape \"pipe\" needs"],
            ),
            (
                with(BLOCK, |text| {
                    geometry(text, "shapes: [(name: \"pipe\", solid: Ball(radius: 0.1))]")
                }),
                [BLOCK, "Ball"],
            ),
            (
                with(BLOCK, |text| {
                    geometry(
                        text,
                        "shapes: [(name: \"a\", solid: Cylinder(from: (0, 0, 0), to: (1, 0, 0), radius: 1), margin: 3)]",
                    )
                }),
                [BLOCK, "margin"],
            ),
            (
                with(BLOCK, |text| {
                    geometry(
                        text,
                        "points: [(name: \"in\", at: (0, 0, 0), to: (0, 1, 0))]",
                    )
                }),
                [BLOCK, "the point \"in\" needs"],
            ),
            (
                with(BLOCK, |text| {
                    geometry(
                        text,
                        "points: [(name: \"in\", at: (0, 0, 0)), (name: \"in\", at: (1, 0, 0))]",
                    )
                }),
                [BLOCK, "the point \"in\" is there twice"],
            ),
            (
                with(SPACE, edit("\"vireo.bonnet\":", "\"vireo.lid\":")),
                [SPACE, "there's no part vireo.lid"],
            ),
            (
                with(SPACE, edit("model: \"", "model: \"0")),
                [SPACE, "run tools/models/space.py"],
            ),
            (
                with(
                    "vireo/engine-mounts/b-series.ron",
                    edit("\"b-series\"", "\"b-series\", moved: (0, 2, 0)"),
                ),
                ["vireo/engine-mounts/b-series.ron", "half a metre"],
            ),
            (
                with(SHELL, edit("Doors:", "EngineMounts:")),
                [SHELL, "no place for EngineMounts"],
            ),
            (
                with(
                    SHELL,
                    edit("FrontKnuckles: (mount: \"vireo.knuckle.front\"),", ""),
                ),
                [SHELL, "a place for FrontKnuckles"],
            ),
            (
                with(SHELL, edit("RearBench: (),", "")),
                [SHELL, "a place for the seat"],
            ),
            (
                with(
                    "vireo/trim/2-0.ron",
                    edit("shown: 2,", "shown: 2, base: true,"),
                ),
                [SHELL, "2 of its 4 trims say they're its `base`"],
            ),
            (
                with("vireo/trim/2-0.ron", edit("stock: true,", "")),
                [SHELL, "0 of its trims with the B20"],
            ),
            (
                with(TRIM, edit("chassis: \"vireo\"", "chassis: \"virago\"")),
                [TRIM, "no chassis \"virago\""],
            ),
            (gone("paints/factory.ron"), ["trim/", "no paint"]),
            (
                with("paints/shop.ron", edit("racing-blue", "signal-red")),
                ["paints/shop.ron", "signal-red is there twice"],
            ),
            (
                with(TRIM, edit("engine: \"B16\"", "engine: \"B17\"")),
                [TRIM, "no engine \"B17\""],
            ),
            // Trims that can't be put together, or make no car to drive off in.
            (
                with(TRIM, edit("\"vireo.bonnet\"", "\"merrow.bonnet\"")),
                [TRIM, "the merrow.bonnet goes on merrow.bonnet"],
            ),
            (
                with(TRIM, edit("\"vireo.bonnet\"", "\"vireo.hatch\"")),
                [TRIM, "Bonnet: the vireo.hatch is no part for there"],
            ),
            (
                with(TRIM, edit("Horn: \"horn.single\",", "")),
                [TRIM, "nothing for Horn"],
            ),
            (
                with(
                    TRIM,
                    edit("Horn:", "PropShaft: \"vireo.drive-shafts\", Horn:"),
                ),
                [TRIM, "nothing on the car has a place for PropShaft"],
            ),
            (
                with(TRIM, edit("gearbox.5-speed", "gearbox.k-5-speed")),
                [TRIM, "the gearbox.k-5-speed-transverse goes on"],
            ),
            (
                with(
                    "harlow/trim/2-3t.ron",
                    edit("PropShaft: \"harlow.prop-shaft\",", ""),
                ),
                ["harlow/trim/2-3t.ron", "prop shaft"],
            ),
            (
                with(
                    "harlow/rear-axle-drive.ron",
                    edit("(size: 3.31)", "(size: 33.1)"),
                ),
                ["harlow/rear-axle-drive.ron", "gears down 1 to 8 times"],
            ),
            (
                with(
                    "harlow/trim/5-0-auto.ron",
                    edit("torque-converter.h-d-series", "clutch.h-d-series"),
                ),
                [
                    "harlow/trim/5-0-auto.ron",
                    "takes a torque converter, not a clutch",
                ],
            ),
            (
                with(
                    "vireo/drive-shafts.ron",
                    edit("B-series drive", "K-series drive"),
                ),
                [TRIM, "not K-series drive shaft splines"],
            ),
            (
                with(
                    "bothy/rear-axle-drive.ron",
                    edit("(size: 4.76)", "(name: \"4.76:1\", size: 4.3)"),
                ),
                ["bothy/trim/2-4-awd.ron", "would have the axles fight"],
            ),
            (
                with(
                    TRIM,
                    edit("\n    },\n)", "\n    },\n    settings: (caster: 1.0),\n)"),
                ),
                [TRIM, "only camber and caster plates"],
            ),
            (
                with(
                    "vireo/trim/1-6r.ron",
                    edit(
                        "FrontSprings: (\"vireo.spring.front-sport\", \"1.6R\")",
                        "FrontSprings: (\"coilover-spring.linear\", \"84.8 N/mm × 325 mm\")",
                    ),
                ),
                ["vireo/trim/1-6r.ron", "needs a damper with a threaded body"],
            ),
            (
                with(
                    "harlow/trim/5-0-drift.ron",
                    edit(
                        "TopMounts: \"harlow.top-mounts.camber-caster\"",
                        "TopMounts: \"harlow.top-mounts.rubber\"",
                    ),
                ),
                [
                    "harlow/trim/5-0-drift.ron",
                    "the front's camber at -6.6 is outside",
                ],
            ),
            (
                with(
                    TRIM,
                    edit("vireo.top-mounts.rubber", "harlow.top-mounts.camber-caster"),
                ),
                [
                    TRIM,
                    "TopMounts: the harlow.top-mounts.camber-caster goes on harlow.top-mounts",
                ],
            ),
            (
                with("vireo/trim/1-6r.ron", |text| {
                    let text = text.replace("\"15×6.0\"", "\"16×7.5\"");
                    text.replace("\"195/55 R15\"", "\"235/60 R16\"")
                }),
                ["vireo/trim/1-6r.ron", "235/60 R16"],
            ),
            (
                with("vireo/trim/1-6.ron", |text| {
                    let v10 = text.replace("engine: \"B16\"", "engine: \"R80\"");
                    v10.replace("    stock: true,\n", "")
                }),
                [SHELL, "0 of its trims with the R80"],
            ),
            (
                with(
                    "vireo/trim/1-6.ron",
                    edit("engine: \"B16\"", "engine: \"R80\""),
                ),
                [TRIM, "too wide for the front, transverse bay"],
            ),
        ] {
            let why = refused(&files);
            if !words.iter().all(|word| why.contains(word)) {
                wrong.push(format!("{why}: {words:?}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// A product may state its id, its variants their names, masses and prices, and it may
    /// have connection points.
    #[test]
    fn a_product_says_what_differs() {
        let text = r#"Tire(
            id: "tire.old-id",
            maker: "tires-road",
            name: "Heavy tire",
            packed: (0.7, 0.7, 0.3),
            mass: 9.0,
            price: 5000,
            interfaces: ["bead.15"],
            geometry: (points: [
                (name: "left", at: (-0.1, 0.0, 0.0), interface: "bead.15"),
                (name: "right", at: (0.1, 0.0, 0.0), interface: "bead.15"),
            ]),
            data: (
                category: Touring,
                compound: "Heavy",
                about: "For a test",
                construction: (stiffness: 1.0, weight: 1.2),
                rubber: (grip: 1.0, peak_angle: 0.2, peak_ratio: 0.1, c_lat: 1.3, c_long: 1.4,
                    best: 60.0, cold: 0.9, overheat: 30.0, life: 1e8, rolling: 1.0, wet: 1.0),
            ),
            variants: [
                (size: (width: 195, aspect: 65, rim: 15, load: 91, speed: "H")),
                (name: "van", size: (width: 195, aspect: 70, rim: 15, load: 104, speed: "S"),
                    mass: 12.5, price: 7000),
            ],
        )"#;
        let contents = files::parse(&with("vans/tire.ron", |_| text.into())).unwrap();
        let catalogue = made(&contents, false).unwrap();
        let def = &catalogue.defs[crate::items::by_id(&catalogue, "tire.old-id").unwrap()];
        assert_eq!(catalogue.makers[def.maker.unwrap()].name, "Marlough");
        let names: Vec<&str> = def.variants.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["195/65 R15", "van"]);
        assert_eq!([def.mass_of(0), def.mass_of(1)], [9.0, 12.5]);
        assert_eq!((def.price, def.variants[1].price), (5000, Some(7000)));
        assert_eq!(def.mounts, ["bead.15"]);
        let ratings: Vec<String> =
            (def.variants.iter().map(|made| made.rating.unwrap().label())).collect();
        assert_eq!(ratings, ["91H", "104S"]);
    }

    /// Every tire there is goes on a rim that's made: the cars' own, or (tires come in the usual
    /// sizes besides the factory's) one of the tests' (`testdata/parts/rim`), which stand for the
    /// wheels to come.
    #[test]
    fn every_tire_has_a_rim() {
        let catalogue = crate::catalogue::with_every_variant();
        let rims: Vec<_> = (catalogue.defs.iter())
            .flat_map(|def| def.rims().map(|(_, rim)| rim))
            .collect();
        for def in &builtin().defs {
            for (_, tire) in def.tires() {
                let goes = rims.iter().any(|rim| tire.fits(rim));
                assert!(goes, "{} in {}", def.id, tire.label());
            }
        }
    }

    /// A chassis has engine mounts for every engine family that fits its bay, and no other: the
    /// factory's and the tests' own (`testdata/parts`), which stand for the kits to come.
    #[test]
    fn every_family_that_fits_a_bay_has_mounts() {
        use crate::items::Does;
        let catalogue = crate::catalogue::with_every_variant();
        for (c, chassis) in catalogue.chassis.iter().enumerate() {
            let shell = (catalogue.defs.iter()).find(|def| def.does == Does::Chassis(c));
            let start = format!("{}.engine-mounts.", shell.expect("its shell").id);
            for (f, family) in catalogue.families.iter().enumerate() {
                let fits = chassis.fit_in(&catalogue, f, &chassis.bay).is_ok();
                let made = (catalogue.defs.iter()).any(|def| {
                    def.does == Does::EngineMounts { family: f } && def.id.starts_with(&start)
                });
                assert_eq!(made, fits, "{start}{}", family.id);
            }
        }
    }

    /// An engine whose maps aren't shipped is refused by its name.
    #[test]
    fn an_engine_without_maps_is_refused_by_name() {
        let checked = |files: &[File]| {
            let contents = files::parse(files).unwrap();
            shipped(&hardware(&contents, false).unwrap())
        };
        assert_eq!(checked(&repo_files()), Ok(()));
        // Other pistons in the B20: another engine.
        let changed = with("b-series/pistons/b20.ron", |text| {
            text.replacen("compression: 9.2", "compression: 9.3", 1)
        });
        assert!(checked(&changed).unwrap_err().contains("the engine B20"));
    }

    /// Every car and part has a maker, and every maker makes something here.
    #[test]
    fn everything_has_a_maker() {
        let catalogue = builtin();
        let mut makes = vec![false; catalogue.makers.len()];
        for def in &catalogue.defs {
            if let Some(maker) = def.maker {
                makes[maker] = true;
            }
            // (A wheel is only a rim with its tire, a "None" nothing, what's made of tube
            // the shop's own work.)
            let bought = !def.absent && !def.made();
            let made = def.kind != crate::items::Kind::Wheel && bought;
            assert!(!made || def.maker.is_some(), "{} has no maker", def.id);
        }
        assert!(makes.iter().all(|makes| *makes), "{:?}", catalogue.makers);
    }
}
