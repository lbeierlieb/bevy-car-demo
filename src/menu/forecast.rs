//! The central menu's weather screen: the game time, the weather now, and the forecast
//! hour by hour (`weather::forecast`), each with a picture drawn by egui's painter.

use bevy_egui::egui::{
    self, Align2, Color32, FontId, Painter, Pos2, Sense, Stroke, Ui, pos2, vec2,
};

use super::kit::{self, ROW_FILL, TEXT, WEAK};
use crate::weather::{Conditions, Kind, Known, forecast::Hour, hour};

/// A forecast row's height (points).
const ROW: f32 = 36.0;

/// The time of day at game time `game`, as `14:05`.
pub fn clock(game: f64) -> String {
    let minutes = (hour(game) * 60.0).floor() as u32;
    format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

/// The weather now in a few words, for the main screen's row: "Cloudy, 17 °C".
pub fn summary(conditions: &Conditions) -> String {
    format!(
        "{}, {:.0} °C",
        conditions.kind().name(),
        conditions.temperature
    )
}

/// Whether it's dark at game time `game` (for the pictures: a moon instead of the sun).
fn night(game: f64) -> bool {
    let h = hour(game);
    !(6.0..20.5).contains(&h)
}

/// The screen, for the weather `known` at `now` (our `Time<Real>`): the world's, and in
/// an event's round with a weather of its own, that too ("This event").
pub fn screen(ui: &mut Ui, known: Option<&Known>, now: f64) {
    let Some(known) = known else {
        kit::note(ui, "The server hasn't told the weather yet.");
        return;
    };
    let game = known.game_seconds(now);
    let conditions = known.timeline.at(game);
    kit::info(ui, "Time", &clock(game));
    row(
        ui,
        "Now",
        conditions.kind(),
        night(game),
        conditions.temperature,
        None,
    );
    kit::info(ui, "Visibility", &visibility(conditions.visibility()));
    if known.apart().is_some() {
        kit::info(ui, "This event", &summary(&known.here.at(game)));
    }
    kit::section(ui, "Forecast");
    for Hour {
        start,
        kind,
        temperature,
        rain_chance,
    } in known.timeline.forecast(game)
    {
        let middle = start + 1800.0;
        row(
            ui,
            &clock(start),
            kind,
            night(middle),
            temperature,
            Some(rain_chance),
        );
    }
    kit::note(
        ui,
        "A forecast: the further ahead, the less sure. The chance of rain is for the hour.",
    );
}

fn visibility(metres: f32) -> String {
    if metres >= 10_000.0 {
        "Over 10 km".into()
    } else if metres >= 1_000.0 {
        format!("{:.0} km", metres / 1000.0)
    } else {
        format!("{:.0} m", (metres / 50.0).round() * 50.0)
    }
}

/// A row: the time (or "Now"), the picture, the kind, the temperature, the chance of rain.
fn row(
    ui: &mut Ui,
    label: &str,
    kind: Kind,
    night: bool,
    temperature: f32,
    rain_chance: Option<f32>,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 7.0, ROW_FILL);
    let y = rect.center().y;
    let font = FontId::proportional(16.0);
    painter.text(
        pos2(rect.left() + 14.0, y),
        Align2::LEFT_CENTER,
        label,
        font.clone(),
        TEXT,
    );
    picture(painter, pos2(rect.left() + 92.0, y), 13.0, kind, night);
    painter.text(
        pos2(rect.left() + 118.0, y),
        Align2::LEFT_CENTER,
        kind.name(),
        font.clone(),
        TEXT,
    );
    painter.text(
        pos2(rect.right() - 110.0, y),
        Align2::RIGHT_CENTER,
        format!("{:.0} °C", temperature),
        font,
        TEXT,
    );
    if let Some(chance) = rain_chance {
        let color = if chance >= 0.5 { RAIN } else { WEAK };
        painter.text(
            pos2(rect.right() - 14.0, y),
            Align2::RIGHT_CENTER,
            format!("Rain {:.0} %", chance * 100.0),
            FontId::proportional(15.0),
            color,
        );
    }
    ui.add_space(2.0);
}

const SUN: Color32 = Color32::from_rgb(255, 196, 70);
const MOON: Color32 = Color32::from_rgb(210, 216, 230);
const CLOUD: Color32 = Color32::from_rgb(200, 204, 212);
const DARK_CLOUD: Color32 = Color32::from_rgb(130, 136, 148);
const RAIN: Color32 = Color32::from_rgb(110, 170, 255);
const FOG: Color32 = Color32::from_rgb(170, 174, 182);

/// The kind's picture, `r` points in radius about `at`.
fn picture(painter: &Painter, at: Pos2, r: f32, kind: Kind, night: bool) {
    let sky = |painter: &Painter, at: Pos2, r: f32| {
        if night {
            painter.circle_filled(at, r, MOON);
            painter.circle_filled(at + vec2(r * 0.45, -r * 0.3), r * 0.85, ROW_FILL);
        } else {
            painter.circle_filled(at, r * 0.6, SUN);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                painter.line_segment(
                    [at + d * r * 0.8, at + d * r * 1.05],
                    Stroke::new(r * 0.14, SUN),
                );
            }
        }
    };
    let cloud = |painter: &Painter, at: Pos2, r: f32, color: Color32| {
        painter.circle_filled(at + vec2(-r * 0.45, r * 0.15), r * 0.45, color);
        painter.circle_filled(at + vec2(0.05 * r, -r * 0.1), r * 0.58, color);
        painter.circle_filled(at + vec2(r * 0.55, r * 0.2), r * 0.4, color);
        painter.rect_filled(
            egui::Rect::from_min_max(at + vec2(-r * 0.45, r * 0.1), at + vec2(r * 0.55, r * 0.6)),
            0.0,
            color,
        );
    };
    let drops = |painter: &Painter, at: Pos2, r: f32, count: usize| {
        for i in 0..count {
            let x = (i as f32 - (count as f32 - 1.0) / 2.0) * r * 0.38;
            let top = at + vec2(x, r * 0.75);
            painter.line_segment(
                [top, top + vec2(-r * 0.12, r * 0.4)],
                Stroke::new(r * 0.12, RAIN),
            );
        }
    };
    match kind {
        Kind::Clear => sky(painter, at, r),
        Kind::Cloudy => {
            sky(painter, at + vec2(-r * 0.35, -r * 0.35), r * 0.75);
            cloud(painter, at + vec2(r * 0.15, r * 0.1), r * 0.85, CLOUD);
        }
        Kind::Overcast => {
            cloud(
                painter,
                at + vec2(-r * 0.25, -r * 0.25),
                r * 0.7,
                DARK_CLOUD,
            );
            cloud(painter, at + vec2(r * 0.1, r * 0.05), r * 0.9, CLOUD);
        }
        Kind::Fog => {
            for (i, width) in [0.9f32, 1.0, 0.7, 0.95].into_iter().enumerate() {
                let y = at.y - r * 0.6 + i as f32 * r * 0.4;
                let x = at.x + if i % 2 == 0 { -r * 0.1 } else { r * 0.1 };
                painter.line_segment(
                    [pos2(x - r * width, y), pos2(x + r * width, y)],
                    Stroke::new(r * 0.16, FOG),
                );
            }
        }
        Kind::Drizzle | Kind::Rain | Kind::HeavyRain => {
            let (color, count) = match kind {
                Kind::Drizzle => (CLOUD, 2),
                Kind::Rain => (DARK_CLOUD, 3),
                _ => (DARK_CLOUD, 4),
            };
            cloud(painter, at + vec2(0.0, -r * 0.35), r * 0.9, color);
            drops(painter, at + vec2(0.0, -r * 0.1), r, count);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks_and_sights_read_well() {
        assert_eq!(clock(0.0), "00:00");
        assert_eq!(
            clock(3.0 * 86_400.0 + 14.0 * 3600.0 + 5.0 * 60.0 + 30.0),
            "14:05"
        );
        assert_eq!(visibility(30_000.0), "Over 10 km");
        assert_eq!(visibility(2_400.0), "2 km");
        assert_eq!(visibility(230.0), "250 m");
        assert!(night(23.0 * 3600.0) && !night(12.0 * 3600.0));
    }
}
