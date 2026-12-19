//! Traffic lights at the network's junctions (a pure function of the map and the server's
//! clock, so the server's traffic and every game's drawing agree without sending anything).
//!
//! A junction is signalled where the map has traffic signals (`Terrain::signals`:
//! `highway=traffic_signals` or `crossing=traffic_signals` nodes) on one of its legs in,
//! within `REACH` of its end (or at its node), and its legs in make two phases or more.
//! The legs in are grouped into phases: each with the one most nearly opposite it (within
//! `OPPOSITE`), the rest one each, taking turns in a fixed cycle: green (`GREEN_MAIN` for
//! a phase with a leg of the junction's best class, else `GREEN_SIDE`), amber (`AMBER`),
//! then all red (`ALL_RED`) before the next phase's green, which shows red and amber for
//! the last `RED_AMBER` of it (German lights). Where in its cycle a junction is comes from
//! the clock and a hash of the junction (`Lights::offset`): the server's clock on the
//! server (`net::stamp`), `Connection::server_time` in a game.
//!
//! Drivers stop at the line on red and red and amber, and on amber where they can stop
//! with `AMBER_BRAKING` (`traffic/yielding.rs`' `may_go`); on green the junction's conflicts
//! count only between legs of the same phase (turning left gives way to oncoming), and
//! anyone still going through from another phase is let through first. Signals the
//! junctions don't use (a crossing's for people on foot: there are none, user's decision)
//! always show green.

use crate::maths;
use bevy::prelude::*;

use super::junctions::Entrance;
use super::network::{Leg, Network};
use crate::terrain::{Signals, Terrain};

/// Signals on a leg in this near its end (m, along the way in, through joins of two roads)
/// make the junction signalled.
pub const REACH: f32 = 30.0;
/// Legs in coming from within this of opposite ways share a phase (rad).
const OPPOSITE: f32 = 35.0 * std::f32::consts::PI / 180.0;
/// Green for a phase with a leg of the junction's best class, and for the others (s).
pub const GREEN_MAIN: f32 = 20.0;
pub const GREEN_SIDE: f32 = 15.0;
/// Amber after green, all red before the next phase's green, red and amber before green
/// (the end of the all red) (s).
pub const AMBER: f32 = 3.0;
pub const ALL_RED: f32 = 2.0;
pub const RED_AMBER: f32 = 1.0;
/// On amber a driver stops if it can with this (m/s²; the comfortable braking if harder):
/// one that can't is past the line before red at its speed up to 2 × `AMBER` × this
/// (75 km/h).
pub const AMBER_BRAKING: f32 = 3.5;

/// What a leg's light shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    Red,
    RedAmber,
    Green,
    Amber,
}

impl Light {
    /// Whether its red, amber and green lamps are lit.
    pub fn lamps(self) -> [bool; 3] {
        match self {
            Light::Red => [true, false, false],
            Light::RedAmber => [true, true, false],
            Light::Green => [false, false, true],
            Light::Amber => [false, true, false],
        }
    }
}

/// A signalled junction's lights.
#[derive(Clone, Debug, PartialEq)]
pub struct Lights {
    /// Each leg in's phase (by `Junction::entrances`).
    pub phase: Vec<usize>,
    /// Each phase's green (s).
    pub greens: Vec<f32>,
    /// Where in its cycle the junction is at the clock's 0 (s).
    pub offset: f32,
}

impl Lights {
    /// The lights of junction `j` with legs in `entrances`, if it's signalled.
    pub fn of(
        network: &Network,
        terrain: &Terrain,
        j: u32,
        entrances: &[Entrance],
    ) -> Option<Self> {
        if entrances.len() < 2 || !entrances.iter().any(|e| signalled(network, terrain, e.leg)) {
            return None;
        }
        let mut phase = vec![usize::MAX; entrances.len()];
        let mut phases = 0;
        for k in 0..entrances.len() {
            if phase[k] != usize::MAX {
                continue;
            }
            phase[k] = phases;
            let heading = entrances[k].heading;
            let opposite = (k + 1..entrances.len())
                .filter(|&m| phase[m] == usize::MAX)
                .map(|m| (m, heading.angle_to(entrances[m].heading).abs()))
                .filter(|&(_, angle)| angle > std::f32::consts::PI - OPPOSITE)
                .max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((m, _)) = opposite {
                phase[m] = phases;
            }
            phases += 1;
        }
        if phases < 2 {
            return None;
        }
        let best = entrances.iter().map(|e| e.class).min()?;
        let greens: Vec<f32> = (0..phases)
            .map(|p| {
                let main =
                    (0..entrances.len()).any(|k| phase[k] == p && entrances[k].class == best);
                if main { GREEN_MAIN } else { GREEN_SIDE }
            })
            .collect();
        let mut lights = Lights {
            phase,
            greens,
            offset: 0.0,
        };
        // A junction's own place in its cycle (the same everywhere: a hash of its index).
        let hash = (u64::from(j) + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40;
        lights.offset = (hash as f32 / (1u64 << 24) as f32) * lights.cycle();
        Some(lights)
    }

    /// How long the whole cycle takes (s).
    pub fn cycle(&self) -> f32 {
        self.greens.iter().map(|g| g + AMBER + ALL_RED).sum()
    }

    /// What leg in `entrance`'s light shows at `time` (s on the server's clock).
    pub fn light(&self, entrance: usize, time: f64) -> Light {
        let cycle = self.cycle();
        let t = (time + f64::from(self.offset)).rem_euclid(f64::from(cycle)) as f32;
        let mine = self.phase[entrance];
        let start: f32 = self.greens[..mine]
            .iter()
            .map(|g| g + AMBER + ALL_RED)
            .sum();
        let into = (t - start).rem_euclid(cycle);
        let green = self.greens[mine];
        if into < green {
            Light::Green
        } else if into < green + AMBER {
            Light::Amber
        } else if into >= cycle - RED_AMBER {
            Light::RedAmber
        } else {
            Light::Red
        }
    }
}

/// Whether traffic signals are on `leg` within `REACH` of its end.
fn signalled(network: &Network, terrain: &Terrain, leg: Leg) -> bool {
    (terrain.signals.iter()).any(|s| near_end(network, s, leg))
}

/// Whether signals `s` are on the way in along `leg` within `REACH` of its end: on the
/// leg, or back on the edges before it where only two meet (a road joining another, not
/// a junction: a short leg's signals are often on the road before it).
fn near_end(network: &Network, s: &Signals, leg: Leg) -> bool {
    let (mut leg, mut reach) = (leg, REACH);
    // (A few edges at most: a ring of joins would go round for ever.)
    for _ in 0..8 {
        let edge = &network.edges[leg.edge as usize];
        let end = edge.along[usize::from(leg.forward)];
        let (low, high) = (
            edge.along[0].min(edge.along[1]),
            edge.along[0].max(edge.along[1]),
        );
        if s.road == edge.road as usize
            && s.along >= low - 0.5
            && s.along <= high + 0.5
            && (s.along - end).abs() <= reach
        {
            return true;
        }
        reach -= edge.length;
        let start = edge.ends[usize::from(!leg.forward)];
        let edges = &network.nodes[start as usize].edges;
        let before = match edges.as_slice() {
            &[a, b] if reach > 0.0 => {
                if a == leg.edge {
                    b
                } else {
                    a
                }
            }
            _ => return false,
        };
        if before == leg.edge {
            return false;
        }
        // The edge before, driven towards `start`.
        let forward = network.edges[before as usize].ends[1] == start;
        leg = Leg {
            edge: before,
            forward,
        };
    }
    false
}

/// Which of the map's traffic signals (`Terrain::signals`) are a signalled junction's: on
/// one of its legs in (`near_end`), or inside it (on an edge between two of its nodes: a
/// split junction's inner lights).
pub fn used(network: &Network, terrain: &Terrain) -> Vec<bool> {
    let inside = |s: &Signals, nodes: &[u32]| {
        (network.edges.iter()).any(|edge| {
            edge.road as usize == s.road
                && nodes.contains(&edge.ends[0])
                && nodes.contains(&edge.ends[1])
                && s.along >= edge.along[0].min(edge.along[1]) - 0.5
                && s.along <= edge.along[0].max(edge.along[1]) + 0.5
        })
    };
    (terrain.signals.iter())
        .map(|s| {
            (network.junctions.list.iter())
                .filter(|j| j.lights.is_some())
                .any(|j| {
                    j.entrances.iter().any(|e| near_end(network, s, e.leg)) || inside(s, &j.nodes)
                })
        })
        .collect()
}

/// Where a light's head stands: its pole's foot, the way it faces (towards the drivers it's
/// for, unit, xz), and whose light it shows (a junction and its leg in; none: always green).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Head {
    pub at: Vec3,
    pub facing: Vec2,
    pub of: Option<(u32, usize)>,
}

/// The heads of the lights: one at each signalled junction's leg in, where drivers wait
/// (`Entrance::wait`), and one for each way at the map's other signals (always green).
/// Each pole stands at the roadside as German signals do, never where cars drive: on
/// ground `OFF_ROAD` clear of every road for cars and curbed corner (the verge, or the
/// island beyond a slip lane), right of the road as driven, the nearest such place to
/// the line and the road's edge within `SEEK` back along the road and out from it (by
/// the cross road the verge is often too narrow); failing that on the left of a one-way
/// road; failing both, that leg has no head (its drivers still stop).
pub fn heads(network: &Network, terrain: &Terrain) -> Vec<Head> {
    let mut heads = Vec::new();
    // Beside the road `road` (`width` wide) at `p` going `direction`: on its right.
    let beside = |road: usize, width: f32, p: Vec2, direction: Vec2| {
        let right = Vec2::new(-direction.y, direction.x);
        let points = &terrain.roads[road].points;
        let centre = |p: Vec2| {
            (points.windows(2))
                .map(|pair| {
                    let (a, b) = (pair[0], pair[1]);
                    let t =
                        ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
                    a.lerp(b, t)
                })
                .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
                .unwrap_or(p)
        };
        let sides: &[f32] = if terrain.roads[road].oneway != 0 {
            &[1.0, -1.0]
        } else {
            &[1.0]
        };
        // The place nearest the line and the road: back along the road (by the
        // cross road's corner the verge is often too narrow), then out from its edge.
        let mut best: Option<(f32, Vec2)> = None;
        for back in (0..=(SEEK / SEEK_STEP) as usize).map(|k| k as f32 * SEEK_STEP) {
            if best.is_some_and(|(cost, _)| cost <= back) {
                break;
            }
            let centre = centre(p - direction * back);
            for &side in sides {
                let edge = centre + right * side * width / 2.0;
                let out = (0..=(SEEK / SEEK_STEP) as usize)
                    .map(|k| k as f32 * SEEK_STEP)
                    .take_while(|&out| best.is_none_or(|(cost, _)| back + out < cost))
                    .find(|&out| {
                        let q = edge + right * side * (OFF_ROAD + out);
                        terrain.has(q.x, q.y)
                            && terrain.car_road_clearance(q, OFF_ROAD + 0.1) >= OFF_ROAD
                    });
                if let Some(out) = out {
                    // The left side of a one-way road only where the right has nothing.
                    let cost = back + out + if side < 0.0 { SEEK } else { 0.0 };
                    if best.is_none_or(|(c, _)| cost < c) {
                        best = Some((cost, edge + right * side * (OFF_ROAD + out)));
                    }
                }
            }
        }
        let (_, foot) = best?;
        let height = terrain.ground(foot.x, foot.y, f32::NEG_INFINITY).height;
        Some(Vec3::new(foot.x, height, foot.y))
    };
    for (j, junction) in network.junctions.list.iter().enumerate() {
        if junction.lights.is_none() {
            continue;
        }
        for (k, e) in junction.entrances.iter().enumerate() {
            let edge = &network.edges[e.leg.edge as usize];
            let lane = network.lane(e.leg);
            let s = (lane.length() - e.wait).max(0.0);
            let direction = lane.direction(s);
            if let Some(at) = beside(edge.road as usize, edge.width, lane.point(s), direction) {
                heads.push(Head {
                    at,
                    facing: -direction,
                    of: Some((j as u32, k)),
                });
            }
        }
    }
    for (s, _) in (terrain.signals.iter().zip(used(network, terrain))).filter(|(_, used)| !used) {
        let road = &terrain.roads[s.road];
        if !road.for_cars() {
            continue;
        }
        let i = road
            .along
            .partition_point(|&a| a <= s.along)
            .clamp(1, road.points.len() - 1);
        let (a, b) = (road.points[i - 1], road.points[i]);
        let t = ((s.along - road.along[i - 1]) / (road.along[i] - road.along[i - 1]).max(1e-6))
            .clamp(0.0, 1.0);
        let (p, along) = (a.lerp(b, t), (b - a).normalize_or(Vec2::X));
        let width = road.width_at(s.along);
        for direction in [along, -along] {
            let legal = match road.oneway {
                0 => true,
                1 => direction == along,
                _ => direction != along,
            };
            if let Some(at) = legal.then(|| beside(s.road, width, p, direction)).flatten() {
                heads.push(Head {
                    at,
                    facing: -direction,
                    of: None,
                });
            }
        }
    }
    heads
}

/// The traffic lights to draw (`LightsPlugin`): every head, and the signalled junctions'
/// cycles in the network's order (a head's `of` is a place among them and its leg in).
/// Of the road network on a whole map; a streamed map's layer carries them (its
/// `Overview::signals`, the whole map's), so the web game needs no road network.
#[derive(Resource, Clone, Default, Debug, PartialEq)]
pub struct Signalling {
    pub heads: Vec<Head>,
    pub lights: Vec<Lights>,
}

impl Signalling {
    pub fn of(network: &Network, terrain: &Terrain) -> Self {
        let mut place = vec![u32::MAX; network.junctions.list.len()];
        let mut lights = Vec::new();
        for (j, junction) in network.junctions.list.iter().enumerate() {
            if let Some(l) = &junction.lights {
                place[j] = lights.len() as u32;
                lights.push(l.clone());
            }
        }
        let heads = (heads(network, terrain).into_iter())
            .map(|head| Head {
                of: head.of.map(|(j, k)| (place[j as usize], k)),
                ..head
            })
            .collect();
        Self { heads, lights }
    }

    /// What leg in `k` of cycle `j` shows at `time` (none: always green).
    fn shows(&self, of: Option<(u32, usize)>, time: f64) -> Light {
        of.and_then(|(j, k)| {
            (self.lights.get(j as usize))
                .filter(|l| k < l.phase.len())
                .map(|l| l.light(k, time))
        })
        .unwrap_or(Light::Green)
    }
}

/// A light's pole stands at least this far off every road for cars' edge (m): the AI
/// drivers' lines keep that far off obstacles (the bake's `OFF_ROAD`, as lanterns and
/// fences).
pub const OFF_ROAD: f32 = 1.8;
/// How far back along the road and out beyond its edge a pole's place is looked for, and in
/// what steps (m).
const SEEK: f32 = 16.0;
const SEEK_STEP: f32 = 0.25;
/// A light's head's middle is this high (m), the head's size (wide, tall, deep, m), its
/// lamps' radius and spacing (m).
const HEAD_HEIGHT: f32 = 2.7;
const HEAD: Vec3 = Vec3::new(0.32, 0.95, 0.22);
const LAMP: f32 = 0.1;
const LAMP_SPACING: f32 = 0.3;
/// How the lit lamps glow by day and at full dark (emissive, linear; red, amber, green),
/// as the cars' brake lamps (`night.rs`): seen in the sun, brighter at night.
const LAMP_GLOW: [(LinearRgba, LinearRgba); 3] = [
    (
        LinearRgba::rgb(6.0, 0.08, 0.03),
        LinearRgba::rgb(12.0, 0.2, 0.08),
    ),
    (
        LinearRgba::rgb(5.0, 1.8, 0.0),
        LinearRgba::rgb(9.0, 3.2, 0.0),
    ),
    (
        LinearRgba::rgb(0.1, 4.0, 1.6),
        LinearRgba::rgb(0.2, 8.0, 3.2),
    ),
];

/// The game's drawing of the traffic lights (the sandbox's: the server's traffic only goes
/// by them): poles with three-lamp heads (`heads`), lit as the server's clock says.
pub struct LightsPlugin;

impl Plugin for LightsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (draw, light).chain());
    }
}

/// A light's head, showing cycle `of`'s leg in's light (`Signalling`; none: always green).
#[derive(Component)]
struct SignalHead {
    of: Option<(u32, usize)>,
    /// What it shows now.
    shown: Option<Light>,
}

/// One of a head's lamps: red (0), amber (1), green (2).
#[derive(Component)]
struct SignalLamp(usize);

/// The lamps' materials: dark, lit (red, amber, green); the pole's and head's.
#[derive(Resource)]
struct LampMaterials {
    dark: [Handle<StandardMaterial>; 3],
    lit: [Handle<StandardMaterial>; 3],
    darkness: Option<f32>,
}

/// The heads, drawn anew for each road network (the server's map can come later), or a
/// streamed map's (its layer's, once per map).
fn draw(
    mut commands: Commands,
    network: Option<Res<Network>>,
    terrain: Res<Terrain>,
    old: Query<Entity, With<SignalHead>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    (mut streamed, graphics): (Local<Option<u64>>, Option<Res<crate::graphics::Graphics>>),
) {
    let signalling = match (terrain.overview(), network) {
        (Some(overview), _) if *streamed != Some(terrain.fingerprint) => overview.signals.clone(),
        (None, Some(network)) if network.is_changed() => Signalling::of(&network, &terrain),
        _ => return,
    };
    *streamed = terrain.is_streamed().then_some(terrain.fingerprint);
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let paint = |materials: &mut Assets<StandardMaterial>, color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.6,
            ..default()
        })
    };
    let colours = [
        Color::srgb(0.9, 0.06, 0.03),
        Color::srgb(1.0, 0.6, 0.05),
        Color::srgb(0.1, 0.9, 0.45),
    ];
    let lens = |materials: &mut Assets<StandardMaterial>, color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.15,
            ..default()
        })
    };
    let lamp_materials = LampMaterials {
        dark: colours.map(|c| lens(&mut materials, c.darker(0.75))),
        lit: colours.map(|c| lens(&mut materials, c)),
        darkness: None,
    };
    let grey = paint(&mut materials, Color::srgb(0.32, 0.33, 0.34));
    let black = paint(&mut materials, Color::srgb(0.03, 0.03, 0.03));
    let pole = meshes.add(Cylinder::new(0.06, HEAD_HEIGHT + HEAD.y / 2.0));
    let housing = meshes.add(Cuboid::new(HEAD.x, HEAD.y, HEAD.z));
    let lamp = meshes.add(Cylinder::new(LAMP, 0.04));
    // The whole map's heads are here: each drawn only to the fog's end.
    let fogged = || crate::graphics::EndsInFog::with(graphics.as_deref());
    for head in &signalling.heads {
        let turn = Quat::from_rotation_y(maths::atan2(head.facing.x, head.facing.y));
        commands
            .spawn((
                SignalHead {
                    of: head.of,
                    shown: None,
                },
                Transform::from_translation(head.at).with_rotation(turn),
                Visibility::default(),
            ))
            .with_children(|parent| {
                let top = HEAD_HEIGHT + HEAD.y / 2.0;
                parent.spawn((
                    Mesh3d(pole.clone()),
                    MeshMaterial3d(grey.clone()),
                    Transform::from_xyz(0.0, top / 2.0, -HEAD.z / 2.0 - 0.06),
                    fogged(),
                ));
                parent.spawn((
                    Mesh3d(housing.clone()),
                    MeshMaterial3d(black.clone()),
                    Transform::from_xyz(0.0, HEAD_HEIGHT, 0.0),
                    fogged(),
                ));
                for (k, material) in lamp_materials.dark.iter().enumerate() {
                    parent.spawn((
                        SignalLamp(k),
                        Mesh3d(lamp.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::from_xyz(
                            0.0,
                            HEAD_HEIGHT + LAMP_SPACING * (1.0 - k as f32),
                            HEAD.z / 2.0,
                        )
                        .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                        fogged(),
                    ));
                }
            });
    }
    commands.insert_resource(lamp_materials);
    commands.insert_resource(signalling);
}

/// Lights each head's lamps as its light shows now (by the server's clock), and the lit
/// lamps' glow by how dark it is.
#[allow(clippy::type_complexity)]
fn light(
    signalling: Option<Res<Signalling>>,
    (time, connection): (Res<Time<Real>>, Option<Res<crate::net::Connection>>),
    darkness: Option<Res<crate::grade::Darkness>>,
    lamp_materials: Option<ResMut<LampMaterials>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut heads: Query<(&mut SignalHead, &Children)>,
    mut lamps: Query<(&SignalLamp, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let (Some(signalling), Some(mut lamp_materials)) = (signalling, lamp_materials) else {
        return;
    };
    let dark = darkness.map_or(0.0, |d| d.0);
    if lamp_materials
        .darkness
        .is_none_or(|last| (last - dark).abs() > 0.005)
    {
        lamp_materials.darkness = Some(dark);
        for (handle, (day, night)) in lamp_materials.lit.iter().zip(LAMP_GLOW) {
            if let Some(mut material) = materials.get_mut(handle) {
                material.emissive = day * (1.0 - dark) + night * dark;
            }
        }
    }
    let now = time.elapsed_secs_f64();
    let clock = (connection.as_deref())
        .and_then(|c| crate::events::objects::clock_now(c, crate::events::view::Clock::Server, now))
        .unwrap_or(now);
    for (mut head, children) in &mut heads {
        let shown = signalling.shows(head.of, clock);
        if head.shown == Some(shown) {
            continue;
        }
        head.shown = Some(shown);
        let lit = shown.lamps();
        for &child in children {
            if let Ok((lamp, mut material)) = lamps.get_mut(child) {
                material.0 = if lit[lamp.0] {
                    lamp_materials.lit[lamp.0].clone()
                } else {
                    lamp_materials.dark[lamp.0].clone()
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gerach's signalled junctions: two phases or more each, taking turns: at any time at
    /// most one phase shows green or amber, every leg is green its phase's share of the
    /// cycle, red and amber comes only just before green; each leg in has a head where its
    /// drivers wait, beside the road.
    #[test]
    fn traffic_lights_take_turns() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let signalled: Vec<_> = (network.junctions.list.iter())
            .filter_map(|j| Some((j, j.lights.as_ref()?)))
            .collect();
        let heads = heads(&network, &terrain);
        let used = used(&network, &terrain).iter().filter(|&&u| u).count();
        println!(
            "{} signalled junctions ({} legs in), {} heads; {used} of {} signals used",
            signalled.len(),
            signalled
                .iter()
                .map(|(j, _)| j.entrances.len())
                .sum::<usize>(),
            heads.len(),
            terrain.signals.len()
        );
        assert!(signalled.len() >= 5);
        let mut headless = 0;
        for (junction, lights) in &signalled {
            let phases = lights.greens.len();
            assert!(phases >= 2 && lights.phase.iter().all(|&p| p < phases));
            let entrances = junction.entrances.len();
            let mut green = vec![0usize; entrances];
            let step = 0.1;
            let steps = (lights.cycle() / step).round() as usize;
            for n in 0..steps {
                let t = 1000.0 + n as f64 * f64::from(step);
                let shown: Vec<Light> = (0..entrances).map(|k| lights.light(k, t)).collect();
                let going: std::collections::BTreeSet<usize> = (0..entrances)
                    .filter(|&k| matches!(shown[k], Light::Green | Light::Amber))
                    .map(|k| lights.phase[k])
                    .collect();
                assert!(going.len() <= 1, "{shown:?}");
                for k in 0..entrances {
                    green[k] += usize::from(shown[k] == Light::Green);
                    if shown[k] == Light::RedAmber {
                        let soon = lights.light(k, t + f64::from(RED_AMBER));
                        assert_eq!(soon, Light::Green, "red and amber before green");
                    }
                }
            }
            for k in 0..entrances {
                let share = green[k] as f32 * step;
                assert!(
                    (share - lights.greens[lights.phase[k]]).abs() < 0.3,
                    "{share}"
                );
                let j = (network.junctions.list.iter()).position(|j| std::ptr::eq(j, *junction));
                let head = heads.iter().find(|h| h.of == Some((j.unwrap() as u32, k)));
                let Some(head) = head else {
                    headless += 1;
                    continue;
                };
                let lane = network.lane(junction.entrances[k].leg);
                let wait = lane.point(lane.length() - junction.entrances[k].wait);
                let off = head.at.xz().distance(wait);
                let width = network.edges[junction.entrances[k].leg.edge as usize].width;
                assert!(
                    off < width + OFF_ROAD + 2.0 * SEEK,
                    "{off} m from where drivers wait"
                );
            }
        }
        // Every head at the roadside, off where cars drive; nearly every leg in has one.
        for head in &heads {
            let clear = terrain.car_road_clearance(head.at.xz(), 3.0);
            assert!(
                clear >= OFF_ROAD - 0.01,
                "a light at {} on the road",
                head.at
            );
        }
        println!("{headless} legs in without a head");
        assert!(
            headless * 10 <= heads.len(),
            "{headless} legs in without a head"
        );
    }

    /// The map's signals just before a junction on the road before its (short) leg in, and
    /// those inside a split junction, are the junction's: no always-green poles beside its
    /// lights (at 485 3013 there were four, two each way, on the road before an 8.8 m leg).
    #[test]
    fn signals_by_a_junction_are_its_own() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let heads = heads(&network, &terrain);
        let lit: Vec<&Head> = heads.iter().filter(|h| h.of.is_some()).collect();
        let near = |at: Vec2| lit.iter().any(|h| h.at.xz().distance(at) < 12.0);
        let stray: Vec<Vec2> = (heads.iter())
            .filter(|h| h.of.is_none() && near(h.at.xz()))
            .map(|h| h.at.xz())
            .collect();
        assert!(
            stray.is_empty(),
            "always green beside a junction's lights: {stray:?}"
        );
        let used = used(&network, &terrain).iter().filter(|&&u| u).count();
        assert!(used >= 45, "{used} of {} used", terrain.signals.len());
    }
}
