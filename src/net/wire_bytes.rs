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

use super::protocol::{CarState, MapPlayer, PROTOCOL, ToClient, ToServer, Yours};
use super::wire::{Blob, decode_with, encode};
use crate::audio::EngineRun;
use crate::car::{Button, CarSetup, DriverInput, Taken};
use crate::catalogue::builtin;
use crate::dyno::rollers::{DynoAsk, DynoSaid, Hold};
use crate::events::view::{
    Act, Clock, Cue, HudLine, Lamp, MapMark, Menu, MenuAct, Moves, Object, ObjectKind, Piece,
    PieceKind, Place, Rgba, Row, RowKind, Rules, Sound, Target, Time, TimerFormat, TreeLamp, View,
};
use crate::events::{EventKind, Listed};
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
        flat: i == 2.0,
    };
    Motion {
        wheels: [wheel(1.0), wheel(2.0), wheel(3.0), wheel(4.0)],
        engine: EngineRun {
            running: true,
            rpm: 3456.5,
            fill: 0.75,
            turbo_speed: 1234.0,
            diverted: 0.125,
            dead: 0b100,
            cut: true,
        },
        lamps: Lamps {
            braking: true,
            reversing: false,
            indicators: [false, true],
            horn: true,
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
        wake: false,
        heli,
        rocket: None,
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
            steer: -0.375,
            throttle: 1.0,
            brake: 0.0,
            clutch: Some(0.625),
            handbrake: Some(0.875),
            handbrake_held: false,
            shifter: Some(-1),
            ignition_held: false,
            away: true,
            traction_control: true,
            abs: false,
            horn: true,
            ..default()
        }
        .pressing(Button::IndicateLeft, 2)
        .pressing(Button::IndicateRight, 3)
        .pressing(Button::Hazards, 1)
        .pressing(Button::ShiftUp, 1)
        .pressing(Button::Handbrake, 1)
        .pressing(Button::Reset, 1)
        .pressing(Button::Park, 30),
    ]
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
        moves: (id % 3 == 1).then_some(Moves {
            up: id > 1,
            down: id < 7,
        }),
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
    up("EnterEvent", ToServer::EnterEvent(4));
    up("LeaveEvent", ToServer::LeaveEvent);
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
    up("Travel", ToServer::Travel { to: 514 });
    up("TripReady", ToServer::TripReady);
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
        ("Up", Act::Up),
        ("Down", Act::Down),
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
            name: "Anna 2".into(),
            car: 70_000,
            chat: true,
        },
    );
    down("Refused", ToClient::Refused("Press Ctrl+F5".into()));
    down(
        "MapIs",
        ToClient::MapIs {
            fingerprint: 0xdead_beef_0bad_f00d,
            url: "/map".into(),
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
        ToClient::Cars {
            step: 1234,
            cars: vec![
                (7, state(None)),
                (8, state(Some(heli()))),
                (
                    9,
                    CarState {
                        scripted: true,
                        rocket: Some(crate::net::protocol::RocketState {
                            clock: 11.3,
                            clouds: 412.5,
                            held: true,
                        }),
                        ..state(None)
                    },
                ),
            ],
        },
    );
    down(
        "Tag",
        ToClient::Tag {
            car: 7,
            tag: Some(crate::net::protocol::NameTag {
                name: "Anna".into(),
                color: Rgba::rgb(255, 60, 40),
            }),
        },
    );
    down("Tag.none", ToClient::Tag { car: 8, tag: None });
    down(
        "Tint",
        ToClient::Tint {
            car: 7,
            tint: Some(Rgba::rgb(130, 200, 40).with_alpha(150)),
        },
    );
    down("Tint.none", ToClient::Tint { car: 8, tint: None });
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
        "Clock",
        ToClient::Clock(super::daytime::Reading {
            seconds: 9.5 * 3600.0,
            rate: 12.0,
            time: 1234.5,
        }),
    );
    down(
        "Weather",
        ToClient::Weather(crate::weather::Told {
            seed: 0x0123_4567_89ab_cdef,
            source: crate::weather::Source::World,
            here: crate::weather::Source::World,
            at: 3.5 * 86_400.0 + 9.5 * 3600.0,
            rate: 12.0,
            time: 1234.5,
        }),
    );
    down(
        "Weather.fixed",
        ToClient::Weather(crate::weather::Told {
            seed: 7,
            source: crate::weather::Source::Fixed(crate::weather::Kind::HeavyRain),
            here: crate::weather::Source::World,
            at: 1.0,
            rate: 24.0,
            time: 0.5,
        }),
    );
    down(
        "Weather.round",
        ToClient::Weather(crate::weather::Told {
            seed: 7,
            source: crate::weather::Source::World,
            here: crate::weather::Source::Fixed(crate::weather::Kind::Fog),
            at: 2.0,
            rate: 24.0,
            time: 0.5,
        }),
    );
    down(
        "Train",
        ToClient::Train(crate::rail::TrainLooks {
            model: 0x0123_4567_89ab_cdef,
            paint: [196, 64, 48],
        }),
    );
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
                heading: 90.0,
                sells: Vec::new(),
            },
            Shop {
                kind: ShopKind::Market,
                name: "Markt".into(),
                at: Vec2::new(-10.0, 5.5),
                heading: 271.5,
                sells: vec!["*".into(), "exhaust.*".into()],
            },
            Shop {
                kind: ShopKind::named("car"),
                name: "Werkstatt".into(),
                at: Vec2::new(0.5, -5.5),
                heading: 0.0,
                sells: vec!["clutch.*".into()],
            },
        ]),
    );
    down(
        "Travel",
        ToClient::Travel {
            points: vec![crate::travel::TravelPoint {
                name: "Breitengüßbach".into(),
                at: Vec2::new(2228.25, 4175.5),
                heading: 356.0,
            }],
            rocket: 0x1234_5678_9abc_def0,
        },
    );
    down(
        "TravelRefused",
        ToClient::TravelRefused("Stop the car first.".into()),
    );
    down(
        "Events",
        ToClient::Events(vec![
            Listed {
                look: EventKind::Race.look(),
                name: "Ring".into(),
                at: Vec2::new(1.0, 2.0),
                heading: 180.0,
            },
            Listed {
                look: EventKind::Drag.look(),
                name: "Strip".into(),
                at: Vec2::new(3.0, 4.0),
                heading: 12.5,
            },
        ]),
    );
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
        "Laid",
        ToClient::Laid {
            id: 8,
            plan: None,
            why: "That's no place for a pipe".into(),
        },
    );
    down(
        "Tried",
        ToClient::Tried {
            id: 7,
            why: Some("The cylinder head hits the left strut tower by 2 cm".into()),
            hits: vec![crate::geometry::Collision {
                says: "The cylinder head hits the left strut tower by 2 cm".into(),
                solids: Vec::new(),
            }],
        },
    );
    {
        use crate::geometry::{Collision, Fit, Pose, Solid};
        let turned = Pose::new(Vec3::new(0.1, 0.5, -1.2), Vec3::NEG_X, Vec3::Y).unwrap();
        let hits = |solids| Collision {
            says: "The cylinder head hits the left strut tower by 2 cm".into(),
            solids,
        };
        let fit = Fit {
            hits: vec![hits(vec![
                Solid::Box {
                    pose: turned,
                    size: Vec3::new(0.4, 0.2, 0.3),
                },
                Solid::Wall {
                    pose: turned,
                    size: [0.5, 0.25],
                },
            ])],
            refused: vec![hits(vec![
                Solid::Cylinder {
                    from: Vec3::ZERO,
                    to: Vec3::X,
                    radius: 0.1,
                },
                Solid::Tube {
                    path: vec![Vec3::ZERO, Vec3::X, Vec3::ONE],
                    radius: 0.03,
                },
                Solid::Ring {
                    from: Vec3::X,
                    to: Vec3::ZERO,
                    inner: 0.25,
                    outer: 0.5,
                },
            ])],
        };
        down("Fit", ToClient::Fit(Box::new(fit)));
    }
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
    let setup = CarSetup::named("vireo.1-6");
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
            parts: Box::new(spec.parts.clone()),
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
                keep: vec![5],
            },
        ),
        (
            "Fit.Wheel",
            Work::Fit {
                slots: vec![vec![4]],
                supply: Supply::Wheel(Box::new(Supply::Trunk(1)), Box::new(Supply::Held(2))),
                keep: Vec::new(),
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
        ("PutBack", Work::PutBack { at: path.clone() }),
        (
            "Rebore",
            Work::Rebore {
                at: path.clone(),
                size: 1,
            },
        ),
        (
            "Buy",
            Work::Buy {
                supply: Supply::Assembly(2),
                to: crate::fitting::Dest::Ship(7),
            },
        ),
        (
            "Buy.Trunk",
            Work::Buy {
                supply: Supply::Part {
                    def: 3,
                    variant: 1,
                    paint: 2,
                },
                to: crate::fitting::Dest::Trunk,
            },
        ),
        (
            "Buy.Here",
            Work::Buy {
                supply: Supply::Assembly(4),
                to: crate::fitting::Dest::Here,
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
        "ToServer.Lay",
        Message::Up(ToServer::Lay {
            id: 8,
            wanted: crate::geometry::exhaust::making::Wanted {
                place: Some(20),
                bore: 57.0,
                length: 0.0,
            },
        }),
    );
    data(
        "ToServer.Try",
        Message::Up(ToServer::Try {
            id: 7,
            works: vec![Work::Rebore {
                at: vec![4],
                size: 1,
            }],
        }),
    );
    data(
        "ToClient.Looks",
        Message::Down(ToClient::Looks {
            car: 3,
            looks: Box::new(Looks::of(&setup)),
        }),
    );
    data(
        "ToClient.Rig",
        Message::Down(ToClient::Rig {
            car: 4,
            rig: Box::new(crate::traffic::a_rig()),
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
        "ToServer.LaptopTune",
        Message::Up(ToServer::LaptopTune(Box::new(spec.ecu.clone()))),
    );
    data(
        "ToServer.Adjust",
        Message::Up(ToServer::Adjust {
            at: vec![6, 0],
            knob: 1,
            value: -2.5,
        }),
    );
    data(
        "ToClient.Adjusted",
        Message::Down(ToClient::Adjusted {
            at: vec![6, 0],
            knob: 1,
            value: -2.5,
            why: Some("It doesn't go that far".into()),
        }),
    );
    data(
        "ToClient.Retuned",
        Message::Down(ToClient::Retuned {
            ecu: Box::new(spec.ecu.clone()),
            why: Some("There's no laptop in the car".into()),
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
