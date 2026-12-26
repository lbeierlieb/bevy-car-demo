//! Pacing the finished frames (native only): with a frame rate limit, a frame is handed to
//! the GPU a fixed while after the limiter let it go (`graphics::limit_frame_rate`), not
//! whenever it happens to be ready. The limiter releases the frames evenly, but what is
//! worked out for each takes longer or shorter, so without this they reach the screen
//! unevenly, which a display that follows the game (FreeSync) shows as it is.
//!
//! The wait (`pace`) is on the render thread, before the frame's commands are submitted
//! rather than just before it's presented: the GPU's work comes after the submission, so
//! a frame submitted on time is also finished on time. The limiter's own wait stays before
//! the input is read; this one only makes up for what varies after it.
//!
//! How long after its release a frame is due (`Pacer::delay`) follows the frames
//! themselves: as late as nearly all of the last `WINDOW` were ready (`READY_SHARE`), but at
//! most `MOST_LATER` after the middle one, so that is the most a usual frame is held back
//! and a few late ones don't hold up all the others. It moves there slowly (`FOLLOW`), as a
//! jump would be an uneven frame itself. Every frame is measured from its own place in the
//! limiter's grid, so errors don't add up, and after a slow frame the next one is simply on
//! time again.
//!
//! Nothing is held back without a limit, while the game can't reach it (most frames come to
//! the limiter late: `Pacer::spare`), or where the render thread would be late for the next
//! frame (`Ready::left`).

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::render::renderer::{RenderGraph, RenderGraphSystems};
use bevy::render::{Extract, ExtractSchedule, RenderApp};

/// How many of the last frames say when one is ready (a second at 120 a second).
const WINDOW: usize = 120;
/// The fewest of them that do.
const FEWEST: usize = 30;
/// The share of those frames that are ready by the time a frame is due.
const READY_SHARE: f32 = 0.95;
/// A frame is due at most this long after the middle one is ready (s).
const MOST_LATER: f32 = 0.001;
/// The longest a single frame is held back (s): one ready early, or while `Pacer::delay`
/// still follows frames that have become quicker.
const MOST_WAIT: f32 = 0.002;
/// How much of the way to where it should be the delay goes each frame.
const FOLLOW: f32 = 0.05;
/// Kept free before the render thread is needed for the next frame (s).
const MARGIN: f32 = 0.0005;

/// A frame's place in the limiter's grid (the limiter writes it; none without a limit).
#[derive(Resource, Clone, Copy, Default)]
pub struct Released(pub Option<Slot>);

#[derive(Clone, Copy)]
pub struct Slot {
    /// When the frame was due to start.
    pub due: Instant,
    pub interval: Duration,
    /// Whether the limiter held it until then (else it came late).
    pub held: bool,
}

pub struct PacingPlugin;

impl Plugin for PacingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Released>();
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<Paced>()
            .add_systems(ExtractSchedule, take_slot)
            .add_systems(
                RenderGraph,
                (
                    pace.after(RenderGraphSystems::Render)
                        .before(RenderGraphSystems::Submit),
                    submitted.in_set(RenderGraphSystems::Finish),
                ),
            );
    }
}

/// The render world's: the frame being drawn, and the pacer.
#[derive(Resource, Default)]
struct Paced {
    slot: Option<Slot>,
    /// When the render thread took the frame over.
    began: Option<Instant>,
    /// When its commands began to be submitted, and how long that took the last time (s).
    submitting: Option<Instant>,
    submission: f32,
    pacer: Pacer,
}

fn take_slot(released: Extract<Res<Released>>, mut paced: ResMut<Paced>) {
    paced.slot = released.0;
    paced.began = Some(Instant::now());
}

/// Holds a frame that's ready early until it's due. (Exclusive, so it's the render thread
/// that sleeps and not one of the threads the main world's systems run on.)
fn pace(world: &mut World) {
    let paced = &mut *world.resource_mut::<Paced>();
    let now = Instant::now();
    if let (Some(slot), Some(began)) = (paced.slot, paced.began) {
        let taken = now.saturating_duration_since(began).as_secs_f32();
        let wait = paced.pacer.wait(Ready {
            after: now.saturating_duration_since(slot.due).as_secs_f32(),
            held: slot.held,
            left: slot.interval.as_secs_f32() - taken - paced.submission - MARGIN,
        });
        if wait > 0.0 {
            let _span = crate::profile_span!("frame held back");
            std::thread::sleep(Duration::from_secs_f32(wait));
        }
    } else {
        paced.pacer = Pacer::default();
    }
    paced.submitting = Some(Instant::now());
}

fn submitted(mut paced: ResMut<Paced>) {
    if let Some(since) = paced.submitting.take() {
        paced.submission = since.elapsed().as_secs_f32();
    }
}

/// A frame ready to be submitted.
#[derive(Clone, Copy)]
struct Ready {
    /// How long after its place in the grid (s).
    after: f32,
    /// `Slot::held`.
    held: bool,
    /// How long the render thread can wait and still be done for the next frame (s; under 0:
    /// it can't).
    left: f32,
}

/// Says how long each frame is held back.
struct Pacer {
    /// How long after their place in the grid the last frames were ready (s; those the
    /// limiter held: the others started late), round and round.
    ready: [f32; WINDOW],
    count: usize,
    /// About what share of the last frames the limiter held.
    spare: f32,
    /// How long after its place in the grid a frame is due (s; none yet).
    delay: Option<f32>,
}

impl Default for Pacer {
    fn default() -> Self {
        Self {
            ready: [0.0; WINDOW],
            count: 0,
            spare: 0.0,
            delay: None,
        }
    }
}

impl Pacer {
    /// How long to hold back this frame (s).
    fn wait(&mut self, frame: Ready) -> f32 {
        let held = if frame.held { 1.0 } else { 0.0 };
        self.spare += (held - self.spare) * FOLLOW;
        if frame.held {
            self.ready[self.count % WINDOW] = frame.after;
            self.count += 1;
        }
        let count = self.count.min(WINDOW);
        if count < FEWEST {
            return 0.0;
        }
        let mut sorted = self.ready;
        let sorted = &mut sorted[..count];
        sorted.sort_unstable_by(f32::total_cmp);
        let nearly_all = sorted[((count - 1) as f32 * READY_SHARE) as usize];
        let goal = nearly_all.min(sorted[count / 2] + MOST_LATER);
        let delay = self.delay.map_or(goal, |was| was + (goal - was) * FOLLOW);
        self.delay = Some(delay);
        if self.spare < 0.5 {
            return 0.0;
        }
        (delay - frame.after)
            .min(MOST_WAIT)
            .min(frame.left)
            .max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTERVAL: f32 = 1.0 / 120.0;

    /// Something between 0 and 1 that looks random.
    fn noise(i: usize) -> f32 {
        (i as f32 * 0.618_034 + (i * i % 17) as f32 * 0.31).fract()
    }

    /// Runs frames ready `after(i)` after their release through a pacer: when each was
    /// submitted after its release, and how long it waited (s).
    fn run(frames: usize, after: impl Fn(usize) -> f32) -> Vec<(f32, f32)> {
        let mut pacer = Pacer::default();
        (0..frames)
            .map(|i| {
                let after = after(i);
                let wait = pacer.wait(Ready {
                    after,
                    held: true,
                    left: INTERVAL,
                });
                (after + wait, wait)
            })
            .collect()
    }

    /// The longest difference between two frames' intervals and the limit's (s).
    fn unevenness(submitted: &[(f32, f32)]) -> f32 {
        (submitted.windows(2)).fold(0.0, |most, w| f32::max(most, (w[1].0 - w[0].0).abs()))
    }

    /// Frames ready up to 0.9 ms apart go out evenly, each held back no more than that.
    #[test]
    fn varying_frames_go_out_evenly() {
        let after = |i| 0.0095 + 0.0009 * noise(i);
        let run = run(1000, after);
        assert!(unevenness(&run[..FEWEST]) > 0.0005, "the frames do vary");
        assert!(
            unevenness(&run[200..]) < 0.0001,
            "{}",
            unevenness(&run[200..])
        );
        let waits = run[200..].iter().map(|r| r.1);
        assert!(waits.clone().fold(0.0, f32::max) <= 0.0009);
        assert!(waits.sum::<f32>() / 800.0 < 0.0006);
    }

    /// Steady frames wait for nothing; ones that vary a lot aren't all held back for the
    /// slowest.
    #[test]
    fn a_frame_waits_no_longer_than_it_varies() {
        assert!(run(500, |_| 0.008).iter().all(|r| r.1 < 1e-6));
        // Every tenth 4 ms late.
        let spiky = run(500, |i| 0.008 + if i % 10 == 0 { 0.004 } else { 0.0 });
        assert!(spiky.iter().all(|r| r.1 <= MOST_LATER + 1e-6));
    }

    /// A slow frame goes out at once and the next is on time: nothing adds up.
    #[test]
    fn a_slow_frame_changes_nothing_after_it() {
        let after = |i| 0.0095 + 0.0009 * noise(i);
        let usual = run(600, after);
        let slow = run(600, |i| if i == 400 { 0.020 } else { after(i) });
        assert_eq!(slow[400].1, 0.0);
        for i in 401..600 {
            assert!((slow[i].0 - usual[i].0).abs() < 0.0001, "{i}");
        }
    }

    /// The delay goes to a new level little by little, never a frame held back longer than
    /// `MOST_WAIT`.
    #[test]
    fn a_change_of_scene_is_followed_smoothly() {
        let run = run(1500, |i| {
            let level = if (500..1000).contains(&i) {
                0.012
            } else {
                0.009
            };
            level + 0.0005 * noise(i)
        });
        assert!(run.iter().all(|r| r.1 <= MOST_WAIT + 1e-6));
        // Settled at each level: even again.
        for part in [300..500, 800..1000, 1300..1500] {
            assert!(unevenness(&run[part.clone()]) < 0.0001, "{part:?}");
        }
    }

    /// Nothing is held back while most frames come late to the limiter, nor longer than the
    /// render thread has left.
    #[test]
    fn nothing_waits_without_time_to_spare() {
        let mut pacer = Pacer::default();
        let waited = |pacer: &mut Pacer, i, held, left| {
            let after = 0.0095 + 0.0009 * noise(i);
            pacer.wait(Ready { after, held, left })
        };
        for i in 0..200 {
            waited(&mut pacer, i, true, INTERVAL);
        }
        assert!((200..300).all(|i| waited(&mut pacer, i, true, 0.0002) <= 0.0002));
        assert!((300..400).all(|i| waited(&mut pacer, i, true, -0.003) == 0.0));
        for i in 400..430 {
            waited(&mut pacer, i, false, INTERVAL);
        }
        assert!((430..600).all(|i| waited(&mut pacer, i, false, INTERVAL) == 0.0));
    }
}
