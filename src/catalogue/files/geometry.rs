//! What the files say of geometry (`crate::geometry`): a part's own, in its envelope
//! (`Geometry`), and a body's, measured off its model for the shell and the parts made for it
//! (`<car>/space.ron`: `Space`). Metres, x right, y up, z back; a direction needn't be of
//! length 1.

use bevy::prelude::*;
use serde::Deserialize;

use super::Axle;
use crate::geometry::wheels::{Arch as Lip, Well as Walls};
use crate::geometry::{Point as Joint, Pose, Shape as Room, Solid};

/// The most room a margin may ask for, and the furthest a point may be from its part (m): more
/// is a slip of the unit.
const MARGIN: f32 = 0.2;
const FAR: f32 = 10.0;

/// A part's geometry in its own frame. A part may have any number of points (a Y-pipe's two
/// inlets and an outlet).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Geometry {
    /// Where it's held, by the point's interface, wherever on the car that's offered (a gearbox:
    /// on its bellhousing). None: by the slot it's in.
    #[serde(default)]
    pub held: Option<Point>,
    /// What it offers: the point with a slot's interface is where what's in the slot goes.
    #[serde(default)]
    pub points: Vec<Point>,
    /// The room it takes, or a shell has taken.
    #[serde(default)]
    pub shapes: Vec<Shape>,
    /// A shell's wheel wells, and how far out the lips of its wings (or a fender's, a flare's)
    /// are.
    #[serde(default)]
    pub wells: Vec<Well>,
    #[serde(default)]
    pub arches: Vec<Arch>,
    /// Edges of a body's panels, of the right side, that parts by their own figures go along
    /// (`body::addons`): each its name and its points.
    #[serde(default)]
    pub edges: Vec<Edge>,
}

/// An edge other makers' parts go along ("lower edge", "wheel arch").
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub name: String,
    pub path: Vec<[f32; 3]>,
}

/// A wheel well: its inner wall from the car's middle, and its front and back ends along it (m).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Well {
    pub axle: Axle,
    pub inner: f32,
    pub ends: [f32; 2],
}

/// A wing's lip over the wheel's middle, from the car's middle (m).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arch {
    pub axle: Axle,
    pub lip: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub name: String,
    pub at: [f32; 3],
    /// Which way what joins it goes on, and which way is up for it.
    #[serde(default = "right")]
    pub to: [f32; 3],
    #[serde(default = "up")]
    pub up: [f32; 3],
    /// The interface it offers there; none: a place only (a hanger).
    #[serde(default)]
    pub interface: Option<String>,
    /// An opening there, this wide and high; `to` is out through it.
    #[serde(default)]
    pub opening: Option<[f32; 2]>,
}

fn right() -> [f32; 3] {
    [1.0, 0.0, 0.0]
}

fn up() -> [f32; 3] {
    [0.0, 1.0, 0.0]
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    /// What it's called, as in "hits the … by 2 cm".
    pub name: String,
    pub solid: Form,
    /// How near it anything may come.
    #[serde(default)]
    pub margin: f32,
}

#[derive(Clone, Debug, Deserialize)]
pub enum Form {
    /// About its middle; `to` and `up` turn it (its size is along `to`, along `up`, and across).
    Box {
        at: [f32; 3],
        size: [f32; 3],
        #[serde(default = "right")]
        to: [f32; 3],
        #[serde(default = "up")]
        up: [f32; 3],
    },
    Cylinder {
        from: [f32; 3],
        to: [f32; 3],
        radius: f32,
    },
    /// Along a path of two points or more.
    Tube { path: Vec<[f32; 3]>, radius: f32 },
    /// A wall's face about `at`, `to` pointing from it into the free room, this wide and high;
    /// whatever is behind it is in it.
    Wall {
        at: [f32; 3],
        to: [f32; 3],
        size: [f32; 2],
        #[serde(default = "up")]
        up: [f32; 3],
    },
}

fn fine(numbers: &[f32]) -> bool {
    numbers.iter().all(|x| x.is_finite() && x.abs() <= FAR)
}

fn above_0(numbers: &[f32]) -> bool {
    numbers.iter().all(|x| *x > 0.0 && *x <= FAR)
}

impl Point {
    fn made(&self) -> Result<Joint, String> {
        let name = &self.name;
        let place = [self.at, self.to, self.up].concat();
        let pose = Pose::new(self.at.into(), self.to.into(), self.up.into())
            .filter(|_| fine(&place) && !name.is_empty())
            .ok_or_else(|| {
                format!(
                    "the point {name:?} needs a name, a place, and a `to` and an `up` across it"
                )
            })?;
        if self.opening.is_some_and(|size| !above_0(&size)) {
            return Err(format!("the opening {name:?} has no size"));
        }
        Ok(Joint {
            name: name.clone(),
            interface: self.interface.clone(),
            pose,
            opening: self.opening,
        })
    }
}

impl Form {
    fn made(&self) -> Option<Solid> {
        match self {
            Form::Box { at, size, to, up } => {
                let pose = Pose::new((*at).into(), (*to).into(), (*up).into())?;
                (fine(at) && above_0(size)).then_some(Solid::Box {
                    pose,
                    size: (*size).into(),
                })
            }
            Form::Cylinder { from, to, radius } => {
                let (from, to) = (Vec3::from(*from), Vec3::from(*to));
                (fine(&[from.to_array(), to.to_array()].concat())
                    && above_0(&[*radius, from.distance(to)]))
                .then_some(Solid::Cylinder {
                    from,
                    to,
                    radius: *radius,
                })
            }
            Form::Tube { path, radius } => {
                let long = |pair: &[[f32; 3]]| pair[0] != pair[1];
                (path.len() >= 2
                    && fine(&path.concat())
                    && path.windows(2).all(long)
                    && above_0(&[*radius]))
                .then(|| Solid::Tube {
                    path: path.iter().map(|&p| p.into()).collect(),
                    radius: *radius,
                })
            }
            Form::Wall { at, to, size, up } => {
                let pose = Pose::new((*at).into(), (*to).into(), (*up).into())?;
                (fine(at) && above_0(size)).then_some(Solid::Wall { pose, size: *size })
            }
        }
    }
}

impl Shape {
    fn made(&self) -> Result<Room, String> {
        let name = &self.name;
        if name.is_empty() {
            return Err("a shape without a name".into());
        }
        if !(0.0..=MARGIN).contains(&self.margin) {
            return Err(format!(
                "the shape {name:?} has a margin of 0 to {MARGIN} m"
            ));
        }
        let solid = (self.solid.made()).ok_or_else(|| {
            format!("the shape {name:?} needs a place, sizes above 0 and an `up` across its `to`")
        })?;
        Ok(Room {
            name: name.clone(),
            solid,
            margin: self.margin,
        })
    }
}

impl Geometry {
    /// What the game makes of it, or what's wrong with it.
    pub fn made(&self) -> Result<crate::geometry::Geometry, String> {
        for (n, point) in self.points.iter().enumerate() {
            if self.points[..n]
                .iter()
                .any(|other| other.name == point.name)
            {
                return Err(format!("the point {:?} is there twice", point.name));
            }
        }
        let held = self.held.as_ref().map(Point::made).transpose()?;
        if held.as_ref().is_some_and(|held| held.interface.is_none()) {
            return Err("where it's held needs an interface".into());
        }
        let arches = (self.arches.iter()).all(|arch| above_0(&[arch.lip]));
        let wells = (self.wells.iter())
            .all(|well| above_0(&[well.inner, well.ends[1] - well.ends[0]]) && fine(&well.ends));
        let edges =
            (self.edges.iter()).all(|edge| edge.path.len() >= 2 && fine(&edge.path.concat()));
        if !edges {
            return Err("an edge has two points or more".into());
        }
        if !(arches && wells) {
            return Err("a wheel well has walls and ends, an arch a lip".into());
        }
        Ok(crate::geometry::Geometry {
            wells: (self.wells.iter())
                .map(|well| Walls {
                    front: well.axle == Axle::Front,
                    inner: well.inner,
                    turned: well.inner,
                    ends: well.ends,
                    turned_ends: well.ends,
                    top: 0.0,
                })
                .collect(),
            arches: (self.arches.iter())
                .map(|arch| Lip {
                    front: arch.axle == Axle::Front,
                    lip: arch.lip,
                })
                .collect(),
            held,
            reach: 0.0,
            points: self
                .points
                .iter()
                .map(Point::made)
                .collect::<Result<_, _>>()?,
            shapes: self
                .shapes
                .iter()
                .map(Shape::made)
                .collect::<Result<_, _>>()?,
        })
    }

    /// The interfaces its points name.
    pub fn interfaces(&self) -> impl Iterator<Item = &String> {
        (self.points.iter().chain(&self.held)).filter_map(|point| point.interface.as_ref())
    }
}

/// A car's space: what `tools/models/space.py` measured off its body model, for the shell and the
/// parts made for it (by their ids). A part whose own file has a geometry says it there instead.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Space {
    /// The file it's from, for errors.
    #[serde(skip)]
    pub file: String,
    /// The fingerprint of the model it was measured off (`body::model::fingerprint`, hex):
    /// another one's needs measuring again (`every_space_is_its_models`).
    pub model: String,
    pub parts: std::collections::BTreeMap<String, Geometry>,
}
