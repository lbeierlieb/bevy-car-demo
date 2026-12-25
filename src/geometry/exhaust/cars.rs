/// How one car's exhausts run, for each engine it comes with (its code in small letters and a trim
/// with it, the first the rough way is for).
struct Lay {
    car: &'static str,
    about: &'static str,
    engines: &'static [(&'static str, &'static str)],
    ways: Vec<Way>,
    /// The pipes' bore they're laid with (mm), about.
    bore: f32,
    /// Whether a pipe joins the two lines.
    crossover: bool,
}

impl Lay {
    /// How many times as much as its engine's own exhaust the one for `code` flows: pipes, catalysts,
    /// silencers (the ones the factory fitted bigger or freer).
    fn more(&self, code: &str) -> [f64; 3] {
        match code {
            "s40" => [1.37, 1.5, 1.5],
            "t16t" => [1.0, 1.0, 1.5],
            _ => [1.0; 3],
        }
    }
}

fn body(at: [f32; 3], long: f32, size: [f32; 2]) -> Body {
    Body {
        at,
        along: BACK,
        long,
        size,
    }
}

/// A line with everything on it in a row, front to back.
fn way(
    outlet: usize,
    down: &[[f32; 3]],
    catalyst: Body,
    between: &[[f32; 3]],
    silencer: Body,
    behind: &[[f32; 3]],
    tip: [f32; 3],
) -> Way {
    Way {
        outlet,
        down: down.to_vec(),
        catalyst,
        between: between.to_vec(),
        silencer,
        behind: behind.to_vec(),
        tip,
        out: BACK,
    }
}

/// A transverse engine's in the front, its exhaust side towards the cabin: down before the subframe,
/// back under the floor and past the tank, one silencer behind the axle.
fn transverse(z: f32, y: f32, tank: [f32; 2], silencer: Body, tip: [f32; 3]) -> Vec<Way> {
    let line = y - 45.0;
    vec![way(
        0,
        &[[150.0, line, z + 90.0]],
        body([160.0, y - 60.0, z + 400.0], 250.0, [170.0, 80.0]),
        &[[170.0, line, tank[0]], [180.0, line, tank[1]]],
        silencer,
        &[],
        tip,
    )]
}

fn cars() -> Vec<Lay> {
    let side = |x: f32| [x, 186.0, 725.0];
    let mut merrow = vec![
        way(
            0,
            &[[560.0, 200.0, -620.0]],
            body([730.0, 170.0, -690.0], 150.0, [150.0, 110.0]),
            &[],
            body([765.0, 192.0, 150.0], 220.0, [124.0, 132.0]),
            &[],
            side(935.0),
        ),
        way(
            1,
            &[[-560.0, 200.0, -620.0]],
            body([-730.0, 170.0, -690.0], 150.0, [150.0, 110.0]),
            &[],
            body([-765.0, 192.0, 150.0], 220.0, [124.0, 132.0]),
            &[],
            side(-935.0),
        ),
    ];
    merrow[0].out = [0.936, 0.0, 0.351];
    merrow[1].out = [-0.936, 0.0, 0.351];
    vec![
        Lay {
            car: "vireo",
            about: "One line: down behind the engine, under the floor right of the tank, out at the right.",
            engines: &[
                ("b16", "vireo.1-6"),
                ("b20", "vireo.2-0"),
                ("b16r", "vireo.1-6r"),
                ("b16t", "vireo.1-6-tx"),
            ],
            ways: transverse(
                -1245.0,
                140.0,
                [600.0, 1150.0],
                body([260.0, 190.0, 1500.0], 280.0, [260.0, 130.0]),
                [400.0, 252.0, 1925.0],
            ),
            bore: 60.0,
            crossover: false,
        },
        Lay {
            car: "tessel",
            about: "One line: down behind the engine, under the floor right of the tank, out at the right.",
            engines: &[("k20", "tessel.2-0"), ("k20r", "tessel.2-0r")],
            ways: transverse(
                -1260.0,
                150.0,
                [500.0, 1200.0],
                body([280.0, 180.0, 1530.0], 300.0, [280.0, 130.0]),
                [400.0, 255.0, 1985.0],
            ),
            bore: 66.0,
            crossover: false,
        },
        Lay {
            car: "aldine",
            about: "One line: down behind the engine, under the floor right of the tank, out at the right.",
            engines: &[("k20", "aldine.2-0"), ("k24", "aldine.2-4")],
            ways: transverse(
                -1385.0,
                150.0,
                [500.0, 1250.0],
                body([290.0, 190.0, 1750.0], 380.0, [300.0, 150.0]),
                [400.0, 359.0, 2470.0],
            ),
            bore: 68.0,
            crossover: false,
        },
        Lay {
            car: "bothy",
            about: "One line: down behind the engine, under the floor between the prop shaft and the right \
                    sill, out at the right.",
            engines: &[("k24", "bothy.2-4-awd")],
            ways: transverse(
                -1272.0,
                200.0,
                [300.0, 1200.0],
                body([290.0, 180.0, 1560.0], 340.0, [280.0, 140.0]),
                [400.0, 276.0, 2122.0],
            ),
            bore: 70.0,
            crossover: false,
        },
        Lay {
            car: "pipit",
            about: "One line: down behind the engine, under the floor right of the tank, out at the right.",
            engines: &[("t16t", "pipit.1-6-r4"), ("t15", "pipit.1-5")],
            ways: transverse(
                -1190.0,
                150.0,
                [500.0, 1150.0],
                body([290.0, 190.0, 1480.0], 270.0, [260.0, 130.0]),
                [495.0, 278.0, 1815.0],
            ),
            bore: 58.0,
            crossover: false,
        },
        Lay {
            car: "linnet",
            about: "One line: down beside the gearbox, under the floor right of the prop shaft and the \
                    tank, out at the right.",
            engines: &[("n16", "linnet.1-6")],
            ways: vec![way(
                0,
                &[[210.0, 200.0, -800.0]],
                body([200.0, 70.0, -500.0], 240.0, [160.0, 80.0]),
                &[[150.0, 75.0, 300.0], [160.0, 75.0, 1000.0]],
                body([270.0, 150.0, 1400.0], 280.0, [250.0, 120.0]),
                &[],
                [400.0, 334.0, 1958.0],
            )],
            bore: 58.0,
            crossover: false,
        },
        Lay {
            car: "harlow",
            about: "One line from the turbine's outlet: down beside the engine, under the floor between the prop shaft \
                    and the sill, out at the right.",
            engines: &[("d23t", "harlow.2-3t")],
            ways: vec![way(
                0,
                &[[285.0, 200.0, -960.0]],
                body([230.0, 85.0, -600.0], 260.0, [180.0, 85.0]),
                &[[150.0, 90.0, 300.0], [160.0, 90.0, 1200.0]],
                body([280.0, 190.0, 1680.0], 380.0, [320.0, 150.0]),
                &[],
                [590.0, 305.0, 2400.0],
            )],
            bore: 70.0,
            crossover: false,
        },
        Lay {
            car: "harlow",
            about: "Two lines, one a bank, a pipe between them under the prop shaft: both past the tank's right, out \
                    at the bumper's two ends.",
            engines: &[("h50", "harlow.5-0")],
            ways: vec![
                way(
                    0,
                    &[[330.0, 180.0, -800.0]],
                    body([260.0, 85.0, -560.0], 240.0, [170.0, 85.0]),
                    &[[120.0, 85.0, 250.0], [160.0, 85.0, 1200.0]],
                    body([370.0, 190.0, 1700.0], 360.0, [230.0, 150.0]),
                    &[],
                    [590.0, 305.0, 2400.0],
                ),
                way(
                    1,
                    &[[-330.0, 180.0, -800.0]],
                    body([-260.0, 85.0, -560.0], 240.0, [170.0, 85.0]),
                    &[[-90.0, 85.0, 250.0], [-90.0, 85.0, 1400.0]],
                    body([-330.0, 190.0, 1800.0], 260.0, [230.0, 150.0]),
                    &[],
                    [-590.0, 305.0, 2400.0],
                ),
            ],
            bore: 72.0,
            crossover: true,
        },
        Lay {
            car: "corwin",
            about: "Two lines, one a bank, a pipe between them under the prop shaft: both past the tank's right, out \
                    side by side at the right.",
            engines: &[("f47", "corwin.4-7")],
            ways: vec![
                way(
                    0,
                    &[[300.0, 180.0, -820.0]],
                    body([270.0, 85.0, -600.0], 240.0, [170.0, 85.0]),
                    &[[170.0, 90.0, 250.0], [280.0, 90.0, 1200.0]],
                    body([390.0, 150.0, 1680.0], 380.0, [170.0, 130.0]),
                    &[],
                    [460.0, 297.0, 2420.0],
                ),
                way(
                    1,
                    &[[-300.0, 180.0, -820.0]],
                    body([-270.0, 85.0, -600.0], 240.0, [170.0, 85.0]),
                    &[[-60.0, 90.0, 250.0], [80.0, 90.0, 1200.0]],
                    body([150.0, 150.0, 1680.0], 380.0, [170.0, 130.0]),
                    &[],
                    [360.0, 297.0, 2420.0],
                ),
            ],
            bore: 71.0,
            crossover: true,
        },
        Lay {
            car: "merrow",
            about: "Two lines, one a bank: out behind the front wheels and along the sills, out ahead of the rear wheels.",
            engines: &[("r80", "merrow.r80")],
            ways: merrow,
            bore: 82.0,
            crossover: false,
        },
        Lay {
            car: "shrike",
            about: "Two short lines, one a bank: out beside the engine and back to the bumper's two ends.",
            engines: &[
                ("s36", "shrike.3-6"),
                ("s40", "shrike.4-0-r"),
                ("s37t", "shrike.3-7-tt"),
            ],
            ways: [(0, -1.0), (1, 1.0)]
                .map(|(outlet, side)| {
                    way(
                        outlet,
                        &[[side * 330.0, 110.0, 1490.0]],
                        body([side * 440.0, 130.0, 1620.0], 120.0, [130.0, 100.0]),
                        &[],
                        body([side * 440.0, 180.0, 1900.0], 210.0, [180.0, 140.0]),
                        &[],
                        [side * 400.0, 220.0, 2285.0],
                    )
                })
                .into(),
            bore: 62.0,
            crossover: false,
        },
        Lay {
            car: "skerry",
            about: "One line: up beside the head, back over the gearbox and out of the engine cover's end.",
            engines: &[("k20r", "skerry.2-0"), ("k20s", "skerry.2-0s")],
            ways: vec![way(
                0,
                &[[193.0, 185.0, 614.0], [167.0, 520.0, 546.0]],
                body([166.0, 566.0, 625.0], 130.0, [90.0, 90.0]),
                &[],
                Body {
                    along: [0.0, -0.174, 0.985],
                    ..body([4.0, 523.0, 1077.0], 340.0, [168.0, 92.0])
                },
                &[[42.0, 408.0, 1577.0]],
                [112.0, 425.0, 1700.0],
            )],
            bore: 60.0,
            crossover: false,
        },
    ]
}
