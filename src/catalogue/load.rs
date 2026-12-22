//! Making the catalogue from its files (`files`) and from the parts still written in Rust,
//! in stages: the hardware, then the engines' maps, then the ECUs (their factory tunes are
//! worked out from the maps), then the items and the stock cars.

use std::sync::Arc;

#[cfg(test)]
use super::files::File;
use super::files::{self, Contents, Product};
use super::{Catalogue, Clutch, Paint, Shared, TireCompound, chassis, engines, items, parts};
use crate::chassis::Gearbox;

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
    let within = |why: String| format!("The catalogue in {}: {why}", dir.display());
    let contents = files::parse(&files::read(&dir)?).map_err(within)?;
    let hardware = hardware(&contents).map_err(within)?;
    shipped(&hardware).map_err(within)?;
    let catalogue = Arc::new(finished(hardware, &contents, false).map_err(within)?);
    sendable(&catalogue).map_err(within)?;
    Ok(catalogue)
}

/// Where the catalogue's files are: beside the packaged server
/// (`<package>/share/car-sim/catalogue`), else in the working directory, else in the source
/// tree this was built from (as `Terrain::file` looks for the map).
#[cfg(not(target_arch = "wasm32"))]
fn folder() -> Result<std::path::PathBuf, String> {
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
    finished(hardware(contents)?, contents, every_item)
}

/// The first stage: the cars, engines, gearboxes, rubbers and the rest, and the makers.
fn hardware(contents: &Contents) -> Result<Catalogue, String> {
    let compounds: Vec<TireCompound> = (contents.tires.iter())
        .map(|tire| TireCompound {
            id: tire.id.clone(),
            name: tire.data.compound.clone(),
            about: tire.data.about.clone(),
            rubber: tire.data.rubber,
        })
        .collect();
    Ok(Catalogue {
        makers: contents.makers.clone(),
        chassis: chassis::all(contents)?,
        gearboxes: (contents.gearboxes.iter()).map(gearbox).collect(),
        clutches: (contents.clutches.iter())
            .map(|clutch| Clutch {
                id: clutch.id.clone(),
                name: clutch.name.clone(),
                torque: clutch.data.torque,
            })
            .collect(),
        suspensions: contents.kits.clone(),
        paints: (contents.paints.iter())
            .map(|paint| Paint {
                id: paint.id.clone(),
                name: paint.name.clone(),
                color: paint.color,
                shop: paint.shop,
            })
            .collect(),
        compounds,
        families: engines::families(),
        slots: parts::slots(),
        ..Catalogue::default()
    })
}

/// The gearbox a product is.
fn gearbox(product: &Product<files::Gearbox>) -> Gearbox {
    let data = product.data.clone();
    Gearbox {
        id: product.id.clone(),
        name: product.name.clone(),
        kind: data.kind,
        bellhousing: data.bellhousing,
        transfer: data.transfer,
        gears: data.gears,
        reverse: data.reverse,
        mass: product.mass,
        clutch_torque: data.clutch_torque,
        torque: data.torque,
        shift_time: data.shift_time,
        engage_time: data.engage_time,
        dogs: data.dogs,
        automatic: data.automatic,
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
    catalogue.ecus = engines::ecus(&mut catalogue);
    let mut catalogue = items::with_items(catalogue, contents, every_item)?;
    catalogue.start = (catalogue.trims.iter())
        .position(|trim| trim.id == contents.start)
        .ok_or_else(|| {
            format!(
                "catalogue.ron: there's no trim {:?} to start in",
                contents.start
            )
        })?;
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
                with(STREET, edit("tires-road", "nobody")),
                [STREET, "maker \"nobody\""],
            ),
            (
                with(STREET, edit("mass: 8.0,", "mass: 8.0, colour: 3,")),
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
                    edit("mass: 8.0,", "mass: 8.0, interfaces: [\"bolts.5x100\"],"),
                ),
                [STREET, "\"bolts.5x100\" isn't declared"],
            ),
            (
                with(
                    STREET,
                    edit(
                        "mass: 8.0,",
                        "mass: 8.0, geometry: (points: [(name: \"in\", at: (0, 0, 0), interface: \"flange\")]),",
                    ),
                ),
                [STREET, "\"flange\" isn't declared"],
            ),
            (
                with("interfaces/beads.ron", edit("diameter: 15", "diameter: 16")),
                ["rim/alloy.ron", "bead.15"],
            ),
            (
                with("interfaces/beads.ron", edit("bead.14", "bead.13")),
                ["interfaces/beads.ron", "bead.13 is declared twice"],
            ),
            (
                with(
                    STREET,
                    edit(
                        "(size: (width: 185, aspect: 60, rim: 14)),",
                        "(size: (width: 185, aspect: 65, rim: 14)),",
                    ),
                ),
                [STREET, "185/65 R14 is there twice"],
            ),
            (
                with(
                    STREET,
                    edit("(size: (width: 185, aspect: 60, rim: 14)),", ""),
                ),
                [STREET, "the Vireo has it in 185/60 R14"],
            ),
            (
                with(
                    "rim/steel.ron",
                    edit("(size: (diameter: 14, width: 55)),", ""),
                ),
                ["rim/steel.ron", "the Vireo has it in 14×5.5"],
            ),
            (
                with(
                    "rim/alloy.ron",
                    edit("(size: (diameter: 15, width: 60)),", ""),
                ),
                [
                    "vireo/trim/2-0.ron",
                    "the Vireo 2.0 has it in 15×6.0, which isn't a variant of rim/alloy.ron",
                ],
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
                // (Engine mounts are still made in the code.)
                with("tire/other.ron", |text| {
                    let id = "id: \"vireo.engine-mounts.b-series\", maker:";
                    street(text).replacen("maker:", id, 1)
                }),
                [
                    "tire/other.ron",
                    "another part vireo.engine-mounts.b-series",
                ],
            ),
            (
                gone("knuckle/modified.ron"),
                ["knuckle.modified", "the Harlow 5.0 Drift has"],
            ),
            (
                gone("suspension-kits/track.ron"),
                ["harlow/", "no suspension kit \"track\""],
            ),
            (
                gone("vireo/brake/rear-drum.ron"),
                ["vireo.brake.rear-drum", "the Vireo 1.6 has"],
            ),
            (
                with("vireo/anti-roll-bar/front.ron", edit("(size: 20),", "")),
                ["vireo/anti-roll-bar/front.ron", "in 20 mm"],
            ),
            (
                gone("centre/reactive.ron"),
                ["gearbox/k-5-speed-awd-transverse.ron", "centre.reactive"],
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
            (gone("rim/steel.ron"), ["rim.steel", "Vireo"]),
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
                with(SHELL, edit("Doors:", "EngineMounts:")),
                [SHELL, "no place for EngineMounts"],
            ),
            (
                with(SHELL, edit("Knuckles: (),", "")),
                [SHELL, "a place for Knuckles"],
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
                [SHELL, "2 of its 3 trims say they're its `base`"],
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
                with(TRIM, edit("final_drive: 4.25", "final_drive: 42.5")),
                [TRIM, "ratio at 42.5 is outside"],
            ),
            (
                with(
                    TRIM,
                    edit("final_drive: 4.25", "final_drive: 4.25, caster: 1.0"),
                ),
                [TRIM, "only CamberPlates"],
            ),
            (
                with(
                    "vireo/trim/1-6r.ron",
                    edit(
                        "RearDampers: \"vireo.damper.sport\"",
                        "RearDampers: \"vireo.damper.stock\"",
                    ),
                ),
                ["vireo/trim/1-6r.ron", "RearDampers: a car's springs"],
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
                compound: "Heavy",
                about: "For a test",
                rubber: (grip: 1.0, peak_angle: 0.2, peak_ratio: 0.1, c_lat: 1.3, c_long: 1.4,
                    best: 60.0, cold: 0.9, overheat: 30.0, life: 1e8, rolling: 1.0, wet: 1.0),
            ),
            variants: [
                (size: (width: 195, aspect: 65, rim: 15)),
                (name: "van", size: (width: 195, aspect: 70, rim: 15), mass: 12.5, price: 7000),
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
    }

    /// Every tire there is goes on a rim that's made.
    #[test]
    fn every_tire_has_a_rim() {
        let catalogue = builtin();
        let rims: Vec<_> = (catalogue.defs.iter())
            .flat_map(|def| def.rims().map(|(_, rim)| rim))
            .collect();
        for def in &catalogue.defs {
            for (_, tire) in def.tires() {
                let goes = rims.iter().any(|rim| tire.fits(rim));
                assert!(goes, "{} in {}", def.id, tire.label());
            }
        }
    }

    /// An engine whose maps aren't shipped is refused by its name.
    #[test]
    fn an_engine_without_maps_is_refused_by_name() {
        let contents = files::parse(&repo_files()).unwrap();
        let mut hardware = hardware(&contents).unwrap();
        assert_eq!(shipped(&hardware), Ok(()));
        let family = &mut hardware.families[0];
        let code = family.versions[1].code.clone();
        family.versions[1].block.stroke *= 1.01;
        assert!(shipped(&hardware).unwrap_err().contains(&code));
    }

    /// Every car has a maker, and every maker makes something here.
    #[test]
    fn everything_moved_has_a_maker() {
        let catalogue = builtin();
        let mut makes = vec![false; catalogue.makers.len()];
        for def in &catalogue.defs {
            if let Some(maker) = def.maker {
                makes[maker] = true;
            }
            // (These are still in Rust, and a wheel is only a rim with its tire.)
            use crate::items::Kind;
            let code = matches!(
                def.kind,
                Kind::EngineMounts
                    | Kind::LongBlock
                    | Kind::Head
                    | Kind::Manifold
                    | Kind::Turbo
                    | Kind::EnginePart(_)
                    | Kind::Ecu
                    | Kind::Wheel
            );
            assert!(code || def.maker.is_some(), "{} has no maker", def.id);
        }
        assert!(makes.iter().all(|makes| *makes), "{:?}", catalogue.makers);
    }
}
