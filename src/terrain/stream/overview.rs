//! What the game draws, hears and places of the whole map beyond the chunks here, worked
//! out from the whole map by `Terrain::split` and carried in the layer (`Overview`): a
//! streamed map's consumers read it (`Terrain::overview`), a whole map's work it out
//! themselves with the same functions, so both give the same.

use super::write::Out;
use super::*;
use crate::terrain::file::{Bytes, MOST_HEIGHT};
use crate::things::tall::Tall;
use crate::traffic::lights::{Head, Lights, Signalling};
use crate::traffic::parked::Spot;

/// The most pixels the map view's image may have (as `MOST_LAYER` bounds the rest).
const MOST_PIXELS: usize = 1 << 24;

/// A streamed map's whole-map facts for the game (see the module's head).
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Overview {
    /// The map view's ground image, a byte a pixel row by row (`map::image_bytes`).
    pub image: Vec<u8>,
    /// The houses the map view draws (`map::houses`).
    pub houses: Vec<[Vec2; 4]>,
    /// The tall things, seen from afar (`things::tall::list`).
    pub tall: Vec<Tall>,
    /// The churches, for their bells (`audio::ambience::churches`).
    pub churches: Vec<Vec2>,
    /// The houses' middles, for where the roads are built up (`traffic::network::Houses`:
    /// the road markings' village rules).
    pub middles: Vec<Vec2>,
    /// How far one sees past beside each road with lines (`markings::clearances`: by road,
    /// ascending), which needs the ground along all of it.
    pub clearances: Vec<(u32, Vec<[f32; 2]>)>,
    /// The traffic lights (`Signalling::of` the road network).
    pub signals: Signalling,
    /// Where cars are parked (`traffic::parked::spots`, against the map's obstacles).
    pub spots: Vec<Spot>,
}

impl Overview {
    /// Road `r`'s clearances (`clearances`), if it has lines.
    pub fn clearances(&self, r: usize) -> Option<&[[f32; 2]]> {
        let k = (self.clearances).binary_search_by_key(&(r as u32), |(road, _)| *road);
        k.ok().map(|k| &self.clearances[k].1[..])
    }

    /// A whole map's.
    pub fn of(terrain: &Terrain) -> Self {
        let obstacles = if terrain.obstacles.boxes.is_empty() {
            crate::obstacles::build(terrain)
        } else {
            terrain.obstacles.with_parked(Vec::new())
        };
        let network = crate::traffic::network::Network::new(terrain);
        Self {
            image: crate::map::image_bytes(terrain),
            houses: crate::map::houses(terrain),
            tall: crate::things::tall::list(terrain),
            churches: crate::audio::ambience::churches(terrain),
            middles: crate::traffic::network::Houses::middles(terrain),
            clearances: crate::markings::clearances(terrain),
            signals: Signalling::of(&network, terrain),
            spots: crate::traffic::parked::spots(terrain, &obstacles),
        }
    }

    /// Into the layer: the image's size and bytes; the houses' corners; the tall things
    /// (place among the things, kind, variant, middle, angle, height, ground); the
    /// churches; the houses' middles; the clearances by road; the lights' cycles (phases of each leg in, greens, offset) and heads
    /// (foot, facing, whose: 0 none, else 1, the cycle and its leg in); the parking spots
    /// (middle, nose's way, hash).
    pub(super) fn write(&self, out: &mut Out, size: [usize; 2]) {
        out.len(size[0]);
        out.len(size[1]);
        out.len(self.image.len());
        out.0.extend_from_slice(&self.image);
        out.len(self.houses.len());
        for house in &self.houses {
            for &p in house {
                out.point(p);
            }
        }
        out.len(self.tall.len());
        for t in &self.tall {
            out.u32(t.id);
            out.u8(t.thing.kind);
            out.u8(t.thing.variant);
            out.point(t.thing.at);
            out.f32(t.thing.angle);
            out.f32(t.thing.height);
            out.f32(t.ground);
        }
        out.points(&self.churches);
        out.points(&self.middles);
        out.len(self.clearances.len());
        for (r, looked) in &self.clearances {
            out.u32(*r);
            out.len(looked.len());
            for [left, right] in looked {
                out.f32(*left);
                out.f32(*right);
            }
        }
        out.len(self.signals.lights.len());
        for lights in &self.signals.lights {
            out.len(lights.phase.len());
            for &p in &lights.phase {
                out.len(p);
            }
            out.len(lights.greens.len());
            for &g in &lights.greens {
                out.f32(g);
            }
            out.f32(lights.offset);
        }
        out.len(self.signals.heads.len());
        for head in &self.signals.heads {
            out.point(head.at.xz());
            out.f32(head.at.y);
            out.point(head.facing);
            match head.of {
                Some((j, k)) => {
                    out.u8(1);
                    out.u32(j);
                    out.len(k);
                }
                None => out.u8(0),
            }
        }
        out.len(self.spots.len());
        for spot in &self.spots {
            out.point(spot.at);
            out.point(spot.forward);
            out.u64(spot.hash);
        }
    }

    /// From the layer (`write`'s), checked: every count within the file, every place and
    /// index in range, every number within reason.
    pub(super) fn read(
        r: &mut Bytes,
        layout: &Layout,
        things: u32,
        roads: usize,
    ) -> Result<Self, String> {
        let (w, h) = (r.u32()? as usize, r.u32()? as usize);
        let n = r.count(1)?;
        if n != w.saturating_mul(h) || n > MOST_PIXELS {
            return Err(format!("a map image of {n} pixels for {w} × {h}"));
        }
        let image = r.take(n)?.to_vec();
        let houses = (0..r.count(4 * 8)?)
            .map(|_| {
                Ok([
                    r.point(layout)?,
                    r.point(layout)?,
                    r.point(layout)?,
                    r.point(layout)?,
                ])
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut last: Option<u32> = None;
        let tall = (0..r.count(4 + 2 + 5 * 4)?)
            .map(|_| {
                let id = r.u32()?;
                if id >= things || last.is_some_and(|l| id <= l) {
                    return Err(format!("tall thing {id} out of order"));
                }
                last = Some(id);
                let (kind, variant) = (r.u8()?, r.u8()?);
                if !crate::things::tall::is_tall(kind)
                    || variant >= format::thing::VARIANTS[usize::from(kind)]
                {
                    return Err(format!("no tall thing is of kind {kind} ({variant})"));
                }
                let at = r.point(layout)?;
                let (angle, height, ground) = (r.f32()?, r.f32()?, r.f32()?);
                if angle.abs() > 100.0
                    || !(height > 0.0 && height <= format::thing::TALLEST as f32)
                    || ground.abs() > MOST_HEIGHT
                {
                    return Err(format!("a tall thing {height} m tall at {ground} m"));
                }
                let thing = crate::things::Thing {
                    kind,
                    variant,
                    at,
                    angle,
                    height,
                };
                Ok(Tall { id, thing, ground })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let churches = (0..r.count(8)?)
            .map(|_| r.point(layout))
            .collect::<Result<Vec<_>, String>>()?;
        let middles = (0..r.count(8)?)
            .map(|_| r.point(layout))
            .collect::<Result<Vec<_>, String>>()?;
        let mut last: Option<u32> = None;
        let clearances = (0..r.count(8)?)
            .map(|_| {
                let road = r.u32()?;
                if road as usize >= roads || last.is_some_and(|l| road <= l) {
                    return Err(format!("clearances of road {road} out of order"));
                }
                last = Some(road);
                let looked = (0..r.count(8)?)
                    .map(|_| {
                        let (left, right) = (r.f32()?, r.f32()?);
                        if !(0.0..=1e4).contains(&left) || !(0.0..=1e4).contains(&right) {
                            return Err(format!("a clearance of {left}, {right} m"));
                        }
                        Ok([left, right])
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                Ok((road, looked))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let lights = (0..r.count(4 + 4 + 4)?)
            .map(|_| {
                let phase = (0..r.count(4)?)
                    .map(|_| Ok(r.u32()? as usize))
                    .collect::<Result<Vec<_>, String>>()?;
                let greens = (0..r.count(4)?)
                    .map(|_| r.f32())
                    .collect::<Result<Vec<_>, String>>()?;
                let offset = r.f32()?;
                if phase.iter().any(|&p| p >= greens.len())
                    || greens.iter().any(|g| !(0.0..=1000.0).contains(g))
                    || offset.abs() > 1e5
                {
                    return Err("a junction's lights out of their cycle".to_string());
                }
                Ok(Lights {
                    phase,
                    greens,
                    offset,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let heads = (0..r.count(5 * 4 + 1)?)
            .map(|_| {
                let at = r.point(layout)?;
                let y = r.f32()?;
                let facing = Vec2::new(r.f32()?, r.f32()?);
                if y.abs() > MOST_HEIGHT || facing.length() > 2.0 {
                    return Err(format!("a light's head {y} m up"));
                }
                let of = match r.u8()? {
                    0 => None,
                    1 => {
                        let (j, k) = (r.u32()?, r.u32()? as usize);
                        if !lights.get(j as usize).is_some_and(|l| k < l.phase.len()) {
                            return Err(format!("a head of junction {j}'s leg {k}"));
                        }
                        Some((j, k))
                    }
                    byte => return Err(format!("a head flagged {byte}")),
                };
                Ok(Head {
                    at: Vec3::new(at.x, y, at.y),
                    facing,
                    of,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let spots = (0..r.count(4 * 4 + 8)?)
            .map(|_| {
                let at = r.point(layout)?;
                let forward = Vec2::new(r.f32()?, r.f32()?);
                if forward.length() > 2.0 {
                    return Err(format!("a parking spot facing {forward}"));
                }
                let hash = u64::from_le_bytes(r.array()?);
                Ok(Spot { at, forward, hash })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Self {
            image,
            houses,
            tall,
            churches,
            middles,
            clearances,
            signals: Signalling { heads, lights },
            spots,
        })
    }
}
