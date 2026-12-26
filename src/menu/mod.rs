//! The menus' common ground: how big everything is (from the window's size, not the
//! display's scaling, times the player's "UI size"), the fonts and the style.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::{EguiContexts, egui};

use crate::car::SETTINGS;
use crate::map::{Minimap, MinimapSize};

pub mod central;
pub mod curve;
pub mod forecast;
pub mod kit;
pub mod nav;
pub mod travel;

/// The window size the UI is laid out for, in points: in a window this many pixels (or a
/// multiple of it) one point is one pixel (or that multiple), whatever the display's
/// scaling says. A 4K screen shows the same as a 720p one, only sharper.
pub const LAYOUT: Vec2 = Vec2::new(1280.0, 720.0);
/// The range of the player's "UI size".
pub const SIZES: std::ops::RangeInclusive<f32> = 0.7..=1.5;
/// The ranges of the fields of view (vertical degrees): the driver's and the chase view's.
pub const DRIVER_FOVS: std::ops::RangeInclusive<f32> = 30.0..=90.0;
pub const CHASE_FOVS: std::ops::RangeInclusive<f32> = 35.0..=80.0;
/// The range of how much wider the chase view gets at speed (degrees; 0: never).
pub const SPEED_FOVS: std::ops::RangeInclusive<f32> = 0.0..=15.0;
/// Fewest pixels per point, so a tiny window stays readable.
const LEAST_PPP: f32 = 0.6;

/// The highlight colour: the focus, keys in hints, what's picked.
pub const ACCENT: egui::Color32 = egui::Color32::from_rgb(255, 184, 64);
/// The panels' background.
pub const PANEL: egui::Color32 = egui::Color32::from_rgb(15, 17, 21);
/// The font family of titles and menu rows (Ubuntu Medium).
pub const MEDIUM: &str = "medium";

/// The scale, fonts and style of every egui window in a driving app.
pub struct LookPlugin;

impl Plugin for LookPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(nav::NavPlugin)
            .insert_resource(Display::load())
            .add_systems(Update, (scale, save_display));
    }
}

/// The display settings kept between runs (`~/.config/car-sim/settings/display.cfg`).
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct Display {
    /// The player's scale on top of the window's (1: as laid out).
    pub ui_size: f32,
    /// Vertical field of view from the driver's seat (degrees).
    pub driver_fov: f32,
    /// Vertical field of view of the chase view (degrees).
    pub chase_fov: f32,
    /// How much wider the chase view gets at speed (degrees; see `camera::widening`).
    pub speed_fov: f32,
    /// The minimap in the bottom left corner.
    pub minimap: Minimap,
    pub minimap_size: MinimapSize,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            ui_size: 1.0,
            driver_fov: crate::camera::DRIVER_FOV.to_degrees().round(),
            chase_fov: crate::camera::CHASE_FOV.to_degrees().round(),
            speed_fov: crate::camera::SPEED_FOV.to_degrees().round(),
            minimap: Minimap::default(),
            minimap_size: MinimapSize::default(),
        }
    }
}

impl Display {
    fn load() -> Self {
        Self::parse(&SETTINGS.load("display").unwrap_or_default())
    }

    /// The settings in `text` (as the method `text` writes them), the defaults for what it lacks.
    fn parse(text: &str) -> Self {
        let mut display = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once(' ') else {
                continue;
            };
            let value = value.trim();
            match key {
                "minimap" => {
                    let named = Minimap::ALL.into_iter().find(|m| m.code() == value);
                    display.minimap = named.unwrap_or_default();
                }
                "minimap_size" => {
                    let named = MinimapSize::ALL.into_iter().find(|s| s.code() == value);
                    display.minimap_size = named.unwrap_or_default();
                }
                _ => {}
            }
            let Ok(value) = value.parse::<f32>() else {
                continue;
            };
            if !value.is_finite() {
                continue;
            }
            let clamp =
                |range: std::ops::RangeInclusive<f32>| value.clamp(*range.start(), *range.end());
            match key {
                "ui_size" => display.ui_size = clamp(SIZES),
                "driver_fov" => display.driver_fov = clamp(DRIVER_FOVS),
                "chase_fov" => display.chase_fov = clamp(CHASE_FOVS),
                "speed_fov" => display.speed_fov = clamp(SPEED_FOVS),
                _ => {}
            }
        }
        display
    }

    fn text(&self) -> String {
        format!(
            "ui_size {}\ndriver_fov {}\nchase_fov {}\nspeed_fov {}\nminimap {}\nminimap_size {}\n",
            self.ui_size,
            self.driver_fov,
            self.chase_fov,
            self.speed_fov,
            self.minimap.code(),
            self.minimap_size.code()
        )
    }

    fn save(&self) {
        if let Err(e) = SETTINGS.save("display", &self.text()) {
            warn!("Couldn't save the display settings: {e}");
        }
    }
}

fn save_display(display: Res<Display>) {
    if display.is_changed() && !display.is_added() {
        display.save();
    }
}

/// Pixels per point for a window of this many physical pixels.
pub fn pixels_per_point(physical: Vec2, ui_size: f32) -> f32 {
    ((physical / LAYOUT).min_element() * ui_size).max(LEAST_PPP)
}

/// Sets egui's zoom so a point is `pixels_per_point` pixels, over the display's own
/// scaling (which egui takes as its native pixels per point); the fonts and style once.
fn scale(
    mut contexts: EguiContexts,
    windows: Query<&Window, With<PrimaryWindow>>,
    display: Res<Display>,
    mut styled: Local<bool>,
) -> Result {
    let Ok(window) = windows.single() else {
        return Ok(());
    };
    let Ok(ctx) = contexts.ctx_mut() else {
        return Ok(());
    };
    if !*styled {
        *styled = true;
        style(ctx);
    }
    // The display's pixels, not the window's: on the web the render resolution gives the
    // canvas fewer, and the menus stay the same size on the screen.
    let physical = crate::graphics::display_pixels(window);
    if physical.min_element() < 1.0 {
        return Ok(());
    }
    let zoom = pixels_per_point(physical, display.ui_size) / window.resolution.base_scale_factor();
    if (ctx.zoom_factor() - zoom).abs() > 1e-4 {
        ctx.set_zoom_factor(zoom);
    }
    Ok(())
}

/// A point in the window's logical pixels (as `Camera::world_to_viewport` gives it) in
/// egui's points.
pub fn to_points(ctx: &egui::Context, logical: Vec2) -> egui::Pos2 {
    let p = logical / ctx.zoom_factor();
    egui::pos2(p.x, p.y)
}

/// A size for text painted onto something in the scene (a screen, a pump's display, a
/// sign), which changes as the camera moves: rounded to 12 steps an octave. egui keeps
/// glyphs per exact size, so a new size every frame (dragging or zooming a shop's camera)
/// fills its font atlas, which it then throws away and builds again, the whole font
/// texture going to the GPU anew each time: every egui panel flickered in shops.
pub fn scene_text(size: f32) -> f32 {
    2f32.powf((size.max(1.0).log2() * 12.0).round() / 12.0)
}

/// Ubuntu Regular for text (egui's own Ubuntu Light is too thin over the scene), Ubuntu
/// Medium for titles and menu rows, and a style with room to aim at things.
pub(crate) fn style(ctx: &egui::Context) {
    use egui::{FontData, FontDefinitions, FontFamily, FontId, TextStyle};
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "regular".into(),
        FontData::from_static(include_bytes!("../../assets/fonts/Ubuntu-R.ttf")).into(),
    );
    fonts.font_data.insert(
        MEDIUM.into(),
        FontData::from_static(include_bytes!("../../assets/fonts/Ubuntu-M.ttf")).into(),
    );
    let fallbacks = fonts.families[&FontFamily::Proportional].clone();
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "regular".into());
    fonts.families.insert(
        FontFamily::Name(MEDIUM.into()),
        std::iter::once(MEDIUM.to_string())
            .chain(fallbacks)
            .collect(),
    );
    ctx.set_fonts(fonts);
    ctx.options_mut(|options| {
        options.zoom_with_keyboard = false;
        // A click outside the focused row doesn't take its focus (the menu would give it
        // to its first row and scroll there); text fields end typing on a press outside
        // themselves (`nav::drop_on_press_outside`), menu rows take the focus when pressed
        // (`nav::take_pressed`).
        options.input_options.surrender_focus_on = egui::SurrenderFocusOn::Never;
    });
    ctx.all_styles_mut(|style| {
        let medium = FontFamily::Name(MEDIUM.into());
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Body, FontId::proportional(14.5)),
            (TextStyle::Button, FontId::proportional(14.5)),
            (TextStyle::Heading, FontId::new(21.0, medium)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        // Text isn't for selecting in a game, and a selectable label would take the focus.
        style.interaction.selectable_labels = false;
        let spacing = &mut style.spacing;
        spacing.item_spacing = egui::vec2(8.0, 6.0);
        spacing.button_padding = egui::vec2(10.0, 4.0);
        spacing.interact_size = egui::vec2(40.0, 26.0);
        spacing.slider_width = 170.0;
        spacing.icon_width = 18.0;
        spacing.icon_width_inner = 10.0;
        spacing.window_margin = egui::Margin::same(12);
        spacing.combo_width = 160.0;
        let visuals = &mut style.visuals;
        visuals.window_fill = PANEL;
        visuals.panel_fill = PANEL;
        visuals.window_corner_radius = egui::CornerRadius::same(10);
        visuals.window_stroke = egui::Stroke::new(1.0, egui::Color32::from_gray(60));
        visuals.selection.bg_fill = egui::Color32::from_rgb(150, 98, 20);
        visuals.selection.stroke = egui::Stroke::new(1.5, ACCENT);
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.corner_radius = egui::CornerRadius::same(6);
        }
        visuals.widgets.inactive.weak_bg_fill = egui::Color32::from_gray(48);
        visuals.widgets.inactive.bg_fill = egui::Color32::from_gray(48);
        visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_gray(66);
        visuals.widgets.hovered.bg_fill = egui::Color32::from_gray(66);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ui_scales_with_the_window_not_the_display() {
        // The layout size: a point a pixel; 4K: three pixels, whatever the scaling.
        assert_eq!(pixels_per_point(LAYOUT, 1.0), 1.0);
        assert_eq!(pixels_per_point(Vec2::new(3840.0, 2160.0), 1.0), 3.0);
        // Ultra-wide: the height decides; narrow: the width.
        assert_eq!(pixels_per_point(Vec2::new(3440.0, 1440.0), 1.0), 2.0);
        assert_eq!(pixels_per_point(Vec2::new(1024.0, 768.0), 1.0), 0.8);
        assert_eq!(pixels_per_point(Vec2::new(1920.0, 1080.0), 1.2), 1.5 * 1.2);
        assert_eq!(pixels_per_point(Vec2::new(320.0, 200.0), 1.0), LEAST_PPP);
    }

    #[test]
    fn the_display_settings_come_back_as_saved() {
        for minimap in Minimap::ALL {
            for minimap_size in MinimapSize::ALL {
                let display = Display {
                    ui_size: 1.2,
                    speed_fov: 5.0,
                    minimap,
                    minimap_size,
                    ..Display::default()
                };
                assert_eq!(Display::parse(&display.text()), display);
            }
        }
        // A file from before the minimap, or with a word it doesn't know: the default (shown,
        // turning), the rest as it says.
        for text in ["ui_size 1.2\n", "minimap sideways\nui_size 1.2\n"] {
            let read = Display::parse(text);
            assert_eq!(read.ui_size, 1.2);
            assert_eq!(read.minimap, Minimap::Turning);
            assert_eq!(read.minimap_size, MinimapSize::Medium);
        }
    }

    #[test]
    fn the_chase_view_widens_with_speed_by_default() {
        // +15° by default (user's decision), within the slider's range, the camera's own
        // default the same.
        let display = Display::default();
        assert_eq!(display.speed_fov, 15.0);
        assert!(SPEED_FOVS.contains(&display.speed_fov));
        assert!((display.speed_fov.to_radians() - crate::camera::SPEED_FOV).abs() < 1e-6);
    }
}
