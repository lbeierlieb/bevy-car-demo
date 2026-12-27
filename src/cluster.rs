//! Instrument clusters (`Kind::Cluster`, `Does::Cluster`): what the driver reads in the
//! dashboard, a part like any (see "Instrument clusters" in `src/catalogue/CLAUDE.md`).
//! Every cluster has the one standard size and mounting (`cockpit::SLOT`), so any fits any
//! car; it reads the car's standard signals (`Signal`) whatever the engine. Its scales are
//! its own, not the engine's: another engine swapped in keeps it, a stale red band and all,
//! and a needle past its scale stops at the end. The look is data (`look`), laid out by
//! `layout`, told what it reads by `reading` and drawn by the game (`cockpit::cluster`).

pub mod glyphs;
pub mod layout;
pub mod look;
pub mod reading;

use crate::catalogue::Catalogue;
use crate::items::{Does, Item, Kind};
pub use look::{Look, Rgb, Signal};

/// What a cluster shows its readings on, and how far.
#[derive(Clone, Debug, PartialEq)]
pub struct Cluster {
    /// The speedometer's top (km/h).
    pub speedo: u16,
    /// The rev counter's top, and where its red band starts (rpm).
    pub revs: u16,
    pub red: u16,
    pub look: Look,
}

/// The standard slot's face (m): every cluster is drawn within it (`cockpit::SLOT`).
pub const SLOT_WIDTH: f32 = 0.25;
pub const SLOT_HEIGHT: f32 = 0.13;

/// A rev counter's top for an engine of `redline` rpm: a round thousand about a thousand
/// above it.
#[cfg(test)]
pub fn rev_top(redline: f32) -> u16 {
    (((redline + 1000.0) / 1000.0).round() * 1000.0) as u16
}

/// Where a red band starts for an engine of `redline` rpm (to the hundred).
#[cfg(test)]
pub fn red_from(redline: f32) -> u16 {
    ((redline / 100.0).round() * 100.0) as u16
}

impl Cluster {
    /// The cluster fitted to `car` (a car's tree; in the shell's own slot), if any.
    pub fn of<'a>(catalogue: &'a Catalogue, car: &Item) -> Option<&'a Cluster> {
        let item = car.fitted(catalogue, Kind::Cluster).next()?;
        match &item.def(catalogue).does {
            Does::Cluster(cluster) => Some(cluster),
            _ => None,
        }
    }

    /// Its scales, for the parts list: "Speedometer to 220 km/h, rev counter to 7,000 rpm,
    /// red from 5,800".
    pub fn about(&self) -> String {
        format!(
            "Speedometer to {} km/h, rev counter to {} rpm, red from {}",
            self.speedo,
            thousands(self.revs),
            thousands(self.red)
        )
    }

    /// The factory cluster for `car` (a car's tree): the one of its chassis' trim nearest
    /// it (the same engine version first, then the most parts on the shell alike), for a
    /// car saved before it had one.
    pub fn factory_for(catalogue: &Catalogue, car: &Item) -> Option<usize> {
        let version = |car: &Item| {
            (car.all().into_iter()).find_map(|item| match item.def(catalogue).does {
                Does::Block { family, version } => Some((family, version)),
                _ => None,
            })
        };
        let ours = version(car);
        let cluster_of = |trim: &Item| {
            (trim.def(catalogue).slots.iter().zip(&trim.slots))
                .find(|(slot, _)| slot.kind == Kind::Cluster)
                .and_then(|(_, item)| item.as_ref())
                .map(|item| item.def)
        };
        (catalogue.trims.iter())
            .filter(|trim| trim.car.def == car.def)
            .filter_map(|trim| {
                let alike = (trim.car.slots.iter().zip(&car.slots))
                    .filter(|(a, b)| match (a, b) {
                        (Some(a), Some(b)) => a.def == b.def,
                        _ => false,
                    })
                    .count();
                let engine = usize::from(ours.is_some() && version(&trim.car) == ours);
                let score = (engine, alike, trim.base, trim.stock);
                Some((score, cluster_of(&trim.car)?))
            })
            // The best (as good, the base trim's, then a stock one's).
            .fold(None, |best: Option<(_, usize)>, (score, def)| match best {
                Some((top, _)) if top >= score => best,
                _ => Some((score, def)),
            })
            .map(|(_, def)| def)
    }
}

/// 7000 as "7,000".
pub fn thousands(n: u16) -> String {
    match n {
        1000.. => format!("{},{:03}", n / 1000, n % 1000),
        _ => n.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::layout::{Reads, When};
    use super::look::{Block, Colour, Side};
    use super::*;

    #[test]
    fn rev_scales_round_a_thousand_above_the_redline() {
        assert_eq!(rev_top(5800.0), 7000);
        assert_eq!(rev_top(6300.0), 7000);
        assert_eq!(rev_top(6500.0), 8000);
        assert_eq!(rev_top(8600.0), 10000);
        assert_eq!(red_from(6537.0), 6500);
        assert_eq!(thousands(10000), "10,000");
    }

    /// The Corwin's 4.7, as its own cluster reads it.
    fn corwins() -> Cluster {
        let catalogue = crate::catalogue::builtin();
        let corwin = (catalogue.trims.iter()).find(|trim| trim.id == "corwin.4-7");
        let cluster = Cluster::of(&catalogue, &corwin.unwrap().car).unwrap();
        cluster.clone()
    }

    /// A block as a look's file writes it.
    fn block(text: &str) -> Block {
        use ron::extensions::Extensions;
        let options = ron::Options::default().with_default_extension(
            Extensions::UNWRAP_VARIANT_NEWTYPES | Extensions::IMPLICIT_SOME,
        );
        options
            .from_str(text)
            .unwrap_or_else(|e| panic!("{text}: {e}"))
    }

    fn with(blocks: Vec<Block>) -> Cluster {
        let colours = ["a", "b"].map(|name| Colour {
            name: name.into(),
            day: [255, 0, 0],
            night: None,
        });
        Cluster {
            speedo: 220,
            revs: 7000,
            red: 5800,
            look: Look {
                colours: colours.into(),
                blocks,
            },
        }
    }

    /// Every cluster of the catalogue is laid out within the slot, in a few pieces.
    #[test]
    fn every_shipped_cluster_is_drawn() {
        let catalogue = crate::catalogue::builtin();
        for def in catalogue.defs.iter() {
            let Does::Cluster(cluster) = &def.does else {
                continue;
            };
            let pieces = (cluster.pieces()).unwrap_or_else(|why| panic!("{}: {why}", def.id));
            let quads: usize = pieces.iter().map(|p| p.corners.len() / 4).sum();
            println!("{}: {} pieces, {quads} quads", def.id, pieces.len());
            assert!(pieces.len() <= 14, "{}: {} pieces", def.id, pieces.len());
            for signal in [Signal::Revs, Signal::Speed] {
                let read = pieces.iter().any(|piece| match piece.reads {
                    Some(Reads::Share(read, _) | Reads::Number(read, _)) => read == signal,
                    _ => false,
                });
                assert!(read, "{} doesn't show the {signal:?}", def.id);
            }
            for side in Side::ALL {
                let blinks = Some(Reads::Blink(*side));
                assert!(
                    pieces.iter().any(|piece| piece.reads == blinks),
                    "{}",
                    def.id
                );
            }
        }
    }

    /// The Corwin's needles: at rest at the scale's start, a red-lining engine's where the
    /// red band starts.
    #[test]
    fn a_dials_needle_follows_its_scale() {
        let cluster = corwins();
        assert_eq!(
            (cluster.speedo, cluster.revs, cluster.red),
            (220, 7000, 5800)
        );
        let pieces = cluster.pieces().unwrap();
        let needle = (pieces.iter())
            .find(|piece| {
                piece.moves.is_some()
                    && piece.reads == Some(Reads::Share(Signal::Revs, [0.0, 7000.0]))
            })
            .unwrap();
        let ([x, y], angle) = needle.moves.unwrap().at(5800.0 / 7000.0);
        assert_eq!((x, y), (0.062, 0.0));
        assert!((angle - (-120.0 + 240.0 * 5800.0 / 7000.0)).abs() < 1e-3);
    }

    /// A scale turned to where its red part starts keeps its sweep.
    #[test]
    fn the_red_can_be_put_at_an_angle() {
        let mut cluster = with(vec![block(
            "Scale(reads: Revs, along: Arc(at: (0, 0), radius: 50, from: 0, to: 270, red_at: 0), \
             marks: [Needle(inset: (0, 60), width: (3, 1), colour: \"a\")])",
        )]);
        for (revs, red) in [(7000, 5800), (10000, 9000)] {
            (cluster.revs, cluster.red) = (revs, red);
            let pieces = cluster.pieces().unwrap();
            let moves = pieces[0].moves.unwrap();
            let share = f32::from(red) / f32::from(revs);
            assert!(moves.at(share).1.abs() < 1e-3);
            assert!((moves.at(1.0).1 - moves.at(0.0).1 - 270.0).abs() < 1e-3);
        }
    }

    /// A bar's steps light one after the other, as many as the reading's share.
    #[test]
    fn a_bar_fills_in_steps() {
        let cluster = with(vec![block(
            "Scale(reads: Fuel, along: Line(from: (-40, 0), to: (40, 0)), \
             marks: [Fill(inset: (0, 5), every: 0.125, gap: 1, colour: \"a\", dark: \"b\")])",
        )]);
        let pieces = cluster.pieces().unwrap();
        assert_eq!(pieces.len(), 1);
        let lit = |share: f32| {
            (pieces[0].corners.iter())
                .filter(|corner| match corner.when {
                    When::Within([from, to]) => share > from && share <= to,
                    _ => panic!("always lit"),
                })
                .count()
                / 4
        };
        assert_eq!([0.0, 0.05, 0.5, 0.95, 1.0].map(lit), [0, 0, 4, 8, 8]);
    }

    /// Digits in the middle have a set of characters for every number of them there may be,
    /// digits that stand still one.
    #[test]
    fn digits_have_every_character_ready() {
        let shows = |text: &str| {
            let pieces = with(vec![block(text)]).pieces().unwrap();
            let mut all: Vec<_> = (pieces[0].corners.iter())
                .map(|corner| match corner.when {
                    When::Shows {
                        place,
                        shows,
                        count,
                    } => (count, place, shows),
                    _ => panic!("always lit"),
                })
                .collect();
            all.sort();
            all.dedup();
            all.len()
        };
        let digits = "Digits(reads: Speed, at: (0, 0), places: 3, font: (height: 20)";
        // (All but the blank, in 1 + 2 + 3 places.)
        assert_eq!(shows(&format!("{digits}, colour: \"a\")")), 6 * 14);
        assert_eq!(
            shows(&format!("{digits}, align: Right, colour: \"a\")")),
            3 * 14
        );
        let segments = format!("{digits}, segments: true, colour: \"a\", dark: \"b\")");
        assert_eq!(shows(&segments), 3 * 7);
    }

    /// Whatever a server sends for a look, it's refused or drawn within the slot.
    #[test]
    fn hostile_looks_are_refused() {
        let refused = |text: &str| {
            let why = with(vec![block(text)]).pieces().unwrap_err();
            println!("{text}: {why}");
        };
        for text in [
            "Lift(100)",
            "Lift(inf)",
            "Box(at: (0, 0), size: (300, 10), colour: \"a\")",
            "Box(at: (NaN, 0), size: (10, 10), colour: \"a\")",
            "Box(at: (0, 0), size: (-10, 10), colour: \"a\")",
            "Box(at: (0, 0), size: (10, 10), cut: 6, colour: \"a\")",
            "Box(at: (0, 0), size: (10, 10), colour: \"none\")",
            "Box(at: (0, 0), size: (1, 1), times: (60000, 60000), colour: \"a\")",
            "Shape(points: [(0, 0), (1, 0)], colour: \"a\")",
            "Shape(points: [(0, 0), (9, 0), (1, 1), (0, 9)], colour: \"a\")",
            "Disc(at: (0, 0), radius: 10, sides: 60000, colour: \"a\")",
            "Disc(at: (0, 0), radius: 10, sides: 0, colour: \"a\")",
            "Ring(at: (0, 60), radii: (5, 10), colour: \"a\")",
            "Line(from: (0, 0), to: (0, 1e30), width: 1, colour: \"a\")",
            "Text(text: \"\", at: (0, 0), font: (height: 9), colour: \"a\")",
            "Text(text: \"漢\", at: (0, 0), font: (height: 9), colour: \"a\")",
            "Text(text: \"00000000000000000\", at: (0, 0), font: (height: 1), colour: \"a\")",
            "Text(text: \"0\", at: (0, 0), font: (height: 0), colour: \"a\")",
            "Text(text: \"0\", at: (0, 0), font: (height: 9, slant: 1e9), colour: \"a\")",
            "Digits(reads: Speed, at: (0, 0), places: 200, font: (height: 9), colour: \"a\")",
            "Digits(reads: Boost, at: (0, 0), places: 2, font: (height: 9), colour: \"a\")",
            "Digits(reads: Speed, at: (100, 0), places: 3, font: (height: 40), colour: \"a\")",
            "Lamps(reads: Revs, from: (0, 0), to: (9, 0), shape: Round(2), on: (0, 1), lamps: [])",
            "Lamps(reads: Revs, from: (0, 0), to: (9, 0), shape: Round(inf), on: (0, 1), \
             lamps: [(\"a\", \"b\")])",
            "Arrow(side: Left, at: (124, 0), size: 10, lit: \"a\")",
            "Shape(points: [(0, 0), (9, 0), (0, 9)], times: (60000, 60000), colour: \"a\")",
            "Shape(points: [(0, 0), (9, 0), (0, 9)], times: (9, 1), step: (20, 0), colour: \"a\")",
            "While(reads: Fuel, within: (NaN, 1))",
            "While(reads: Fuel, within: (1, 0))",
        ] {
            refused(text);
        }
        let arc = "Arc(at: (0, 0), radius: 50, from: -90, to: 90)";
        let ticks = "Ticks(every: 1000, inset: (0, 5), width: 1, colour: \"a\")";
        for (range, along, mark) in [
            (
                "",
                arc,
                "Ticks(every: 0, inset: (0, 5), width: 1, colour: \"a\")",
            ),
            (
                "",
                arc,
                "Ticks(every: -1, inset: (0, 5), width: 1, colour: \"a\")",
            ),
            (
                "",
                arc,
                "Ticks(every: 0.001, inset: (0, 5), width: 1, colour: \"a\")",
            ),
            (
                "",
                arc,
                "Ticks(every: NaN, inset: (0, 5), width: 1, colour: \"a\")",
            ),
            ("", arc, "Fill(every: 1e-30, inset: (0, 5), colour: \"a\")"),
            (
                "",
                arc,
                "Needle(inset: (-40, 60), width: (3, 1), colour: \"a\")",
            ),
            (
                "",
                arc,
                "Needle(inset: (0, 60), width: (3, NaN), colour: \"a\")",
            ),
            ("range: (5, 5),", arc, ticks),
            ("range: (0, inf),", arc, ticks),
            ("red: (NaN, 5),", arc, ticks),
            ("", "Arc(at: (0, 0), radius: 0, from: -90, to: 90)", ticks),
            ("", "Arc(at: (0, 0), radius: 50, from: 0, to: 900)", ticks),
            ("", "Arc(at: (0, 0), radius: 50, from: 0, to: 0)", ticks),
            (
                "",
                "Square(at: (0, 0), half: 50, cut: 90, from: 0, to: 90)",
                ticks,
            ),
            ("", "Line(from: (0, 0), to: (0, 0))", ticks),
        ] {
            refused(&format!(
                "Scale(reads: Revs, {range} along: {along}, marks: [{mark}])"
            ));
        }
        // Too much of everything that's fine by itself.
        let boxed = block("Box(at: (0, 0), size: (1, 1), times: (32, 32), colour: \"a\")");
        assert!(with(vec![boxed.clone()]).pieces().is_ok());
        assert!(with(vec![boxed.clone(); 60]).pieces().is_err());
        assert!(with(vec![block("Lift(0)"); 65]).pieces().is_err());
        assert!(with(Vec::new()).pieces().is_err());
        let mut twice = with(vec![block("Lift(0)")]);
        twice.look.colours[1].name = "a".into();
        assert!(twice.pieces().is_err());
        twice.look.colours[1].name = "Ä".into();
        assert!(twice.pieces().is_err());
    }

    /// Draws every cluster of the catalogue as an SVG, by day and by night, at some readings,
    /// into the folder `CLUSTERS` names: to look at a design without the game.
    #[test]
    #[ignore = "writes pictures"]
    fn draw_clusters() {
        let folder = std::env::var("CLUSTERS").expect("CLUSTERS names a folder");
        let catalogue = crate::catalogue::builtin();
        for def in catalogue.defs.iter() {
            let Does::Cluster(cluster) = &def.does else {
                continue;
            };
            let readings = reading::Readings {
                revs: 0.72 * f32::from(cluster.revs),
                speed: 0.45 * f32::from(cluster.speedo),
                gear: '4',
                fuel: 0.7,
                coolant: 90.0,
                boost: 0.4,
                lit: [true, false],
            };
            for night in [false, true] {
                let time = if night { "night" } else { "day" };
                let path = format!("{folder}/{}-{time}.svg", def.id);
                std::fs::write(path, svg(cluster, &readings, night)).expect("written");
            }
        }
    }

    /// `cluster` as `shaders/cluster.wesl` draws it (without what stands out).
    fn svg(cluster: &Cluster, readings: &reading::Readings, night: bool) -> String {
        let mut quads = Vec::new();
        for piece in cluster.pieces().unwrap() {
            let share = (piece.reads).map_or(0.0, |reads| reads.share(readings));
            let tag = (piece.reads).map_or(0, |reads| reads.tag(readings, &mut None));
            let ([px, py], turn) = piece.moves.map_or(([0.0; 2], 0.0), |moves| moves.at(share));
            let (sin, cos) = crate::maths::sin_cos(turn.to_radians());
            for quad in piece.corners.chunks(4) {
                // (A smooth fill's quad as its middle is.)
                let lit = match quad[0].when {
                    When::Always => true,
                    When::Within([_, to]) => {
                        let from = quad.iter().map(|corner| match corner.when {
                            When::Within([from, _]) => from / 4.0,
                            _ => 0.0,
                        });
                        share > from.sum() && share <= to
                    }
                    When::Shows {
                        place,
                        shows,
                        count,
                    } => {
                        let shown = tag >> (4 * place) & 15;
                        shows >> shown & 1 == 1 && (count == 0 || u32::from(count) == tag >> 16)
                    }
                };
                let ink = quad[0].inks[2 * usize::from(!lit) + usize::from(night)];
                let Some([r, g, b]) = ink else {
                    continue;
                };
                let points: Vec<String> = (quad.iter())
                    .map(|corner| {
                        let [x, y, _] = corner.at;
                        let (x, y) = (px + x * cos + y * sin, py + y * cos - x * sin);
                        format!("{:.3},{:.3}", 1000.0 * x, -1000.0 * y)
                    })
                    .collect();
                quads.push((
                    quad[0].layer,
                    format!(
                        "<polygon points=\"{}\" fill=\"rgb({r},{g},{b})\"/>",
                        points.join(" ")
                    ),
                ));
            }
        }
        quads.sort_by_key(|(layer, _)| *layer);
        let quads: String = quads.into_iter().map(|(_, quad)| quad).collect();
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"750\" height=\"390\" \
             viewBox=\"-125 -65 250 130\">{quads}</svg>"
        )
    }
}
