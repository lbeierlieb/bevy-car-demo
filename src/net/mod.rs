//! Multiplayer: a server simulates every car (each player's from the inputs their game
//! sends, and its traffic) and sends the states to the players near them; a player's game
//! predicts its own car and shows the others as remote cars (see `client`), and has no
//! traffic of its own (see "Server authority" and "Multiplayer" in the notes).
//! `ServerPlugin` and `ClientPlugin` do nothing until there's a `Server` or a
//! `Connection` resource.

pub mod accounts;
#[cfg(any(test, server))]
pub mod bakes;
pub mod client;
pub mod daytime;
pub mod drafting;
#[cfg(any(test, server))]
pub mod follow;
pub mod following;
#[cfg(any(test, server))]
pub mod laying;
pub mod link;
#[cfg(any(test, server))]
pub mod logging;
pub mod map_file;
pub mod map_stream;
pub mod predict;
pub mod protocol;
#[cfg(not(target_arch = "wasm32"))]
pub mod quic;
#[cfg(any(test, server))]
pub mod server;
#[cfg(any(test, server))]
pub mod shadow;
#[cfg(any(test, server))]
pub mod spots;
#[cfg(any(test, server))]
pub mod stash;
#[cfg(any(test, server))]
pub mod trading;
#[cfg(any(test, server))]
pub mod travel;
#[cfg(any(test, server))]
pub mod trials;
#[cfg(target_arch = "wasm32")]
pub mod web;
pub mod wire;
#[cfg(test)]
mod wire_bytes;

pub use client::{ChatLine, ClientPlugin, Connection, GhostPlayers, Status, WantsGhost};
#[cfg(any(test, server))]
pub use server::{MapPlayers, Presence, Server, ServerPlugin};

use bevy::ecs::resource::Resource;
use bevy::ecs::system::Res;
use bevy::time::{Fixed, Real, Time, TimeUpdateStrategy};

/// The UDP port servers listen on unless told otherwise.
pub const PORT: u16 = 4433;

/// The WebTransport address of a server given as `host`, `host:port` or a whole
/// `https://` address.
pub fn url(address: &str) -> String {
    let address = address.trim().trim_end_matches('/');
    let host = address.strip_prefix("https://").unwrap_or(address);
    // A port after the host (an IPv6 address is in brackets).
    let has_port = host.rsplit_once(':').is_some_and(|(before, port)| {
        !before.ends_with(':')
            && port.parse::<u16>().is_ok()
            && (!before.contains(':') || before.ends_with(']'))
    });
    if has_port {
        format!("https://{host}")
    } else {
        format!("https://{host}:{PORT}")
    }
}

/// Starts joining the server at `address` (see `url`); the link is there at once and
/// says what went wrong if it fails. Natively, `CAR_SIM_INSECURE=1` accepts any
/// certificate (a development server's throwaway one).
pub fn connect(address: &str) -> Box<dyn link::Link> {
    let url = url(address);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let verify = std::env::var_os("CAR_SIM_INSECURE").is_none();
        Box::new(quic::connect(&url, verify))
    }
    #[cfg(target_arch = "wasm32")]
    {
        Box::new(web::connect(&url))
    }
}

/// The app a server runs, 60 updates a second: the world with its traffic (`cars` around
/// each player) and `server` taking players. With `log`, it logs (the dedicated server;
/// in a game the game logs already).
#[cfg(any(test, server))]
pub fn server_app(
    server: Server,
    terrain: crate::terrain::Terrain,
    catalogue: crate::catalogue::Shared,
    cars: usize,
    log: bool,
) -> bevy::app::App {
    use bevy::app::ScheduleRunnerPlugin;
    use bevy::prelude::*;
    let mut app = App::new();
    app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(
        std::time::Duration::from_secs_f64(1.0 / 60.0),
    )));
    if log {
        app.add_plugins(bevy::log::LogPlugin::default());
    }
    // The map goes in first, so `TerrainPlugin` doesn't put in an empty one.
    app.insert_resource(terrain)
        .insert_resource(crate::catalogue::Current(catalogue))
        .add_plugins((
            crate::WorldPlugin,
            crate::traffic::TrafficPlugin,
            ServerPlugin,
        ))
        .insert_resource(server)
        .insert_resource(crate::traffic::Traffic { cars, ..default() });
    app
}

/// Runs a server's app on this thread until it exits.
#[cfg(any(test, server))]
pub fn run_server(mut app: bevy::app::App) -> bevy::app::AppExit {
    // One thread for the systems: there's little to do in each, and handing it to the
    // task pool's threads every frame cost more than the work (an idle server: 2.3 % of a
    // core, 0.6 % so; with traffic 5.5 %, 3.1 %); the VPS it runs on has one core anyway.
    for (_, schedule) in app
        .world_mut()
        .resource_mut::<bevy::ecs::schedule::Schedules>()
        .iter_mut()
    {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    }
    app.run()
}

/// The longest message either side takes off the stream (bytes); a longer one ends the
/// connection. The catalogue is the longest there is, so it's held to this as it's loaded
/// (`catalogue::load`).
pub const MAX_MESSAGE: usize = 1 << 20;

/// How often the server sends the cars' states to the players (per second, at the most:
/// `RATES` by distance).
pub const SEND_RATE: f64 = 30.0;
/// How far other players' cars are seen (m).
pub const NEAR: f32 = 600.0;
/// How often a car's state is passed on to a player within each distance of it (m, per
/// second); the last one reaches to `NEAR`.
pub const RATES: [(f32, f64); 3] = [(150.0, 30.0), (350.0, 10.0), (NEAR, 3.0)];

/// The time on our clock (s) that a car's state, as the last simulation step left it, is
/// from: the step's end, not now (now is up to a step later, unevenly from frame to
/// frame, which would make a steadily moving car seem to jerk).
pub fn stamp(real: &Time<Real>, fixed: &Time<Fixed>) -> f64 {
    real.elapsed_secs_f64() - fixed.overstep().as_secs_f64()
}

/// How long a frame had been going when it read something (s), for time stepped by hand:
/// a test's stand-in for the machine's clock, which `Arrival` reads otherwise.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct FrameAge(pub f64);

/// How far step `a` is after step `b` (negative: before), the counters wrapping.
pub fn steps_after(a: u32, b: u32) -> i32 {
    a.wrapping_sub(b) as i32
}

/// Now on `Time<Real>`'s timeline (s): the frame's start (for timing arrivals, `Arrival`).
fn now(time: &Time<Real>) -> f64 {
    time.elapsed_secs_f64()
}

/// Our clock as it is at the moment of asking (s on `Time<Real>`'s timeline), not the
/// frame's start: what anything arriving is timed by when that feeds a clock offset.
/// `Time<Real>` can be far behind the moment: it's when the frame began, and with
/// pipelined rendering (native) when the render world last finished, which ran beside
/// the main world's frame before: a long frame (a race's start) leaves the next frame's
/// `Time<Real>` that much behind, and states the server stamped meanwhile looked as if
/// they'd come over impossibly quickly. Time stepped by hand (a test's) has no moment
/// but the frame's start, plus a `FrameAge` if the test put one in.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Arrival<'w> {
    real: Res<'w, Time<Real>>,
    strategy: Res<'w, TimeUpdateStrategy>,
    age: Option<Res<'w, FrameAge>>,
}

impl Arrival<'_> {
    /// Now, on `Time<Real>`'s timeline (s).
    pub fn now(&self) -> f64 {
        let frame = self.real.elapsed_secs_f64();
        let into = match *self.strategy {
            TimeUpdateStrategy::Automatic => self.real.last_update().map_or(0.0, |at| {
                bevy::platform::time::Instant::now()
                    .saturating_duration_since(at)
                    .as_secs_f64()
            }),
            _ => self.age.as_ref().map_or(0.0, |age| age.0),
        };
        frame + into
    }
}

/// How fast the clock offset may rise (s per s): enough to follow a sender whose clock
/// runs slow (a few hundred parts per million at most) and a route that got slower for
/// good (20 ms in 4 s), slow enough that it stays near the quickest delivery however many
/// states come in.
const RISE: f64 = 0.005;
/// Our clock less a sender's, as low as it's been seen (the clocks' difference plus the
/// quickest a state came over), rising at most `RISE` per second towards later samples,
/// so a slower route or a slow clock is followed. By time, not per sample: how many
/// states come in (the traffic's share one clock) mustn't lift it off the quickest
/// delivery, or cars would be predicted to a time before their latest state.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ClockOffset(Option<(f64, f64)>);

impl ClockOffset {
    /// Takes in a state stamped `then` (their clock) arriving `now` (ours).
    pub(crate) fn heard(&mut self, then: f64, now: f64) {
        let sample = now - then;
        let offset = match self.0 {
            Some((offset, at)) if sample > offset => (offset + RISE * (now - at)).min(sample),
            _ => sample,
        };
        self.0 = Some((offset, now));
    }

    /// The time on their clock that it is `now` on ours, as quickly as states come.
    pub(crate) fn their(&self, now: f64) -> Option<f64> {
        self.0.map(|(offset, _)| now - offset)
    }

    /// The time on our clock that it was `then` on theirs (as quickly as states come).
    pub(crate) fn ours(&self, then: f64) -> Option<f64> {
        self.0.map(|(offset, _)| then + offset)
    }
}

#[cfg(test)]
mod tests;
