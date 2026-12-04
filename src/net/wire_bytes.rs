//! The bytes of every message as recorded (`testdata/wire_bytes.txt`): a message's
//! encoding mustn't change without a `PROTOCOL` bump. One sample of every message's
//! variant, and of every variant of what's in them, encoded and compared with the
//! recording, and read back as the same bytes.
//!
//! Samples marked as the game's data (made from the built-in catalogue, a factory car)
//! change with that data: after a change to it, re-record with the ignored
//! `write_wire_bytes` (it refuses to change any other sample unless `PROTOCOL` was
//! bumped). After a bump, re-record too.

use bevy::prelude::*;

use super::protocol::{CarState, MapPlayer, PROTOCOL, ToClient, ToServer, Whole, Yours};
use super::wire::{Blob, decode_with, encode};
use crate::audio::EngineRun;
use crate::car::{CarSetup, DriverInput, Taken};
use crate::catalogue::builtin;
use crate::dyno::rollers::{DynoAsk, DynoSaid, Hold};
use crate::events::round::{Action, Game, Outcome, Phase, Play, Round};
use crate::events::view::{
    Act, Clock, Cue, HudLine, Lamp, MapMark, Menu, MenuAct, Object, ObjectKind, Piece, PieceKind,
    Place, Rgba, Row, RowKind, Rules, Sound, Target, Time, TimerFormat, TreeLamp, View,
};
use crate::events::{Event, EventKind, drag, hunt, race};
use crate::fitting::{Supply, Work};
use crate::heli::HeliPose;
use crate::logs::{LogAsk, LogInfo, LogStatus};
use crate::looks::{Lamps, Looks, Motion, WheelMotion};
use crate::owned::{OwnedView, ParkedView, Source, Stash};
use crate::shops::{Shop, ShopKind};
use crate::spec::CarSpec;
use crate::trade::{CarWare, Market, OfferView, Offered, Offering, Origin, Stock, Trade, Ware};
use crate::tunes::{Tune, TuneAct};

const RECORDED: &str = include_str!("testdata/wire_bytes.txt");
const FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/src/net/testdata/wire_bytes.txt"
);

enum Message {
    Up(ToServer),
    Down(ToClient),
}

impl Message {
    fn bytes(&self) -> Vec<u8> {
        match self {
            Message::Up(m) => encode(m),
            Message::Down(m) => encode(m),
        }
    }

    /// The bytes read as a message of the same kind and written again.
    fn again(&self, bytes: &[u8]) -> Option<Vec<u8>> {
        let catalogue = builtin();
        match self {
            Message::Up(_) => decode_with::<ToServer>(bytes, Some(&catalogue)).map(|m| encode(&m)),
            Message::Down(_) => {
                decode_with::<ToClient>(bytes, Some(&catalogue)).map(|m| encode(&m))
            }
        }
    }
}

/// A sample: its name, whether it's made of the game's data, the message.
struct Sample(String, bool, Message);

fn hello() -> ToServer {
    ToServer::Hello {
        protocol: 77,
        map: 0x0123_4567_89ab_cdef,
        name: "Anna".into(),
        password: "pässwort".into(),
    }
}

fn heli() -> HeliPose {
    HeliPose {
        time: 12.25,
        position: Vec3::new(4.0, 60.0, -3.0),
        velocity: Vec3::new(20.0, -1.5, 0.5),
        rotation: Quat::from_rotation_y(1.0),
        cable: 11.5,
        hooked: true,
    }
}

fn motion() -> Motion {
    let wheel = |i: f32| WheelMotion {
        theta: 0.1 * i,
        steer: -0.2 * i,
        spin: 3.0 + i,
    };
    Motion {
        wheels: [wheel(1.0), wheel(2.0), wheel(3.0), wheel(4.0)],
        engine: EngineRun {
            running: true,
            rpm: 3456.5,
            fill: 0.75,
            turbo_speed: 1234.0,
            diverted: 0.125,
        },
        lamps: Lamps {
            braking: true,
            reversing: false,
        },
    }
}

fn state(heli: Option<HeliPose>) -> CarState {
    CarState {
        time: 98.5,
        position: Vec3::new(1.0, 2.0, 3.0),
        rotation: Quat::from_rotation_y(0.3),
        velocity: Vec3::new(4.0, 5.0, 6.0),
        angular_velocity: Vec3::new(-0.5, 0.25, 0.125),
        motion: motion(),
        ghost: true,
        scripted: false,
        heli,
    }
}

fn inputs() -> Vec<DriverInput> {
    vec![
        DriverInput {
            throttle: 0.5,
            brake: 0.25,
            ..default()
        },
        DriverInput {
            steer: Some(-0.375),
            steer_keys: 1.0,
            throttle: 1.0,
            brake: 0.0,
            clutch: Some(0.625),
            handbrake: Some(0.875),
            handbrake_toggle: true,
            handbrake_held: false,
            shifter: Some(-1),
            shift: 1,
            ignition: true,
            ignition_held: false,
            reset: true,
            park: false,
            away: true,
            traction_control: true,
            abs: false,
        },
    ]
}

fn route() -> race::Route {
    race::Route {
        name: "Ring".into(),
        looped: true,
        grid: vec![
            race::GridSpot {
                at: Vec2::new(10.0, -5.0),
                heading: 1.5,
            },
            race::GridSpot {
                at: Vec2::new(12.0, -9.0),
                heading: 1.25,
            },
        ],
        checkpoints: vec![Vec2::new(100.0, 0.0), Vec2::new(0.0, 100.0)],
        line: vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(50.0, 1.0),
            Vec2::new(100.0, 3.0),
        ],
        widths: vec![6.0, 6.5, 7.0],
        marks: vec![0, 1, 1, 2],
        barriers: vec![race::Barrier {
            at: Vec2::new(40.0, 8.0),
            out: Vec2::new(0.0, 1.0),
            width: 5.5,
        }],
        placed: vec![race::Barrier {
            at: Vec2::new(60.0, -4.0),
            out: Vec2::new(1.0, 0.0),
            width: 9.0,
        }],
        open: vec![Vec2::new(70.0, 2.0)],
    }
}

fn race_settings(cars: race::Cars) -> race::Settings {
    race::Settings {
        route: 1,
        laps: 3,
        traffic: true,
        collisions: false,
        resets: true,
        cars,
        ai: vec![race::AiDriver { trim: 2 }, race::AiDriver { trim: 5 }],
        ai_skill: 4,
    }
}

fn hunt_settings(cars: hunt::Cars, catch: hunt::Catch) -> hunt::Settings {
    hunt::Settings {
        head_start: 30,
        duration: 600,
        traffic: false,
        hunters_reset: true,
        cars,
        catch,
    }
}

fn drag_settings() -> drag::Settings {
    drag::Settings {
        cars: race::Cars::Trim(3),
        ai: Some(race::AiDriver { trim: 7 }),
        ai_skill: 2,
    }
}

fn lane(player: u32, name: &str) -> drag::Lane {
    drag::Lane {
        player,
        name: name.into(),
        ai: player > 5,
        left: false,
        slip: drag::Slip {
            reaction: Some(0.5 + player as f32),
            marks: [Some(1.5), None, Some(4.25), Some(9.75), Some(13.5)],
            speeds: [Some(30.5), None],
        },
    }
}

fn standing() -> race::Standing {
    let racer = |player, ai| race::Racer {
        player,
        name: format!("Racer {player}"),
        gates: 3 + player as u16,
        at: 20.5,
        laps: vec![81.5, 79.25],
        finished: if ai { None } else { Some(161.0) },
        left: ai,
        ai,
    };
    race::Standing {
        racers: vec![racer(1, false), racer(7, true)],
        closes: Some(190.0),
    }
}

fn round(game: Game, phase: Phase) -> Round {
    Round {
        event: 2,
        players: vec![3, 1, 9],
        host: 1,
        game,
        phase,
        best: vec![race::Best {
            name: "Ben".into(),
            time: 75.5,
        }],
        ai_room: 5,
        preparing: true,
    }
}

fn log_info(id: i64) -> LogInfo {
    LogInfo {
        id,
        created: 1_700_000_000 + id,
        car: "Vireo".into(),
        engine: "B16".into(),
        engine_print: 0xfeed_beef_1234,
        ecu: "Stock".into(),
        tune: Some("track day".into()),
        seconds: 42.5,
        note: "pulls hard in third".into(),
        dyno: true,
        size: 9876,
    }
}

/// Every sample, in the recording's order.
/// An event view with every kind of row, piece, thing and mark in it.
fn event_view() -> View {
    let server = |at| Time {
        at,
        clock: Clock::Server,
    };
    let car = |at| Time {
        at,
        clock: Clock::OurCar,
    };
    let red = Rgba::rgb(255, 0, 0);
    let lamp = Lamp {
        color: Rgba::rgb(255, 160, 10),
        on: car(4.0),
        off: Some(car(4.5)),
    };
    let row = |id, kind| Row {
        id,
        enabled: id % 2 == 0,
        kind,
    };
    let piece = |kind| Piece {
        color: Rgba::WHITE,
        size: 18.0,
        kind,
    };
    let at = Vec2::new(-87.0, 2286.0);
    let forward = Vec2::new(0.6, 0.8);
    View {
        menu: Some(Menu {
            id: 3,
            rev: 12,
            acked: 4,
            title: "Car hunt".into(),
            place: Place::Right,
            width: 440.0,
            rows: vec![
                row(0, RowKind::Section("Settings".into())),
                row(1, RowKind::Note("Waiting for a hunter.".into())),
                row(2, RowKind::Warning("Not with traffic.".into())),
                row(
                    3,
                    RowKind::Info {
                        label: "Hunted".into(),
                        value: "Anna".into(),
                    },
                ),
                row(
                    4,
                    RowKind::Button {
                        label: "Start".into(),
                        detail: "2 players".into(),
                    },
                ),
                row(
                    5,
                    RowKind::Toggle {
                        label: "Traffic".into(),
                        on: true,
                    },
                ),
                row(
                    6,
                    RowKind::Choice {
                        label: "Cars".into(),
                        options: vec!["Player cars".into(), "Factory cars".into()],
                        index: 1,
                    },
                ),
                row(
                    7,
                    RowKind::Slider {
                        label: "Head start".into(),
                        min: 0.0,
                        max: 120.0,
                        step: 5.0,
                        value: 10.0,
                        unit: "s".into(),
                    },
                ),
                row(
                    8,
                    RowKind::Submenu {
                        label: "AI drivers".into(),
                        value: "2".into(),
                        rows: vec![row(9, RowKind::Section("Inside".into()))],
                    },
                ),
                row(
                    10,
                    RowKind::Table {
                        cells: vec![
                            vec![
                                ("Reaction".into(), Rgba::rgb(170, 170, 170)),
                                ("0.412".into(), Rgba::WHITE),
                            ],
                            vec![("Win".into(), Rgba::rgb(255, 210, 40))],
                        ],
                    },
                ),
            ],
        }),
        hud: vec![
            HudLine {
                pieces: vec![
                    piece(PieceKind::Text("Lap 2/3".into())),
                    piece(PieceKind::Timer {
                        at: server(12.5),
                        down: false,
                        format: TimerFormat::Minutes,
                    }),
                    piece(PieceKind::Distance {
                        to: Target::NearestOf(vec![2, 3]),
                        steps: vec![(100.0, 5.0), (f32::MAX, 10.0)],
                        colors: vec![(50.0, red)],
                    }),
                ],
                from: Some(server(10.0)),
                until: None,
            },
            HudLine {
                pieces: vec![
                    piece(PieceKind::Arrow {
                        to: Target::Point(at),
                    }),
                    piece(PieceKind::Meter {
                        from: server(20.0),
                        to: server(30.0),
                    }),
                    piece(PieceKind::Lamps(vec![lamp])),
                    piece(PieceKind::Button {
                        row: 7,
                        label: "Start again".into(),
                    }),
                ],
                from: None,
                until: Some(car(3.0)),
            },
        ],
        objects: vec![
            Object {
                id: 1,
                kind: ObjectKind::Gate {
                    at,
                    forward,
                    width: 6.5,
                    color: Rgba::rgb(80, 255, 80).with_alpha(217),
                },
            },
            Object {
                id: 2,
                kind: ObjectKind::Banner {
                    at,
                    forward,
                    width: 6.5,
                    color: Rgba::rgb(255, 210, 40),
                    text: "Finish".into(),
                },
            },
            Object {
                id: 3,
                kind: ObjectKind::RoadLine {
                    points: vec![at, at + forward * 400.0],
                    width: 0.1,
                    color: Rgba::WHITE,
                    dash: Some((3.0, 9.0)),
                },
            },
            Object {
                id: 4,
                kind: ObjectKind::LampTree {
                    at,
                    forward,
                    lamps: vec![TreeLamp {
                        right: -0.25,
                        up: 1.4,
                        radius: 0.09,
                        lamp,
                    }],
                },
            },
            Object {
                id: 5,
                kind: ObjectKind::Disc {
                    at,
                    radius: 4.0,
                    color: red,
                },
            },
            Object {
                id: 6,
                kind: ObjectKind::Barrier {
                    at,
                    out: forward,
                    width: 7.5,
                },
            },
        ],
        marks: vec![
            MapMark::Line {
                points: vec![at, at + forward * 100.0],
                color: Rgba::rgb(60, 200, 255),
                width: 4.0,
            },
            MapMark::Point {
                at,
                color: red,
                label: "Next".into(),
                radius: 6.0,
            },
            MapMark::Cars {
                players: vec![2],
                color: red,
                legend: "Hunters".into(),
            },
        ],
        rules: Rules {
            held_until: Some(server(15.0)),
            ghost_players: true,
            private: true,
            leave: Some("Leave the hunt".into()),
        },
        cues: vec![
            Cue {
                at: car(3.5),
                sound: Sound::Count,
            },
            Cue {
                at: car(5.0),
                sound: Sound::Go,
            },
        ],
        central: vec![row(
            0,
            RowKind::Button {
                label: "Start again".into(),
                detail: String::new(),
            },
        )],
    }
}

fn samples() -> Vec<Sample> {
    let mut all = Vec::new();
    let mut up = |name: &str, m: ToServer| {
        all.push(Sample(format!("ToServer.{name}"), false, Message::Up(m)))
    };

    up("Hello", hello());
    up("Chat", ToServer::Chat("Hallo, Grüße".into()));
    for (name, action) in [
        ("Enter", Action::Enter(4)),
        ("Lobby", Action::Lobby(5)),
        ("Leave", Action::Leave),
        (
            "Game.Hunt",
            Action::Game(Game::Hunt(hunt_settings(
                hunt::Cars::Factory,
                hunt::Catch::Tag,
            ))),
        ),
        (
            "Game.Hunt.own",
            Action::Game(Game::Hunt(hunt_settings(
                hunt::Cars::Own,
                hunt::Catch::Stop,
            ))),
        ),
        (
            "Game.Race",
            Action::Game(Game::Race(race_settings(race::Cars::Own))),
        ),
        (
            "Game.Trial",
            Action::Game(Game::Trial(race_settings(race::Cars::Trim(6)))),
        ),
        ("Game.Drag", Action::Game(Game::Drag(drag_settings()))),
        ("Host", Action::Host(77)),
        ("Start", Action::Start),
        ("Trial", Action::Trial(3)),
        ("Restart", Action::Restart),
    ] {
        up(&format!("Event.{name}"), ToServer::Event(action));
    }
    up(
        "Buy",
        ToServer::Buy {
            trim: 5,
            trade_in: true,
        },
    );
    up(
        "Maps",
        ToServer::Maps {
            fingerprint: 0x1122_3344_5566_7788,
        },
    );
    up(
        "Model",
        ToServer::Model {
            fingerprint: 0x8877_6655_4433_2211,
        },
    );
    up(
        "Inputs",
        ToServer::Inputs {
            last: 4321,
            inputs: inputs(),
        },
    );
    up(
        "Fill",
        ToServer::Fill {
            grade: 2,
            litres: 0.375,
        },
    );
    up(
        "Put",
        ToServer::Put {
            state: vec![1, 2, 3, 250],
        },
    );
    for (name, stash) in [
        ("Unload", Stash::Unload { item: 3 }),
        ("Load", Stash::Load { item: 4 }),
        (
            "ShipHome.here",
            Stash::ShipHome {
                from: Source::Here,
                item: 5,
            },
        ),
        (
            "ShipHome.trunk",
            Stash::ShipHome {
                from: Source::Trunk,
                item: 6,
            },
        ),
        ("Ship", Stash::Ship { item: 7, shop: 8 }),
        ("Drive", Stash::Drive { car: 9 }),
        ("FreeCar", Stash::FreeCar),
    ] {
        up(&format!("Stash.{name}"), ToServer::Stash(stash));
    }
    up("Rescue", ToServer::Rescue { to: 513 });
    for (name, trade) in [
        ("Look", Trade::Look),
        ("BuyPart", Trade::BuyPart { ware: 70_001 }),
        (
            "Sell",
            Trade::Sell {
                from: Source::Here,
                item: 12,
            },
        ),
        (
            "BuyCar",
            Trade::BuyCar {
                ware: 70_002,
                trade_in: true,
            },
        ),
        (
            "Offer.trunk",
            Trade::Offer {
                what: Offering::Part {
                    from: Origin::Trunk,
                    item: 2,
                },
                price: 12_345,
            },
        ),
        (
            "Offer.here",
            Trade::Offer {
                what: Offering::Part {
                    from: Origin::Here,
                    item: 3,
                },
                price: 23_456,
            },
        ),
        (
            "Offer.garage",
            Trade::Offer {
                what: Offering::Part {
                    from: Origin::Garage,
                    item: 4,
                },
                price: 34_567,
            },
        ),
        (
            "Offer.car",
            Trade::Offer {
                what: Offering::Car { car: 1 },
                price: 1_000_000,
            },
        ),
        ("Withdraw", Trade::Withdraw { offer: 1 << 40 }),
        (
            "BuyOffer",
            Trade::BuyOffer {
                offer: 77,
                price: 999,
            },
        ),
    ] {
        up(&format!("Trade.{name}"), ToServer::Trade(trade));
    }
    up("Here", ToServer::Here);
    up("MapPiece", ToServer::MapPiece { index: 65_537 });
    up(
        "Tune.Save",
        ToServer::Tune(TuneAct::Save(Tune {
            name: "track day".into(),
            text: "ve 1 2 3\nspark 4 5 6\n".into(),
        })),
    );
    up(
        "Tune.Delete",
        ToServer::Tune(TuneAct::Delete { name: "old".into() }),
    );
    for (name, ask) in [
        (
            "Start",
            LogAsk::Start {
                tune: Some("mine".into()),
            },
        ),
        ("Start.none", LogAsk::Start { tune: None }),
        ("Stop", LogAsk::Stop),
        (
            "Save",
            LogAsk::Save {
                note: "a note".into(),
            },
        ),
        ("Discard", LogAsk::Discard),
        ("Delete", LogAsk::Delete { id: -5 }),
        ("Piece", LogAsk::Piece { id: 12, index: 3 }),
        (
            "Upload",
            LogAsk::Upload {
                index: 2,
                last: true,
                bytes: Blob(vec![9, 8, 7]),
                tune: None,
            },
        ),
    ] {
        up(&format!("Log.{name}"), ToServer::Log(ask));
    }
    up(
        "Watch",
        ToServer::Watch {
            cars: vec![3, 9, 70_000],
        },
    );
    let hold = Hold {
        rpm: 4500.0,
        throttle: 0.625,
    };
    for (name, ask) in [
        ("Run", DynoAsk::Run { hold: Some(hold) }),
        ("Run.pull", DynoAsk::Run { hold: None }),
        ("Hold", DynoAsk::Hold(hold)),
        ("Stop", DynoAsk::Stop),
    ] {
        up(&format!("Dyno.{name}"), ToServer::Dyno(ask));
    }
    up("Follow", ToServer::Follow { player: Some(7) });
    up("Follow.none", ToServer::Follow { player: None });
    for (name, act) in [
        ("Press", Act::Press),
        ("Toggle", Act::Toggle(true)),
        ("Choose", Act::Choose(3)),
        ("Slide", Act::Slide(42.5)),
    ] {
        up(
            &format!("EventAct.{name}"),
            ToServer::EventAct(MenuAct {
                menu: 2,
                rev: 17,
                seq: 5,
                row: 9,
                act,
            }),
        );
    }

    let mut down = |name: &str, m: ToClient| {
        all.push(Sample(format!("ToClient.{name}"), false, Message::Down(m)))
    };
    down(
        "Welcome",
        ToClient::Welcome {
            you: 3,
            car: 70_000,
            chat: true,
        },
    );
    down("Refused", ToClient::Refused("Press Ctrl+F5".into()));
    down(
        "MapIs",
        ToClient::MapIs {
            fingerprint: 0xdead_beef_0bad_f00d,
            size: 12_345_678,
            piece: 65_536,
        },
    );
    down(
        "MapPiece",
        ToClient::MapPiece {
            index: 7,
            bytes: Blob(vec![0, 1, 2, 3, 255]),
        },
    );
    down(
        "Joined",
        ToClient::Joined {
            id: 4,
            name: "Ben".into(),
            ai: false,
        },
    );
    down("Left", ToClient::Left { id: 5 });
    down(
        "Cars",
        ToClient::Cars(vec![(7, state(None)), (8, state(Some(heli())))]),
    );
    down(
        "Tag",
        ToClient::Tag {
            car: 7,
            name: Some("Anna".into()),
        },
    );
    down("Tag.none", ToClient::Tag { car: 8, name: None });
    down("Gone", ToClient::Gone { car: 9 });
    down(
        "Map",
        ToClient::Map(vec![MapPlayer {
            id: 2,
            position: Vec2::new(100.5, -200.25),
            velocity: Vec2::new(3.0, 4.0),
            forward: Vec2::new(0.6, 0.8),
            paint: 1,
        }]),
    );
    down("Pings", ToClient::Pings(vec![(1, 35), (2, 250)]));
    down(
        "Chat",
        ToClient::Chat {
            from: 0,
            text: "Anna joined".into(),
        },
    );
    down(
        "Shops",
        ToClient::Shops(vec![
            Shop {
                kind: ShopKind::Gas,
                name: "Tankstelle".into(),
                at: Vec2::new(10.0, 20.0),
                sells: Vec::new(),
            },
            Shop {
                kind: ShopKind::Market,
                name: "Markt".into(),
                at: Vec2::new(-10.0, 5.5),
                sells: vec!["*".into(), "exhaust.*".into()],
            },
        ]),
    );
    down(
        "Events",
        ToClient::Events(vec![
            Event {
                kind: EventKind::Race,
                look: EventKind::Race.look(),
                name: "Ring".into(),
                at: Vec2::new(1.0, 2.0),
                routes: vec![route()],
                start: Some((Vec2::new(7.0, 8.0), 0.5)),
                strip: None,
            },
            Event {
                kind: EventKind::Drag,
                look: EventKind::Drag.look(),
                name: "Strip".into(),
                at: Vec2::new(3.0, 4.0),
                routes: Vec::new(),
                start: None,
                strip: Some(drag::Strip {
                    line: vec![Vec2::new(0.0, 0.0), Vec2::new(0.0, 400.0)],
                    width: 12.5,
                }),
            },
        ]),
    );
    let hunt_outcome = |ending| {
        Outcome::Hunt(hunt::Outcome {
            hunted: "Anna".into(),
            ending,
        })
    };
    let hunt_game = Game::Hunt(hunt_settings(hunt::Cars::Factory, hunt::Catch::Stop));
    for (name, phase) in [
        ("Lobby", Phase::Lobby { last: None }),
        (
            "Lobby.Caught",
            Phase::Lobby {
                last: Some(hunt_outcome(hunt::Ending::Caught(253.0))),
            },
        ),
        (
            "Lobby.Escaped",
            Phase::Lobby {
                last: Some(hunt_outcome(hunt::Ending::Escaped)),
            },
        ),
        (
            "Lobby.HuntedLeft",
            Phase::Lobby {
                last: Some(hunt_outcome(hunt::Ending::HuntedLeft)),
            },
        ),
        (
            "Lobby.NoHunters",
            Phase::Lobby {
                last: Some(hunt_outcome(hunt::Ending::NoHunters)),
            },
        ),
        (
            "Lobby.Tagged",
            Phase::Lobby {
                last: Some(hunt_outcome(hunt::Ending::Tagged {
                    by: "Ben".into(),
                    after: 61.5,
                })),
            },
        ),
        (
            "Lobby.Race",
            Phase::Lobby {
                last: Some(Outcome::Race(race::Results {
                    route: "Ring".into(),
                    entries: vec![
                        race::Entry {
                            name: "Anna".into(),
                            time: Some(160.5),
                            best_lap: Some(79.25),
                            left: false,
                            ai: false,
                        },
                        race::Entry {
                            name: "Bot".into(),
                            time: None,
                            best_lap: None,
                            left: true,
                            ai: true,
                        },
                    ],
                })),
            },
        ),
        (
            "Lobby.Drag",
            Phase::Lobby {
                last: Some(Outcome::Drag(drag::Timeslip {
                    lanes: vec![lane(1, "Anna"), lane(9, "Bot")],
                    winner: Some(1),
                    verdict: drag::Verdict::First,
                })),
            },
        ),
        (
            "Running.Hunt",
            Phase::Running {
                start: 12.5,
                play: Play::Hunt { slow: Some(30.25) },
            },
        ),
        (
            "Running.Race",
            Phase::Running {
                start: 3.0,
                play: Play::Race(standing()),
            },
        ),
        (
            "Running.Drag",
            Phase::Running {
                start: 5.0,
                play: Play::Drag(drag::Run {
                    green: 6.5,
                    lanes: vec![lane(2, "Ben")],
                    closes: 66.5,
                }),
            },
        ),
    ] {
        down(
            &format!("Round.{name}"),
            ToClient::Round(Some(round(hunt_game.clone(), phase))),
        );
    }
    for (i, verdict) in [
        drag::Verdict::Solo,
        drag::Verdict::RedLight,
        drag::Verdict::BothRed,
        drag::Verdict::Alone,
        drag::Verdict::Nobody,
    ]
    .into_iter()
    .enumerate()
    {
        let slip = drag::Timeslip {
            lanes: vec![lane(i as u32, "Anna")],
            winner: None,
            verdict,
        };
        let phase = Phase::Lobby {
            last: Some(Outcome::Drag(slip)),
        };
        down(
            &format!("Round.Lobby.Drag.{verdict:?}"),
            ToClient::Round(Some(round(Game::Drag(drag_settings()), phase))),
        );
    }
    down("Round.none", ToClient::Round(None));
    down("Busy", ToClient::Busy(vec![(1, 2), (3, 4)]));
    down("Heli", ToClient::Heli(heli()));
    down("Pace", ToClient::Pace { early: -3 });
    down(
        "Yours",
        ToClient::Yours(Yours {
            step: 1234,
            time: 56.75,
            moved: 3,
            taken: Some(Taken::Rescued("The helicopter has your car".into())),
            state: vec![5, 6, 7],
        }),
    );
    down(
        "Yours.held",
        ToClient::Yours(Yours {
            step: 1234,
            time: 56.75,
            moved: 3,
            taken: Some(Taken::Held),
            state: vec![5, 6, 7],
        }),
    );
    down(
        "Maps",
        ToClient::Maps {
            fingerprint: 11,
            text: Some(Blob(vec![1, 2])),
        },
    );
    down(
        "Model",
        ToClient::Model {
            fingerprint: 12,
            text: None,
        },
    );
    down("Done", ToClient::Done { id: 99 });
    down(
        "Carless",
        ToClient::Carless {
            garage: 2,
            said: "You have no car".into(),
        },
    );
    down(
        "Tunes",
        ToClient::Tunes(vec![Tune {
            name: "a".into(),
            text: "b".into(),
        }]),
    );
    down(
        "Logging",
        ToClient::Logging(LogStatus {
            recording: Some(12.5),
            unsaved: Some(log_info(1)),
            saved: vec![log_info(2), log_info(3)],
            said: Some("Saved".into()),
        }),
    );
    down("Logging.none", ToClient::Logging(LogStatus::default()));
    down(
        "LogPiece",
        ToClient::LogPiece {
            id: 4,
            index: 5,
            size: 6,
            bytes: Blob(vec![7, 8]),
        },
    );
    down(
        "BakedFor",
        ToClient::BakedFor {
            fingerprint: 13,
            text: None,
            why: "Not that one".into(),
        },
    );
    down(
        "Whole",
        ToClient::Whole(Whole {
            car: 17,
            time: 45.5,
            input: inputs()[1],
            state: (0..200u8).collect(),
        }),
    );
    down(
        "Dyno.Started",
        ToClient::Dyno(DynoSaid::Started {
            state: vec![1, 2, 3],
        }),
    );
    down(
        "Dyno.Refused",
        ToClient::Dyno(DynoSaid::Refused("No fuel".into())),
    );
    down(
        "Following",
        ToClient::Following {
            player: Some(7),
            car: 70_000,
            why: String::new(),
        },
    );
    down(
        "Following.over",
        ToClient::Following {
            player: None,
            car: 0,
            why: "Anna left".into(),
        },
    );
    down("Watched", ToClient::Watched { by: 7, on: true });
    down(
        "EventView",
        ToClient::EventView(Some(Box::new(event_view()))),
    );
    down("EventView.empty", ToClient::EventView(Some(Box::default())));
    down("EventView.none", ToClient::EventView(None));

    // Made of the game's data.
    let catalogue = builtin();
    let setup = CarSetup::factory(0, 0);
    let spec = CarSpec::of(&setup);
    let car = spec.car.clone();
    let part = (car.slots.iter().flatten())
        .find(|item| item.def(&catalogue).kind != crate::items::Kind::Chassis)
        .expect("a part on the car")
        .clone();
    let parked = ParkedView {
        car: car.clone(),
        cargo: vec![part.clone()],
    };
    let mut data = |name: &str, m: Message| all.push(Sample(name.into(), true, m));
    data(
        "ToServer.PutSpec",
        Message::Up(ToServer::PutSpec {
            spec: Box::new(spec.clone()),
        }),
    );
    data(
        "ToServer.BakeFor",
        Message::Up(ToServer::BakeFor {
            parts: spec.parts.clone(),
        }),
    );
    let path = vec![0u8, 2];
    for (name, work) in [
        (
            "Fit",
            Work::Fit {
                slots: vec![path.clone(), vec![1]],
                supply: Supply::Part {
                    def: 3,
                    variant: 1,
                    paint: 2,
                },
            },
        ),
        (
            "Fit.Wheel",
            Work::Fit {
                slots: vec![vec![4]],
                supply: Supply::Wheel(Box::new(Supply::Trunk(1)), Box::new(Supply::Held(2))),
            },
        ),
        ("Remove", Work::Remove { slot: path.clone() }),
        (
            "Knob",
            Work::Knob {
                at: path.clone(),
                knob: 1,
                value: 0.25,
            },
        ),
        (
            "Paint",
            Work::Paint {
                at: path.clone(),
                paint: 3,
            },
        ),
        ("Tune", Work::Tune(Box::new(spec.ecu.clone()))),
        ("MakeWheel", Work::MakeWheel(Supply::Assembly(5))),
        ("Split", Work::Split { item: 6 }),
        (
            "Rebore",
            Work::Rebore {
                at: path.clone(),
                size: 1,
            },
        ),
    ] {
        data(
            &format!("ToServer.Work.{name}"),
            Message::Up(ToServer::Work {
                id: 31,
                works: vec![work],
            }),
        );
    }
    data(
        "ToClient.Looks",
        Message::Down(ToClient::Looks {
            car: 3,
            looks: Box::new(Looks::of(&setup)),
        }),
    );
    data(
        "ToClient.Catalogue",
        Message::Down(ToClient::Catalogue(catalogue.clone())),
    );
    data(
        "ToClient.YourCar",
        Message::Down(ToClient::YourCar(Box::new(spec.clone()))),
    );
    data(
        "ToClient.Built",
        Message::Down(ToClient::Built {
            car: 7,
            spec: Box::new(spec.clone()),
        }),
    );
    data(
        "ToClient.Owned",
        Message::Down(ToClient::Owned {
            owned: Box::new(OwnedView {
                money: 123_456,
                cars: vec![parked.clone()],
                parts: vec![part.clone()],
                held: vec![(4, vec![part.clone()])],
            }),
            why: Some("No room".into()),
        }),
    );
    data(
        "ToClient.Stock",
        Message::Down(ToClient::Stock(Box::new(Stock {
            shop: 5,
            parts: vec![Ware {
                id: 1,
                item: part.clone(),
                price: 4_500,
            }],
            cars: vec![CarWare {
                id: 2,
                trim: 0,
                car: car.clone(),
                km: 120_000,
                price: 300_000,
            }],
        }))),
    );
    data(
        "ToClient.Market",
        Message::Down(ToClient::Market(Box::new(Market {
            offers: vec![
                OfferView {
                    id: 1,
                    seller: "Anna".into(),
                    mine: false,
                    price: 1000,
                    what: Offered::Part(part.clone()),
                },
                OfferView {
                    id: 2,
                    seller: "Ben".into(),
                    mine: true,
                    price: 2000,
                    what: Offered::Car(parked.clone()),
                },
            ],
        }))),
    );
    all
}

/// The longest message recorded byte by byte; a longer one by its length and hash.
const LONGEST_HEX: usize = 2048;

/// A message's bytes as recorded: as hex, or a long one's length and hash.
fn hex(bytes: &[u8]) -> String {
    if bytes.len() > LONGEST_HEX {
        let hash = crate::terrain::fingerprint(bytes);
        return format!("{}:{hash:016x}", bytes.len());
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The recording: the protocol it was made under, and each sample's bytes by name.
fn recorded(text: &str) -> (u32, Vec<(String, String)>) {
    let mut lines = text.lines();
    let protocol = (lines.next())
        .and_then(|l| l.strip_prefix("protocol "))
        .and_then(|n| n.parse().ok())
        .expect("the protocol on the first line");
    let samples = lines
        .map(|l| {
            let (name, bytes) = l.split_once(' ').expect("a name and bytes");
            (name.to_string(), bytes.to_string())
        })
        .collect();
    (protocol, samples)
}

#[test]
fn messages_are_encoded_as_recorded() {
    let (protocol, recorded) = recorded(RECORDED);
    assert_eq!(
        protocol, PROTOCOL,
        "PROTOCOL was bumped: re-record with write_wire_bytes"
    );
    let samples = samples();
    let names: Vec<&str> = samples.iter().map(|s| s.0.as_str()).collect();
    let unique: std::collections::HashSet<&str> = names.iter().copied().collect();
    assert_eq!(unique.len(), names.len(), "two samples of the same name");
    let kept: Vec<&str> = recorded.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(names, kept, "the samples aren't the recorded ones");
    for (Sample(name, data, message), (_, bytes)) in samples.iter().zip(&recorded) {
        let now = message.bytes();
        assert!(
            hex(&now) == *bytes,
            "{name}'s bytes changed: bump PROTOCOL and re-record (write_wire_bytes){}",
            if *data {
                ", or re-record if only the game's data changed"
            } else {
                ""
            }
        );
        assert_eq!(
            message.again(&now).map(|b| hex(&b)),
            Some(bytes.clone()),
            "{name} doesn't read back as itself"
        );
    }
}

/// Records the samples' bytes; a sample not made of the game's data only if it's new or
/// `PROTOCOL` was bumped.
#[test]
#[ignore]
fn write_wire_bytes() {
    let (protocol, recorded) = std::fs::read_to_string(FILE)
        .ok()
        .map_or((PROTOCOL, Vec::new()), |text| recorded(&text));
    let mut out = format!("protocol {PROTOCOL}\n");
    for Sample(name, data, message) in samples() {
        let now = hex(&message.bytes());
        if let Some((_, was)) = recorded.iter().find(|(n, _)| *n == name) {
            assert!(
                data || protocol != PROTOCOL || *was == now,
                "{name}'s bytes changed with PROTOCOL as it was: bump it"
            );
        }
        out += &format!("{name} {now}\n");
    }
    std::fs::write(FILE, out).unwrap();
}
