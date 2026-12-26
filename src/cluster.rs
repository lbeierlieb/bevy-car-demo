//! Instrument clusters (`Kind::Cluster`, `Does::Cluster`): the cockpit's rev counter,
//! speedometer and indicator arrows, a part like any (see "Instrument clusters" in
//! `src/catalogue/CLAUDE.md`). Every cluster has the one standard size and mounting
//! (`cockpit::SLOT`), so any fits any car; it reads the car's standard signals (the
//! engine's speed, the road speed, the indicators) whatever the engine. Its scales are its
//! own, not the engine's: another engine swapped in keeps it, a stale red band and all,
//! and a needle past its scale stops at the end. The look is data (`Look`), drawn by the
//! game (`cockpit.rs`).

use crate::catalogue::Catalogue;
use crate::items::{Does, Item, Kind};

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

/// How a cluster looks: one kind for now (a programmable digital one would be another).
#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    /// Two round dials with needles, the indicator arrows beside them.
    Dials(Dials),
}

/// sRGB, 0–255.
pub type Rgb = [u8; 3];

/// Two round dials, the rev counter and the speedometer, side by side in the slot (each
/// where and as large as its design says), and the indicator arrows. Lengths in metres on
/// the slot's face, from its middle (x right, y up).
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Dials {
    /// The rev counter's and the speedometer's place and size: each dial's centre
    /// sideways from the slot's middle, and its radius to the bezel's inner edge. Twin
    /// dials stand side by side alike; a sports car's large rev counter in the middle has a
    /// smaller speedometer beside it.
    pub rev_dial: [f32; 2],
    pub speed_dial: [f32; 2],
    /// The bezel's width, round each dial.
    pub bezel_width: f32,
    /// How far the needle sweeps from 0 to the scale's top (degrees), the middle of the
    /// sweep straight up.
    pub sweep: f32,
    /// The speedometer's ticks and numerals every so many km/h.
    pub speedo_ticks: u16,
    pub speedo_numbers: u16,
    /// Half-way ticks between the ticks, on both dials (the rev counter's ticks are every
    /// thousand, numbered in thousands).
    pub minor_ticks: bool,
    /// The needle's width, and how far it reaches back past the hub (a share of its dial's
    /// radius).
    pub needle_width: f32,
    pub needle_tail: f32,
    /// The indicator arrows: the right one's centre (the left one mirrored) and size.
    pub arrows: [f32; 2],
    pub arrow_size: f32,
    /// The panel the dials sit in (the slot's face), each bezel outside and in, the
    /// faces, the ticks and numerals, the red band, the needles, their hub caps, an
    /// arrow lit (unlit it's dark).
    pub panel: Rgb,
    pub bezel: Rgb,
    pub bezel_inner: Rgb,
    pub face: Rgb,
    pub marks: Rgb,
    pub red: Rgb,
    pub needle: Rgb,
    pub cap: Rgb,
    pub arrow: Rgb,
}

/// The standard slot's face (m): every cluster is drawn within it (`cockpit::SLOT`).
pub const SLOT_WIDTH: f32 = 0.25;
pub const SLOT_HEIGHT: f32 = 0.13;

impl Dials {
    /// Its sizes kept within the slot (the wire's check).
    pub fn within_slot(mut self) -> Self {
        let finite = |x: f32| if x.is_finite() { x } else { 0.0 };
        self.bezel_width = finite(self.bezel_width).clamp(0.0, 0.01);
        let bezel = self.bezel_width;
        for dial in [&mut self.rev_dial, &mut self.speed_dial] {
            let radius = finite(dial[1]).clamp(0.02, SLOT_HEIGHT / 2.0 - bezel);
            let reach = SLOT_WIDTH / 2.0 - bezel - radius;
            *dial = [finite(dial[0]).clamp(-reach, reach), radius];
        }
        self.sweep = finite(self.sweep).clamp(90.0, 320.0);
        self.speedo_ticks = self.speedo_ticks.clamp(5, 100);
        self.speedo_numbers = self.speedo_numbers.clamp(self.speedo_ticks, 200);
        self.needle_width = finite(self.needle_width).clamp(0.001, 0.008);
        self.needle_tail = finite(self.needle_tail).clamp(0.0, 0.4);
        self.arrow_size = finite(self.arrow_size).clamp(0.004, 0.02);
        self.arrows = [
            finite(self.arrows[0]).clamp(self.arrow_size, SLOT_WIDTH / 2.0 - self.arrow_size),
            finite(self.arrows[1]).clamp(
                self.arrow_size - SLOT_HEIGHT / 2.0,
                SLOT_HEIGHT / 2.0 - self.arrow_size,
            ),
        ];
        self
    }
}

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

    /// How far round its scale the rev counter's needle stands at `rpm` (0 to 1: it stops
    /// at the scale's ends).
    pub fn rev_reading(&self, rpm: f32) -> f32 {
        (rpm / f32::from(self.revs.max(1))).clamp(0.0, 1.0)
    }

    /// How far round its scale the speedometer's needle stands at `kmh`.
    pub fn speed_reading(&self, kmh: f32) -> f32 {
        (kmh / f32::from(self.speedo.max(1))).clamp(0.0, 1.0)
    }

    /// Where the red band starts round the rev counter's scale (0 to 1).
    pub fn red_reading(&self) -> f32 {
        self.rev_reading(f32::from(self.red))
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

    /// A needle stops at its scale's ends: an engine revving past the rev counter's top,
    /// a car faster than the speedometer, a car rolling backwards.
    #[test]
    fn needles_peg_at_the_stops() {
        let catalogue = crate::catalogue::builtin();
        let corwin = (catalogue.trims.iter()).find(|trim| trim.id == "corwin.4-7");
        let cluster = Cluster::of(&catalogue, &corwin.unwrap().car).unwrap();
        assert_eq!(
            (cluster.speedo, cluster.revs, cluster.red),
            (220, 7000, 5800)
        );
        assert_eq!(cluster.rev_reading(7500.0), 1.0);
        assert_eq!(cluster.rev_reading(3500.0), 0.5);
        assert_eq!(cluster.speed_reading(260.0), 1.0);
        assert_eq!(cluster.speed_reading(-10.0), 0.0);
        assert!((cluster.red_reading() - 5800.0 / 7000.0).abs() < 1e-6);
    }
}
