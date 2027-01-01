//! What a building looks like: from its kind, its age (`Age`, told by the bake's `ages.rs`
//! for homes) and its id, every choice in one place (`Look`, with a home's `Style`: its
//! windows, doors and what's on its walls), so that a house's features go together. A few
//! features an age, one palette each: more variety looked random.

use super::surface::Skin;
use super::*;

/// When a home was built, as the bake tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Age {
    /// An old farmhouse or town house: small upright windows in stone surrounds, shutters,
    /// a sandstone base.
    Old,
    /// One half-timbered over a plastered ground floor.
    Timbered,
    /// 1950s to 1970s: wide windows, a balcony with plain railings, a shallow roof far out.
    Postwar,
    /// 1980s and 1990s: brown windows with rolling shutters, a wooden balcony, dormers.
    Eighties,
    /// Smooth white and grey, tall windows in anthracite, a dark roof hardly out.
    Recent,
    /// Flats: rows of windows, balconies over each other.
    Block,
}

impl Age {
    /// The age a baked file's byte stands for (0: not told).
    pub fn from_byte(byte: u8) -> Option<Option<Self>> {
        use crate::terrain::format::looks;
        Some(match byte {
            looks::NO_AGE => None,
            looks::OLD => Some(Self::Old),
            looks::TIMBERED => Some(Self::Timbered),
            looks::POSTWAR => Some(Self::Postwar),
            looks::EIGHTIES => Some(Self::Eighties),
            looks::RECENT => Some(Self::Recent),
            looks::BLOCK => Some(Self::Block),
            _ => return None,
        })
    }

    /// A home's age: the bake's, or by its place for a map that tells none.
    pub(super) fn of(building: &Building) -> Self {
        (building.age).unwrap_or(if building.core {
            Self::Old
        } else {
            Self::Postwar
        })
    }
}

/// How much a roof hangs over: at its eaves (level, m), over a gable.
pub(super) const REACH: [f32; 2] = [0.45, 0.22];

/// Homes' render by age (linear): old lime washes and faded colours; plain post-war whites,
/// greys and a pale yellow; the eighties' whites and creams; the new white and greys.
const OLD_RENDER: [Rgba; 8] = [
    [0.80, 0.75, 0.64, 1.0],
    [0.84, 0.81, 0.73, 1.0],
    [0.74, 0.65, 0.47, 1.0],
    [0.68, 0.50, 0.27, 1.0],
    [0.70, 0.50, 0.38, 1.0],
    [0.62, 0.57, 0.47, 1.0],
    [0.58, 0.61, 0.45, 1.0],
    [0.80, 0.75, 0.64, 1.0],
];
const INFILL: [Rgba; 3] = [
    [0.86, 0.83, 0.75, 1.0],
    [0.82, 0.76, 0.62, 1.0],
    [0.88, 0.87, 0.82, 1.0],
];
const POSTWAR_RENDER: [Rgba; 6] = [
    [0.82, 0.80, 0.74, 1.0],
    [0.76, 0.72, 0.61, 1.0],
    [0.76, 0.67, 0.44, 1.0],
    [0.63, 0.62, 0.58, 1.0],
    [0.85, 0.84, 0.80, 1.0],
    [0.72, 0.63, 0.51, 1.0],
];
const EIGHTIES_RENDER: [Rgba; 5] = [
    [0.88, 0.86, 0.81, 1.0],
    [0.88, 0.86, 0.81, 1.0],
    [0.84, 0.77, 0.62, 1.0],
    [0.82, 0.69, 0.50, 1.0],
    [0.80, 0.78, 0.72, 1.0],
];
const RECENT_RENDER: [Rgba; 6] = [
    [0.90, 0.90, 0.89, 1.0],
    [0.90, 0.90, 0.89, 1.0],
    [0.90, 0.90, 0.89, 1.0],
    [0.62, 0.62, 0.61, 1.0],
    [0.76, 0.73, 0.67, 1.0],
    [0.44, 0.445, 0.45, 1.0],
];
const BLOCK_RENDER: [Rgba; 4] = [
    [0.82, 0.80, 0.75, 1.0],
    [0.74, 0.70, 0.60, 1.0],
    [0.70, 0.70, 0.69, 1.0],
    [0.80, 0.70, 0.50, 1.0],
];
/// A new house's one accent: anthracite, grey, larch.
const ACCENTS: [Rgba; 4] = [
    [0.075, 0.08, 0.085, 1.0],
    [0.30, 0.30, 0.305, 1.0],
    [0.30, 0.17, 0.085, 1.0],
    [0.075, 0.08, 0.085, 1.0],
];
/// Timber frames: dark brown, ox-blood red, black.
const BEAMS: [Rgba; 4] = [
    [0.075, 0.040, 0.024, 1.0],
    [0.135, 0.040, 0.024, 1.0],
    [0.040, 0.034, 0.030, 1.0],
    [0.10, 0.055, 0.032, 1.0],
];
/// Stone round old windows and at old houses' corners.
const SURROUNDS: [Rgba; 3] = [
    [0.52, 0.41, 0.27, 1.0],
    [0.58, 0.50, 0.38, 1.0],
    [0.46, 0.33, 0.21, 1.0],
];
const SHUTTERS: [Rgba; 4] = [
    [0.055, 0.13, 0.075, 1.0],
    [0.17, 0.075, 0.04, 1.0],
    [0.055, 0.13, 0.075, 1.0],
    [0.20, 0.22, 0.21, 1.0],
];
const WHITE_FRAME: Rgba = [0.86, 0.86, 0.84, 1.0];
const BROWN_FRAME: Rgba = [0.13, 0.065, 0.03, 1.0];
const ANTHRACITE: Rgba = [0.10, 0.105, 0.112, 1.0];
/// Old doors: oak, brown, green; plain ones after the war; new ones.
const OLD_DOORS: [Rgba; 4] = [
    [0.16, 0.085, 0.04, 1.0],
    [0.23, 0.13, 0.06, 1.0],
    [0.06, 0.11, 0.075, 1.0],
    [0.13, 0.07, 0.04, 1.0],
];
const DOORS: [Rgba; 3] = [
    [0.21, 0.115, 0.055, 1.0],
    [0.60, 0.59, 0.56, 1.0],
    [0.12, 0.065, 0.03, 1.0],
];
/// Railings after the war (white, grey, brown boards, a dull green or red panel) and the
/// eighties' wooden ones.
const RAILINGS: [Rgba; 4] = [
    [0.70, 0.69, 0.66, 1.0],
    [0.38, 0.38, 0.375, 1.0],
    [0.16, 0.09, 0.05, 1.0],
    [0.24, 0.30, 0.24, 1.0],
];
const WOOD_RAILINGS: [Rgba; 2] = [[0.15, 0.075, 0.035, 1.0], [0.22, 0.12, 0.055, 1.0]];

pub(super) type Rgba = [f32; 4];

/// A balcony's railing: boards or a panel, or bars.
#[derive(Clone, Copy)]
pub(super) struct Railing {
    pub colour: Rgba,
    /// Upright lines on it: a wooden one's gaps, a new one's bars.
    pub lines: Option<Rgba>,
    /// How far out it is (m), how wide at most.
    pub depth: f32,
    pub width: f32,
}

/// A home's features (another kind's: the plain ones of `Style::plain`).
pub(super) struct Style {
    pub age: Option<Age>,
    /// Its windows' size, how far apart they are, their sill over the floor (m).
    pub window: Vec2,
    pub spacing: f32,
    pub sill: f32,
    /// Every so many columns (0: none) has windows down to the floor, this size.
    pub tall: (u32, Vec2),
    /// The size of the windows up under a gable.
    pub attic: Vec2,
    pub frame: Rgba,
    /// A bar across under its top, over the one down its middle.
    pub cross: bool,
    /// Round each window and door: its colour, how wide (m).
    pub surround: Option<(Rgba, f32)>,
    pub sill_stone: Rgba,
    pub shutters: Option<Rgba>,
    pub flowers: Option<Rgba>,
    /// The rolling shutters' boxes over the windows.
    pub boxes: Option<Rgba>,
    pub door: Rgba,
    pub door_size: Vec2,
    /// A slab over the door.
    pub canopy: Option<Rgba>,
    /// Stones up its corners.
    pub quoins: Option<Rgba>,
    /// The bay of the door in another colour.
    pub accent: Option<Rgba>,
    /// A strip of glass blocks over the door, up the stairs.
    pub stairs: bool,
    pub balcony: Option<Railing>,
    /// Timber framing over the ground floor: its colour, its infill's, whether crosses are
    /// under the windows.
    pub timber: Option<Timber>,
    /// Dormers of this width with a pitched roof or (`true`) a flat one.
    pub dormers: Option<(f32, bool)>,
    pub chimney: Option<Rgba>,
    pub reach: [f32; 2],
}

#[derive(Clone, Copy)]
pub(super) struct Timber {
    pub beam: Rgba,
    pub infill: Rgba,
    pub crosses: bool,
}

impl Style {
    /// What isn't a home: its kind's windows, a plain frame.
    fn plain(kind: BuildingKind, r: &dyn Fn(u32) -> f32) -> Self {
        let (spacing, window) = match kind {
            BuildingKind::Barn => (8.0, Vec2::new(0.8, 0.6)),
            BuildingKind::Church => (4.5, Vec2::new(1.4, 3.2)),
            _ => (2.6, Vec2::new(1.4, 1.4)),
        };
        let barn = kind == BuildingKind::Barn;
        Self {
            age: None,
            window,
            spacing,
            sill: SILL,
            tall: (0, Vec2::ZERO),
            attic: window,
            frame: if barn { BEAM } else { FRAME },
            cross: false,
            surround: None,
            sill_stone: SILL_STONE,
            shutters: None,
            flowers: None,
            boxes: None,
            door: pick(&DOORS, r(17)),
            door_size: DOOR,
            canopy: None,
            quoins: None,
            accent: None,
            stairs: false,
            balcony: None,
            timber: None,
            dormers: None,
            chimney: (kind == BuildingKind::Plain && r(18) < 0.5).then_some(CHIMNEY),
            reach: REACH,
        }
    }

    /// A shop's, a dealer's, a workshop's or a hall's: wide windows in dark frames, nothing of a home.
    fn premises(kind: BuildingKind, r: &dyn Fn(u32) -> f32) -> Self {
        Self {
            window: Vec2::new(1.8, 1.15),
            spacing: 3.4,
            sill: 1.25,
            frame: super::premises::FRAMES,
            sill_stone: [0.42, 0.43, 0.43, 1.0],
            chimney: None,
            ..Self::plain(kind, r)
        }
    }

    /// A home's of an age. `r`: its own random numbers.
    fn home(age: Age, r: &dyn Fn(u32) -> f32) -> Self {
        let plain = Self::plain(BuildingKind::House, r);
        let some = |salt: u32, share: f32| r(salt) < share;
        match age {
            Age::Old | Age::Timbered => {
                let timbered = age == Age::Timbered;
                let stone = pick(&SURROUNDS, r(28));
                let surround = if timbered {
                    None
                } else {
                    some(29, 0.7).then_some((stone, 0.15))
                };
                let quoins = !timbered && some(30, 0.35);
                Self {
                    window: Vec2::new(0.92, 1.28),
                    spacing: 2.35,
                    sill: 0.85,
                    attic: Vec2::new(0.68, 0.9),
                    frame: WHITE_FRAME,
                    cross: true,
                    surround,
                    sill_stone: if surround.is_some() {
                        stone
                    } else {
                        SILL_STONE
                    },
                    shutters: some(13, if timbered { 0.3 } else { 0.5 })
                        .then(|| pick(&SHUTTERS, r(15))),
                    flowers: some(14, 0.25).then(|| pick(&FLOWERS, r(16))),
                    door: pick(&OLD_DOORS, r(17)),
                    door_size: Vec2::new(1.1, 2.15),
                    quoins: quoins.then_some(stone),
                    timber: timbered.then(|| Timber {
                        beam: pick(&BEAMS, r(31)),
                        infill: pick(&INFILL, r(32)),
                        crosses: some(33, 0.5),
                    }),
                    dormers: some(19, 0.18).then_some((1.3, false)),
                    chimney: some(18, 0.9).then_some(CHIMNEY),
                    reach: [0.42, 0.18],
                    age: Some(age),
                    ..plain
                }
            }
            Age::Postwar => Self {
                window: Vec2::new(1.65, 1.3),
                spacing: 3.6,
                attic: Vec2::new(1.25, 1.1),
                frame: WHITE_FRAME,
                boxes: some(34, 0.4).then_some([0.55, 0.55, 0.53, 1.0]),
                canopy: some(35, 0.7).then_some([0.5, 0.5, 0.49, 1.0]),
                stairs: some(36, 0.45),
                balcony: some(37, 0.65).then(|| Railing {
                    colour: pick(&RAILINGS, r(38)),
                    lines: None,
                    depth: 1.2,
                    width: 4.2,
                }),
                dormers: some(19, 0.12).then_some((2.4, true)),
                chimney: some(18, 0.95).then_some([0.42, 0.40, 0.37, 1.0]),
                reach: [0.62, 0.36],
                age: Some(age),
                ..plain
            },
            Age::Eighties => Self {
                window: Vec2::new(1.25, 1.3),
                spacing: 3.0,
                attic: Vec2::new(1.1, 1.2),
                frame: if some(39, 0.7) {
                    BROWN_FRAME
                } else {
                    WHITE_FRAME
                },
                cross: some(40, 0.3),
                boxes: some(34, 0.65).then_some([0.62, 0.60, 0.55, 1.0]),
                flowers: some(14, 0.2).then(|| pick(&FLOWERS, r(16))),
                door: DOORS[if some(17, 0.7) { 0 } else { 1 }],
                canopy: some(35, 0.4).then_some(BROWN_FRAME),
                balcony: some(37, 0.7).then(|| Railing {
                    colour: pick(&WOOD_RAILINGS, r(38)),
                    lines: Some([0.05, 0.03, 0.02, 1.0]),
                    depth: 1.35,
                    width: 5.0,
                }),
                dormers: some(19, 0.45).then_some((1.7, some(41, 0.4))),
                chimney: some(18, 0.95).then_some([0.30, 0.16, 0.11, 1.0]),
                reach: [0.66, 0.5],
                age: Some(age),
                ..plain
            },
            Age::Recent => Self {
                window: Vec2::new(1.25, 1.35),
                spacing: 2.9,
                tall: (2, Vec2::new(0.95, 2.2)),
                attic: Vec2::new(1.0, 1.9),
                frame: if some(39, 0.8) {
                    ANTHRACITE
                } else {
                    WHITE_FRAME
                },
                sill_stone: [0.30, 0.30, 0.31, 1.0],
                door: ANTHRACITE,
                door_size: Vec2::new(1.15, 2.2),
                canopy: some(35, 0.6).then_some(ANTHRACITE),
                accent: some(42, 0.45).then(|| pick(&ACCENTS, r(43))),
                balcony: some(37, 0.3).then_some(Railing {
                    colour: [0.42, 0.44, 0.45, 1.0],
                    lines: Some(ANTHRACITE),
                    depth: 1.3,
                    width: 4.0,
                }),
                chimney: some(18, 0.35).then_some([0.50, 0.51, 0.52, 1.0]),
                reach: [0.24, 0.1],
                age: Some(age),
                ..plain
            },
            Age::Block => Self {
                window: Vec2::new(1.4, 1.35),
                spacing: 2.8,
                frame: WHITE_FRAME,
                canopy: Some([0.5, 0.5, 0.49, 1.0]),
                stairs: true,
                balcony: Some(Railing {
                    colour: pick(&RAILINGS, r(38)),
                    lines: None,
                    depth: 1.3,
                    width: 3.6,
                }),
                chimney: None,
                reach: [0.4, 0.2],
                age: Some(age),
                ..plain
            },
        }
    }
}

/// What a building (or one part of it: a home's barn or garage under one outline) looks
/// like: what it is, its walls' colour and make, its roof's tone and colour, a home's
/// features.
pub(super) struct Look {
    pub kind: BuildingKind,
    pub wall: Rgba,
    pub skin: Skin,
    tone: RoofTone,
    roof: Rgba,
    /// A flat roof's colour.
    flat: Rgba,
    /// Its roof's small flat tiles (an old house's, a church's).
    old: bool,
    /// Its gate's or garage door's colour.
    pub gate: Rgba,
    /// The band over a shop's glass, or along a hall's walls.
    pub band: Option<Rgba>,
    /// Whether it's a shop, a workshop or a works' hall.
    premises: bool,
    pub style: Style,
}

/// A fire station's doors and what's written over them.
pub(super) const FIRE_RED: Rgba = [0.50, 0.025, 0.02, 1.0];

impl Look {
    /// The look of `building`'s part `part` (0: the building itself), a `kind` with a roof
    /// of `tone`, maybe a shop or workshop (`premises`): tagged colours, else picked by its
    /// kind, its age and the building's id.
    pub(super) fn of(
        building: &Building,
        kind: BuildingKind,
        premises: Option<PremisesKind>,
        tone: Option<RoofTone>,
        part: usize,
    ) -> Self {
        // (Parts of the building's own kind look alike: one house in one colour; a shop's too.)
        let own = kind == building.kind || premises.is_some();
        let salts = if own { 0 } else { 64 * part as u32 };
        let r = |salt: u32| roll(building, salt + salts);
        let age = Age::of(building);
        let old_home = matches!(age, Age::Old | Age::Timbered);
        let tagged = building.wall_colour.filter(|_| own);
        let brick = kind == BuildingKind::TransformerTower && roll(building, 9) < 0.6;
        let (wall, skin) = match kind {
            _ if let Some(premises) = premises => {
                // (A works' hall whose roof isn't told has a metal one, as below.)
                let works = premises == PremisesKind::Works && kind == BuildingKind::Hall;
                let tone = tone.or(works.then_some(RoofTone::Metal));
                super::premises::walls(premises, tone, &r)
            }
            BuildingKind::Barn => match r(23) {
                // Plastered or sandstone barns are an old core's; boarded ones everywhere.
                x if x < if building.core { 0.35 } else { 0.55 } => {
                    (pick(&BOARDS, r(6)), Skin::Boards)
                }
                x if x < 0.8 => (pick(&BARN_PLASTER, r(6)), Skin::Stone),
                _ => (pick(&SANDSTONE, r(6)), Skin::Ashlar),
            },
            BuildingKind::Shed | BuildingKind::Carport => (pick(&BOARDS, r(6)), Skin::Boards),
            BuildingKind::Hall if r(23) < 0.25 => (pick(&BOARDS, r(6)), Skin::Boards),
            BuildingKind::Hall => (pick(&SIDING, r(6)), Skin::Siding),
            BuildingKind::Plain
            | BuildingKind::FireStation
            | BuildingKind::Garage
            | BuildingKind::Station => (pick(&PLAIN, r(6)), Skin::Rendered),
            BuildingKind::TransformerTower if brick => (pick(&BRICK, r(6)), Skin::Brick),
            BuildingKind::TransformerTower => (pick(&RENDER, r(6)), Skin::Rendered),
            BuildingKind::Church => (pick(&RENDER, r(6)), Skin::Stone),
            BuildingKind::House => {
                let palette: &[Rgba] = match age {
                    Age::Old | Age::Timbered => &OLD_RENDER,
                    Age::Postwar => &POSTWAR_RENDER,
                    Age::Eighties => &EIGHTIES_RENDER,
                    Age::Recent => &RECENT_RENDER,
                    Age::Block => &BLOCK_RENDER,
                };
                let skin = match (age, r(23)) {
                    (Age::Old | Age::Timbered, ..0.7) => Skin::Stone,
                    (Age::Old | Age::Timbered, _) => Skin::Painted,
                    (Age::Eighties, ..0.5) => Skin::Painted,
                    (Age::Recent, _) => Skin::Smooth,
                    _ => Skin::Rendered,
                };
                (pick(palette, r(6)), skin)
            }
        };
        let (wall, skin) = match (tagged, skin) {
            (Some(c), Skin::Boards | Skin::Brick | Skin::Ashlar) => (c, Skin::Rendered),
            (Some(c), skin) => (c, skin),
            (None, skin) => (wall, skin),
        };
        let tone = tone.unwrap_or_else(|| match kind {
            BuildingKind::Hall | BuildingKind::Carport => RoofTone::Metal,
            BuildingKind::House if age == Age::Recent => pick(&NEW_TONES, r(8)),
            _ => pick(&TONES, r(8)),
        });
        // No two roofs quite alike.
        let own_shade = 0.86 + 0.28 * r(7);
        let browner = 0.3 * r(27);
        let of_tone = |t: RoofTone| {
            let (own, brown) = (ROOFS[t as usize], ROOFS[RoofTone::Brown as usize]);
            let clay = matches!(t, RoofTone::Red | RoofTone::Weathered);
            let by = if clay { browner } else { 0.0 };
            shade(
                std::array::from_fn(|k| own[k] + (brown[k] - own[k]) * by),
                own_shade,
            )
        };
        let flat = match tone {
            RoofTone::Dark => shade(FLAT_ROOF, 0.45 * own_shade),
            RoofTone::Grey => shade(FLAT_ROOF, own_shade),
            // (Clay on a flat roof: a box the map has no slopes for.)
            _ => of_tone(tone),
        };
        let tagged = building.roof_colour.filter(|_| own);
        Self {
            kind,
            wall,
            skin,
            tone,
            roof: tagged.unwrap_or_else(|| of_tone(tone)),
            flat: tagged.unwrap_or(flat),
            old: match kind {
                BuildingKind::Church => true,
                BuildingKind::House => r(24) < if old_home { 0.75 } else { 0.05 },
                BuildingKind::Barn | BuildingKind::Shed => {
                    r(24) < if building.core { 0.7 } else { 0.15 }
                }
                _ => false,
            },
            gate: match kind {
                _ if premises.is_some() => pick(&ROLLER_DOORS, r(17)),
                BuildingKind::Garage => pick(&GARAGE_DOORS, r(17)),
                BuildingKind::Hall => pick(&ROLLER_DOORS, r(17)),
                BuildingKind::FireStation => FIRE_RED,
                _ => pick(&GATES, r(17)),
            },
            band: premises.and_then(|p| match p {
                PremisesKind::Works => works::band(&r),
                _ => Some(super::premises::band(&r)),
            }),
            premises: premises.is_some(),
            style: match kind {
                _ if premises.is_some() => Style::premises(kind, &r),
                BuildingKind::House => Style::home(age, &r),
                _ => Style::plain(kind, &r),
            },
        }
    }

    /// What a roof face with this normal's `y` is covered with, and its colour: under some
    /// 14° a flat roof (sheet metal where it looks so); clay tiles down to there, the other
    /// tones only from 20° (barns, halls and sheds with a grey roof have fibre cement, drawn
    /// as sheets, at any slope).
    pub(super) fn cover(&self, y: f32) -> (Rgba, Skin) {
        let clay = matches!(
            self.tone,
            RoofTone::Red | RoofTone::Weathered | RoofTone::Brown
        );
        let home = matches!(
            self.kind,
            BuildingKind::House
                | BuildingKind::Church
                | BuildingKind::Plain
                | BuildingKind::FireStation
        );
        let skin = match (y, self.tone) {
            (0.97.., RoofTone::Metal) => Skin::Sheet,
            (0.97.., _) => return (self.flat, Skin::Flat),
            (_, RoofTone::Metal) => Skin::Sheet,
            (_, RoofTone::Grey) if !home => Skin::Sheet,
            (y, _) if y > 0.94 && !clay => Skin::Sheet,
            _ if self.old => Skin::PlainTiles,
            _ => Skin::Pantiles,
        };
        (self.roof, skin)
    }

    /// Whether it has gutters, a chimney and dormers.
    pub(super) fn lived_in(&self) -> bool {
        matches!(
            self.kind,
            BuildingKind::House | BuildingKind::Plain | BuildingKind::FireStation
        )
    }

    /// The boards along the roof's edges.
    pub(super) fn trim(&self, r: f32) -> Rgba {
        if self.premises {
            return [0.24, 0.245, 0.25, 1.0];
        }
        match self.style.age {
            Some(Age::Recent) => [0.10, 0.105, 0.11, 1.0],
            Some(Age::Eighties) => TRIM[1 + usize::from(r < 0.5)],
            Some(Age::Postwar | Age::Block) => TRIM[if r < 0.6 { 0 } else { 3 }],
            _ => pick(&TRIM, r),
        }
    }
}
