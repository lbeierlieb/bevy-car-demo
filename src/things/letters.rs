//! Letters as meshes, for the signs (`signs`): each letter is a few strokes of one width,
//! as on German road signs (drawn here after their look: capitals 1 high, small letters
//! 0.72), laid out in a line and turned into flat ribbons. No font file, no texture.

use bevy::prelude::*;

use super::signs::Face;
use crate::maths;
use crate::terrain::FlatMesh;

/// A stroke's width, a capital 1 high.
pub const STROKE: f32 = 0.14;
/// Between letters, and a space.
const GAP: f32 = 0.11;
const SPACE: f32 = 0.30;
/// Letters are narrowed to this much of their width before a line that's too long for its
/// room is made smaller.
const NARROWEST: f32 = 0.74;

/// A letter's width and its strokes, in hundredths (y up from the line it stands on; the
/// strokes' middles): `m x y` starts a stroke, `l x y` goes on to a point, `a x y rx ry
/// from to` along an ellipse's arc (degrees, 0 to the right, 90 up), `z` closes it.
/// `None`: a letter there's no drawing of.
fn glyph(c: char) -> Option<(f32, &'static str)> {
    // (The dots of ä, ö and ü are added by `strokes`.)
    let o = "m 41 48 a 24 48 17 17 0 180 l 7 24 a 24 24 17 17 180 360 z";
    Some(match c {
        'a' | 'ä' => (
            48.0,
            "m 9 56 a 24 48 17 17 150 0 l 41 0 m 41 38 l 23 38 a 23 22.5 16 15.5 90 270 l 41 7",
        ),
        'b' => (
            48.0,
            "m 7 100 l 7 0 m 7 48 a 24 48 17 17 180 0 l 41 24 a 24 24 17 17 0 -180",
        ),
        'c' => (
            44.0,
            "m 41 53 a 24 48 17 17 20 180 l 7 24 a 24 24 17 17 180 340",
        ),
        'd' => (
            48.0,
            "m 41 100 l 41 0 m 41 48 a 24 48 17 17 0 180 l 7 24 a 24 24 17 17 180 360",
        ),
        'e' => (
            48.0,
            "m 7 36 l 41 36 l 41 48 a 24 48 17 17 0 180 l 7 24 a 24 24 17 17 180 335",
        ),
        'f' => (
            32.0,
            "m 13 0 l 13 78 a 28 78 15 15 180 90 l 32 93 m 1 65 l 30 65",
        ),
        'g' => (
            48.0,
            "m 41 48 a 24 48 17 17 0 180 l 7 24 a 24 24 17 17 180 360 m 41 72 l 41 -4 a 24 -4 17 17 0 -150",
        ),
        'h' => (48.0, "m 7 100 l 7 0 m 7 48 a 24 48 17 17 180 0 l 41 0"),
        'i' => (14.0, "m 7 72 l 7 0 m 7 100 l 7 86"),
        'j' => (18.0, "m 11 72 l 11 -9 a -2 -9 13 12 0 -90 m 11 100 l 11 86"),
        'k' => (45.0, "m 7 100 l 7 0 m 40 72 l 9 32 m 19 43 l 42 0"),
        'l' => (22.0, "m 7 100 l 7 17 a 17 17 10 10 180 270 l 22 7"),
        'm' => (
            74.0,
            "m 7 72 l 7 0 m 7 50 a 22 50 15 15 180 0 l 37 0 m 37 50 a 52 50 15 15 180 0 l 67 0",
        ),
        'n' => (48.0, "m 7 72 l 7 0 m 7 48 a 24 48 17 17 180 0 l 41 0"),
        'o' | 'ö' => (48.0, o),
        'p' => (
            48.0,
            "m 7 72 l 7 -28 m 7 48 a 24 48 17 17 180 0 l 41 24 a 24 24 17 17 0 -180",
        ),
        'q' => (
            48.0,
            "m 41 72 l 41 -28 m 41 48 a 24 48 17 17 0 180 l 7 24 a 24 24 17 17 180 360",
        ),
        'r' => (32.0, "m 7 72 l 7 0 m 7 46 a 26 46 19 19 180 80"),
        's' => (44.0, "m 38 57 a 22 51 15 14 25 270 a 22 22 16 15 90 -155"),
        't' => (
            33.0,
            "m 14 92 l 14 20 a 27 20 13 13 180 270 l 33 7 m 1 65 l 31 65",
        ),
        'u' | 'ü' => (48.0, "m 7 72 l 7 24 a 24 24 17 17 180 360 m 41 72 l 41 0"),
        'v' => (46.0, "m 4 72 l 23 7 l 42 72"),
        'w' => (70.0, "m 4 72 l 19 7 l 35 66 l 51 7 l 66 72"),
        'x' => (45.0, "m 5 72 l 40 0 m 40 72 l 5 0"),
        'y' => (46.0, "m 4 72 l 24 7 m 42 72 l 17 -22"),
        'z' => (44.0, "m 5 65 l 36 65 l 8 7 l 40 7"),
        'ß' => (
            50.0,
            "m 7 0 l 7 76 a 23 76 16 17 180 -90 l 18 59 m 23 59 a 23 33 20 26 90 -125",
        ),
        'A' | 'Ä' => (56.0, "m 4 0 l 28 92 l 52 0 m 12 27 l 44 27"),
        'B' => (
            54.0,
            "m 7 0 l 7 93 l 27 93 a 27 73 17 20 90 -90 l 7 53 m 27 53 a 27 30 20 23 90 -90 l 0 7",
        ),
        'C' => (
            52.0,
            "m 47 78 a 27 73 20 20 15 180 l 7 27 a 27 27 20 20 180 345",
        ),
        'D' => (
            54.0,
            "m 7 0 l 7 93 l 25 93 a 25 71 22 22 90 0 l 47 29 a 25 29 22 22 0 -90 l 0 7",
        ),
        'E' => (47.0, "m 45 93 l 7 93 l 7 7 l 46 7 m 7 51 l 41 51"),
        'F' => (46.0, "m 45 93 l 7 93 l 7 0 m 7 50 l 41 50"),
        'G' => (
            54.0,
            "m 47 78 a 27 73 20 20 15 180 l 7 27 a 27 27 20 20 180 360 l 47 46 l 28 46",
        ),
        'H' => (54.0, "m 7 100 l 7 0 m 47 100 l 47 0 m 7 51 l 47 51"),
        'I' => (14.0, "m 7 100 l 7 0"),
        'J' => (42.0, "m 35 100 l 35 24 a 18 24 17 17 0 -155"),
        'K' => (52.0, "m 7 100 l 7 0 m 47 100 l 9 42 m 20 57 l 49 0"),
        'L' => (43.0, "m 7 100 l 7 7 l 43 7"),
        'M' => (66.0, "m 7 0 l 7 100 m 59 0 l 59 100 m 9 96 l 33 30 l 57 96"),
        'N' => (54.0, "m 7 0 l 7 100 m 47 0 l 47 100 m 8 95 l 46 5"),
        'O' | 'Ö' => (
            54.0,
            "m 47 73 a 27 73 20 20 0 180 l 7 27 a 27 27 20 20 180 360 z",
        ),
        'P' => (52.0, "m 7 0 l 7 93 l 27 93 a 27 70 20 23 90 -90 l 7 47"),
        'Q' => (
            54.0,
            "m 47 73 a 27 73 20 20 0 180 l 7 27 a 27 27 20 20 180 360 z m 30 24 l 51 0",
        ),
        'R' => (
            54.0,
            "m 7 0 l 7 93 l 27 93 a 27 70 20 23 90 -90 l 7 47 m 28 47 l 50 0",
        ),
        'S' => (51.0, "m 45 81 a 26 72 19 21 25 270 a 26 29 19 22 90 -155"),
        'T' => (50.0, "m 0 93 l 50 93 m 25 93 l 25 0"),
        'U' | 'Ü' => (54.0, "m 7 100 l 7 27 a 27 27 20 20 180 360 l 47 100"),
        'V' => (54.0, "m 4 100 l 27 6 l 50 100"),
        'W' => (74.0, "m 4 100 l 20 7 l 37 88 l 54 7 l 70 100"),
        'X' => (52.0, "m 5 100 l 47 0 m 47 100 l 5 0"),
        'Y' => (52.0, "m 4 100 l 26 48 l 48 100 m 26 50 l 26 0"),
        'Z' => (50.0, "m 5 93 l 42 93 l 8 7 l 46 7"),
        '0' => (
            50.0,
            "m 43 75 a 25 75 18 18 0 180 l 7 25 a 25 25 18 18 180 360 z",
        ),
        '1' => (34.0, "m 3 74 l 24 94 l 24 0"),
        '2' => (49.0, "m 8 80 a 25 75 18 18 165 -30 l 8 7 l 46 7"),
        '3' => (
            49.0,
            "m 9 83 a 24 73 17 20 150 -90 l 18 53 m 24 53 a 24 30 19 23 90 -150",
        ),
        '4' => (50.0, "m 31 98 l 6 27 l 48 27 m 34 48 l 34 0"),
        '5' => (49.0, "m 42 93 l 12 93 l 10 52 a 25 32 18 25 130 -150"),
        '6' => (50.0, "m 43 31 a 25 31 18 24 0 360 z m 35 100 l 8 40"),
        '7' => (47.0, "m 3 93 l 42 93 l 17 0"),
        '8' => (
            50.0,
            "m 41 73 a 25 73 16 20 0 360 z m 44 30 a 25 30 19 23 0 360 z",
        ),
        '9' => (50.0, "m 43 69 a 25 69 18 24 0 360 z m 42 60 l 15 0"),
        '-' => (30.0, "m 3 36 l 27 36"),
        '.' => (14.0, "m 7 14 l 7 0"),
        '/' => (30.0, "m 3 -5 l 27 105"),
        '(' => (24.0, "m 21 108 a 34 47 27 62 115 245"),
        ')' => (24.0, "m 3 108 a -10 47 27 62 65 -65"),
        _ => return None,
    })
}

/// Whether there's a drawing of every letter of a text.
pub fn known(text: &str) -> bool {
    text.chars().all(|c| c == ' ' || glyph(c).is_some())
}

/// A letter's strokes: points along each one's middle, and whether it closes. `step`: how
/// far round an arc a point goes (degrees).
fn strokes(c: char, step: f32) -> Vec<(Vec<Vec2>, bool)> {
    let mut out: Vec<(Vec<Vec2>, bool)> = Vec::new();
    let Some((_, path)) = glyph(c) else {
        return out;
    };
    let mut words = path.split_ascii_whitespace();
    let push = |out: &mut Vec<(Vec<Vec2>, bool)>, p: Vec2| {
        let stroke = &mut out.last_mut().expect("a stroke begun").0;
        if stroke.last().is_none_or(|q| q.distance(p) > 0.005) {
            stroke.push(p);
        }
    };
    while let Some(word) = words.next() {
        let mut n = || -> f32 {
            let v = words.next().and_then(|w| w.parse().ok());
            v.expect("a number in a letter")
        };
        match word {
            "m" => {
                out.push((Vec::new(), false));
                push(&mut out, Vec2::new(n(), n()) / 100.0);
            }
            "l" => push(&mut out, Vec2::new(n(), n()) / 100.0),
            "a" => {
                let (centre, r) = (Vec2::new(n(), n()) / 100.0, Vec2::new(n(), n()) / 100.0);
                let (from, to) = (n(), n());
                let pieces = ((to - from).abs() / step).ceil().max(1.0);
                for k in 0..=pieces as usize {
                    let a = (from + (to - from) * k as f32 / pieces).to_radians();
                    push(
                        &mut out,
                        centre + r * Vec2::new(maths::cos(a), maths::sin(a)),
                    );
                }
            }
            _ => {
                let stroke = out.last_mut().expect("a stroke to close");
                if stroke.0[0].distance(stroke.0[stroke.0.len() - 1]) <= 0.005 {
                    stroke.0.pop();
                }
                stroke.1 = true;
            }
        }
    }
    // The dots over ä, ö, ü.
    let dots = match c {
        'ä' | 'ö' | 'ü' => Some((0.24, 0.86)),
        'Ä' | 'Ö' | 'Ü' => Some((0.27, 1.08)),
        _ => None,
    };
    for x in dots.iter().flat_map(|d| [d.0 - 0.11, d.0 + 0.11]) {
        let y = dots.expect("dots").1;
        out.push((vec![Vec2::new(x, y + 0.14), Vec2::new(x, y)], false));
    }
    out
}

/// How wide a text is, a capital 1 high.
pub fn width(text: &str) -> f32 {
    let mut width = 0.0;
    for c in text.chars() {
        width += match glyph(c) {
            Some((w, _)) => w / 100.0 + GAP,
            None => SPACE,
        };
    }
    (width - GAP).max(0.0)
}

/// A line of text on a sign's face: its middle at `middle` (its capitals' middle), its
/// capitals `size` high, no wider than `room` (narrowed first, then smaller); every arc's
/// point `step` degrees on. What `color` makes of the strokes' width (m) is their colour.
#[allow(clippy::too_many_arguments)]
pub fn text(
    mesh: &mut FlatMesh,
    face: &Face,
    text: &str,
    middle: Vec2,
    size: f32,
    room: f32,
    step: f32,
    color: impl Fn(f32) -> [f32; 4],
) {
    let long = width(text) * size;
    let narrow = (room / long.max(1e-3)).clamp(NARROWEST, 1.0);
    let size = size * (room / (long * narrow).max(1e-3)).min(1.0);
    let scale = Vec2::new(size * narrow, size);
    let half = STROKE * size / 2.0;
    let color = color(2.0 * half);
    let mut x = middle.x - width(text) * scale.x / 2.0;
    for c in text.chars() {
        let Some((wide, _)) = glyph(c) else {
            x += SPACE * scale.x;
            continue;
        };
        for (points, closed) in strokes(c, step) {
            let points: Vec<Vec2> = (points.iter())
                .map(|p| Vec2::new(x, middle.y - size / 2.0) + *p * scale)
                .collect();
            ribbon(mesh, face, &points, closed, half, color);
        }
        x += (wide / 100.0 + GAP) * scale.x;
    }
}

/// A flat ribbon `half` to either side of the line through `points`, its corners mitred.
fn ribbon(
    mesh: &mut FlatMesh,
    face: &Face,
    points: &[Vec2],
    closed: bool,
    half: f32,
    color: [f32; 4],
) {
    let n = points.len();
    if n < 2 {
        return;
    }
    let towards = |i: usize, j: usize| (points[j] - points[i]).normalize_or(Vec2::X);
    let sides: Vec<Vec2> = (0..n)
        .map(|i| {
            let before = (closed || i > 0).then(|| towards((i + n - 1) % n, i));
            let after = (closed || i + 1 < n).then(|| towards(i, (i + 1) % n));
            let (a, b) = (before.or(after), after.or(before));
            let (a, b) = (a.unwrap_or(Vec2::X).perp(), b.unwrap_or(Vec2::X).perp());
            // (A sharp corner's mitre no longer than twice the ribbon's half.)
            let mid = (a + b).normalize_or(a);
            mid * (half / mid.dot(a).max(0.5))
        })
        .collect();
    let last = if closed { n } else { n - 1 };
    for i in 0..last {
        let j = (i + 1) % n;
        face.quad(
            mesh,
            [
                points[i] - sides[i],
                points[j] - sides[j],
                points[j] + sides[j],
                points[i] + sides[i],
            ],
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every letter German place names are written with is drawn, inside its room.
    #[test]
    fn every_letter_is_drawn_in_its_width() {
        let all = "abcdefghijklmnopqrstuvwxyzäöüßABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÜ0123456789-./()";
        assert!(known(all) && known("Gerach 3 km"));
        for c in all.chars() {
            let (wide, _) = glyph(c).unwrap();
            let strokes = strokes(c, 30.0);
            assert!(!strokes.is_empty(), "{c}");
            for p in strokes.iter().flat_map(|s| &s.0) {
                assert!(
                    (-0.05..=wide / 100.0 + 0.05).contains(&p.x) && (-0.3..=1.25).contains(&p.y),
                    "{c}: {p}"
                );
            }
        }
        assert!(!known("Gerach→"));
    }
}
