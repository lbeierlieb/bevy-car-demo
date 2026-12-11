//! What a player is shown of the event round they're in, as the server sends it
//! (`ToClient::EventView`): a window of rows, lines of the bar at the top, things in the
//! world, marks on the map, sounds at times, the round's rules for the game and rows for
//! the central menu. All of it generic pieces, no game's words: the server builds a view
//! per player from its rules (`rounds`, `views`), the game shows whatever comes. It's
//! sent whole when it changes; live values (clocks, lamps, distances) the game counts
//! itself from the times and targets in it, so it changes on things happening, not
//! every frame. What players do in a menu goes back as `ToServer::EventAct`.

use bevy::color::Color;
use bevy::math::Vec2;

use crate::net::protocol::PlayerId;
use crate::net::wire::{LongText, Reader, Wire, fields, listed, tagged};

/// The most rows in a menu (or a submenu), options in a choice, lines in the bar, pieces in
/// a line, things in the world, marks on the map, cues, rows for the central menu, lamps
/// (in a piece or a tree), players in a target or a map mark, and points in a line.
pub const MOST_ROWS: usize = 64;
pub const MOST_OPTIONS: usize = 64;
pub const MOST_LINES: usize = 8;
pub const MOST_PIECES: usize = 16;
pub const MOST_OBJECTS: usize = 1024;
pub const MOST_MARKS: usize = 1024;
pub const MOST_CUES: usize = 64;
pub const MOST_CENTRAL: usize = 8;
pub const MOST_LAMPS: usize = 64;
pub const MOST_PLAYERS: usize = 64;
pub const MOST_POINTS: usize = 16_384;
/// The most columns in a table.
pub const MOST_COLUMNS: usize = 8;
/// The most thresholds in a distance's steps or colours.
pub const MOST_THRESHOLDS: usize = 8;

/// The menu id that acts on the central menu's rows (`View::central`) carry.
pub const CENTRAL: u16 = u16::MAX;

/// The id of a menu's row that leaves the event (a button: the game's own leaving, as
/// back does where no submenu is open).
pub const LEAVE: u16 = u16::MAX;

/// Everything we're shown of the round we're in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// The window (a lobby, a question, the results), if any.
    pub menu: Option<Menu>,
    /// The bar at the top, a line each, top first.
    pub hud: Vec<HudLine>,
    /// Things in the world (only ours: the round's realm has them).
    pub objects: Vec<Object>,
    /// Marks on the map (M).
    pub marks: Vec<MapMark>,
    pub rules: Rules,
    /// Sounds to play at their times.
    pub cues: Vec<Cue>,
    /// Rows for the central menu (Esc) while we're in the round (restart a time trial),
    /// acted on with the menu id `CENTRAL`.
    pub central: Vec<Row>,
}

/// What the round changes about playing, whatever the game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    /// Our car is held (the server's `Car::hold`) until then: the game says so and
    /// counts it down.
    pub held_until: Option<Time>,
    /// Other players' cars are ghosts to ours (they're named: a race without collisions).
    pub ghost_players: bool,
    /// Shops' and events' markers are hidden (a round under way, in a world of its own).
    pub private: bool,
    /// What leaving is called in the game's own menus ("Leave the race"); none: there's
    /// nothing to leave (the game's leaving stays as it is, generic).
    pub leave: Option<String>,
}

/// A moment, on one of the clocks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Time {
    /// Seconds on `clock`.
    pub at: f64,
    pub clock: Clock,
}

impl Time {
    /// `at` on the server's clock.
    pub const fn server(at: f64) -> Self {
        Self {
            at,
            clock: Clock::Server,
        }
    }

    /// `at` on our car's timeline.
    pub const fn our_car(at: f64) -> Self {
        Self {
            at,
            clock: Clock::OurCar,
        }
    }
}

/// The clocks a `Time` can be on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clock {
    /// The server's (`Connection::server_time`): a countdown everyone sees alike.
    #[default]
    Server,
    /// Our car's timeline (the server's time of the step our car is at,
    /// `Connection::step_time`): a drag tree's lamps, so the round trip isn't part of a
    /// reaction.
    OurCar,
}

impl Clock {
    pub const ALL: [Clock; 2] = [Self::Server, Self::OurCar];
}

/// A colour on the wire: sRGB and alpha, a byte each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const WHITE: Rgba = Rgba::rgb(255, 255, 255);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }

    pub const fn with_alpha(self, alpha: u8) -> Self {
        let [r, g, b, _] = self.0;
        Self([r, g, b, alpha])
    }

    pub fn color(self) -> Color {
        let [r, g, b, a] = self.0;
        Color::srgba_u8(r, g, b, a)
    }
}

impl Wire for Rgba {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Self(r.get()?))
    }
}

/// A window of rows (the kit's look), as the server has it now.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    /// Which menu it is: a new id is another window (its focus starts at the top).
    pub id: u16,
    /// Its revision, rising: one older than one already taken is dropped.
    pub rev: u32,
    /// The latest of our acts on it (their `seq`) that it shows the outcome of: rows we
    /// changed since keep our value until it's acked.
    pub acked: u32,
    pub title: String,
    pub place: Place,
    /// Its width (points).
    pub width: f32,
    pub rows: Vec<Row>,
}

impl Menu {
    /// A menu at the right edge, `width` wide, its revision and ack left to the sending
    /// (`views::stamp`).
    pub fn new(id: u16, title: impl Into<String>, width: f32, rows: Vec<Row>) -> Self {
        Self {
            id,
            rev: 0,
            acked: 0,
            title: title.into(),
            place: Place::Right,
            width,
            rows,
        }
    }

    /// Its row `id`, in submenus too.
    pub fn row(&self, id: u16) -> Option<&Row> {
        fn find(rows: &[Row], id: u16) -> Option<&Row> {
            rows.iter().find_map(|row| match &row.kind {
                _ if row.id == id => Some(row),
                RowKind::Submenu { rows, .. } => find(rows, id),
                _ => None,
            })
        }
        find(&self.rows, id)
    }
}

/// Where a menu sits (as `kit::Place`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    Center,
    /// At the right edge, leaving the scene in view (lobbies).
    #[default]
    Right,
}

impl Place {
    pub const ALL: [Place; 2] = [Self::Center, Self::Right];
}

/// A menu's row: its id (the focus stays on it when rows come and go; acts name it),
/// whether it can be used, what it is, and whether it has arrows beside it to move it up
/// or down a list (a race's grid).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: u16,
    pub enabled: bool,
    pub kind: RowKind,
    pub moves: Option<Moves>,
}

/// A row's arrows to move it up a list (`Act::Up`) or down (`Act::Down`): each usable
/// where it can go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moves {
    pub up: bool,
    pub down: bool,
}

/// Rows made shortly (the games' builders), enabled.
impl Row {
    pub fn new(id: u16, kind: RowKind) -> Self {
        Self {
            id,
            enabled: true,
            kind,
            moves: None,
        }
    }

    /// The row, usable only if `enabled`.
    pub fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }

    /// The row with arrows to move it up (if `up`) or down (if `down`) a list.
    pub fn movable(self, up: bool, down: bool) -> Self {
        let moves = Some(Moves { up, down });
        Self { moves, ..self }
    }

    pub fn section(id: u16, text: impl Into<String>) -> Self {
        Self::new(id, RowKind::Section(text.into()))
    }

    pub fn note(id: u16, text: impl Into<String>) -> Self {
        Self::new(id, RowKind::Note(text.into()))
    }

    pub fn warning(id: u16, text: impl Into<String>) -> Self {
        Self::new(id, RowKind::Warning(text.into()))
    }

    pub fn info(id: u16, label: impl Into<String>, value: impl Into<String>) -> Self {
        let (label, value) = (label.into(), value.into());
        Self::new(id, RowKind::Info { label, value })
    }

    pub fn button(id: u16, label: impl Into<String>) -> Self {
        Self::button_with(id, label, "")
    }

    pub fn button_with(id: u16, label: impl Into<String>, detail: impl Into<String>) -> Self {
        let (label, detail) = (label.into(), detail.into());
        Self::new(id, RowKind::Button { label, detail })
    }

    pub fn toggle(id: u16, label: impl Into<String>, on: bool) -> Self {
        let label = label.into();
        Self::new(id, RowKind::Toggle { label, on })
    }

    /// A choice of `options`, `index` chosen (the first if it isn't one of them).
    pub fn choice(id: u16, label: impl Into<String>, options: Vec<String>, index: usize) -> Self {
        let index = if index < options.len() { index } else { 0 } as u16;
        let label = label.into();
        Self::new(
            id,
            RowKind::Choice {
                label,
                options,
                index,
            },
        )
    }

    /// A slider from `min` to `max` (`value` kept within) in steps of `step`.
    pub fn slider(
        id: u16,
        label: impl Into<String>,
        (min, max, step): (f32, f32, f32),
        value: f32,
        unit: impl Into<String>,
    ) -> Self {
        let (label, unit) = (label.into(), unit.into());
        let value = value.clamp(min, max);
        Self::new(
            id,
            RowKind::Slider {
                label,
                min,
                max,
                step,
                value,
                unit,
            },
        )
    }
}

/// What a row is (the kit's rows).
#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    /// A heading.
    Section(String),
    /// Text, weak.
    Note(String),
    /// Text, warning.
    Warning(String),
    /// A label and its value, read only.
    Info { label: String, value: String },
    /// Pressed (`Act::Press`); `detail` (if not empty) beside the label.
    Button { label: String, detail: String },
    /// On or off (`Act::Toggle`).
    Toggle { label: String, on: bool },
    /// One of `options` (`Act::Choose`).
    Choice {
        label: String,
        options: Vec<String>,
        index: u16,
    },
    /// A value from `min` to `max` in steps of `step`, shown with `unit` (`Act::Slide`).
    Slider {
        label: String,
        min: f32,
        max: f32,
        step: f32,
        value: f32,
        unit: String,
    },
    /// More rows, opened and closed on the client (back is instant); `value` beside the
    /// label.
    Submenu {
        label: String,
        value: String,
        rows: Vec<Row>,
    },
    /// A table of text in columns, a line each, each cell in its colour (the first
    /// column, the lines' names, smaller): a drag race's timeslip.
    Table { cells: Vec<Vec<(String, Rgba)>> },
}

impl RowKind {
    /// Whether it holds together (counts within bounds, a choice's index among its
    /// options, a slider's value within its range).
    fn sane(&self) -> bool {
        match self {
            Self::Choice { options, index, .. } => {
                options.len() <= MOST_OPTIONS && usize::from(*index) < options.len()
            }
            Self::Slider {
                min,
                max,
                step,
                value,
                ..
            } => min < max && *step > 0.0 && (min..=max).contains(&value),
            Self::Submenu { rows, .. } => rows.len() <= MOST_ROWS,
            Self::Table { cells } => {
                cells.len() <= MOST_ROWS && cells.iter().all(|line| line.len() <= MOST_COLUMNS)
            }
            _ => true,
        }
    }
}

/// A submenu's rows (`Reader::nested`).
fn sub_rows(r: &mut Reader) -> Option<Vec<Row>> {
    r.nested()
}

/// Something done in a menu: which (`Menu::id`, `CENTRAL` for the central menu's rows),
/// as we saw it (its `rev`), our act's number (rising: what `Menu::acked` counts), the
/// row and what was done to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuAct {
    pub menu: u16,
    pub rev: u32,
    pub seq: u32,
    pub row: u16,
    pub act: Act,
}

/// What was done to a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// A button pressed.
    Press,
    /// A toggle set.
    Toggle(bool),
    /// A choice's option chosen (its index).
    Choose(u16),
    /// A slider set.
    Slide(f32),
    /// A row moved a place up or down its list (its arrows, `Row::moves`).
    Up,
    Down,
}

/// A line of the bar at the top: pieces side by side (text, timers and distances run on as
/// one text), shown from `from` until `until` (each if given).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudLine {
    pub pieces: Vec<Piece>,
    pub from: Option<Time>,
    pub until: Option<Time>,
}

impl HudLine {
    pub fn new(pieces: Vec<Piece>) -> Self {
        Self {
            pieces,
            from: None,
            until: None,
        }
    }

    /// A line of text.
    pub fn text(text: impl Into<String>, color: Rgba, size: f32) -> Self {
        Self::new(vec![Piece::text(text, color, size)])
    }

    /// The line, shown only from `at`.
    pub fn from(self, at: Time) -> Self {
        Self {
            from: Some(at),
            ..self
        }
    }

    /// The line, shown only until `at`.
    pub fn until(self, at: Time) -> Self {
        Self {
            until: Some(at),
            ..self
        }
    }

    /// Whether it's shown, `now` telling where a clock is now (if known): a line from a
    /// time on a clock not known isn't, a line until one is.
    pub fn shown(&self, now: impl Fn(Clock) -> Option<f64>) -> bool {
        let past = |time: Time| now(time.clock).map(|t| t >= time.at);
        self.from.is_none_or(|from| past(from) == Some(true))
            && self.until.is_none_or(|until| past(until) != Some(true))
    }

    /// Its text as shown with every clock at `now`, if it's shown then (a distance is
    /// "? m", an arrow, lamps and a meter nothing, a button its label in brackets): for
    /// tests of what a bar says.
    #[cfg(test)]
    pub fn text_at(&self, now: f64) -> Option<String> {
        self.shown(|_| Some(now)).then(|| {
            (self.pieces.iter())
                .map(|piece| match &piece.kind {
                    PieceKind::Text(text) => text.clone(),
                    PieceKind::Timer { at, down, format } => {
                        format.text(if *down { at.at - now } else { now - at.at }, *down)
                    }
                    PieceKind::Distance { .. } => "? m".into(),
                    PieceKind::Button { label, .. } => format!("[{label}]"),
                    PieceKind::Arrow { .. } | PieceKind::Meter { .. } | PieceKind::Lamps(_) => {
                        String::new()
                    }
                })
                .collect()
        })
    }
}

/// A piece of a line of the bar, in its colour and text size (points).
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub color: Rgba,
    pub size: f32,
    pub kind: PieceKind,
}

impl Piece {
    pub fn new(kind: PieceKind, color: Rgba, size: f32) -> Self {
        Self { color, size, kind }
    }

    pub fn text(text: impl Into<String>, color: Rgba, size: f32) -> Self {
        Self::new(PieceKind::Text(text.into()), color, size)
    }

    /// A clock counting up from `at` (or down to it), shown as `format` says.
    pub fn timer(at: Time, down: bool, format: TimerFormat, color: Rgba, size: f32) -> Self {
        Self::new(PieceKind::Timer { at, down, format }, color, size)
    }

    /// A small button (`row` pressed is acted on as the central menu's row, `LEAVE`
    /// leaves).
    pub fn button(row: u16, label: impl Into<String>) -> Self {
        let label = label.into();
        Self::new(PieceKind::Button { row, label }, Rgba::WHITE, 14.0)
    }
}

/// What a piece of the bar shows.
#[derive(Clone, Debug, PartialEq)]
pub enum PieceKind {
    Text(String),
    /// A clock counting up from `at`, or down to it (never below 0), shown as `format`
    /// says.
    Timer {
        at: Time,
        down: bool,
        format: TimerFormat,
    },
    /// How far `to` is from our car ("93 m"): rounded to the step of the first of `steps`
    /// (under so many metres, the step) it's under (else the last's), in the colour of
    /// the first of `colors` (under so many metres) it's under (else the piece's).
    Distance {
        to: Target,
        steps: Vec<(f32, f32)>,
        colors: Vec<(f32, Rgba)>,
    },
    /// An arrow pointing at `to`, turned from our car's heading.
    Arrow {
        to: Target,
    },
    /// A bar filling from empty at `from` to full at `to`.
    Meter {
        from: Time,
        to: Time,
    },
    /// Lamps in a row, each `size` across (dim while not lit).
    Lamps(Vec<Lamp>),
    /// A small button: pressed, the central menu's row `row` is pressed (`LEAVE`: we
    /// leave, the game's own leaving).
    Button {
        row: u16,
        label: String,
    },
}

/// How a timer shows its seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimerFormat {
    /// m:ss.t ("1:02.3").
    #[default]
    Tenths,
    /// m:ss ("1:02"), whole seconds gone.
    Minutes,
    /// Whole seconds ("7"): counting down, rounded up (a countdown's "3, 2, 1").
    Seconds,
    /// Seconds and tenths ("12.3").
    SecondsTenths,
}

impl TimerFormat {
    pub const ALL: [TimerFormat; 4] = [
        Self::Tenths,
        Self::Minutes,
        Self::Seconds,
        Self::SecondsTenths,
    ];

    /// `seconds` (below 0 as 0) shown so, on a timer counting down or not.
    pub fn text(self, seconds: f64, down: bool) -> String {
        let seconds = seconds.max(0.0);
        match self {
            Self::Tenths => {
                let tenths = (seconds * 10.0).round() as u64;
                format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
            }
            Self::Minutes => {
                let whole = seconds as u64;
                format!("{}:{:02}", whole / 60, whole % 60)
            }
            Self::Seconds if down => format!("{}", seconds.ceil() as u64),
            Self::Seconds => format!("{}", seconds as u64),
            Self::SecondsTenths => format!("{seconds:.1}"),
        }
    }
}

impl PieceKind {
    fn sane(&self) -> bool {
        match self {
            Self::Distance { to, steps, colors } => {
                to.sane()
                    && steps.len() <= MOST_THRESHOLDS
                    && colors.len() <= MOST_THRESHOLDS
                    && steps.iter().all(|&(_, step)| step > 0.0)
            }
            Self::Arrow { to } => to.sane(),
            Self::Lamps(lamps) => lamps.len() <= MOST_LAMPS,
            _ => true,
        }
    }
}

/// A lamp: its colour, lit from `on` (until `off`, if it goes off).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    pub color: Rgba,
    pub on: Time,
    pub off: Option<Time>,
}

/// What a distance or an arrow is to.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A point on the map (x, z).
    Point(Vec2),
    /// The nearest of these players' cars, as the map shows them (`Connection::on_map`).
    NearestOf(Vec<PlayerId>),
}

impl Target {
    fn sane(&self) -> bool {
        match self {
            Self::Point(_) => true,
            Self::NearestOf(players) => players.len() <= MOST_PLAYERS,
        }
    }
}

/// A thing in the world. Its id keeps it (its entity) when a view changes only how it
/// looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    pub id: u16,
    pub kind: ObjectKind,
}

/// What a thing in the world is. Places are on the map (x, z), standing on the ground;
/// `forward` a unit vector along the road.
#[derive(Clone, Debug, PartialEq)]
pub enum ObjectKind {
    /// Two posts past a road's edges (`width` apart, plus their room) and a banner across
    /// in `color` (its alpha too), facing along `forward` (`racing::spawn_gate`).
    Gate {
        at: Vec2,
        forward: Vec2,
        width: f32,
        color: Rgba,
    },
    /// A gate with words on its banner (a client that can't draw them shows a gate).
    Banner {
        at: Vec2,
        forward: Vec2,
        width: f32,
        color: Rgba,
        text: String,
    },
    /// Paint on the ground `width` wide along `points`: solid, or dashed (so many metres
    /// painted, so many left out).
    RoadLine {
        points: Vec<Vec2>,
        width: f32,
        color: Rgba,
        dash: Option<(f32, f32)>,
    },
    /// A post with lamps on a dark board, facing along `forward` (a drag tree).
    LampTree {
        at: Vec2,
        forward: Vec2,
        lamps: Vec<TreeLamp>,
    },
    /// A disc on the ground with a beam of light (a marker).
    Disc { at: Vec2, radius: f32, color: Rgba },
    /// A barrier across a road (`barriers::spawn_barrier`): its middle, the unit vector
    /// along its road away from what it closes off, its width.
    Barrier { at: Vec2, out: Vec2, width: f32 },
}

impl ObjectKind {
    fn sane(&self) -> bool {
        let size = |x: f32| x > 0.0 && x <= 100.0;
        match self {
            Self::Gate { width, .. } | Self::Banner { width, .. } | Self::Barrier { width, .. } => {
                size(*width)
            }
            Self::RoadLine {
                points,
                width,
                dash,
                ..
            } => {
                (2..=MOST_POINTS).contains(&points.len())
                    && size(*width)
                    && dash.is_none_or(|(on, off)| size(on) && (0.0..=100.0).contains(&off))
            }
            Self::LampTree { lamps, .. } => lamps.len() <= MOST_LAMPS,
            Self::Disc { radius, .. } => size(*radius),
        }
    }
}

/// A lamp on a tree: where on its board (m right of its middle and up from the
/// ground, as seen facing it), how big (its radius, m), and when it's lit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeLamp {
    pub right: f32,
    pub up: f32,
    pub radius: f32,
    pub lamp: Lamp,
}

/// A mark on the map (M), under the events' owner (`map::MapMarks`, `MapLegend`).
#[derive(Clone, Debug, PartialEq)]
pub enum MapMark {
    /// A line through `points` (x, z), `width` points wide.
    Line {
        points: Vec<Vec2>,
        color: Rgba,
        width: f32,
    },
    /// A dot at `at` (x, z), `radius` points, with a label (if not empty, always shown).
    Point {
        at: Vec2,
        color: Rgba,
        label: String,
        radius: f32,
    },
    /// These players' cars pointed out (as the map shows them), in the legend as `legend`.
    Cars {
        players: Vec<PlayerId>,
        color: Rgba,
        legend: String,
    },
}

impl MapMark {
    fn sane(&self) -> bool {
        match self {
            Self::Line { points, width, .. } => {
                (2..=MOST_POINTS).contains(&points.len()) && *width > 0.0 && *width <= 50.0
            }
            Self::Point { radius, .. } => *radius > 0.0 && *radius <= 50.0,
            Self::Cars { players, .. } => players.len() <= MOST_PLAYERS,
        }
    }
}

/// A sound to play at its time (only within a moment of it: joining late, or the clock
/// catching up, plays nothing).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cue {
    pub at: Time,
    pub sound: Sound,
}

/// The sounds a cue can play (the game's own effects).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// A countdown's beat (`effects::Call::Count`).
    Count,
    /// The start (`effects::Call::Go`).
    Go,
}

impl Sound {
    pub const ALL: [Sound; 2] = [Self::Count, Self::Go];
}

/// A unit vector, read from any vector not near zero.
fn unit(r: &mut Reader) -> Option<Vec2> {
    let v: Vec2 = r.get()?;
    (v.length_squared() > 0.25).then(|| v.normalize())
}

fields!(View {
    menu,
    hud,
    objects,
    marks,
    rules,
    cues,
    central
} check |view| view.hud.len() <= MOST_LINES
    && view.objects.len() <= MOST_OBJECTS
    && view.marks.len() <= MOST_MARKS
    && view.marks.iter().all(MapMark::sane)
    && view.cues.len() <= MOST_CUES
    && view.central.len() <= MOST_CENTRAL);
fields!(Rules {
    held_until,
    ghost_players,
    private,
    leave
});
fields!(Time { at, clock });
listed!(Clock, Clock::ALL);
fields!(Menu {
    id,
    rev,
    acked,
    title,
    place,
    width,
    rows
} check |menu| menu.rows.len() <= MOST_ROWS && (100.0..=2000.0).contains(&menu.width));
listed!(Place, Place::ALL);
fields!(Row { id, enabled, kind, moves } check |row| row.kind.sane());
fields!(Moves { up, down });
tagged!(RowKind {
    0 => Section(text),
    1 => Note(text as LongText),
    2 => Warning(text as LongText),
    3 => Info { label, value },
    4 => Button { label, detail },
    5 => Toggle { label, on },
    6 => Choice { label, options, index },
    7 => Slider { label, min, max, step, value, unit },
    8 => Submenu { label, value, rows: sub_rows },
    9 => Table { cells },
});
fields!(MenuAct {
    menu,
    rev,
    seq,
    row,
    act
});
tagged!(Act {
    0 => Press,
    1 => Toggle(on),
    2 => Choose(index),
    3 => Slide(value),
    4 => Up,
    5 => Down,
});
fields!(HudLine { pieces, from, until } check |line| line.pieces.len() <= MOST_PIECES);
fields!(Piece { color, size, kind } check |piece| (4.0..=96.0).contains(&piece.size)
    && piece.kind.sane());
tagged!(PieceKind {
    0 => Text(text),
    1 => Timer { at, down, format },
    2 => Distance { to, steps, colors },
    3 => Arrow { to },
    4 => Meter { from, to },
    5 => Lamps(lamps),
    6 => Button { row, label },
});
listed!(TimerFormat, TimerFormat::ALL);
fields!(Lamp { color, on, off });
tagged!(Target {
    0 => Point(at),
    1 => NearestOf(players),
});
fields!(Object { id, kind } check |object| object.kind.sane());
tagged!(ObjectKind {
    0 => Gate { at, forward: unit, width, color },
    1 => Banner { at, forward: unit, width, color, text },
    2 => RoadLine { points, width, color, dash },
    3 => LampTree { at, forward: unit, lamps },
    4 => Disc { at, radius, color },
    5 => Barrier { at, out: unit, width },
});
fields!(TreeLamp {
    right,
    up,
    radius,
    lamp
} check |lamp| lamp.radius > 0.0 && lamp.radius <= 2.0);
tagged!(MapMark {
    0 => Line { points, color, width },
    1 => Point { at, color, label, radius },
    2 => Cars { players, color, legend },
});
fields!(Cue { at, sound });
listed!(Sound, Sound::ALL);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::wire::{decode, encode};

    fn row(kind: RowKind) -> Row {
        Row {
            id: 1,
            enabled: true,
            kind,
            moves: None,
        }
    }

    #[test]
    fn submenus_nest_only_so_deep() {
        let mut rows = vec![row(RowKind::Section("Deep".into()))];
        let nest = |rows: Vec<Row>| {
            vec![row(RowKind::Submenu {
                label: "More".into(),
                value: String::new(),
                rows,
            })]
        };
        for _ in 0..crate::net::wire::MOST_NESTED {
            rows = nest(rows);
        }
        assert_eq!(decode::<Vec<Row>>(&encode(&rows)).as_ref(), Some(&rows));
        assert_eq!(decode::<Vec<Row>>(&encode(&nest(rows))), None);
    }

    #[test]
    fn rows_that_dont_hold_together_are_refused() {
        let choice = |index| {
            row(RowKind::Choice {
                label: "Laps".into(),
                options: vec!["1".into(), "2".into()],
                index,
            })
        };
        assert!(decode::<Row>(&encode(&choice(1))).is_some());
        assert_eq!(decode::<Row>(&encode(&choice(2))), None);
        let slider = |value| {
            row(RowKind::Slider {
                label: "Head start".into(),
                min: 0.0,
                max: 120.0,
                step: 5.0,
                value,
                unit: "s".into(),
            })
        };
        assert!(decode::<Row>(&encode(&slider(10.0))).is_some());
        assert_eq!(decode::<Row>(&encode(&slider(130.0))), None);
    }
}
