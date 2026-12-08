//! Bad links (late, flaky, bursty) and other cars watched over them.

use super::*;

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
    let car = Car::spawn_at(CarSetup::factory(0, 0), &terrain, 30.0, 0.0, 0.0);
    ben.add_systems(Update, (crate::looks::show_cars, put_car))
        .add_plugins((ClientPlugin, crate::sim::SimPlugin, crate::car::CarPlugin))
        .init_resource::<crate::input::WheelInput>()
        .insert_resource(PutCar(Some(crate::snapshot::save(&car))))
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
        wheel.throttle = Some((0.2 + 0.8 * (t * 0.8).sin()).max(0.0));
        wheel.steer = Some(0.4 * (t * 0.5).sin());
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
    /// With the car driven on here (`remote`): the steps that took and how long each
    /// (µs), and how many whole states were loaded and agreed with.
    driven: Option<(usize, f64, usize, usize)>,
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
        if let Some((steps, each, loaded, agreed)) = b.driven {
            println!(
                "    driven on here: {steps} steps ({:.0} a second) at {each:.0} µs, \
                 {loaded} whole states loaded, {agreed} agreed with",
                steps as f64 / (b.frames as f64 * FRAME).max(1.0)
            );
        }
    }
}

/// A car's pose as drawn or as the server has it: when, the chassis frame, the wheels.
type Posed = (f64, Vec3, Quat, Motion);

fn pitch_roll(rotation: Quat) -> (f32, f32) {
    let pitch = (rotation * Vec3::NEG_Z).y.asin().to_degrees();
    let roll = (rotation * Vec3::X).y.asin().to_degrees();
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
    watched_as(drive, link, false)
}

/// The same, Anna's game driving his car on itself if `driven_here` (see `remote`),
/// else carrying it on by dead reckoning.
fn watched_as<L: link::Link + 'static>(
    drive: Drive,
    link: impl FnOnce(link::Loopback) -> L,
    driven_here: bool,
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
    let side = start + Vec2::new(yaw.cos(), -yaw.sin()) * 12.0;
    let mut anna = player_facing(
        link(listener.connect()),
        "Anna",
        (side, yaw),
        terrain.clone(),
    );
    if driven_here {
        anna.insert_resource(remote::DrivenHere(remote::NEAREST));
    }
    let mut ben = player_facing(listener.connect(), "Ben", (start, yaw), terrain.clone());
    teleport(&mut ben, |car| {
        let engine = car.setup.engine.clone();
        car.drivetrain.shift_to(&engine, 1)
    });
    run(&mut [&mut server, &mut anna, &mut ben], 240);
    if drive == Drive::Fast {
        teleport(&mut ben, |car| {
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
    let settled = anna.world().resource::<remote::Cost>().all;
    for frame in 0..frames {
        let t = frame as f32 * FRAME as f32;
        let (throttle, brake, steer) = match drive {
            Drive::Straight if frame < 150 => (1.0, 0.0, 0.0),
            Drive::Straight => (0.0, 1.0, 0.0),
            Drive::Fast if frame < 90 => (0.5, 0.0, 0.0),
            Drive::Fast => (0.0, 1.0, 0.0),
            Drive::Slalom => (0.6, 0.0, if t < 2.0 { 0.0 } else { 0.25 * (t * 3.0).sin() }),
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
            (remote.iter(anna.world())).find(|(_, tag, ..)| tag.0 == "Ben")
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
    if driven_here {
        let (steps, time, loaded, agreed) = anna.world().resource::<remote::Cost>().all;
        let (steps, time) = (steps - settled.0, time - settled.1);
        let each = time.as_secs_f64() * 1e6 / steps.max(1) as f64;
        bounce.driven = Some((steps, each, loaded - settled.2, agreed - settled.3));
    }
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

/// Driven on by the watcher's game itself (`remote`, the "Other cars' motion"
/// setting), a car's body moves as the server's does, not late: alone it's within
/// half a degree through a launch and hard braking (dead reckoned 1.3° behind), on
/// the ground and in its place.
#[test]
fn a_car_driven_on_here_moves_as_the_servers_does() {
    let bounce = watched_as(Drive::Straight, |link| link, true);
    bounce.print("a launch and braking, local, driven on here");
    let (steps, _, loaded, agreed) = bounce.driven.unwrap();
    assert!(bounce.frames > 200, "{} frames compared", bounce.frames);
    // A step a step of the game's own (120 a second), and few states to load: where
    // the copy agrees with the server's car it drives on.
    let seconds = bounce.frames as f64 * FRAME;
    assert!(
        (100.0..160.0).contains(&(steps as f64 / seconds)),
        "{steps} steps in {seconds} s"
    );
    assert!(
        loaded >= 1 && agreed > loaded,
        "{loaded} loaded, {agreed} agreed"
    );
    let within = |(least, most): (f32, f32), bound: f32| least > -bound && most < bound;
    assert!(within(bounce.pitch, 0.5), "pitch {:?}", bounce.pitch);
    assert!(within(bounce.tires, 0.01), "tires {:?}", bounce.tires);
    assert!(within(bounce.height, 0.01), "height {:?}", bounce.height);
    assert!(bounce.place < 0.05, "{} m from its place", bounce.place);
    // 100 ms from the server each way it can't know the driver braked for a quarter
    // of a second: still on the ground.
    let bounce = watched_as(Drive::Straight, |link| Slow::new(link, 6), true);
    bounce.print("a launch and braking, 100 ms each way, driven on here");
    assert!(bounce.driven.unwrap().0 > 0);
    assert!(within(bounce.tires, 0.02), "tires {:?}", bounce.tires);
}

/// Only cars that show a name are sent whole (a server without name tags tells
/// nobody which cars are players': they can hide in traffic), and only to a game that
/// asks; the others are dead reckoned as ever.
#[test]
fn cars_are_driven_on_here_only_if_asked_and_named() {
    let driven = |tags: bool, asked: bool| {
        let listener = LoopbackListener::default();
        let mut server = app();
        let mut with = Server::new(listener.clone()).with_name_tags(tags);
        with.trust_placements = true;
        server.add_plugins(ServerPlugin).insert_resource(with);
        let mut anna = player(&listener, "Anna", 0.0);
        if asked {
            anna.insert_resource(remote::DrivenHere(remote::NEAREST));
        }
        let mut ben = driver_at(&listener, "Ben", Vec2::new(10.0, 0.0));
        (ben.world_mut().resource_mut::<crate::input::WheelInput>()).throttle = Some(0.3);
        run(&mut [&mut server, &mut anna, &mut ben], 200);
        assert_eq!(remote(&mut anna).len(), 1, "Ben's car in Anna's game");
        let steps = anna.world().resource::<remote::Cost>().all.0;
        // Switched off, the cars go back to dead reckoning and the server stops
        // sending them whole.
        anna.insert_resource(remote::DrivenHere(0));
        run(&mut [&mut server, &mut anna, &mut ben], 60);
        let then = anna.world().resource::<remote::Cost>().all.0;
        run(&mut [&mut server, &mut anna, &mut ben], 60);
        let after = anna.world().resource::<remote::Cost>().all.0;
        assert_eq!(then, after, "driven on though switched off");
        steps
    };
    assert!(driven(true, true) > 100);
    assert_eq!(driven(true, false), 0);
    assert_eq!(driven(false, true), 0);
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
        for driven in [false, true] {
            let how = if driven {
                "driven on here"
            } else {
                "dead reckoned"
            };
            watched_as(drive, |link| link, driven).print(&format!("{name}, local, {how}"));
            watched_as(drive, |link| Slow::new(link, 3), driven)
                .print(&format!("{name}, 50 ms each way, {how}"));
            watched_as(drive, |link| Slow::new(link, 6), driven)
                .print(&format!("{name}, 100 ms each way, {how}"));
            watched_as(drive, Flaky::new, driven).print(&format!("{name}, bad wifi, {how}"));
        }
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
#[should_panic(expected = "Entity despawned")]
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
    let looks = Looks::of(&CarSetup::factory(0, 1));
    assert_ne!(remote(all[2])[0].2.as_ref(), Some(&looks));
    extra.lock().unwrap().extend([
        ToClient::Gone { car },
        ToClient::Looks {
            car,
            looks: Box::new(looks.clone()),
        },
        ToClient::Tag {
            car,
            name: Some("Anna".to_string()),
        },
        ToClient::Cars(vec![(car, state)]),
    ]);
    run(&mut all, 1);
    let seen = remote(all[2]);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, car);
    assert_eq!(seen[0].2.as_ref(), Some(&looks), "the new looks");
    assert_eq!(seen[0].3.as_deref(), Some("Anna"));
}
