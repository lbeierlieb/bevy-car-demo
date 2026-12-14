//! A farmland polygon split into the fields the aerial photo shows (`photo.rs`): OSM's
//! farmland often covers several strips side by side, each sown on its own. Within the
//! polygon's cells: the photo's colours smoothed (`SMOOTH`), segmented by colour
//! (Felzenszwalb's graph segmentation: neighbouring cells join while their difference is
//! within each piece's own spread plus `JOIN` over its size), then pieces too small
//! (`LEAST`) or too thin (`THIN`) merged into the neighbour they share the longest border
//! with, the borders moved to where the colours change (`refine`), evened out (`EVEN`, a
//! majority over the cells round) and made
//! straight lines (`straighten`: Franconian strips are; a crooked border is no field's
//! edge, its pieces join). Each strip
//! then gets the field class nearest its colour (`class_of`). Everything goes in a fixed
//! order (edges sorted by weight, then place; merges smallest first, then by label), so
//! the same photo and polygon split the same way.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

use crate::format::class;

/// The colours are smoothed over this many cells round each (a square), within the field.
const SMOOTH: i64 = 2;
/// How readily pieces join (colour difference, 0–255 per channel, times cells).
const JOIN: f32 = 1500.0;
/// A strip covers this many cells at least (2 m cells: 0.2 ha).
const LEAST: usize = 500;
/// A strip's cells over its border's length (cells) is this at least: about half its
/// width (a long strip under 8 m wide is merged into its neighbour).
const THIN: f32 = 2.0;
/// Passes of the majority over the 3 × 3 cells round each, evening out the borders.
const EVEN: usize = 2;
/// A border between strips further off its straight line than this (cells, RMS) isn't a
/// field's edge; within `BAND` cells of a straight one the cells follow the line.
const CROOKED: f32 = 2.0;
/// Cells this near another piece (cells) may move to it (`refine`).
const REFINE: i64 = 3;
const BAND: f32 = 6.0;

/// A polygon's cells on a raster of its own: `w` × `h`, row-major; per cell whether it's
/// the field's and its photo's colour (sRGB, none where the photo has none).
pub struct Field {
    pub w: usize,
    pub h: usize,
    pub inside: Vec<bool>,
    pub colour: Vec<Option<[f32; 3]>>,
}

/// A strip: its cells' mean colour (none if the photo has none of them) and how many.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    pub colour: Option<[f32; 3]>,
    pub cells: usize,
}

/// Union-find over the cells.
struct Sets {
    parent: Vec<u32>,
}

impl Sets {
    fn find(&mut self, mut a: u32) -> u32 {
        while self.parent[a as usize] != a {
            let up = self.parent[self.parent[a as usize] as usize];
            self.parent[a as usize] = up;
            a = up;
        }
        a
    }
}

impl Field {
    /// The cells' colours smoothed over the field's cells round them.
    fn smoothed(&self) -> Vec<[f32; 3]> {
        let mean = self.mean(|_| true).unwrap_or([128.0; 3]);
        let (w, h) = (self.w as i64, self.h as i64);
        (0..self.w * self.h)
            .map(|c| {
                if !self.inside[c] {
                    return [0.0; 3];
                }
                let (x, y) = ((c % self.w) as i64, (c / self.w) as i64);
                let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
                for v in (y - SMOOTH).max(0)..=(y + SMOOTH).min(h - 1) {
                    for u in (x - SMOOTH).max(0)..=(x + SMOOTH).min(w - 1) {
                        let k = (v * w + u) as usize;
                        if let (true, Some(c)) = (self.inside[k], self.colour[k]) {
                            for i in 0..3 {
                                sum[i] += c[i];
                            }
                            n += 1.0;
                        }
                    }
                }
                if n > 0.0 { sum.map(|s| s / n) } else { mean }
            })
            .collect()
    }

    /// The mean colour of the field's cells `which` takes, if the photo has any.
    fn mean(&self, which: impl Fn(usize) -> bool) -> Option<[f32; 3]> {
        let (mut sum, mut n) = ([0.0f64; 3], 0.0);
        for c in (0..self.inside.len()).filter(|&c| self.inside[c] && which(c)) {
            if let Some(colour) = self.colour[c] {
                for i in 0..3 {
                    sum[i] += f64::from(colour[i]);
                }
                n += 1.0;
            }
        }
        (n > 0.0).then(|| sum.map(|s| (s / n) as f32))
    }

    /// Splits the field into strips: per cell its strip (`u32::MAX` outside), and the
    /// strips.
    pub fn split(&self) -> (Vec<u32>, Vec<Strip>) {
        let n = self.w * self.h;
        let smooth = self.smoothed();
        let difference = |a: usize, b: usize| {
            let (p, q) = (smooth[a], smooth[b]);
            ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
        };
        // The edges between neighbouring cells of the field, lightest first.
        let mut edges: Vec<(f32, u32, u32)> = Vec::new();
        for c in (0..n).filter(|&c| self.inside[c]) {
            let (x, y) = (c % self.w, c / self.w);
            if x + 1 < self.w && self.inside[c + 1] {
                edges.push((difference(c, c + 1), c as u32, c as u32 + 1));
            }
            if y + 1 < self.h && self.inside[c + self.w] {
                edges.push((difference(c, c + self.w), c as u32, (c + self.w) as u32));
            }
        }
        edges.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        let mut sets = Sets {
            parent: (0..n as u32).collect(),
        };
        let mut size = vec![1usize; n];
        let mut spread = vec![0.0f32; n];
        for &(weight, a, b) in &edges {
            let (a, b) = (sets.find(a), sets.find(b));
            if a == b {
                continue;
            }
            let room = |r: u32| spread[r as usize] + JOIN / size[r as usize] as f32;
            if weight <= room(a).min(room(b)) {
                let (keep, gone) = if a < b { (a, b) } else { (b, a) };
                sets.parent[gone as usize] = keep;
                size[keep as usize] += size[gone as usize];
                spread[keep as usize] =
                    weight.max(spread[keep as usize]).max(spread[gone as usize]);
            }
        }
        let mut label: Vec<u32> = (0..n)
            .map(|c| {
                if self.inside[c] {
                    sets.find(c as u32)
                } else {
                    u32::MAX
                }
            })
            .collect();
        self.merge_small(&mut label);
        self.refine(&mut label);
        for _ in 0..EVEN {
            self.even(&mut label);
        }
        self.straighten(&mut label);
        self.merge_small(&mut label);
        // Number the strips in order of their first cell.
        let mut number: BTreeMap<u32, u32> = BTreeMap::new();
        for l in label.iter_mut().filter(|l| **l != u32::MAX) {
            let next = number.len() as u32;
            *l = *number.entry(*l).or_insert(next);
        }
        let strips = (0..number.len() as u32)
            .map(|s| Strip {
                colour: self.mean(|c| label[c] == s),
                cells: label.iter().filter(|&&l| l == s).count(),
            })
            .collect();
        (label, strips)
    }

    /// Merges the pieces under `LEAST` cells or thinner than `THIN` into the neighbour
    /// they share the longest border with, smallest first.
    fn merge_small(&self, label: &mut [u32]) {
        let n = self.w * self.h;
        // Per piece: cells, border with each neighbour, border with the outside.
        let mut cells: BTreeMap<u32, usize> = BTreeMap::new();
        let mut borders: BTreeMap<u32, BTreeMap<u32, usize>> = BTreeMap::new();
        let mut outside: BTreeMap<u32, usize> = BTreeMap::new();
        for c in (0..n).filter(|&c| label[c] != u32::MAX) {
            let l = label[c];
            *cells.entry(l).or_default() += 1;
            let (x, y) = (c % self.w, c / self.w);
            let around = [
                (x > 0).then(|| c - 1),
                (x + 1 < self.w).then(|| c + 1),
                (y > 0).then(|| c - self.w),
                (y + 1 < self.h).then(|| c + self.w),
            ];
            for other in around {
                match other.map(|o| label[o]) {
                    Some(m) if m == l => {}
                    Some(m) if m != u32::MAX => {
                        *borders.entry(l).or_default().entry(m).or_default() += 1;
                    }
                    _ => *outside.entry(l).or_default() += 1,
                }
            }
        }
        let small =
            |cells: usize, border: usize| cells < LEAST || (cells as f32) < THIN * border as f32;
        let border = |l: u32,
                      borders: &BTreeMap<u32, BTreeMap<u32, usize>>,
                      outside: &BTreeMap<u32, usize>| {
            borders.get(&l).map_or(0, |b| b.values().sum::<usize>())
                + outside.get(&l).copied().unwrap_or(0)
        };
        let mut heap: BinaryHeap<Reverse<(usize, u32)>> =
            cells.iter().map(|(&l, &c)| Reverse((c, l))).collect();
        // Where each piece went.
        let mut into: BTreeMap<u32, u32> = BTreeMap::new();
        while let Some(Reverse((count, l))) = heap.pop() {
            if cells.get(&l) != Some(&count) || !small(count, border(l, &borders, &outside)) {
                continue;
            }
            // The neighbour with the longest shared border (the lowest label of equals).
            let Some((&target, _)) = (borders.get(&l).into_iter().flatten())
                .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
            else {
                continue;
            };
            let mine = borders.remove(&l).unwrap_or_default();
            for (&m, &length) in &mine {
                let theirs = borders.entry(m).or_default();
                theirs.remove(&l);
                if m != target {
                    *theirs.entry(target).or_default() += length;
                    *borders.entry(target).or_default().entry(m).or_default() += length;
                }
            }
            if let Some(o) = outside.remove(&l) {
                *outside.entry(target).or_default() += o;
            }
            let total = cells.remove(&l).unwrap_or(0) + cells[&target];
            cells.insert(target, total);
            into.insert(l, target);
            heap.push(Reverse((total, target)));
        }
        let find = |mut l: u32| {
            while let Some(&next) = into.get(&l) {
                l = next;
            }
            l
        };
        for l in label.iter_mut().filter(|l| **l != u32::MAX) {
            *l = find(*l);
        }
    }

    /// Moves the borders to where the colours change: the smoothing blurs them by
    /// `SMOOTH` cells, so each cell within `REFINE` of another piece takes the piece among
    /// those round it whose mean colour is nearest its own (over the 3 × 3 round it).
    fn refine(&self, label: &mut [u32]) {
        let mut sums: BTreeMap<u32, ([f64; 3], f64)> = BTreeMap::new();
        for c in (0..self.w * self.h).filter(|&c| label[c] != u32::MAX) {
            if let Some(colour) = self.colour[c] {
                let s = sums.entry(label[c]).or_default();
                for i in 0..3 {
                    s.0[i] += f64::from(colour[i]);
                }
                s.1 += 1.0;
            }
        }
        let means: BTreeMap<u32, [f32; 3]> = (sums.into_iter())
            .map(|(l, (s, n))| (l, s.map(|v| (v / n.max(1.0)) as f32)))
            .collect();
        let before = label.to_vec();
        let (w, h) = (self.w as i64, self.h as i64);
        for c in (0..self.w * self.h).filter(|&c| before[c] != u32::MAX) {
            let (x, y) = ((c % self.w) as i64, (c / self.w) as i64);
            let mut near = std::collections::BTreeSet::new();
            let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
            for v in (y - REFINE).max(0)..=(y + REFINE).min(h - 1) {
                for u in (x - REFINE).max(0)..=(x + REFINE).min(w - 1) {
                    let k = (v * w + u) as usize;
                    if before[k] == u32::MAX {
                        continue;
                    }
                    near.insert(before[k]);
                    if (u - x).abs() <= 1
                        && (v - y).abs() <= 1
                        && let Some(colour) = self.colour[k]
                    {
                        for i in 0..3 {
                            sum[i] += colour[i];
                        }
                        n += 1.0;
                    }
                }
            }
            if near.len() < 2 || n == 0.0 {
                continue;
            }
            let own = sum.map(|s| s / n);
            let distance = |l: &u32| {
                means.get(l).map_or(f32::MAX, |m| {
                    (0..3).map(|i| (m[i] - own[i]).powi(2)).sum::<f32>()
                })
            };
            if let Some(&best) = near
                .iter()
                .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            {
                label[c] = best;
            }
        }
    }

    /// Makes the borders between strips straight lines: per pair of neighbouring pieces
    /// (in order), a line fitted through their border; within `BAND` of it (and along its
    /// length) the cells take the side's piece. A border that isn't straight (off its
    /// line by over `CROOKED` cells, RMS) is no field's edge: the smaller piece joins the
    /// larger. Until nothing changes (at most a few rounds).
    fn straighten(&self, label: &mut [u32]) {
        for _ in 0..4 {
            // The border's points (between two cells' middles) per pair of pieces.
            let mut borders: BTreeMap<(u32, u32), Vec<(f32, f32)>> = BTreeMap::new();
            for c in (0..self.w * self.h).filter(|&c| label[c] != u32::MAX) {
                let (x, y) = (c % self.w, c / self.w);
                let mut look = |o: usize, at: (f32, f32)| {
                    let (a, b) = (label[c], label[o]);
                    if b != u32::MAX && a != b {
                        borders.entry((a.min(b), a.max(b))).or_default().push(at);
                    }
                };
                if x + 1 < self.w {
                    look(c + 1, (x as f32 + 1.0, y as f32 + 0.5));
                }
                if y + 1 < self.h {
                    look(c + self.w, (x as f32 + 0.5, y as f32 + 1.0));
                }
            }
            let mut changed = false;
            for (&(a, b), points) in &borders {
                // Both still there (an earlier pair's merge may have taken one).
                if !label.contains(&a) || !label.contains(&b) {
                    continue;
                }
                let n = points.len() as f32;
                let mean = points
                    .iter()
                    .fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
                let (mut xx, mut xy, mut yy) = (0.0f32, 0.0f32, 0.0f32);
                for p in points {
                    let (dx, dy) = (p.0 - mean.0, p.1 - mean.1);
                    (xx, xy, yy) = (xx + dx * dx, xy + dx * dy, yy + dy * dy);
                }
                // The principal direction, and the spread across it.
                let angle = 0.5 * (2.0 * xy).atan2(xx - yy);
                let (ux, uy) = (angle.cos(), angle.sin());
                let across = |p: (f32, f32)| (p.0 - mean.0) * -uy + (p.1 - mean.1) * ux;
                let along = |p: (f32, f32)| (p.0 - mean.0) * ux + (p.1 - mean.1) * uy;
                let rms = (points.iter().map(|&p| across(p).powi(2)).sum::<f32>() / n).sqrt();
                if rms > CROOKED {
                    let size = |l: u32| label.iter().filter(|&&m| m == l).count();
                    let (keep, gone) = if size(a) >= size(b) { (a, b) } else { (b, a) };
                    for l in label.iter_mut().filter(|l| **l == gone) {
                        *l = keep;
                    }
                    changed = true;
                    continue;
                }
                let (lo, hi) = points.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &p| {
                    (lo.min(along(p)), hi.max(along(p)))
                });
                // Which side each piece is on: where most of its cells near the border are.
                let mut side = 0.0f32;
                let mut band = Vec::new();
                for c in (0..self.w * self.h).filter(|&c| label[c] == a || label[c] == b) {
                    let p = ((c % self.w) as f32 + 0.5, (c / self.w) as f32 + 0.5);
                    let (d, t) = (across(p), along(p));
                    if d.abs() <= BAND && (lo - 1.0..=hi + 1.0).contains(&t) {
                        side += if label[c] == a { d } else { -d };
                        band.push((c, d));
                    }
                }
                let a_side = side >= 0.0;
                for (c, d) in band {
                    let to = if (d >= 0.0) == a_side { a } else { b };
                    if label[c] != to {
                        label[c] = to;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// Each cell takes the piece most of the field's cells in the 3 × 3 round it are of
    /// (its own on a tie).
    fn even(&self, label: &mut [u32]) {
        let before = label.to_vec();
        for c in (0..self.w * self.h).filter(|&c| before[c] != u32::MAX) {
            let (x, y) = (c % self.w, c / self.w);
            let mut counts: BTreeMap<u32, usize> = BTreeMap::new();
            for v in y.saturating_sub(1)..=(y + 1).min(self.h - 1) {
                for u in x.saturating_sub(1)..=(x + 1).min(self.w - 1) {
                    let l = before[v * self.w + u];
                    if l != u32::MAX {
                        *counts.entry(l).or_default() += 1;
                    }
                }
            }
            let own = counts[&before[c]];
            if let Some((&best, &count)) =
                counts.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
                && count > own
                && count >= 5
            {
                label[c] = best;
            }
        }
    }
}

/// The field class a strip of this colour (sRGB) is. Gerach's photo is of high summer,
/// most fields harvested: green crop where it's green at all (beet, maize, grass; dull
/// greens too), else ploughed where it's dark (`DARKEST`), ripe grain where it's a deep
/// yellow (`YELLOW`, a standing crop), stubble where it's pale.
pub fn class_of(rgb: [f32; 3]) -> u8 {
    let [r, g, b] = rgb;
    let sum = (r + g + b).max(1.0);
    // Green against red, and how yellow (red and green over blue).
    let green = (g - r) / sum;
    let yellow = ((r + g) / 2.0 - b) / sum;
    if green > GREEN {
        class::GREEN_CROP
    } else if sum / 3.0 < DARKEST {
        class::PLOUGHED
    } else if yellow > YELLOW {
        class::FARMLAND
    } else {
        class::STUBBLE
    }
}

/// Greener than this ((g − r) / (r + g + b)) is a green crop.
const GREEN: f32 = 0.005;
/// Darker than this (the mean of R, G, B, 0–255) is ploughed soil.
const DARKEST: f32 = 135.0;
/// Yellower than this (((r + g) / 2 − b) / (r + g + b)) is a standing ripe crop.
const YELLOW: f32 = 0.075;

#[cfg(test)]
mod tests {
    use super::*;

    /// A field of three strips side by side (green, brown, yellow), with noise, a sliver
    /// of a different colour along its edge and a small blob in the middle one.
    fn three_strips() -> Field {
        let (w, h) = (60, 80);
        let mut colour = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let noise = ((x * 7 + y * 13) % 11) as f32 - 5.0;
                let base = match x {
                    0..2 => [200.0, 200.0, 200.0],
                    2..22 => [90.0, 130.0, 60.0],
                    22..40 if (40..44).contains(&y) && (28..32).contains(&x) => [40.0, 40.0, 40.0],
                    22..40 => [120.0, 95.0, 75.0],
                    _ => [200.0, 175.0, 110.0],
                };
                colour.push(Some(base.map(|v| v + noise)));
            }
        }
        Field {
            w,
            h,
            inside: vec![true; w * h],
            colour,
        }
    }

    #[test]
    fn a_field_splits_into_its_strips_the_same_every_time() {
        let field = three_strips();
        let (label, strips) = field.split();
        assert_eq!(strips.len(), 3, "{strips:?}");
        assert_eq!(
            strips.iter().map(|s| s.cells).sum::<usize>(),
            field.w * field.h
        );
        assert!(label.iter().all(|&l| l < 3));
        let classes: Vec<u8> = strips.iter().map(|s| class_of(s.colour.unwrap())).collect();
        assert_eq!(
            classes,
            [class::GREEN_CROP, class::PLOUGHED, class::FARMLAND]
        );
        // The middle of each strip is its own.
        let at = |x: usize, y: usize| label[y * field.w + x];
        assert!(at(10, 10) != at(30, 10) && at(30, 10) != at(50, 10));
        assert_eq!(at(30, 42), at(30, 10), "the blob is merged");
        assert_eq!(at(0, 5), at(10, 5), "the sliver is merged");
        // The borders are straight: every row changes strip at the same columns.
        for y in 0..field.h {
            assert!(
                at(21, y) == at(10, 10) && at(22, y) == at(30, 10),
                "row {y}: {:?}",
                (18..44).map(|x| at(x, y)).collect::<Vec<_>>()
            );
            assert!(
                at(39, y) == at(30, 10) && at(40, y) == at(50, 10),
                "row {y}"
            );
        }
        assert_eq!(field.split(), (label, strips));
    }

    #[test]
    fn a_field_of_one_colour_stays_whole() {
        let (w, h) = (40, 30);
        let mut inside = vec![true; w * h];
        // An L shape.
        for y in 0..15 {
            for x in 20..40 {
                inside[y * w + x] = false;
            }
        }
        let field = Field {
            w,
            h,
            colour: (0..w * h)
                .map(|c| Some([180.0 + (c % 5) as f32, 160.0, 100.0]))
                .collect(),
            inside,
        };
        let (label, strips) = field.split();
        assert_eq!(strips.len(), 1);
        assert_eq!(strips[0].cells, field.inside.iter().filter(|&&i| i).count());
        assert!((0..w * h).all(|c| (label[c] == 0) == field.inside[c]));
    }
}
