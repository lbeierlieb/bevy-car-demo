//! A player's side of the drag races (the lobby is the server's menu, `drag::shown`): the
//! bar at the top while a run is on (the tree, the reaction and the times as they come)
//! and the tree's beeps. The strip's paint, banner and tree in the world are the server's
//! (`drag::shown`, shown by `objects`).
//!
//! The tree is shown on our own car's timeline (when the server drives the step our
//! game is at: `Connection::step_time`), not on the server's clock as it comes: so the
//! way to the server and back isn't part of anyone's reaction.

use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use super::drag::{AMBER, AMBERS, Lane, MARK_NAMES, SETTLE, SPEED_MARKS, Tree, Verdict, judge};
use super::lobby::{EventState, elapsed, leave, you};
use super::racing::Line;
use super::round::{Phase, Play, Round};
use crate::audio::effects::{Call, Effects};
use crate::net::Connection;

/// A beep is only played this soon after its lamp came on (s).
const BEEP_LATE: f64 = 0.3;

pub struct StripPlugin;

impl Plugin for StripPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, beeps.after(super::lobby::follow))
            .add_systems(EguiPrimaryContextPass, window);
    }
}

/// How long past the green our car's timeline is in `round`'s run (s; negative before
/// it): when the server drives the step our game is at, else its clock as it comes.
pub fn since_green(connection: &Connection, round: &Round, now: f64) -> Option<f64> {
    let run = round.run()?;
    let ours = (connection.last_step()).and_then(|step| connection.step_time(step));
    Some(ours.or_else(|| connection.server_time(now))? - run.green)
}

/// The tree's beeps: one for each amber, the trumpet's chord at the green.
fn beeps(
    connection: Option<Res<Connection>>,
    effects: Option<Res<Effects>>,
    time: Res<Time<Real>>,
    // The run's green and the beats played of it.
    mut played: Local<(f64, usize)>,
) {
    let (Some(connection), Some(effects)) = (connection, effects) else {
        return;
    };
    let Some(round) = connection.round.as_ref() else {
        return;
    };
    let (Some(run), Some(since)) = (
        round.run(),
        since_green(&connection, round, time.elapsed_secs_f64()),
    ) else {
        return;
    };
    if played.0 != run.green {
        *played = (run.green, 0);
    }
    while played.1 <= AMBERS {
        let beat = -AMBER * (AMBERS - played.1) as f64;
        if since < beat {
            break;
        }
        played.1 += 1;
        if since < beat + BEEP_LATE {
            effects.call(if beat == 0.0 { Call::Go } else { Call::Count });
        }
    }
}

/// A drag race's bar at the top while it runs (its lobby is the server's menu: `menus`).
fn window(
    mut contexts: EguiContexts,
    connection: Option<ResMut<Connection>>,
    mut state: ResMut<EventState>,
    time: Res<Time<Real>>,
) -> Result {
    let Some(mut connection) = connection else {
        return Ok(());
    };
    let (Some(you), Some(round)) = (you(&connection), connection.round.clone()) else {
        return Ok(());
    };
    if round.game.drag().is_none() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let now = time.elapsed_secs_f64();
    match &round.phase {
        Phase::Running {
            start,
            play: Play::Drag(run),
        } => {
            let since = since_green(&connection, &round, now);
            let settling = elapsed(&connection, &state, *start, now) < SETTLE;
            let ours = run.lanes.iter().position(|lane| lane.player == you);
            let lines = run_lines(&run.lanes, ours, since, settling);
            let mut leaving = false;
            egui::Area::new(egui::Id::new("drag bar"))
                .anchor(Align2::CENTER_TOP, egui::vec2(0.0, 8.0))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(Color32::from_black_alpha(180))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                if let Some(since) = since {
                                    tree(ui, &run.lanes, since);
                                }
                                for line in &lines {
                                    line.show(ui);
                                }
                                leaving = ui.small_button("Leave the drag race").clicked();
                            });
                        });
                });
            if leaving {
                leave(&mut connection, &mut state);
            }
        }
        Phase::Running { .. } | Phase::Lobby { .. } => {}
    }
    Ok(())
}

/// A time on the slip.
fn seconds(time: Option<f32>) -> String {
    time.map_or_else(|| "–".into(), |time| format!("{time:.3}"))
}

/// A lamp of a lane's column of the tree.
#[derive(Clone, Copy, PartialEq)]
enum LampKind {
    Stage,
    Amber(u8),
    Green,
    Red,
}

/// Whether a lane's lamp is lit: the tree `since` seconds past the green, the lane with a
/// car (`staged`) which left early or not (`red`).
fn lit(kind: LampKind, since: f64, staged: bool, red: bool) -> bool {
    if !staged {
        return false;
    }
    match (kind, Tree::at(since)) {
        (LampKind::Red, _) => red,
        (LampKind::Stage, _) => true,
        (LampKind::Amber(i), Tree::Staged { amber }) => amber == Some(i),
        (LampKind::Green, Tree::Green) => !red,
        _ => false,
    }
}

/// The bar's tree, lying on its side: per lane the staging lamps, the three ambers, the
/// green and the red, lit as the tree in the world.
fn tree(ui: &mut egui::Ui, lanes: &[Lane], since: f64) {
    let kinds = [
        LampKind::Stage,
        LampKind::Amber(0),
        LampKind::Amber(1),
        LampKind::Amber(2),
        LampKind::Green,
        LampKind::Red,
    ];
    let (radius, gap) = (9.0, 26.0);
    for lane in lanes {
        let size = egui::vec2(gap * kinds.len() as f32, 2.0 * radius + 6.0);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        for (i, kind) in kinds.into_iter().enumerate() {
            let on = lit(kind, since, true, lane.slip.red_light());
            let (r, g, b) = match kind {
                LampKind::Stage | LampKind::Amber(_) => (255, 170, 20),
                LampKind::Green => (60, 255, 90),
                LampKind::Red => (255, 50, 40),
            };
            let color = if on {
                Color32::from_rgb(r, g, b)
            } else {
                Color32::from_rgb(r / 6, g / 6, b / 6)
            };
            let centre = rect.left_center() + egui::vec2(gap * (i as f32 + 0.5), 0.0);
            let radius = if kind == LampKind::Stage {
                radius * 0.6
            } else {
                radius
            };
            ui.painter().circle_filled(centre, radius, color);
        }
    }
}

/// The bar's lines while a run is on: what to do, then our reaction and times as they
/// come, and who won once that's known.
fn run_lines(lanes: &[Lane], ours: Option<usize>, since: Option<f64>, settling: bool) -> Vec<Line> {
    let white = Color32::WHITE;
    let gold = Color32::from_rgb(255, 210, 40);
    let mut lines = Vec::new();
    let Some(me) = ours.and_then(|lane| lanes.get(lane)) else {
        return lines;
    };
    let slip = &me.slip;
    match slip.reaction {
        None if settling => lines.push(Line::new("Staging…".into(), white, 18.0)),
        None if since.is_none_or(|since| since < 0.0) => {
            let text = "Staged: first gear, and go on the green";
            lines.push(Line::new(text.into(), white, 18.0));
        }
        None => lines.push(Line::new(
            "Go!".into(),
            Color32::from_rgb(80, 255, 80),
            40.0,
        )),
        Some(reaction) if reaction < 0.0 => {
            let text = format!("Red light: {:.3} s early", -reaction);
            lines.push(Line::new(text, Color32::from_rgb(255, 80, 60), 24.0));
        }
        Some(reaction) => {
            lines.push(Line::new(format!("Reaction {reaction:.3} s"), white, 18.0));
        }
    }
    // The latest mark passed; the clock until the finish.
    let passed = slip.marks.iter().rposition(|mark| mark.is_some());
    if let Some(i) = passed {
        let speed = (SPEED_MARKS.iter().position(|&mark| mark == i))
            .and_then(|j| slip.speeds[j])
            .map_or_else(String::new, |speed| format!(" at {:.0} km/h", speed * 3.6));
        let text = format!("{} {} s{speed}", MARK_NAMES[i], seconds(slip.marks[i]));
        let done = slip.elapsed().is_some();
        lines.push(Line::new(
            text,
            if done { gold } else { white },
            if done { 24.0 } else { 18.0 },
        ));
    }
    if slip.elapsed().is_none()
        && let (Some(reaction), Some(since)) = (slip.reaction, since)
    {
        let running = (since - f64::from(reaction)).max(0.0);
        lines.push(Line::new(format!("{running:.1} s"), white, 22.0));
    }
    // Who won, once it's decided: a red light, or everyone over the line.
    if lanes.len() > 1 {
        let decided = lanes.iter().any(|lane| lane.slip.red_light())
            || lanes.iter().all(|lane| lane.slip.elapsed().is_some());
        let (winner, verdict) = judge(lanes);
        if let (true, Some(winner)) = (decided, winner) {
            let won = Some(usize::from(winner)) == ours;
            let text = match (won, verdict) {
                (true, Verdict::RedLight | Verdict::BothRed) => "You win: they left early",
                (true, _) => "You win!",
                (false, Verdict::RedLight | Verdict::BothRed) => "You lose: you left early",
                (false, _) => "You lose",
            };
            lines.push(Line::new(text.into(), gold, 24.0));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::drag::Slip;

    fn lane(name: &str, reaction: Option<f32>, marks: [Option<f32>; 5]) -> Lane {
        Lane {
            player: 0,
            name: name.into(),
            ai: name == "Rolf",
            left: false,
            slip: Slip {
                reaction,
                marks,
                speeds: [marks[2].map(|_| 29.5), marks[4].map(|_| 36.4)],
            },
        }
    }

    /// The tree's lamps through a run: staged, the ambers one after the other, green;
    /// red (and no green) for the lane that left early; nothing in a lane without a car.
    #[test]
    fn the_lamps_follow_the_tree() {
        let all = [
            LampKind::Stage,
            LampKind::Amber(0),
            LampKind::Amber(1),
            LampKind::Amber(2),
            LampKind::Green,
            LampKind::Red,
        ];
        let on = |since: f64, red: bool| all.map(|kind| lit(kind, since, true, red));
        assert_eq!(on(-3.0, false), [true, false, false, false, false, false]);
        assert_eq!(on(-1.2, false), [true, true, false, false, false, false]);
        assert_eq!(on(-0.7, false), [true, false, true, false, false, false]);
        assert_eq!(on(-0.2, false), [true, false, false, true, false, false]);
        assert_eq!(on(0.1, false), [true, false, false, false, true, false]);
        assert_eq!(on(-0.2, true), [true, false, false, true, false, true]);
        assert_eq!(on(0.1, true), [true, false, false, false, false, true]);
        assert!(all.iter().all(|&kind| !lit(kind, 0.1, false, false)));
    }

    /// The bar's lines for a run won on the other's red light.
    #[test]
    fn the_bar_says_how_it_went() {
        let marks = [
            Some(2.615),
            Some(7.223),
            Some(11.046),
            Some(14.356),
            Some(17.171),
        ];
        let lanes = [
            lane("Anna", Some(0.412), marks),
            lane("Rolf", Some(-0.031), [Some(2.7), None, None, None, None]),
        ];
        let text = |lines: Vec<Line>| lines.iter().map(Line::text).collect::<Vec<_>>();
        assert_eq!(
            text(run_lines(&lanes, Some(0), Some(18.0), false)),
            [
                "Reaction 0.412 s",
                "1/4 mile 17.171 s at 131 km/h",
                "You win: they left early"
            ]
        );
        assert_eq!(
            text(run_lines(&lanes, Some(1), Some(3.0), false)),
            [
                "Red light: 0.031 s early",
                "60 ft 2.700 s",
                "3.0 s",
                "You lose: you left early"
            ]
        );
        let staged = [lane("Anna", None, [None; 5])];
        assert_eq!(
            text(run_lines(&staged, Some(0), Some(-2.0), true)),
            ["Staging…"]
        );
        assert_eq!(
            text(run_lines(&staged, Some(0), Some(-2.0), false)),
            ["Staged: first gear, and go on the green"]
        );
        assert_eq!(text(run_lines(&staged, Some(0), Some(0.2), false)), ["Go!"]);
    }
}
