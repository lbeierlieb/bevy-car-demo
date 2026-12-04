//! The race editor's mouse and keys. Left click on the ground: with the grid tool (G) a
//! grid spot, its box turning with the mouse until the next click (Esc calls it off);
//! with the checkpoint tool (C) the next checkpoint, Ctrl+click one between the two
//! around it. A disc dragged moves what it marks; a click on a grid spot's disc or box
//! turns it again; a click on the first checkpoint's disc makes the route a loop. With
//! the barrier tool (B) a click on a road puts a barrier across it, a click on a found
//! barrier takes it away (an open point at it); barriers placed by hand drag along the
//! roads. Shift+wheel turns the selected grid spot or barrier a degree a notch,
//! Ctrl+wheel makes the selected barrier wider or narrower, Delete removes what's under
//! the pointer (or what's selected; on a found barrier: takes it away), Ctrl+Z / Ctrl+Y
//! undo and redo.

use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::input::EguiWantsInput;

use super::show::CarBox;
use super::{Draft, Plan};
use crate::editor::camera::{FlyCamera, look_at};
use crate::editor::overlay::ground_hit;
use crate::events::race::{Barrier, GridSpot, MAX_RACERS, Route};
use crate::map::MapView;
use crate::terrain::Terrain;

/// A disc is under the pointer within this many pixels of its middle.
const PICK: f32 = 16.0;
/// The pointer moving this far (pixels) with the button down is a drag, not a click.
const DRAG: f32 = 4.0;
/// A grid spot turns towards the pointer once it's this far from its middle (m).
const TURN_REACH: f32 = 0.5;
/// A barrier is under the pointer this far along its road either side of it (m).
const BARRIER_PICK: f32 = 1.5;
/// A click this far past a road's edge still puts a barrier on it (m).
const ROAD_REACH: f32 = 2.0;
/// A barrier placed within this distance of the route's line faces away from it (m).
const AWAY_REACH: f32 = 40.0;
/// Ctrl+wheel changes a barrier's width by this a notch, within these (m; as the events
/// file takes them).
const WIDTH_STEP: f32 = 0.5;
const WIDTHS: std::ops::RangeInclusive<f32> = 0.5..=50.0;

/// The systems that change the plan.
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub struct EditSet;

pub struct EditPlugin;

impl Plugin for EditPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tool>()
            .init_resource::<Mode>()
            .init_resource::<Pointer>()
            .init_resource::<Selected>()
            .init_resource::<AimAt>()
            .add_systems(Update, (aim, point, edit).chain().in_set(EditSet));
    }
}

/// What a click on the ground places.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Tool {
    #[default]
    Grid,
    Checkpoints,
    Barriers,
}

/// Something placed: a grid spot, a checkpoint, a barrier placed by hand or an open
/// point, by its index in the plan; or a found barrier, by its index in the found
/// route's `barriers`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Spot(usize),
    Check(usize),
    Placed(usize),
    Open(usize),
    Found(usize),
}

/// What the mouse is doing.
#[derive(Resource, Default)]
pub enum Mode {
    #[default]
    Idle,
    /// A grid spot facing the pointer until the next click (`before`: the plan to go
    /// back to if it's called off, without it if it was new).
    Turning { spot: usize, before: Plan },
    /// A disc held down: dragged once the pointer moves (`from`, in pixels), else a click
    /// on it.
    Holding {
        target: Target,
        before: Plan,
        from: Vec2,
        moved: bool,
    },
}

/// Where the pointer is.
#[derive(Resource, Default)]
pub struct Pointer {
    /// On the ground, when it's over the 3D view (not the window, the map, or looking
    /// around).
    pub ground: Option<Vec2>,
    /// What's under it: a disc or a placed barrier (`on_disc`: they drag), or a grid
    /// spot's box or a found barrier.
    pub hover: Option<Target>,
    pub on_disc: bool,
}

/// The grid spot or placed barrier the wheel turns (the last one placed, turned, moved or
/// clicked): a `Target::Spot` or `Target::Placed`.
#[derive(Resource, Default)]
pub struct Selected(pub Option<Target>);

impl Selected {
    /// The selected grid spot.
    pub fn spot(&self) -> Option<usize> {
        match self.0 {
            Some(Target::Spot(i)) => Some(i),
            _ => None,
        }
    }

    /// Forgets what's no longer in `plan`.
    fn keep(&mut self, plan: &Plan) {
        self.0 = self.0.filter(|&target| match target {
            Target::Spot(i) => i < plan.grid.len(),
            Target::Placed(i) => i < plan.placed.len(),
            _ => false,
        });
    }
}

/// A map point for the camera to look at (opening a route).
#[derive(Resource, Default)]
pub struct AimAt(pub Option<Vec2>);

/// Where a map point is drawn: on the road surface there, or the ground.
pub fn on_ground(terrain: &Terrain, p: Vec2) -> Vec3 {
    Vec3::new(p.x, terrain.ground(p.x, p.y, f32::INFINITY).height, p.y)
}

fn aim(
    mut aim: ResMut<AimAt>,
    terrain: Res<Terrain>,
    mut cameras: Query<(&mut FlyCamera, &mut Transform)>,
) {
    let Some(at) = aim.0 else {
        return;
    };
    let Ok((mut camera, mut transform)) = cameras.single_mut() else {
        return;
    };
    look_at(&mut camera, &mut transform, on_ground(&terrain, at), 60.0);
    aim.0 = None;
}

/// Finds where the pointer is on the ground and what's under it.
fn point(
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<FlyCamera>>,
    egui: Res<EguiWantsInput>,
    view: Res<MapView>,
    buttons: Res<ButtonInput<MouseButton>>,
    (terrain, draft, car, mode): (Res<Terrain>, Res<Draft>, Res<CarBox>, Res<Mode>),
    mut pointer: ResMut<Pointer>,
) {
    *pointer = Pointer::default();
    let busy = !matches!(*mode, Mode::Idle);
    let over_ui = !busy && (egui.wants_pointer_input() || egui.is_pointer_over_area());
    if view.open || over_ui || buttons.pressed(MouseButton::Right) {
        return;
    }
    let (Ok(window), Ok((camera, eye))) = (windows.single(), cameras.single()) else {
        return;
    };
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Ok(ray) = camera.viewport_to_world(eye, cursor) else {
        return;
    };
    pointer.ground = ground_hit(&terrain, ray.origin, *ray.direction).map(|(_, p)| p.xz());
    let plan = &draft.plan;
    let discs = (plan.grid.iter().enumerate())
        .map(|(i, spot)| (Target::Spot(i), spot.at))
        .chain((plan.checkpoints.iter().enumerate()).map(|(i, &p)| (Target::Check(i), p)))
        .chain((plan.open.iter().enumerate()).map(|(i, &p)| (Target::Open(i), p)));
    let mut nearest: Option<(f32, Target)> = None;
    for (target, at) in discs {
        let Ok(screen) = camera.world_to_viewport(eye, on_ground(&terrain, at)) else {
            continue;
        };
        let distance = screen.distance(cursor);
        if distance < PICK && nearest.is_none_or(|(d, _)| distance < d) {
            nearest = Some((distance, target));
        }
    }
    let Some(ground) = pointer.ground else {
        if let Some((_, target)) = nearest {
            pointer.hover = Some(target);
            pointer.on_disc = true;
        }
        return;
    };
    let placed = (plan.placed.iter()).position(|b| covers(b, ground));
    if let Some((_, target)) = nearest {
        pointer.hover = Some(target);
        pointer.on_disc = true;
    } else if let Some(i) = placed {
        pointer.hover = Some(Target::Placed(i));
        pointer.on_disc = true;
    } else if let Some(i) = (found(&draft.route).iter()).position(|b| covers(b, ground)) {
        pointer.hover = Some(Target::Found(i));
    } else {
        pointer.hover = (plan.grid.iter())
            .position(|spot| car.covers(spot, ground))
            .map(Target::Spot);
    }
}

/// Whether the map point `p` is on a barrier, seen from above (`BARRIER_PICK` along its
/// road either side).
pub fn covers(barrier: &Barrier, p: Vec2) -> bool {
    let d = p - barrier.at;
    d.dot(barrier.out).abs() <= BARRIER_PICK
        && d.dot(barrier.out.perp()).abs() <= barrier.width / 2.0
}

/// The found route's barriers the server put (not the ones placed by hand, which come
/// after them).
pub fn found(route: &Route) -> &[Barrier] {
    let n = route.barriers.len().saturating_sub(route.placed.len());
    &route.barriers[..n]
}

/// The barrier the barrier tool puts at `p`: on the road for cars nearest it (if `p` is
/// within `ROAD_REACH` of its edge), across it, as wide as it and `PAST_EDGE` either side
/// (as found ones), facing along it away from the route's line if that's near (else
/// either way).
pub fn barrier_at(terrain: &Terrain, route: &Route, p: Vec2) -> Option<Barrier> {
    let (road, i, at) = terrain.closest_on_road(p, |r| r.for_cars())?;
    if at.distance(p) > road.width / 2.0 + ROAD_REACH {
        return None;
    }
    let mut out = (road.points[i + 1] - road.points[i]).normalize_or_zero();
    if out == Vec2::ZERO {
        return None;
    }
    let nearest = (route.line.windows(2))
        .map(|pair| nearest_on_segment(at, pair[0], pair[1]))
        .min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)));
    if let Some(nearest) = nearest
        && nearest.distance(at) < AWAY_REACH
        && out.dot(at - nearest) < 0.0
    {
        out = -out;
    }
    Some(Barrier {
        at,
        out,
        width: road.width + 2.0 * crate::events::routes::PAST_EDGE,
    })
}

/// Clicks, drags, turning and keys.
#[allow(clippy::too_many_arguments)]
fn edit(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    scroll: Res<AccumulatedMouseScroll>,
    windows: Query<&Window, With<PrimaryWindow>>,
    egui: Res<EguiWantsInput>,
    (pointer, terrain): (Res<Pointer>, Res<Terrain>),
    (mut mode, mut tool, mut selected): (ResMut<Mode>, ResMut<Tool>, ResMut<Selected>),
    mut draft: ResMut<Draft>,
) {
    let cursor = windows.single().ok().and_then(|w| w.cursor_position());
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    match std::mem::take(&mut *mode) {
        Mode::Turning { spot, before } => {
            if keys.just_pressed(KeyCode::Escape) || spot >= draft.plan.grid.len() {
                draft.cancel(before);
                selected.keep(&draft.plan);
                return;
            }
            if let Some(ground) = pointer.ground {
                let at = draft.plan.grid[spot].at;
                let to = ground - at;
                if to.length() > TURN_REACH {
                    let heading = GridSpot::heading_of(to.normalize());
                    if heading != draft.plan.grid[spot].heading {
                        draft.plan.grid[spot].heading = heading;
                        draft.touch();
                    }
                }
            }
            if buttons.just_pressed(MouseButton::Left) && pointer.ground.is_some() {
                draft.commit(before);
                selected.0 = Some(Target::Spot(spot));
            } else {
                *mode = Mode::Turning { spot, before };
            }
        }
        Mode::Holding {
            target,
            before,
            from,
            mut moved,
        } => {
            if let Some(cursor) = cursor {
                moved |= cursor.distance(from) > DRAG;
            }
            if moved
                && let Some(ground) = pointer.ground
                && let Target::Placed(i) = target
            {
                // Along the roads: across the one nearest, keeping its width and as near
                // the way it faced as that road goes.
                if let (Some(&old), Some(mut new)) = (
                    draft.plan.placed.get(i),
                    barrier_at(&terrain, &draft.route, ground),
                ) {
                    new.width = old.width;
                    if new.out.dot(old.out) < 0.0 {
                        new.out = -new.out;
                    }
                    if new != old {
                        draft.plan.placed[i] = new;
                        draft.touch();
                    }
                }
            } else if moved && let Some(ground) = pointer.ground {
                let plan = &mut draft.plan;
                let place = match target {
                    Target::Spot(i) => plan.grid.get_mut(i).map(|spot| &mut spot.at),
                    Target::Check(i) => plan.checkpoints.get_mut(i),
                    Target::Open(i) => plan.open.get_mut(i),
                    Target::Placed(_) | Target::Found(_) => None,
                };
                if let Some(place) = place
                    && *place != ground
                {
                    *place = ground;
                    draft.touch();
                }
            }
            if buttons.pressed(MouseButton::Left) {
                *mode = Mode::Holding {
                    target,
                    before,
                    from,
                    moved,
                };
                return;
            }
            if moved {
                draft.commit(before);
                if let Target::Spot(_) | Target::Placed(_) = target {
                    selected.0 = Some(target);
                }
                return;
            }
            // A click on a disc or a placed barrier.
            match target {
                Target::Spot(i) => {
                    selected.0 = Some(target);
                    *mode = Mode::Turning { spot: i, before };
                }
                Target::Placed(_) => selected.0 = Some(target),
                Target::Check(0)
                    if *tool == Tool::Checkpoints
                        && !draft.plan.looped
                        && draft.plan.checkpoints.len() >= 2 =>
                {
                    draft.change(|plan| plan.looped = true);
                }
                Target::Check(_) | Target::Open(_) | Target::Found(_) => {}
            }
        }
        Mode::Idle => {
            if ctrl && keys.just_pressed(KeyCode::KeyZ) {
                if shift {
                    draft.redo();
                } else {
                    draft.undo();
                }
            } else if ctrl && keys.just_pressed(KeyCode::KeyY) {
                draft.redo();
            } else if !ctrl && keys.just_pressed(KeyCode::KeyG) {
                *tool = Tool::Grid;
            } else if !ctrl && keys.just_pressed(KeyCode::KeyC) {
                *tool = Tool::Checkpoints;
            } else if !ctrl && keys.just_pressed(KeyCode::KeyB) {
                *tool = Tool::Barriers;
            } else if keys.any_just_pressed([KeyCode::Delete, KeyCode::Backspace])
                && let Some(target) = (pointer.hover).or(selected.0)
            {
                remove(&mut draft, target);
                selected.0 = None;
            }
            selected.keep(&draft.plan);
            let over_ui = egui.wants_pointer_input() || egui.is_pointer_over_area();
            if (shift || ctrl) && scroll.delta.y != 0.0 && !over_ui {
                wheel(&mut draft, &selected, scroll.delta.y.signum(), shift);
            }
            if !buttons.just_pressed(MouseButton::Left) {
                return;
            }
            if let (Some(target), true) = (pointer.hover, pointer.on_disc) {
                *mode = Mode::Holding {
                    target,
                    before: draft.plan.clone(),
                    from: cursor.unwrap_or_default(),
                    moved: false,
                };
                return;
            }
            if *tool == Tool::Barriers
                && let Some(Target::Found(i)) = pointer.hover
            {
                remove(&mut draft, Target::Found(i));
                return;
            }
            if let Some(Target::Spot(i)) = pointer.hover {
                selected.0 = Some(Target::Spot(i));
                *mode = Mode::Turning {
                    spot: i,
                    before: draft.plan.clone(),
                };
                return;
            }
            let Some(ground) = pointer.ground else {
                return;
            };
            match *tool {
                Tool::Grid if draft.plan.grid.len() >= MAX_RACERS => {
                    draft.note = Some((format!("{MAX_RACERS} grid spots at most."), true));
                }
                Tool::Grid => {
                    let before = draft.plan.clone();
                    // Facing the way the last one placed faces, until turned.
                    let heading = (selected.spot().or(draft.plan.grid.len().checked_sub(1)))
                        .map_or(0.0, |i| draft.plan.grid[i].heading);
                    draft.plan.grid.push(GridSpot {
                        at: ground,
                        heading,
                    });
                    draft.touch();
                    let spot = draft.plan.grid.len() - 1;
                    selected.0 = Some(Target::Spot(spot));
                    *mode = Mode::Turning { spot, before };
                }
                Tool::Checkpoints => {
                    let at = if ctrl {
                        insert_index(&draft, ground)
                    } else {
                        draft.plan.checkpoints.len()
                    };
                    draft.change(|plan| plan.checkpoints.insert(at, ground));
                }
                Tool::Barriers => match barrier_at(&terrain, &draft.route, ground) {
                    Some(barrier) => {
                        draft.change(|plan| plan.placed.push(barrier));
                        selected.0 = Some(Target::Placed(draft.plan.placed.len() - 1));
                    }
                    None => {
                        draft.note = Some(("Barriers go on roads: click on one.".into(), true));
                    }
                },
            }
        }
    }
}

/// Shift+wheel (`turn`) turns the selected grid spot or barrier a degree a notch (`step`:
/// ±1), Ctrl+wheel makes the selected barrier `WIDTH_STEP` wider or narrower. Notches on
/// one thing merge into one undo step.
pub fn wheel(draft: &mut Draft, selected: &Selected, step: f32, turn: bool) {
    match selected.0 {
        Some(Target::Spot(i)) if turn => {
            draft.change_merged((0, i), |plan| {
                let spot = &mut plan.grid[i];
                spot.heading = (spot.heading.round() + step).rem_euclid(360.0);
            });
        }
        Some(Target::Placed(i)) if turn => {
            draft.change_merged((2, i), |plan| {
                let barrier = &mut plan.placed[i];
                barrier.out = turned(barrier.out, step);
            });
        }
        Some(Target::Placed(i)) => {
            draft.change_merged((3, i), |plan| {
                let barrier = &mut plan.placed[i];
                barrier.width =
                    (barrier.width + step * WIDTH_STEP).clamp(*WIDTHS.start(), *WIDTHS.end());
            });
        }
        _ => {}
    }
}

/// Takes a grid spot, checkpoint, placed barrier or open point out, or a found barrier
/// away (an open point at it) (one undo step).
pub fn remove(draft: &mut Draft, target: Target) {
    let opened = match target {
        Target::Found(i) => found(&draft.route).get(i).map(|b| b.at),
        _ => None,
    };
    draft.change(|plan| match target {
        Target::Spot(i) if i < plan.grid.len() => {
            plan.grid.remove(i);
        }
        Target::Check(i) if i < plan.checkpoints.len() => {
            plan.checkpoints.remove(i);
        }
        Target::Placed(i) if i < plan.placed.len() => {
            plan.placed.remove(i);
        }
        Target::Open(i) if i < plan.open.len() => {
            plan.open.remove(i);
        }
        Target::Found(_) => plan.open.extend(opened),
        _ => {}
    });
}

/// `out` turned by `degrees` on the compass, in whole degrees (as the events file keeps
/// it).
fn turned(out: Vec2, degrees: f32) -> Vec2 {
    let heading = (GridSpot::heading_of(out).round() + degrees).rem_euclid(360.0);
    GridSpot {
        at: Vec2::ZERO,
        heading,
    }
    .forward()
}

/// Where a checkpoint at `p` goes into the list: between the two around the part of the
/// route nearest it (along the roads, if the route was found for these checkpoints, else
/// the straight legs between them).
fn insert_index(draft: &Draft, p: Vec2) -> usize {
    let checks = &draft.plan.checkpoints;
    let n = checks.len();
    if n < 2 {
        return n;
    }
    let route = &draft.route;
    if route.checkpoints == *checks && route.marks.len() >= n && route.line.len() >= 2 {
        let nearest = (0..route.line.len() - 1)
            .min_by(|&a, &b| {
                let d = |i: usize| to_segment(p, route.line[i], route.line[i + 1]);
                d(a).total_cmp(&d(b))
            })
            .unwrap_or(0);
        let leg = (route.marks.windows(2))
            .position(|w| usize::from(w[0]) <= nearest && nearest < usize::from(w[1]));
        if let Some(leg) = leg {
            return leg + 1;
        }
    }
    let closing = (draft.plan.looped).then_some((n - 1, 0));
    let legs = (0..n - 1).map(|i| (i, i + 1)).chain(closing);
    legs.min_by(|a, b| {
        let d = |(i, j): (usize, usize)| to_segment(p, checks[i], checks[j]);
        d(*a).total_cmp(&d(*b))
    })
    .map_or(n, |(i, _)| i + 1)
}

/// How far `p` is from the segment `a`–`b`.
fn to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    nearest_on_segment(p, a, b).distance(p)
}

/// The point of the segment `a`–`b` nearest `p`.
fn nearest_on_segment(p: Vec2, a: Vec2, b: Vec2) -> Vec2 {
    let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
    a.lerp(b, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checkpoint_goes_in_between_the_two_around_it() {
        let mut draft = Draft::default();
        draft.plan.checkpoints = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(100.0, 100.0),
        ];
        assert_eq!(insert_index(&draft, Vec2::new(50.0, 5.0)), 1);
        assert_eq!(insert_index(&draft, Vec2::new(95.0, 50.0)), 2);
        // A loop's closing leg is the end of the list.
        assert_eq!(insert_index(&draft, Vec2::new(60.0, 45.0)), 2);
        draft.plan.looped = true;
        assert_eq!(insert_index(&draft, Vec2::new(60.0, 45.0)), 3);
    }

    /// The barrier tool on the RING: a click beside a found barrier puts one like it (on
    /// the road, across it, facing away from the route, as wide); Delete on a found one
    /// takes it away (the route found again leaves it out), undo puts it back; a placed
    /// one turns and widens with the wheel (one undo step each) and goes with Delete.
    #[test]
    fn barriers_are_placed_and_taken_away() {
        let terrain = Terrain::baked();
        let roads = crate::events::routes::Roads::new(&terrain);
        let ring = crate::events::parse(crate::events::tests::RING).unwrap();
        let ring = &ring[0].routes[0];
        let mut draft = Draft {
            plan: Plan {
                looped: ring.looped,
                grid: ring.grid.clone(),
                checkpoints: ring.checkpoints.clone(),
                ..default()
            },
            ..default()
        };
        let resolve = |draft: &mut Draft| {
            let mut route = draft.route();
            crate::events::resolve_route(&roads, &mut route).unwrap();
            draft.route = route;
        };
        resolve(&mut draft);
        let first = found(&draft.route)[0];
        // A click on the road a metre aside of it.
        let click = first.at + first.out.perp() * 1.0 + first.out * 0.5;
        let placed = barrier_at(&terrain, &draft.route, click).expect("on a road");
        assert!(placed.at.distance(first.at) < 1.0, "{placed:?} {first:?}");
        assert!(placed.out.dot(first.out) > 0.9, "{placed:?} {first:?}");
        assert!(
            (placed.width - first.width).abs() < 0.6,
            "{placed:?} {first:?}"
        );
        assert!(barrier_at(&terrain, &draft.route, Vec2::new(-1e4, -1e4)).is_none());
        // Taken away.
        let n = draft.route.barriers.len();
        remove(&mut draft, Target::Found(0));
        assert_eq!(draft.plan.open, [first.at]);
        resolve(&mut draft);
        assert!(!draft.route.barriers.contains(&first));
        assert_eq!(draft.route.barriers.len(), n - 1);
        draft.undo();
        assert!(draft.plan.open.is_empty());
        // Placed, turned, widened, removed.
        draft.change(|plan| plan.placed.push(placed));
        let selected = Selected(Some(Target::Placed(0)));
        let heading = GridSpot::heading_of(placed.out).round();
        for _ in 0..3 {
            wheel(&mut draft, &selected, 1.0, true);
        }
        let turned = GridSpot::heading_of(draft.plan.placed[0].out);
        let off = (turned - heading - 3.0 + 180.0).rem_euclid(360.0) - 180.0;
        assert!(off.abs() < 0.01, "{turned}");
        for _ in 0..2 {
            wheel(&mut draft, &selected, -1.0, false);
        }
        assert_eq!(draft.plan.placed[0].width, placed.width - 1.0);
        draft.undo();
        assert_eq!(draft.plan.placed[0].width, placed.width);
        resolve(&mut draft);
        assert_eq!(draft.route.barriers.len(), n + 1);
        remove(&mut draft, Target::Placed(0));
        assert!(draft.plan.placed.is_empty());
    }

    #[test]
    fn turning_and_dragging_are_one_step_each() {
        let mut draft = Draft::default();
        draft.change(|plan| plan.checkpoints.push(Vec2::ZERO));
        let before = draft.plan.clone();
        draft.plan.checkpoints[0] = Vec2::ONE;
        draft.touch();
        draft.plan.checkpoints[0] = Vec2::splat(2.0);
        draft.touch();
        draft.commit(before);
        draft.undo();
        assert_eq!(draft.plan.checkpoints, [Vec2::ZERO]);
        draft.redo();
        assert_eq!(draft.plan.checkpoints, [Vec2::splat(2.0)]);
        // Wheel notches on one spot merge.
        draft.change(|plan| {
            plan.grid.push(GridSpot {
                at: Vec2::ZERO,
                heading: 0.0,
            })
        });
        for _ in 0..5 {
            draft.change_merged((0, 0), |plan| plan.grid[0].heading += 1.0);
        }
        assert_eq!(draft.plan.grid[0].heading, 5.0);
        draft.undo();
        assert_eq!(draft.plan.grid[0].heading, 0.0);
    }
}
