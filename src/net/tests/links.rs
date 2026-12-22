//! Bad links (late, flaky, bursty) and other cars watched over them.

use super::*;
use crate::maths;

/// A link that hands over what came in with the datagrams first (states and traffic
/// overtaking the stream, as they may on the internet).
struct Overtaking {
    link: link::Loopback,
    held: std::collections::VecDeque<Vec<u8>>,
}

impl link::Link for Overtaking {
    fn send(&mut self, reliable: bool, message: Vec<u8>) {
        self.link.send(reliable, message);
    }
    fn receive(&mut self) -> Option<Vec<u8>> {
        while let Some(message) = self.link.receive() {
            self.held.push_back(message);
        }
        let datagram = self.held.iter().position(|m| {
            let catalogue = crate::catalogue::builtin();
            let message = wire::decode_with::<protocol::ToClient>(m, Some(&catalogue));
            message.is_some_and(|m| !m.reliable())
        });
        match datagram {
            Some(i) => self.held.remove(i),
            None => self.held.pop_front(),
        }
    }
    fn is_open(&self) -> bool {
        self.link.is_open()
    }
    fn close(&mut self) {
        self.link.close();
    }
}

/// A car's first state arriving before its looks: the car still gets them, and its
/// name.
#[test]
fn a_state_overtaking_the_looks_still_shows_the_car() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    let link = Overtaking {
        link: listener.connect(),
        held: Default::default(),
    };
    let mut ben = app();
    let terrain = Terrain::flat();
    let car = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 30.0, 0.0, 0.0);
    ben.add_systems(Update, crate::looks::show_cars)
        .add_plugins((ClientPlugin, crate::sim::SimPlugin, crate::car::CarPlugin))
        .init_resource::<crate::input::WheelInput>()
        .insert_resource(Placing::at(Vec2::new(30.0, 0.0), 0.0))
        .insert_resource(Connection::new(link, "Ben", &terrain));
    ben.world_mut().spawn((
        Transform::default(),
        Looks::of(&car.setup),
        Motion::of(&car),
        car,
    ));
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    let seen = remote(&mut ben);
    assert_eq!(seen.len(), 1);
    assert!(seen[0].2.is_some(), "Anna's car has its looks");
    assert_eq!(seen[0].3.as_deref(), Some("Anna"));
}

/// A way to the server over bad wifi: `delay` frames each way, every `every` frames
/// a stall of `stall` frames in which nothing gets through (reliable messages come
/// after it, datagrams sent in it are lost), and one datagram in `drop` lost anyway.
struct Flaky {
    link: link::Loopback,
    delay: usize,
    every: usize,
    stall: usize,
    drop: usize,
    frame: usize,
    count: usize,
    incoming: std::collections::VecDeque<(usize, Vec<u8>)>,
    outgoing: std::collections::VecDeque<(usize, bool, Vec<u8>)>,
}

impl Flaky {
    fn new(link: link::Loopback) -> Self {
        Self {
            link,
            delay: 3,
            every: 240,
            stall: 90,
            drop: 5,
            frame: 0,
            count: 0,
            incoming: default(),
            outgoing: default(),
        }
    }

    fn stalled(&self, frame: usize) -> bool {
        frame % self.every >= self.every - self.stall
    }

    /// Whether a message sent now is lost.
    fn lost(&mut self, reliable: bool) -> bool {
        self.count += 1;
        !reliable && (self.stalled(self.frame) || self.count.is_multiple_of(self.drop))
    }
}

impl link::Link for Flaky {
    fn send(&mut self, reliable: bool, message: Vec<u8>) {
        if !self.lost(reliable) {
            self.outgoing.push_back((self.frame, reliable, message));
        }
    }

    fn receive(&mut self) -> Option<Vec<u8>> {
        let (frame, delay, open) = (self.frame, self.delay, !self.stalled(self.frame));
        let due = move |sent: usize| open && sent + delay <= frame;
        while self.outgoing.front().is_some_and(|(sent, ..)| due(*sent)) {
            let (_, reliable, message) = self.outgoing.pop_front().unwrap();
            self.link.send(reliable, message);
        }
        while let Some(message) = self.link.receive() {
            let reliable = crate::net::wire::decode::<crate::net::protocol::ToClient>(&message)
                .is_none_or(|message| message.reliable());
            if !self.lost(reliable) {
                self.incoming.push_back((frame, message));
            }
        }
        if self.incoming.front().is_some_and(|(came, _)| due(*came)) {
            return self.incoming.pop_front().map(|(_, message)| message);
        }
        self.frame += 1;
        None
    }

    fn is_open(&self) -> bool {
        self.link.is_open()
    }

    fn close(&mut self) {
        self.link.close();
    }
}

/// Over bad wifi (stalls of 1.5 s every 4 s, a datagram in 5 lost, 50 ms each way),
/// coasting on the fuel cut now and then, the server's states of Anna's car are taken
/// up (a state on the fuel cut didn't load once, and the game ignored the server's word
/// from then on; found by the user, playing over wifi).
#[test]
fn over_bad_wifi_the_server_keeps_correcting_our_car() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver_over(Flaky::new(listener.connect()), "Anna", Vec2::ZERO);
    run(&mut [&mut server, &mut anna], 120);
    let (mut corrected, mut coasted) = (0, false);
    for frame in 0..2400 {
        let t = frame as f32 * FRAME as f32;
        let mut wheel = anna.world_mut().resource_mut::<crate::input::WheelInput>();
        wheel.throttle = Some((0.2 + 0.8 * maths::sin(t * 0.8)).max(0.0));
        wheel.steer = Some(0.4 * maths::sin(t * 0.5));
        run(&mut [&mut server, &mut anna], 1);
        coasted |= car(&mut anna)
            .drivetrain
            .engine
            .exhaust_lambda
            .is_infinite();
        let prediction = anna.world().resource::<crate::net::predict::Prediction>();
        corrected = corrected.max(prediction.corrections().0);
    }
    assert!(coasted, "never on the fuel cut");
    assert!(corrected > 5, "corrected {corrected} times");
}

/// A way to the server over wifi saving power: what's sent waits for the next of the
/// radio's wake-ups, which come 1 to 20 frames apart (17 to 330 ms), each way; nothing
/// is lost.
struct Bursty {
    link: link::Loopback,
    frame: usize,
    /// The frames the radio wakes up in, each way, and the next of each.
    wakes: [usize; 2],
    turn: [usize; 2],
    incoming: std::collections::VecDeque<Vec<u8>>,
    outgoing: std::collections::VecDeque<(bool, Vec<u8>)>,
}

/// Frames between the radio's wake-ups, in turn.
const WAKES: [usize; 12] = [3, 18, 6, 12, 1, 20, 9, 15, 4, 7, 19, 2];

impl Bursty {
    fn new(link: link::Loopback) -> Self {
        Self {
            link,
            frame: 0,
            wakes: [WAKES[0], WAKES[5]],
            turn: [0, 5],
            incoming: default(),
            outgoing: default(),
        }
    }

    /// Whether the radio's awake this frame for way `i` (0 out, 1 in).
    fn awake(&mut self, i: usize) -> bool {
        if self.frame < self.wakes[i] {
            return false;
        }
        self.turn[i] = (self.turn[i] + 1) % WAKES.len();
        self.wakes[i] = self.frame + WAKES[self.turn[i]];
        true
    }
}

impl link::Link for Bursty {
    fn send(&mut self, reliable: bool, message: Vec<u8>) {
        self.outgoing.push_back((reliable, message));
    }

    fn receive(&mut self) -> Option<Vec<u8>> {
        if let Some(message) = self.incoming.pop_front() {
            return Some(message);
        }
        if self.awake(0) {
            for (reliable, message) in std::mem::take(&mut self.outgoing) {
                self.link.send(reliable, message);
            }
        }
        if self.awake(1) {
            while let Some(message) = self.link.receive() {
                self.incoming.push_back(message);
            }
        }
        self.frame += 1;
        self.incoming.pop_front()
    }

    fn is_open(&self) -> bool {
        self.link.is_open()
    }

    fn close(&mut self) {
        self.link.close();
    }
}

/// Over wifi that delivers in bursts up to a third of a second apart (as the user's
/// friend's did: 70 % of their steps driven without their input, the offset moved
/// every second), the server soon waits long enough for the inputs, and keeps doing
/// so.
#[test]
fn over_bursty_wifi_the_server_waits_for_the_inputs() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver_over(Bursty::new(listener.connect()), "Anna", Vec2::ZERO);
    anna.world_mut()
        .resource_mut::<crate::input::WheelInput>()
        .throttle = Some(0.4);
    run(&mut [&mut server, &mut anna], 600);
    let timing = |server: &mut App| {
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        peers.single(server.world()).unwrap().shadow.timing()
    };
    let (mut steps, mut guessed, mut moved) = (0, 0, 0);
    let mut last = timing(&mut server);
    for _ in 0..1800 {
        run(&mut [&mut server, &mut anna], 1);
        let now = timing(&mut server);
        if now.0 < last.0 {
            // (Logged and begun afresh.)
            last = (0, 0, 0);
        }
        steps += now.0 - last.0;
        guessed += now.1 - last.1;
        moved += now.2 - last.2;
        last = now;
    }
    println!("{guessed} of {steps} steps guessed, the offset moved {moved} times");
    assert!(steps > 3000, "{steps} steps");
    assert!(guessed * 100 < steps, "{guessed} of {steps} steps guessed");
    assert!(moved <= 3, "the offset moved {moved} times");
}

/// Runs `players` for `frames` frames while the server doesn't, then the server once over
/// all that time: a server frame that took that long (its thread busy, wherever in the
/// frame: time is stepped by hand), the players' messages waiting for it meanwhile.
fn stall_server(server: &mut App, players: &mut [&mut App], frames: usize) {
    run(players, frames);
    let long = Duration::from_secs_f64(frames as f64 * FRAME);
    server.insert_resource(TimeUpdateStrategy::ManualDuration(long));
    run(&mut [&mut *server], 1);
    let frame = Duration::from_secs_f64(FRAME);
    server.insert_resource(TimeUpdateStrategy::ManualDuration(frame));
}

/// The server's thread stalling (for half a second, then 1.6 s: on the game's own
/// server, which it once had, the user's car was pulled back 21 m after a stall) costs no step and moves no offset: the
/// server catches up, driving every step with the input that came for it, so our car,
/// driving at 25 m/s and steering, isn't corrected.
#[test]
fn a_server_that_stalled_catches_up_with_our_inputs() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver(&listener, "Anna");
    run(&mut [&mut server, &mut anna], 120);
    teleport(&mut anna, |car| {
        let engine = car.setup.engine.clone();
        car.drivetrain.shift_to(&engine, 4);
        car.body.velocity = car.body.rotation * Vec3::NEG_Z * 25.0;
    });
    run(&mut [&mut server, &mut anna], 60);
    let tick = |server: &App| server.world().resource::<shadow::Tick>().0;
    let timing = |server: &mut App| {
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        peers.single(server.world()).unwrap().shadow.timing()
    };
    let first = tick(&server);
    let (mut guessed, mut moved, mut farthest) = (0, 0, 0.0f32);
    let mut last = timing(&mut server);
    let mut frame = 0;
    while frame < 600 {
        let t = frame as f32 * FRAME as f32;
        let mut wheel = anna.world_mut().resource_mut::<crate::input::WheelInput>();
        wheel.throttle = Some(0.5);
        wheel.steer = Some(0.15 * maths::sin(t * 0.7));
        // (The server's report is begun afresh every 10 s, at a frame of its own here.)
        frame += match frame {
            60 => {
                stall_server(&mut server, &mut [&mut anna], 30);
                30
            }
            200 => {
                stall_server(&mut server, &mut [&mut anna], 96);
                96
            }
            _ => {
                run(&mut [&mut server, &mut anna], 1);
                1
            }
        };
        let now = timing(&mut server);
        if now.0 < last.0 {
            last = (0, 0, 0);
        }
        guessed += now.1 - last.1;
        moved += now.2 - last.2;
        last = now;
        let prediction = anna.world().resource::<crate::net::predict::Prediction>();
        farthest = farthest.max(prediction.farthest());
    }
    let steps = tick(&server).wrapping_sub(first);
    let speed = car(&mut anna).body.velocity.length();
    println!(
        "{steps} server steps in 10 s, {guessed} guessed, the offset moved {moved} times, \
         corrected up to {farthest:.3} m (at {speed:.0} m/s)"
    );
    assert!(speed > 15.0, "at {speed} m/s");
    assert!(
        (1198..=1202).contains(&steps),
        "{steps} server steps in 10 s"
    );
    assert_eq!(guessed, 0, "steps guessed");
    assert!(moved <= 1, "the offset moved {moved} times");
    assert!(farthest < 0.05, "corrected by {farthest} m");
}

/// A way to the server that takes as many frames each way as the test says at the time
/// (`delay`, shared with it).
struct Quickening {
    link: link::Loopback,
    delay: Arc<std::sync::atomic::AtomicUsize>,
    frame: usize,
    incoming: std::collections::VecDeque<(usize, Vec<u8>)>,
    outgoing: std::collections::VecDeque<(usize, bool, Vec<u8>)>,
}

impl link::Link for Quickening {
    fn send(&mut self, reliable: bool, message: Vec<u8>) {
        self.outgoing.push_back((self.frame, reliable, message));
    }

    fn receive(&mut self) -> Option<Vec<u8>> {
        let delay = self.delay.load(std::sync::atomic::Ordering::Relaxed);
        let due = |sent: usize| sent + delay <= self.frame;
        while self.outgoing.front().is_some_and(|(sent, ..)| due(*sent)) {
            let (_, reliable, message) = self.outgoing.pop_front().unwrap();
            self.link.send(reliable, message);
        }
        while let Some(message) = self.link.receive() {
            self.incoming.push_back((self.frame, message));
        }
        if self.incoming.front().is_some_and(|(came, _)| due(*came)) {
            return self.incoming.pop_front().map(|(_, message)| message);
        }
        self.frame += 1;
        None
    }

    fn is_open(&self) -> bool {
        self.link.is_open()
    }

    fn close(&mut self) {
        self.link.close();
    }
}

/// A way that got quicker (250 ms each way, then 17 ms): the inputs come early, and the
/// server drives the steps its offset moves on past rather than skipping them, so our
/// car, driving at 25 m/s, isn't pulled back (it was, by a metre or more each time).
#[test]
fn a_way_getting_quicker_moves_the_offset_without_pulling_our_car_back() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let delay = Arc::new(std::sync::atomic::AtomicUsize::new(15));
    let link = Quickening {
        link: listener.connect(),
        delay: delay.clone(),
        frame: 0,
        incoming: default(),
        outgoing: default(),
    };
    let mut anna = driver_over(link, "Anna", Vec2::ZERO);
    run(&mut [&mut server, &mut anna], 240);
    teleport(&mut anna, |car| {
        let engine = car.setup.engine.clone();
        car.drivetrain.shift_to(&engine, 4);
        car.body.velocity = car.body.rotation * Vec3::NEG_Z * 25.0;
    });
    run(&mut [&mut server, &mut anna], 120);
    delay.store(1, std::sync::atomic::Ordering::Relaxed);
    let timing = |server: &mut App| {
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        peers.single(server.world()).unwrap().shadow.timing()
    };
    let (mut guessed, mut moved, mut farthest) = (0, 0, 0.0f32);
    let mut last = timing(&mut server);
    for frame in 0..480 {
        let t = frame as f32 * FRAME as f32;
        let mut wheel = anna.world_mut().resource_mut::<crate::input::WheelInput>();
        wheel.throttle = Some(0.5);
        wheel.steer = Some(0.15 * maths::sin(t * 0.7));
        run(&mut [&mut server, &mut anna], 1);
        let now = timing(&mut server);
        if now.0 < last.0 {
            last = (0, 0, 0);
        }
        guessed += now.1 - last.1;
        moved += now.2 - last.2;
        last = now;
        let prediction = anna.world().resource::<crate::net::predict::Prediction>();
        farthest = farthest.max(prediction.farthest());
    }
    println!("{guessed} guessed, the offset moved {moved} times, corrected up to {farthest:.3} m");
    assert!(moved >= 1, "the offset never moved (nothing tested)");
    assert_eq!(guessed, 0, "steps guessed");
    assert!(farthest < 0.05, "corrected by {farthest} m");
}

/// How far what a watcher's game draws of another car is from the server's car at the
/// time it's drawn as of: the body's height (m), pitch and roll (degrees), the height
/// of the lowest point of each tire (m), each the least and the most of drawn minus
/// true; and the least and most the tires are drawn over the ground (pressed into it:
/// negative), and the true car's are.
#[derive(Clone, Copy, Debug, Default)]
struct Bounce {
    height: (f32, f32),
    pitch: (f32, f32),
    roll: (f32, f32),
    tires: (f32, f32),
    over: (f32, f32),
    truly_over: (f32, f32),
    /// How far along the ground from the true car it was drawn at the most (m).
    place: f32,
    frames: usize,
    /// How long past the car's latest state it was drawn, on average (s).
    ahead: f64,
}

impl Bounce {
    fn print(&self, name: &str) {
        let b = self;
        println!(
            "{name} ({} frames, {:.0} ms past the latest state): height {:+.3}..{:+.3} m, pitch {:+.2}..{:+.2}°, roll \
             {:+.2}..{:+.2}°, tires {:+.3}..{:+.3} m, over the ground {:+.3}..{:+.3} m \
             (truly {:+.3}..{:+.3})",
            b.frames,
            b.ahead * 1000.0,
            b.height.0,
            b.height.1,
            b.pitch.0,
            b.pitch.1,
            b.roll.0,
            b.roll.1,
            b.tires.0,
            b.tires.1,
            b.over.0,
            b.over.1,
            b.truly_over.0,
            b.truly_over.1
        );
        println!("    up to {:.3} m from its place", b.place);
    }
}

/// A car's pose as drawn or as the server has it: when, the chassis frame, the wheels.
type Posed = (f64, Vec3, Quat, Motion);

fn pitch_roll(rotation: Quat) -> (f32, f32) {
    let pitch = maths::asin((rotation * Vec3::NEG_Z).y).to_degrees();
    let roll = maths::asin((rotation * Vec3::X).y).to_degrees();
    (pitch, roll)
}

/// The lowest points of the four tires.
fn tires(looks: &Looks, (_, position, rotation, motion): &Posed) -> [Vec3; 4] {
    std::array::from_fn(|corner| {
        let pose = looks.corner_pose(corner, &motion.wheels);
        let contact = pose.contact_point(looks.axles[corner / 2].radius);
        *position + *rotation * contact
    })
}

/// Where Ben drives while Anna watches.
#[derive(Clone, Copy, PartialEq)]
enum Drive {
    /// On flat ground: a launch at full throttle, then braking as hard as it goes.
    Straight,
    /// On flat ground: from 30 m/s, braking as hard as it goes.
    Fast,
    /// On flat ground: swerving at part throttle.
    Slalom,
    /// Along a road of Gerach (hills, bends, crowned roads), on and off the pedals.
    Gerach,
}

/// Ben drives (`drive`) while Anna's game, over a link made by `link`, watches: how
/// far off it draws his car (see `Bounce`).
fn watched<L: link::Link + 'static>(
    drive: Drive,
    link: impl FnOnce(link::Loopback) -> L,
) -> Bounce {
    let listener = LoopbackListener::default();
    let terrain = match drive {
        Drive::Gerach => Terrain::baked(),
        _ => Terrain::flat(),
    };
    let (start, yaw) = match drive {
        Drive::Gerach => terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0],
        _ => (Vec2::ZERO, 0.0),
    };
    let mut server = app_on(terrain.clone());
    let mut with = Server::new(listener.clone());
    with.trust_placements = true;
    server.add_plugins(ServerPlugin).insert_resource(with);
    // Anna stands 12 m to the side.
    let side = start + Vec2::new(maths::cos(yaw), -maths::sin(yaw)) * 12.0;
    let mut anna = player_facing(
        link(listener.connect()),
        "Anna",
        (side, yaw),
        terrain.clone(),
    );
    let mut ben = player_facing(listener.connect(), "Ben", (start, yaw), terrain.clone());
    teleport(&mut ben, move |car| {
        let engine = car.setup.engine.clone();
        car.drivetrain.shift_to(&engine, 1)
    });
    run(&mut [&mut server, &mut anna, &mut ben], 240);
    if drive == Drive::Fast {
        teleport(&mut ben, move |car| {
            let engine = car.setup.engine.clone();
            car.drivetrain.shift_to(&engine, 4);
            car.body.velocity = car.body.rotation * Vec3::NEG_Z * 30.0;
        });
    }
    let trace = std::env::var("BOUNCE_TRACE").is_ok();
    let mut truth: Vec<Posed> = Vec::new();
    let mut drawn: Vec<(usize, Posed)> = Vec::new();
    let mut looks = None;
    let mut bounce = Bounce::default();
    let frames = match drive {
        Drive::Straight => 270,
        Drive::Fast => 330,
        Drive::Slalom => 420,
        Drive::Gerach => 480,
    };
    let (mut braking, mut aim) = (false, start);
    for frame in 0..frames {
        let t = frame as f32 * FRAME as f32;
        let (throttle, brake, steer) = match drive {
            Drive::Straight if frame < 150 => (1.0, 0.0, 0.0),
            Drive::Straight => (0.0, 1.0, 0.0),
            Drive::Fast if frame < 90 => (0.5, 0.0, 0.0),
            Drive::Fast => (0.0, 1.0, 0.0),
            Drive::Slalom => (
                0.6,
                0.0,
                if t < 2.0 {
                    0.0
                } else {
                    0.25 * maths::sin(t * 3.0)
                },
            ),
            Drive::Gerach => {
                // Flat out to 20 m/s, hard on the brake down to 9, and again; aiming
                // at the road 12 m ahead.
                let car = car(&mut ben);
                let speed = car.forward_speed();
                braking = if braking { speed > 9.0 } else { speed > 20.0 };
                let forward = (car.body.rotation * Vec3::NEG_Z).xz().normalize_or_zero();
                let at = car.body.position.xz();
                if frame % 6 == 0 {
                    let ahead = at + 12.0 * forward;
                    aim = (terrain.drive_spot(ahead, forward)).map_or(ahead, |(spot, _)| spot);
                }
                let to = (aim - at).normalize_or_zero();
                let steer = -(2.0 * forward.perp_dot(to)).clamp(-1.0, 1.0);
                if braking {
                    (0.0, 0.8, steer)
                } else {
                    (1.0, 0.0, steer)
                }
            }
        };
        let mut wheel = ben.world_mut().resource_mut::<crate::input::WheelInput>();
        (wheel.throttle, wheel.brake, wheel.steer) = (Some(throttle), Some(brake), Some(steer));
        server.update();
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        let state = (peers.iter(server.world()))
            .find(|peer| peer.name.as_deref() == Some("Ben"))
            .and_then(|peer| peer.state)
            .expect("Ben's car on the server");
        truth.push((state.time, state.position, state.rotation, state.motion));
        anna.update();
        ben.update();
        let mut remote = anna
            .world_mut()
            .query::<(&RemoteCar, &Tag, &Transform, &Motion, &Looks)>();
        if let Some((car, _, at, motion, its)) =
            (remote.iter(anna.world())).find(|(_, tag, ..)| tag.0.name == "Ben")
        {
            looks = Some(its.clone());
            bounce.ahead += car.shown_at() - car.latest().unwrap().time;
            drawn.push((
                frame,
                (car.shown_at(), at.translation, at.rotation, *motion),
            ));
        }
    }
    let looks = looks.expect("Ben's car in Anna's game");
    bounce.ahead /= drawn.len() as f64;
    let wider = |range: &mut (f32, f32), value: f32| {
        *range = (range.0.min(value), range.1.max(value));
    };
    let over = |p: Vec3| p.y - terrain.ground(p.x, p.z, p.y + 0.3).height;
    for (frame, shown) in &drawn {
        let Some(w) = (truth.windows(2)).find(|w| w[0].0 <= shown.0 && shown.0 <= w[1].0) else {
            continue;
        };
        let u = ((shown.0 - w[0].0) / (w[1].0 - w[0].0)) as f32;
        let mut motion = w[0].3;
        for (wheel, to) in motion.wheels.iter_mut().zip(&w[1].3.wheels) {
            wheel.theta += (to.theta - wheel.theta) * u;
            wheel.steer += (to.steer - wheel.steer) * u;
        }
        let real: Posed = (
            shown.0,
            w[0].1.lerp(w[1].1, u),
            w[0].2.slerp(w[1].2, u),
            motion,
        );
        let (ours, theirs) = (pitch_roll(shown.2), pitch_roll(real.2));
        let height = shown.1.y - real.1.y;
        wider(&mut bounce.height, height);
        wider(&mut bounce.pitch, ours.0 - theirs.0);
        wider(&mut bounce.roll, ours.1 - theirs.1);
        // (Not where the test put the car at speed.)
        if *frame >= 30 {
            bounce.place = bounce.place.max(shown.1.xz().distance(real.1.xz()));
        }
        let mut lowest = (0.0f32, 0.0f32);
        for (ours, theirs) in tires(&looks, shown).iter().zip(tires(&looks, &real)) {
            wider(&mut bounce.tires, ours.y - theirs.y);
            wider(&mut bounce.over, over(*ours));
            wider(&mut bounce.truly_over, over(theirs));
            wider(&mut lowest, over(*ours));
        }
        bounce.frames += 1;
        if trace {
            println!(
                "{frame} {:.3} y {:+.4} pitch {:+.3} (true {:+.3}) roll {:+.3} (true {:+.3}) \
                 over {:+.4} {:+.4} speed {:.1}",
                shown.0,
                height,
                ours.0 - theirs.0,
                theirs.0,
                ours.1 - theirs.1,
                theirs.1,
                lowest.0,
                lowest.1,
                (w[1].1 - w[0].1).length() / (w[1].0 - w[0].0) as f32,
            );
        }
    }
    bounce
}

/// A car someone else drives is drawn on the ground through a hard launch, hard
/// braking and a slalom, its body neither hopping nor diving into the road (carried on
/// as it pitched, it dove 10 cm and its tires 17 cm when braking, 100 ms from the
/// server; found by the user watching AI drivers).
#[test]
fn a_watched_car_doesnt_bounce() {
    for (name, drive, most) in [
        ("a launch and braking", Drive::Straight, 0.015),
        ("braking from 30 m/s", Drive::Fast, 0.015),
        ("a slalom", Drive::Slalom, 0.015),
    ] {
        let bounce = watched(drive, |link| Slow::new(link, 6));
        bounce.print(&format!("{name}, 100 ms each way"));
        assert!(
            bounce.frames > 200,
            "{name}: {} frames compared",
            bounce.frames
        );
        for (what, (least, highest)) in [
            ("height", bounce.height),
            ("tires", bounce.tires),
            (
                "clearance",
                (
                    bounce.over.0 - bounce.truly_over.0,
                    bounce.over.1 - bounce.truly_over.1,
                ),
            ),
        ] {
            assert!(
                least > -most && highest < most,
                "{name}: {what} {least:+.3}..{highest:+.3} m off"
            );
        }
    }
}

/// The same along a road of Gerach: over hills and crowned roads, the tires are drawn
/// on the ground as the server's car's are.
#[test]
fn a_watched_car_is_drawn_on_the_ground_it_drives_over() {
    let bounce = watched(Drive::Gerach, |link| Slow::new(link, 6));
    bounce.print("Gerach, 100 ms each way");
    assert!(bounce.frames > 300, "{} frames compared", bounce.frames);
    let (over, truly) = (bounce.over, bounce.truly_over);
    assert!(
        over.0 > truly.0 - 0.03 && over.1 < truly.1 + 0.03,
        "tires {:+.3}..{:+.3} m over the ground, truly {:+.3}..{:+.3}",
        over.0,
        over.1,
        truly.0,
        truly.1
    );
}

/// Prints how far off a watched car is drawn (see `Bounce`) for each drive over each
/// kind of link: `cargo test how_far_off_a_watched_car_is_drawn -- --ignored
/// --nocapture` (`BOUNCE_TRACE=1` for every frame).
#[test]
#[ignore]
fn how_far_off_a_watched_car_is_drawn() {
    for (name, drive) in [
        ("a launch and braking", Drive::Straight),
        ("braking from 30 m/s", Drive::Fast),
        ("a slalom", Drive::Slalom),
        ("Gerach", Drive::Gerach),
    ] {
        watched(drive, |link| link).print(&format!("{name}, local"));
        watched(drive, |link| Slow::new(link, 3)).print(&format!("{name}, 50 ms each way"));
        watched(drive, |link| Slow::new(link, 6)).print(&format!("{name}, 100 ms each way"));
        watched(drive, Flaky::new).print(&format!("{name}, bad wifi"));
    }
}

/// A long frame of the game's (a race's start: the round's scene, a car's model) while
/// the server goes on: the states it stamped meanwhile are read in a frame whose clock
/// (`Time<Real>`, the frame's start; natively the render world's last finish) is that
/// far behind. Timed by it, they'd look as if they came over impossibly quickly, the
/// clock offset would drop by the hitch and every state after would look that late
/// (cars carried on far past where they are) until the offset rose back, 5 ms a second.
#[test]
fn a_long_frame_doesnt_make_states_look_late() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 10.0);
    run(&mut [&mut server, &mut anna, &mut ben], 120);
    // How far past the server's time Anna takes it to be (s): how old the states she
    // reads look, beyond their way over.
    let ahead = |server: &App, anna: &App| {
        let now = anna.world().resource::<Time<Real>>().elapsed_secs_f64();
        let theirs = server.world().resource::<Time<Real>>().elapsed_secs_f64();
        connection(anna).server_time(now).expect("a clock") - theirs
    };
    let before = ahead(&server, &anna);
    // Anna's frame takes 0.8 s: the server goes on meanwhile.
    const HITCH: f64 = 0.8;
    let frames = (HITCH / FRAME).round() as usize;
    run(&mut [&mut server, &mut ben], frames);
    // Her next frame's clock is where her last left off; she reads 0.8 s into it.
    anna.insert_resource(FrameAge(HITCH));
    run(&mut [&mut server, &mut anna, &mut ben], 1);
    anna.world_mut().remove_resource::<FrameAge>();
    // And the frame after catches up.
    let manual =
        |duration: f64| TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(duration));
    anna.insert_resource(manual(HITCH + FRAME));
    run(&mut [&mut server, &mut anna, &mut ben], 1);
    anna.insert_resource(manual(FRAME));
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    let after = ahead(&server, &anna);
    assert!(
        (after - before).abs() < 0.01,
        "the server's time taken {:.0} ms ahead of it before, {:.0} ms after",
        before * 1000.0,
        after * 1000.0
    );
}

/// A link that hands over, after what came in, messages a test slipped in.
struct Injecting {
    link: link::Loopback,
    extra: Arc<Mutex<std::collections::VecDeque<protocol::ToClient>>>,
}

impl link::Link for Injecting {
    fn send(&mut self, reliable: bool, message: Vec<u8>) {
        self.link.send(reliable, message);
    }
    fn receive(&mut self) -> Option<Vec<u8>> {
        (self.link.receive())
            .or_else(|| Some(wire::encode(&self.extra.lock().unwrap().pop_front()?)))
    }
    fn is_open(&self) -> bool {
        self.link.is_open()
    }
    fn close(&mut self) {
        self.link.close();
    }
}

/// A car gone and back in one frame (two of the server's sends read at once): its new
/// looks, its name and its next state make it anew.
#[test]
fn a_car_gone_and_back_in_one_frame_is_made_anew() {
    use protocol::ToClient;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    let extra = Arc::new(Mutex::new(Default::default()));
    let link = Injecting {
        link: listener.connect(),
        extra: extra.clone(),
    };
    let mut ben = player_over(link, "Ben", Vec2::new(30.0, 0.0), Terrain::flat());
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 60);
    let (car, mut state) = {
        let mut cars = all[2].world_mut().query::<&RemoteCar>();
        let remote = cars.single(all[2].world()).expect("Anna's car");
        (remote.id, *remote.latest().unwrap())
    };
    state.time += 0.01;
    let looks = Looks::of(&CarSetup::named("vireo.2-0"));
    assert_ne!(remote(all[2])[0].2.as_ref(), Some(&looks));
    extra.lock().unwrap().extend([
        ToClient::Gone { car },
        ToClient::Looks {
            car,
            looks: Box::new(looks.clone()),
        },
        ToClient::Tag {
            car,
            tag: Some(crate::net::protocol::NameTag::white("Anna")),
        },
        ToClient::Cars {
            step: 0,
            cars: vec![(car, state)],
        },
    ]);
    run(&mut all, 1);
    let seen = remote(all[2]);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, car);
    assert_eq!(seen[0].2.as_ref(), Some(&looks), "the new looks");
    assert_eq!(seen[0].3.as_deref(), Some("Anna"));
}

/// The most each car's wheels slip (m/s, as tire smoke takes it: `spray::SlipMeter`)
/// in a game, from where the cars are drawn alone (as it was taken before `Moving`) and
/// from how they move: our car and another's.
#[derive(Clone, Copy, Debug, Default)]
struct Slips {
    ours: [f32; 2],
    theirs: [f32; 2],
}

impl Slips {
    fn print(&self, name: &str) {
        println!(
            "{name}: our car's wheels slip up to {:.2} m/s (drawn: {:.2}), the other's {:.2} \
             (drawn: {:.2})",
            self.ours[1], self.ours[0], self.theirs[1], self.theirs[0]
        );
    }
}

/// Anna's game, over a link (`Flaky`, 50 ms each way) through which nothing gets for
/// `gap` frames every 4 s, and Ben's (over a good one) drive steady bends at ~60 km/h:
/// how much the wheels of her car and Ben's slip in her game.
fn slips_over_gaps(gap: usize) -> Slips {
    use crate::spray::SlipMeter;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let link = Flaky {
        every: 240,
        stall: gap,
        drop: usize::MAX,
        ..Flaky::new(listener.connect())
    };
    let mut anna = driver_over(link, "Anna", Vec2::ZERO);
    let mut ben = driver_at(&listener, "Ben", Vec2::new(90.0, 0.0));
    run(&mut [&mut server, &mut anna, &mut ben], 120);
    for app in [&mut anna, &mut ben] {
        teleport(app, move |car| {
            let engine = car.setup.engine.clone();
            car.drivetrain.shift_to(&engine, 3);
            car.body.velocity = car.body.rotation * Vec3::NEG_Z * 16.7;
        });
    }
    let mut meters = [SlipMeter::default(), SlipMeter::default()];
    meters[0].drawn = true;
    let mut slips = Slips::default();
    for frame in 0..1200 {
        for app in [&mut anna, &mut ben] {
            let speed = car(app).forward_speed();
            let mut wheel = app.world_mut().resource_mut::<crate::input::WheelInput>();
            wheel.throttle = Some((0.3 + 0.5 * (16.7 - speed)).clamp(0.0, 1.0));
            wheel.brake = Some(0.0);
            wheel.steer = Some(0.06);
        }
        run(&mut [&mut server, &mut anna, &mut ben], 1);
        let ours = (anna.world_mut().query_filtered::<Entity, With<Car>>())
            .single(anna.world())
            .unwrap();
        let theirs = (anna.world_mut().query_filtered::<Entity, With<RemoteCar>>())
            .single(anna.world())
            .expect("Ben's car in Anna's game");
        for (i, meter) in meters.iter_mut().enumerate() {
            let measured = meter.measure(anna.world_mut(), FRAME as f32);
            // (After the drive settled.)
            if frame >= 240 {
                let most = |entity| measured[&entity].into_iter().fold(0.0f32, f32::max);
                slips.ours[i] = slips.ours[i].max(most(ours));
                slips.theirs[i] = slips.theirs[i].max(most(theirs));
            }
        }
    }
    slips
}

/// Tire smoke follows how cars move, not how they're drawn: after a gap in the link,
/// our corrected car and another car gliding to where the server has it don't smoke
/// (from where they were drawn, they slid at up to 24 and 24 m/s after gaps of 0.3 s;
/// after 0.6 s the other car at 64 m/s, ours is corrected too far to glide, it snaps;
/// found by the user, every car puffing smoke on a hiccup). (After a gap of 0.3 s the
/// other car is no longer drawn far off: the time it's shown as of follows the server's
/// moving our steps' offset gently, `Connection::slew_lead`.)
#[test]
fn a_gap_in_the_link_makes_no_tire_smoke() {
    for (name, gap) in [("0.3 s", 18), ("0.6 s", 36)] {
        let slips = slips_over_gaps(gap);
        slips.print(&format!("gaps of {name}"));
        assert!(
            (slips.ours[0] > 5.0 || gap > 18) && (slips.theirs[0] > 5.0 || gap <= 18),
            "{name}: the gaps no longer move what's drawn (nothing tested)"
        );
        assert!(
            slips.ours[1] < 1.0 && slips.theirs[1] < 1.0,
            "{name}: our car's wheels slip at up to {:.2} m/s, the other's {:.2}",
            slips.ours[1],
            slips.theirs[1]
        );
    }
}

/// A car really sliding still smokes: Ben's handbrake turn at 50 km/h, in his game and
/// in Anna's (100 ms each way).
#[test]
fn a_handbrake_turn_smokes() {
    use crate::spray::SlipMeter;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player_over(
        Slow::new(listener.connect(), 6),
        "Anna",
        Vec2::new(-20.0, 0.0),
        Terrain::flat(),
    );
    let mut ben = driver(&listener, "Ben");
    run(&mut [&mut server, &mut anna, &mut ben], 120);
    teleport(&mut ben, move |car| {
        let engine = car.setup.engine.clone();
        car.drivetrain.shift_to(&engine, 3);
        car.body.velocity = car.body.rotation * Vec3::NEG_Z * 14.0;
        car.parking_brake = false;
        let radius = car.setup.axle(true).tire.radius;
        for corner in &mut car.corners {
            corner.omega = 14.0 / radius;
        }
    });
    let (mut ours, mut theirs) = (SlipMeter::default(), SlipMeter::default());
    let (mut most_ours, mut most_theirs) = (0.0f32, 0.0f32);
    for frame in 0..180 {
        // Rolling on, then the wheel turned hard and the handbrake pulled.
        let turning = frame >= 60;
        let mut wheel = ben.world_mut().resource_mut::<crate::input::WheelInput>();
        wheel.throttle = Some(0.0);
        wheel.brake = Some(0.0);
        wheel.steer = Some(if turning { 1.0 } else { 0.0 });
        wheel.handbrake = Some(if turning { 1.0 } else { 0.0 });
        run(&mut [&mut server, &mut anna, &mut ben], 1);
        let most = |slips: std::collections::HashMap<Entity, [f32; 4]>| {
            (slips.values().flatten()).fold(0.0f32, |a, b| a.max(*b))
        };
        let (b, a) = (
            most(ours.measure(ben.world_mut(), FRAME as f32)),
            most(theirs.measure(anna.world_mut(), FRAME as f32)),
        );
        if frame >= 30 && !turning {
            assert!(
                b < 1.0 && a < 1.0,
                "rolling straight, slipping {b:.2}, {a:.2} m/s"
            );
        }
        (most_ours, most_theirs) = (most_ours.max(b), most_theirs.max(a));
    }
    println!("the handbrake turn slips up to {most_ours:.2} m/s, in Anna's game {most_theirs:.2}");
    for slip in [most_ours, most_theirs] {
        assert!(slip > 6.0, "slipping only {slip:.2} m/s");
    }
}

/// Runs the server for `frames` frames while `player` doesn't, then `player` once over all
/// that time: a game whose frames stopped (its window hidden, its tab in the background,
/// the screen locked), its link to the server still open meanwhile.
fn stall_player(server: &mut App, player: &mut App, frames: usize) {
    run(&mut [&mut *server], frames);
    let long = Duration::from_secs_f64(frames as f64 * FRAME);
    player.insert_resource(TimeUpdateStrategy::ManualDuration(long));
    run(&mut [&mut *player], 1);
    let frame = Duration::from_secs_f64(FRAME);
    player.insert_resource(TimeUpdateStrategy::ManualDuration(frame));
}

/// A game silent for minutes while its link stays open (hidden, in the background, the
/// screen locked) isn't dropped (it was after 30 s): coming back it's still joined and
/// drives on from where its car was, uncorrected.
#[test]
fn a_game_that_stopped_for_minutes_is_still_there_when_it_comes_back() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver(&listener, "Anna");
    run(&mut [&mut server, &mut anna], 120);
    let before = on_server(&mut server, "Anna").expect("Anna's car");
    stall_player(&mut server, &mut anna, 3 * 60 * 60);
    assert!(joined(&anna).is_some(), "{:?}", connection(&anna).status);
    // (Not driven while silent: the car as it was left.)
    let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
    let peer = peers.single(server.world()).expect("Anna on the server");
    let after = peer
        .shadow
        .latest()
        .expect("still Anna's car")
        .body
        .position;
    assert!(before.distance(after) < 1.0, "{before} to {after}");
    // Driving on: the server drives it as we do, from the first frame.
    let mut farthest = 0.0f32;
    for _ in 0..240 {
        anna.world_mut()
            .resource_mut::<crate::input::WheelInput>()
            .throttle = Some(0.6);
        run(&mut [&mut server, &mut anna], 1);
        let prediction = anna.world().resource::<crate::net::predict::Prediction>();
        farthest = farthest.max(prediction.farthest());
    }
    let driven = on_server(&mut server, "Anna").expect("still Anna's car");
    println!(
        "driven {:.1} m, corrected up to {farthest:.3} m",
        after.distance(driven)
    );
    assert!(after.distance(driven) > 10.0, "{after} to {driven}");
    assert!(farthest < 0.05, "corrected by {farthest} m");
}

/// Brakes `player`'s car to a stand for 4 s: then where our game has it, and the server.
fn both_stopped(server: &mut App, player: &mut App) -> (Vec3, Vec3) {
    for _ in 0..240 {
        let mut wheel = player
            .world_mut()
            .resource_mut::<crate::input::WheelInput>();
        wheel.throttle = Some(0.0);
        wheel.brake = Some(1.0);
        run(&mut [&mut *server, &mut *player], 1);
    }
    let name = connection(player).name.clone();
    let theirs = on_server(server, &name).expect("the car on the server");
    (car(player).body.position, theirs)
}

/// A slow frame catches up at most `MOST_FRAME` of steps (no catch-up spiral, user's
/// decision): the time past it is dropped, our inputs come late, the server drives the
/// steps again and corrects our car; standing again, the two agree.
#[test]
fn a_slow_frame_catches_up_a_tenth_of_a_second_and_the_server_corrects_our_car() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver(&listener, "Anna");
    run(&mut [&mut server, &mut anna], 120);
    for _ in 0..90 {
        anna.world_mut()
            .resource_mut::<crate::input::WheelInput>()
            .throttle = Some(0.6);
        run(&mut [&mut server, &mut anna], 1);
    }
    let step = |app: &App| app.world().resource::<crate::car::StepInput>().step;
    let before = step(&anna);
    // Half a second in one frame: 60 steps, of which 12 run.
    stall_player(&mut server, &mut anna, 30);
    let ran = step(&anna).wrapping_sub(before);
    assert!((12..=13).contains(&ran), "{ran} steps in the slow frame");
    let (ours, theirs) = both_stopped(&mut server, &mut anna);
    assert!(
        ours.distance(theirs) < 0.05,
        "ours at {ours}, the server's at {theirs}"
    );
}

/// Over a way whose round trip is longer than a correction drives again
/// (`MOST_REPLAYED`), a move from the server is taken as it is, its steps since not
/// driven again; our car is where the server put it, and standing, where the server has it.
#[test]
fn a_correction_too_long_to_drive_again_is_taken_as_it_is() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    // A second each way: a move from the server comes some 240 steps back.
    let mut anna = player_over(
        Slow::new(listener.connect(), 60),
        "Anna",
        Vec2::ZERO,
        Terrain::flat(),
    );
    run(&mut [&mut server, &mut anna], 600);
    let moves = |app: &App| {
        (app.world())
            .resource::<crate::net::predict::Prediction>()
            .moves()
    };
    let moved = moves(&anna);
    assert!(moved > 0, "Anna has no car");
    teleport(&mut anna, |car| car.body.position.x += 30.0);
    run(&mut [&mut server, &mut anna], 200);
    let prediction = anna.world().resource::<crate::net::predict::Prediction>();
    assert!(prediction.moves() > moved, "the move wasn't taken up");
    assert!(
        prediction.snapped() > 0,
        "the move's steps since were driven again"
    );
    let (ours, theirs) = both_stopped(&mut server, &mut anna);
    assert!((ours.x - 30.0).abs() < 1.0, "ours at {ours}");
    assert!(
        ours.distance(theirs) < 0.05,
        "ours at {ours}, the server's at {theirs}"
    );
}

/// A way to the server `delay` frames each way that holds everything, both ways (the
/// datagrams too), while the test says (`held`), then hands it all over in order: a
/// network hiccup.
struct Hiccup {
    link: link::Loopback,
    delay: usize,
    frame: usize,
    held: Arc<std::sync::atomic::AtomicBool>,
    incoming: std::collections::VecDeque<(usize, Vec<u8>)>,
    outgoing: std::collections::VecDeque<(usize, bool, Vec<u8>)>,
}

impl link::Link for Hiccup {
    fn send(&mut self, reliable: bool, message: Vec<u8>) {
        self.outgoing.push_back((self.frame, reliable, message));
    }

    fn receive(&mut self) -> Option<Vec<u8>> {
        let held = self.held.load(std::sync::atomic::Ordering::Relaxed);
        let due = |sent: usize| sent + self.delay <= self.frame;
        while !held && self.outgoing.front().is_some_and(|(sent, ..)| due(*sent)) {
            let (_, reliable, message) = self.outgoing.pop_front().unwrap();
            self.link.send(reliable, message);
        }
        while let Some(message) = self.link.receive() {
            self.incoming.push_back((self.frame, message));
        }
        if !held && self.incoming.front().is_some_and(|(came, _)| due(*came)) {
            return self.incoming.pop_front().map(|(_, message)| message);
        }
        self.frame += 1;
        None
    }

    fn is_open(&self) -> bool {
        self.link.is_open()
    }

    fn close(&mut self) {
        self.link.close();
    }
}

/// How the traffic near a player was drawn over a stretch of time (see
/// `traffic_drawn_after_a_hiccup`): how far to the side of where the server had each car
/// at the time it was shown as of (m), how much that changed from frame to frame beyond
/// a steady drift (its second difference, m: the wobble), and how far past its latest
/// state each was carried on (s).
#[derive(Clone, Copy, Debug, Default)]
struct Wobble {
    frames: usize,
    sideways: f64,
    jitter: f64,
    most_jitter: f64,
    horizon: f64,
    most_horizon: f64,
    /// The most the time cars are shown as of moved from one frame to the next beyond
    /// what's heard (s: a step of the timeline they're shown on).
    lurch: f64,
    /// How far the server's offset of the player's steps was from before the hiccups
    /// (steps, the least and the most).
    offset: (i32, i32),
}

impl Wobble {
    fn add(&mut self, sideways: f64, jitter: f64, horizon: f64) {
        self.frames += 1;
        self.sideways += sideways * sideways;
        self.jitter += jitter * jitter;
        self.most_jitter = self.most_jitter.max(jitter.abs());
        self.horizon += horizon;
        self.most_horizon = self.most_horizon.max(horizon);
    }

    fn print(&self, name: &str) {
        let n = self.frames.max(1) as f64;
        println!(
            "{name:>15}: {:5} car frames, sideways {:.3} m rms, wobble {:.4} m rms (most \
             {:.3}), carried on {:.0} ms (most {:.0}), timeline lurched {:.1} ms at most, \
             offset {:+}..{:+} steps",
            self.frames,
            (self.sideways / n).sqrt(),
            self.rms_jitter(),
            self.most_jitter,
            self.horizon / n * 1000.0,
            self.most_horizon * 1000.0,
            self.lurch * 1000.0,
            self.offset.0,
            self.offset.1,
        );
    }

    fn rms_jitter(&self) -> f64 {
        (self.jitter / self.frames.max(1) as f64).sqrt()
    }
}

/// After a hiccup of the network (everything held for 0.6 s, then 1.5 s, then handed
/// over in order) over a 100 ms way, the traffic on the motorway past a player is drawn
/// as smoothly as before it: it may jump once, but doesn't wobble from side to side
/// for seconds after (the user saw that: carried on for longer while the server took its
/// spare margin back, a traffic car's turn of one step carried on over all of it).
#[test]
fn traffic_drawn_after_a_hiccup() {
    use crate::terrain::RoadClass;
    use crate::traffic::{TrafficCar, TrafficPlugin};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    let listener = LoopbackListener::default();
    let terrain = Terrain::baked();
    let mut server = app_on(terrain.clone());
    let mut with = Server::new(listener.clone());
    with.trust_placements = true;
    server
        .add_plugins((ServerPlugin, TrafficPlugin))
        .insert_resource(with);
    // Anna stands 40 m off the motorway where it bends the most.
    let (mut bend, mut spot) = (0.0f32, (Vec2::ZERO, 0.0));
    for road in (terrain.roads.iter()).filter(|r| r.class == RoadClass::Motorway && !r.bridge) {
        let p = &road.points;
        for i in 8..p.len().saturating_sub(8) {
            let (a, b) = ((p[i] - p[i - 8]).normalize(), (p[i + 8] - p[i]).normalize());
            let turn = a.angle_to(b).abs() / p[i - 8].distance(p[i + 8]).max(1.0);
            if turn > bend {
                bend = turn;
                let side = Vec2::new(-a.y, a.x) * 40.0;
                spot = (p[i] + side, maths::atan2(-a.x, -a.y));
            }
        }
    }
    let held = Arc::new(AtomicBool::new(false));
    let link = Hiccup {
        link: listener.connect(),
        delay: 6,
        frame: 0,
        held: held.clone(),
        incoming: default(),
        outgoing: default(),
    };
    let mut anna = player_facing(link, "Anna", spot, terrain.clone());
    run(&mut [&mut server, &mut anna], 600);
    // Before, the hiccups' starts and lengths, and how long after (frames).
    let (before, first, second, after) = (300, (300, 36), (1536, 90), 1200);
    let end = second.0 + second.1 + after;
    let offset = |server: &mut App| {
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        let peer = peers.single(server.world()).unwrap();
        peer.shadow.offset().map_or(0, |offset| offset as i32)
    };
    let start_offset = offset(&mut server);
    // Where the server had each traffic car, when (its clock).
    let mut truth: HashMap<u32, Vec<(f64, Vec3, Quat)>> = HashMap::new();
    // Each frame, each car near: the frame, where it's drawn, as of when, how far past
    // its latest state; and the server's offset.
    let mut drawn: HashMap<u32, Vec<(usize, Vec3, f64, f64)>> = HashMap::new();
    let (mut offsets, mut leads) = (Vec::new(), Vec::new());
    for frame in 0..end {
        let hiccup = [first, second]
            .iter()
            .any(|&(start, length)| (start..start + length).contains(&frame));
        held.store(hiccup, Ordering::Relaxed);
        run(&mut [&mut server, &mut anna], 1);
        let stamp = {
            let world = server.world();
            stamp(
                world.resource::<Time<Real>>(),
                world.resource::<Time<Fixed>>(),
            )
        };
        let mut cars = server
            .world_mut()
            .query::<(&TrafficCar, AnyOf<(&Looks, &crate::looks::Rig)>)>();
        for (car, (looks, rig)) in cars.iter(server.world()) {
            let offset = looks.map_or_else(|| rig.unwrap().body_offset, |l| l.body_offset);
            let at = car.transform(offset);
            (truth.entry(car.id).or_default()).push((stamp, at.translation, at.rotation));
        }
        offsets.push(offset(&mut server) - start_offset);
        // How far past what's heard the cars are shown as of (any car's: they all are),
        // both as of the frame's time (the cars are drawn carried on to it, `car::Ahead`).
        let heard = {
            let world = anna.world();
            let at = crate::net::stamp(
                world.resource::<Time<Real>>(),
                world.resource::<Time<Fixed>>(),
            );
            let ahead = world.resource::<crate::car::Ahead>().time();
            connection(&anna)
                .server_time(at)
                .map(|t| t + f64::from(ahead))
        };
        let ours = car(&mut anna).body.position;
        let mut remote = anna.world_mut().query::<(&RemoteCar, &Transform)>();
        let shown = remote
            .iter(anna.world())
            .next()
            .map(|(car, _)| car.shown_at());
        leads.push(shown.zip(heard).map(|(shown, heard)| shown - heard));
        for (car, at) in remote.iter(anna.world()) {
            if at.translation.distance(ours) < 150.0 {
                let horizon = car.shown_at() - car.latest().unwrap().time;
                let seen = (frame, at.translation, car.shown_at(), horizon);
                drawn.entry(car.id).or_default().push(seen);
            }
        }
    }
    // The stretches: before the first hiccup, and after each ends.
    let stretches = |from: usize| {
        [
            ("0-2 s", from, from + 120),
            ("2-5 s", from + 120, from + 300),
            ("5-10 s", from + 300, from + 600),
            ("10-20 s", from + 600, from + 1200),
        ]
    };
    let mut windows = vec![("before", first.0 - before, first.0)];
    windows.extend(stretches(first.0 + first.1));
    windows.extend(stretches(second.0 + second.1));
    let mut wobbles = vec![Wobble::default(); windows.len()];
    for (id, seen) in &drawn {
        let Some(truth) = truth.get(id) else { continue };
        // The sideways error each frame (none where the truth doesn't reach).
        let errors: Vec<(usize, f64, f64)> = (seen.iter())
            .filter_map(|&(frame, at, shown, horizon)| {
                let w = (truth.windows(2)).find(|w| w[0].0 <= shown && shown <= w[1].0)?;
                let u = ((shown - w[0].0) / (w[1].0 - w[0].0)) as f32;
                let (there, turned) = (w[0].1.lerp(w[1].1, u), w[0].2.slerp(w[1].2, u));
                let side = (turned * Vec3::X).with_y(0.0).normalize();
                Some((frame, f64::from((at - there).dot(side)), horizon))
            })
            .collect();
        for e in errors.windows(3) {
            let ((f0, e0, _), (f1, e1, _), (f2, e2, horizon)) = (e[0], e[1], e[2]);
            if f1 != f0 + 1 || f2 != f1 + 1 {
                continue;
            }
            let jitter = e2 - 2.0 * e1 + e0;
            for (wobble, (_, from, to)) in wobbles.iter_mut().zip(&windows) {
                if (*from..*to).contains(&f2) {
                    wobble.add(e2, jitter, horizon);
                }
            }
        }
    }
    for (wobble, (name, from, to)) in wobbles.iter_mut().zip(&windows) {
        let range = &offsets[*from..*to];
        wobble.offset = (*range.iter().min().unwrap(), *range.iter().max().unwrap());
        wobble.lurch = (leads[*from..*to].windows(2))
            .filter_map(|w| Some((w[1]? - w[0]?).abs()))
            .fold(0.0, f64::max);
        let name = match from {
            from if *from < first.0 => (*name).to_string(),
            from if *from < second.0 => format!("0.6 s, {name}"),
            _ => format!("1.5 s, {name}"),
        };
        wobble.print(&name);
    }
    let calm = wobbles[0];
    assert!(calm.frames > 500, "{} car frames before", calm.frames);
    // (Not the 2 s right after a hiccup: a jump is fine there. After the longer one the
    // traffic near is gone for a while: the server's traffic leaves a player silent for
    // over `server::FROZEN`, and comes back.) The time they're shown as of runs on
    // smoothly while the server takes its spare margin back: a little faster or slower
    // than what's heard (`SLEW`), never a step.
    let mut compared = 0;
    for (wobble, (name, from, _)) in wobbles.iter().zip(&windows).skip(1) {
        if *from == first.0 + first.1 || *from == second.0 + second.1 {
            continue;
        }
        assert!(
            wobble.lurch < 0.01,
            "{name}: the timeline lurched {:.1} ms",
            wobble.lurch * 1000.0
        );
        if wobble.frames < 100 {
            continue;
        }
        compared += 1;
        // (4.2 times on the traffic of the day it was set; which lanes the traffic near
        // drives moves it either way: a car that changed lanes while it was carried on
        // through the hiccup is corrected a long way sideways, up to 7.7 times.)
        assert!(
            wobble.rms_jitter() < 8.0 * calm.rms_jitter(),
            "{name}: wobble {:.4} m rms, {:.4} before",
            wobble.rms_jitter(),
            calm.rms_jitter()
        );
    }
    assert!(compared >= 4, "{compared} stretches compared");
}
