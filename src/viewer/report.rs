//! The report on the command line (`catalogue --report`): what the catalogue holds, which
//! engine goes into which car, and what may be a mistake (parts nothing has from the
//! factory, places nothing goes into, factory parts that don't go where the factory puts
//! them). Plain text, the same for the same files.

use std::fmt::Write;

use super::fits::{self, Fits, Outcome, Place, Swap, Ware};
use crate::catalogue::{Catalogue, Opened};
use crate::items::Kind;

/// The parts no trim and no factory engine has, by id (those standing for nothing aside).
pub fn unused(catalogue: &Catalogue, uses: &[fits::Uses]) -> Vec<usize> {
    (0..catalogue.defs.len())
        .filter(|&d| {
            let def = &catalogue.defs[d];
            !def.absent && uses[d].trims.is_empty() && uses[d].engines.is_empty()
        })
        .collect()
}

/// Places nothing's made for, by their names, with the cars and engines (by their codes) that
/// have them.
pub fn empty_places(catalogue: &Catalogue, fits: &Fits) -> Vec<(String, Vec<String>)> {
    let mut empty: Vec<(String, Vec<String>)> = Vec::new();
    let mut add = |places: &[Place], whose: &str| {
        for place in places.iter().filter(|place| !place.made) {
            let at = match empty.iter().position(|(name, _)| *name == place.name) {
                Some(at) => at,
                None => {
                    empty.push((place.name.clone(), Vec::new()));
                    empty.len() - 1
                }
            };
            if !empty[at].1.iter().any(|had| had == whose) {
                empty[at].1.push(whose.into());
            }
        }
    };
    for (trim, places) in catalogue.trims.iter().zip(&fits.cars) {
        add(places, &trim.car.def(catalogue).name);
    }
    for (engine, places) in fits.engines.iter().enumerate() {
        add(places, fits::code_of(catalogue, engine).unwrap_or("?"));
    }
    empty.sort();
    empty
}

/// Factory parts a shop wouldn't put back where they are, or the car wouldn't drive with: which
/// car or engine, where and why. (A welded part never comes off to be put back.)
pub fn misfits(catalogue: &Catalogue, fits: &Fits) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut check = |whose: &str, places: &[Place]| {
        for place in places {
            let Some((def, variant)) = place.fitted else {
                continue;
            };
            let same = |ware: &Ware| match *ware {
                Ware::Part(d) => d == def,
                Ware::Engine(a) => catalogue.assemblies[a].item.def == def,
            };
            let tried = place.tries.iter().find(|(ware, _)| same(ware));
            let Some((_, sizes)) = tried.filter(|_| !place.welded) else {
                continue;
            };
            if let Some(Outcome::But(why) | Outcome::Hits(why) | Outcome::No(why)) =
                sizes.get(variant).or(sizes.first())
            {
                wrong.push(format!("{whose}, {}: {why}", place.name));
            }
        }
    };
    for (trim, places) in catalogue.trims.iter().zip(&fits.cars) {
        check(&trim.name, places);
    }
    for (engine, places) in fits.engines.iter().enumerate() {
        check(fits::code_of(catalogue, engine).unwrap_or("?"), places);
    }
    wrong
}

/// A cell of the table of engines and cars, in few letters.
pub fn cell(swap: &Swap) -> &'static str {
    match swap {
        Swap::Factory => "factory",
        Swap::Drives { .. } => "swap",
        Swap::Hits(_) => "hits",
        Swap::No { mounted: true, .. } => "no drive",
        Swap::No { mounted: false, .. } => "-",
    }
}

/// The engines (rows, by their codes) and the cars (columns).
fn table(out: &mut String, catalogue: &Catalogue, fits: &Fits) {
    let _ = write!(out, "{:<7}", "");
    for chassis in &catalogue.chassis {
        let _ = write!(out, " {:<8}", chassis.name);
    }
    out.push('\n');
    for (engine, cars) in fits.swaps.iter().enumerate() {
        let code = fits::code_of(catalogue, engine).unwrap_or("?");
        let mut row = format!("{code:<7}");
        for swap in cars {
            let _ = write!(row, " {:<8}", cell(swap));
        }
        let _ = writeln!(out, "{}", row.trim_end());
    }
}

pub fn report(opened: &Opened, fits: &Fits) -> String {
    let catalogue = &*opened.catalogue;
    let mut out = String::new();
    let uses = fits::uses(catalogue);
    let count = |n: usize, what: &str| format!("  {n:>4} {what}\n");
    let is_part = |def: &&crate::items::PartDef| {
        !def.absent && !matches!(def.kind, Kind::Chassis | Kind::Wheel)
    };
    let parts = catalogue.defs.iter().filter(is_part).count();
    out += "What there is\n";
    out += &count(opened.files.len(), "files");
    out += &count(catalogue.makers.len(), "makers");
    out += &count(catalogue.chassis.len(), "cars");
    out += &count(catalogue.trims.len(), "trims");
    out += &count(catalogue.families.len(), "engine families");
    out += &count(catalogue.assemblies.len(), "engines");
    out += &count(parts, "parts");
    out += "\nParts by kind\n";
    let mut kinds = std::collections::BTreeMap::new();
    for def in catalogue.defs.iter().filter(is_part) {
        *kinds
            .entry(super::kind_name(catalogue, def.kind))
            .or_insert(0) += 1;
    }
    for (kind, n) in &kinds {
        out += &count(*n, kind);
    }

    out += "\nEngines in cars (\"swap\": it drives with new parts; \"no drive\": it goes in, but \
            nothing takes its power to the wheels; \"hits\": it's in something's way; \"-\": it doesn't go in)\n";
    table(&mut out, catalogue, fits);
    out += "\nWhat a swap needs\n";
    for (engine, cars) in fits.swaps.iter().enumerate() {
        let code = fits::code_of(catalogue, engine).unwrap_or("?");
        for (chassis, swap) in cars.iter().enumerate() {
            if let Swap::Drives { needs, .. } = swap {
                let car = &catalogue.chassis[chassis].name;
                let _ = writeln!(out, "  {code} in the {car}: {}", needs.join(", "));
            }
        }
    }
    out += "\nWhy the others don't\n";
    // (The engines of a family mostly for the same reason.)
    let mut reasons: Vec<(&str, &str, Vec<&str>)> = Vec::new();
    for (engine, cars) in fits.swaps.iter().enumerate() {
        let code = fits::code_of(catalogue, engine).unwrap_or("?");
        for (chassis, swap) in cars.iter().enumerate() {
            let (Swap::No { why, .. } | Swap::Hits(why)) = swap else {
                continue;
            };
            let car = catalogue.chassis[chassis].name.as_str();
            match (reasons.iter_mut()).find(|(c, w, _)| *c == car && w == why) {
                Some((.., codes)) => codes.push(code),
                None => reasons.push((car, why, vec![code])),
            }
        }
    }
    for (car, why, codes) in reasons {
        let _ = writeln!(out, "  {} in the {car}: {why}", codes.join(", "));
    }

    let unused = unused(catalogue, &uses);
    let kinds = super::library::indexed(
        (unused.iter()).map(|&d| (super::kind_name(catalogue, catalogue.defs[d].kind), d)),
    );
    let lines = (kinds.iter()).map(|(kind, parts)| {
        let ids: Vec<&str> = parts.iter().map(|&d| &*catalogue.defs[d].id).collect();
        format!("{kind} ({}): {}", ids.len(), ids.join(", "))
    });
    let count = unused.len();
    let title = "Parts no car or engine has from the factory";
    list(&mut out, title, count, lines.collect());
    let empty = empty_places(catalogue, fits);
    let count = empty.iter().map(|(_, cars)| cars.len()).sum();
    let lines = (empty.iter()).map(|(place, cars)| format!("{place}: {}", cars.join(", ")));
    list(
        &mut out,
        "Places nothing's made for",
        count,
        lines.collect(),
    );
    let wrong = misfits(catalogue, fits);
    let title = "Factory parts a shop wouldn't put back";
    list(&mut out, title, wrong.len(), wrong);
    let wrong = in_the_way(catalogue, fits);
    let title = "Parts that go there but hit something";
    list(&mut out, title, wrong.len(), wrong);
    let sizes = nowhere(catalogue, fits);
    let title = "Rims and tires that go on no car";
    list(&mut out, title, sizes.len(), sizes);
    out
}

/// The parts made for a place on a factory car or engine that hit something there: which, in what,
/// and what they hit.
fn in_the_way(catalogue: &Catalogue, fits: &Fits) -> Vec<String> {
    let mut found = Vec::new();
    let mut look = |whose: &str, places: &[Place]| {
        for place in places {
            for (ware, sizes) in &place.tries {
                let why = sizes.iter().find_map(|outcome| match outcome {
                    Outcome::Hits(why) => Some(why),
                    _ => None,
                });
                if let Some(why) = why {
                    found.push(format!("{} in the {whose}: {why}", ware.id(catalogue)));
                }
            }
        }
    };
    for (trim, places) in catalogue.trims.iter().zip(&fits.cars) {
        look(&trim.name, places);
    }
    for (engine, places) in fits.engines.iter().enumerate() {
        look(fits::code_of(catalogue, engine).unwrap_or("?"), places);
    }
    found
}

/// The sizes of rims and tires that go on no factory car, with any rim or tire.
fn nowhere(catalogue: &Catalogue, fits: &Fits) -> Vec<String> {
    let mut sizes = Vec::new();
    for (d, def) in catalogue.defs.iter().enumerate() {
        if !matches!(def.kind, Kind::Rim | Kind::Tire) {
            continue;
        }
        let tried = || (fits.tried.get(&Ware::Part(d)).into_iter()).flatten();
        for (v, variant) in def.variants.iter().enumerate() {
            let goes =
                |at: &fits::At| !matches!(fits.at(*at).1[v], Outcome::No(_) | Outcome::Hits(_));
            if !tried().any(goes) {
                sizes.push(format!("{} in {}", def.id, variant.name));
            }
        }
    }
    sizes
}

/// A heading with how many there are, and a line each.
fn list(out: &mut String, title: &str, count: usize, lines: Vec<String>) {
    let _ = writeln!(out, "\n{title}: {count}");
    for line in lines {
        let _ = writeln!(out, "  {line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The report on the repo's catalogue: it runs, has every engine and car in its table,
    /// is the same every time, and finds every factory part where the factory put it.
    #[test]
    fn the_report_runs_on_the_repos_catalogue() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("catalogue");
        let opened = crate::catalogue::open(&dir).unwrap_or_else(|why| panic!("{why}"));
        let catalogue = &opened.catalogue;
        let started = std::time::Instant::now();
        let fits = fits::all(catalogue, |_, _| ());
        println!("what fits where took {:?}", started.elapsed());
        let text = report(&opened, &fits);
        println!("{text}");
        assert_eq!(text, report(&opened, &fits));
        for chassis in &catalogue.chassis {
            assert!(text.contains(&chassis.name));
        }
        for (engine, cars) in fits.swaps.iter().enumerate() {
            let code = fits::code_of(catalogue, engine).expect("an engine");
            assert!(text.lines().any(|line| line.starts_with(code)), "{code}");
            assert!(cars.contains(&Swap::Factory), "{code} is in no car");
        }
        assert_eq!(misfits(catalogue, &fits), Vec::<String>::new());
    }
}
