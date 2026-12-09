//! The chunks chosen for the map (`map/<name>.chunks`): the grid they're on, the
//! selection with its undo, the file, and what the selection's edge will be (the distance
//! to the nearest chunk that's out, narrow parts and islands).

use bevy::prelude::*;

use super::protect::Protected;
pub use crate::terrain::grid::MOST_REACH;
use crate::terrain::{Terrain, grid::LOOK};

/// The chunk grid: fixed by the frame's centre, chunk (0, 0) with its corner at the chunk
/// list's `origin` (the baked map's, `Terrain::grid_origin`, without a list; Gerach:
/// (−4800, −4224)); indices run any way, negative too, as far as `MOST_REACH`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// The corner of chunk (0, 0) (map x, z).
    pub origin: Vec2,
    /// A chunk's side (m).
    pub side: f32,
    /// The chunks within reach: from `lo`, `size` of them along x and z.
    pub lo: IVec2,
    pub size: IVec2,
}

impl Grid {
    /// The grid of a baked map.
    pub fn of(terrain: &Terrain) -> Grid {
        Grid::new(terrain.grid_origin(), terrain.chunk_side())
    }

    /// The grid with chunk (0, 0)'s corner at `origin`.
    pub fn new(origin: Vec2, side: f32) -> Grid {
        let lo = ((Vec2::splat(-MOST_REACH) - origin) / side)
            .ceil()
            .as_ivec2();
        let hi = ((Vec2::splat(MOST_REACH) - origin) / side)
            .floor()
            .as_ivec2()
            - IVec2::ONE;
        Grid {
            origin,
            side,
            lo,
            size: hi - lo + IVec2::ONE,
        }
    }

    /// The chunk the map point `p` is in (whether within reach or not).
    pub fn chunk_at(&self, p: Vec2) -> IVec2 {
        ((p - self.origin) / self.side).floor().as_ivec2()
    }

    /// A chunk's corners (min, max; map x, z).
    pub fn rect(&self, c: IVec2) -> (Vec2, Vec2) {
        let lo = self.origin + c.as_vec2() * self.side;
        (lo, lo + Vec2::splat(self.side))
    }

    /// Whether a chunk is within reach (`MOST_REACH`).
    pub fn within(&self, c: IVec2) -> bool {
        let o = c - self.lo;
        o.x >= 0 && o.y >= 0 && o.x < self.size.x && o.y < self.size.y
    }

    fn index(&self, c: IVec2) -> Option<usize> {
        let o = c - self.lo;
        self.within(c).then(|| (o.y * self.size.x + o.x) as usize)
    }

    fn chunk(&self, index: usize) -> IVec2 {
        let i = index as i32;
        self.lo + IVec2::new(i % self.size.x, i / self.size.x)
    }

    /// The reach's corners (min, max; map x, z).
    pub fn reach(&self) -> (Vec2, Vec2) {
        let lo = self.rect(self.lo).0;
        (lo, self.rect(self.lo + self.size - IVec2::ONE).1)
    }
}

/// The chunks chosen, with undo and redo.
#[derive(Clone)]
pub struct Chunks {
    pub grid: Grid,
    inside: Vec<bool>,
    /// Per chunk (as `inside`): in the baked map (`Terrain::has_chunk`).
    baked: Vec<bool>,
    /// Each step: the chunks it changed (index) and what they were before.
    undo: Vec<Vec<(usize, bool)>>,
    redo: Vec<Vec<(usize, bool)>>,
    /// Counts every change (undo and redo too), for what's worked out from the selection.
    pub revision: u64,
    /// The revision last saved or loaded.
    pub saved: u64,
}

impl Chunks {
    /// None chosen (and none baked).
    pub fn empty(grid: Grid) -> Chunks {
        let count = (grid.size.x * grid.size.y) as usize;
        Chunks {
            grid,
            inside: vec![false; count],
            baked: vec![false; count],
            undo: Vec::new(),
            redo: Vec::new(),
            revision: 0,
            saved: 0,
        }
    }

    /// The baked map's chunks, as the map is today.
    pub fn baked(terrain: &Terrain) -> Chunks {
        let mut chunks = Chunks::empty(Grid::of(terrain));
        chunks.mark_baked(terrain);
        chunks.inside = chunks.baked.clone();
        chunks
    }

    /// Takes which chunks are baked from the map (after a bake, too).
    pub fn mark_baked(&mut self, terrain: &Terrain) {
        self.baked.fill(false);
        let (first, _) = terrain.grid_chunks();
        let width = terrain.chunks_x();
        for index in (0..terrain.chunk_count()).filter(|&i| terrain.has_chunk(i)) {
            // The terrain's grid and this one may differ (a list with its own origin).
            let c = first + IVec2::new((index % width) as i32, (index / width) as i32);
            let at = terrain.grid_origin() + (c.as_vec2() + 0.5) * terrain.chunk_side();
            if let Some(i) = self.grid.index(self.grid.chunk_at(at)) {
                self.baked[i] = true;
            }
        }
    }

    /// Whether a chunk is in the baked map.
    pub fn is_baked(&self, c: IVec2) -> bool {
        self.grid.index(c).is_some_and(|i| self.baked[i])
    }

    /// The chunks in these rectangles (`[x0, z0, x1, z1]`, inclusive), as far as within
    /// reach.
    pub fn from_rects(grid: Grid, rects: &[[i32; 4]]) -> Chunks {
        let mut chunks = Chunks::empty(grid);
        for &[x0, z0, x1, z1] in rects {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    if let Some(i) = grid.index(IVec2::new(x, z)) {
                        chunks.inside[i] = true;
                    }
                }
            }
        }
        chunks
    }

    pub fn has(&self, c: IVec2) -> bool {
        self.grid.index(c).is_some_and(|i| self.inside[i])
    }

    /// The chunks chosen.
    pub fn iter(&self) -> impl Iterator<Item = IVec2> + '_ {
        (self.inside.iter().enumerate())
            .filter(|(_, inside)| **inside)
            .map(|(i, _)| self.grid.chunk(i))
    }

    pub fn count(&self) -> usize {
        self.inside.iter().filter(|i| **i).count()
    }

    /// Chunks chosen but not baked, and baked but not chosen.
    pub fn changes(&self) -> (usize, usize) {
        let pairs = self.inside.iter().zip(&self.baked);
        let added = pairs.clone().filter(|(i, b)| **i && !**b).count();
        let removed = pairs.filter(|(i, b)| !**i && **b).count();
        (added, removed)
    }

    pub fn dirty(&self) -> bool {
        self.revision != self.saved
    }

    /// Sets chunks in or out as one undo step (chunks out of reach are skipped); how many
    /// changed.
    pub fn set(&mut self, changes: impl IntoIterator<Item = (IVec2, bool)>) -> usize {
        let mut step = Vec::new();
        for (c, inside) in changes {
            if let Some(i) = self.grid.index(c)
                && self.inside[i] != inside
            {
                step.push((i, self.inside[i]));
                self.inside[i] = inside;
            }
        }
        let changed = step.len();
        if changed > 0 {
            self.undo.push(step);
            self.redo.clear();
            self.revision += 1;
        }
        changed
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Takes back the last step; whether there was one.
    pub fn undo(&mut self) -> bool {
        let Some(step) = self.undo.pop() else {
            return false;
        };
        let back = self.apply(step);
        self.redo.push(back);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(step) = self.redo.pop() else {
            return false;
        };
        let back = self.apply(step);
        self.undo.push(back);
        true
    }

    /// Puts the chunks of a step back as they were; the step that undoes that.
    fn apply(&mut self, step: Vec<(usize, bool)>) -> Vec<(usize, bool)> {
        self.revision += 1;
        (step.into_iter().rev())
            .map(|(i, was)| (i, std::mem::replace(&mut self.inside[i], was)))
            .collect()
    }

    /// A chunk in or out (a click): in if it's out; out if it's in and nothing placed
    /// holds it, else why not. Out of reach: nothing.
    pub fn toggle(&mut self, c: IVec2, protected: &Protected) -> Result<(), String> {
        if !self.grid.within(c) {
            return Err(format!(
                "chunk {} {} is more than {:.0} km out",
                c.x,
                c.y,
                MOST_REACH / 1000.0
            ));
        }
        if self.has(c) {
            if let Some(why) = protected.why(c) {
                return Err(format!("chunk {} {} holds {why}", c.x, c.y));
            }
            self.set([(c, false)]);
        } else {
            self.set([(c, true)]);
        }
        Ok(())
    }

    /// Adds the chunks of the rectangle from `a` to `b` (as far as within reach).
    pub fn add(&mut self, a: IVec2, b: IVec2) -> usize {
        self.set(rect(a, b).map(|c| (c, true)))
    }

    /// Takes away the chunks of the rectangle from `a` to `b` but those something placed
    /// holds; how many went, and why one was kept (the first found).
    pub fn take_away(
        &mut self,
        a: IVec2,
        b: IVec2,
        protected: &Protected,
    ) -> (usize, Option<String>) {
        let mut kept = None;
        let mut out = Vec::new();
        for c in rect(a, b).filter(|c| self.has(*c)) {
            match protected.why(c) {
                Some(why) => {
                    kept.get_or_insert_with(|| format!("chunk {} {} holds {why}", c.x, c.y));
                }
                None => out.push((c, false)),
            }
        }
        (self.set(out), kept)
    }

    /// The chosen chunks as rectangles (`[x0, z0, x1, z1]`, inclusive): runs along x per
    /// row, a run going on down while the next row has the same.
    pub fn rects(&self) -> Vec<[i32; 4]> {
        let g = self.grid;
        let mut done = Vec::new();
        // Open rectangles by their run (x0, x1): started at row z0.
        let mut open: Vec<[i32; 3]> = Vec::new();
        for z in g.lo.y..g.lo.y + g.size.y + 1 {
            let mut runs = Vec::new();
            let mut x = g.lo.x;
            while z < g.lo.y + g.size.y && x < g.lo.x + g.size.x {
                if self.has(IVec2::new(x, z)) {
                    let x0 = x;
                    while self.has(IVec2::new(x + 1, z)) {
                        x += 1;
                    }
                    runs.push([x0, x]);
                }
                x += 1;
            }
            open.retain(|&[x0, x1, z0]| {
                let goes_on = runs.contains(&[x0, x1]);
                if !goes_on {
                    done.push([x0, z0, x1, z - 1]);
                }
                goes_on
            });
            for [x0, x1] in runs {
                if !open.iter().any(|o| o[0] == x0 && o[1] == x1) {
                    open.push([x0, x1, z]);
                }
            }
        }
        done.sort_by_key(|&[x0, z0, ..]| (z0, x0));
        done
    }

    /// The file's text: a comment, then one rectangle per line.
    pub fn write(&self) -> String {
        let mut text = String::from(HEADER);
        let o = self.grid.origin;
        text += &format!("origin {} {}\n", o.x, o.y);
        for [x0, z0, x1, z1] in self.rects() {
            text += &format!("{x0} {z0} {x1} {z1}\n");
        }
        text
    }

    /// Reads a chunk list: its grid's origin (`origin x z`, map metres, if given) and its
    /// rectangles (`x0 z0 x1 z1` a line, inclusive); `#` comments.
    pub fn parse(text: &str) -> Result<(Option<Vec2>, Vec<[i32; 4]>), String> {
        let mut origin = None;
        let mut rects = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix("origin") {
                let wrong = || format!("line {}: not `origin x z`: {line}", n + 1);
                let numbers: Vec<f32> = (rest.split_whitespace().map(str::parse))
                    .collect::<Result<_, _>>()
                    .map_err(|_| wrong())?;
                let [x, z] = numbers[..] else {
                    return Err(wrong());
                };
                origin = Some(Vec2::new(x, z));
                continue;
            }
            let wrong = || format!("line {}: not `x0 z0 x1 z1`: {line}", n + 1);
            let numbers: Vec<i32> = (line.split_whitespace().map(str::parse))
                .collect::<Result<_, _>>()
                .map_err(|_| wrong())?;
            let [x0, z0, x1, z1] = numbers[..] else {
                return Err(wrong());
            };
            if x1 < x0 || z1 < z0 {
                return Err(format!("line {}: an empty rectangle: {line}", n + 1));
            }
            rects.push([x0, z0, x1, z1]);
        }
        Ok((origin, rects))
    }

    /// How far `p` is from the nearest chunk that's out (m; 0 in one), up to `LOOK`
    /// chunks: farther is reported as that. The game's measure
    /// (`terrain::grid::distance_out`, as `Terrain::edge_distance`).
    pub fn distance_out(&self, p: Vec2) -> f32 {
        crate::terrain::grid::distance_out(self.grid.origin, self.grid.side, |c| self.has(c), p)
    }

    /// Whether a chunk is in and has a chunk out within `LOOK` (the band along the
    /// edge, where the edge's lines can be).
    pub fn near_edge(&self, c: IVec2) -> bool {
        self.has(c)
            && (-LOOK..=LOOK).any(|dz| (-LOOK..=LOOK).any(|dx| !self.has(c + IVec2::new(dx, dz))))
    }

    /// Chunks in no 3 × 3 block of chosen chunks: parts under 3 chunks wide, where the
    /// edge's barricades from both sides would meet (no barricades inside).
    pub fn narrow(&self) -> Vec<IVec2> {
        let mut wide = vec![false; self.inside.len()];
        for c in self.iter() {
            let block = (0..3).all(|dz| (0..3).all(|dx| self.has(c + IVec2::new(dx, dz))));
            if block {
                for dz in 0..3 {
                    for dx in 0..3 {
                        if let Some(i) = self.grid.index(c + IVec2::new(dx, dz)) {
                            wide[i] = true;
                        }
                    }
                }
            }
        }
        self.iter()
            .filter(|c| self.grid.index(*c).is_some_and(|i| !wide[i]))
            .collect()
    }

    /// The parts of the selection not touching the largest one (side by side: corners
    /// don't count), each a list of its chunks.
    pub fn islands(&self) -> Vec<Vec<IVec2>> {
        let mut part = vec![usize::MAX; self.inside.len()];
        let mut parts: Vec<Vec<IVec2>> = Vec::new();
        for start in self.iter() {
            let i = self
                .grid
                .index(start)
                .expect("chosen chunks are within reach");
            if part[i] != usize::MAX {
                continue;
            }
            let n = parts.len();
            let mut members = vec![start];
            part[i] = n;
            let mut k = 0;
            while k < members.len() {
                let c = members[k];
                k += 1;
                for d in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
                    if let Some(j) = self.grid.index(c + d)
                        && self.inside[j]
                        && part[j] == usize::MAX
                    {
                        part[j] = n;
                        members.push(c + d);
                    }
                }
            }
            parts.push(members);
        }
        if let Some(main) = (0..parts.len()).max_by_key(|&p| parts[p].len()) {
            parts.swap_remove(main);
        }
        parts
    }
}

/// The chunks of the rectangle with corners `a` and `b` (inclusive, either way round).
pub fn rect(a: IVec2, b: IVec2) -> impl Iterator<Item = IVec2> {
    let (lo, hi) = (a.min(b), a.max(b));
    (lo.y..=hi.y).flat_map(move |z| (lo.x..=hi.x).map(move |x| IVec2::new(x, z)))
}

const HEADER: &str = "\
# The chunks on the map (written by the map editor's chunk view, C; see \"Chunks\" in
# src/editor/CLAUDE.md): rectangles of chunk indices, `x0 z0 x1 z1` a line, inclusive.
# Chunks are 96 m; chunk (0, 0) has its corner at `origin` (metres from the frame's
# centre; never moves, so positions stay), and the grid runs on any way from there
# (negative indices too). The bake bakes exactly these (`bake … map/<name>.chunks …`).
";

#[cfg(test)]
mod tests {
    use super::*;

    /// Gerach's grid: chunks of 96 m from (−4800, −4224).
    fn grid() -> Grid {
        Grid::new(Vec2::new(-4800.0, -4224.0), 96.0)
    }

    /// Gerach as it was, 100 × 88 chunks, all baked.
    fn rectangle(g: Grid) -> Chunks {
        let mut chunks = Chunks::from_rects(g, &[[0, 0, 99, 87]]);
        chunks.baked = chunks.inside.clone();
        chunks
    }

    #[test]
    fn the_grid_reaches_16_km_and_matches_the_baked_map() {
        let g = grid();
        assert_eq!(g, Grid::of(&Terrain::baked()));
        let (lo, hi) = g.reach();
        assert!(lo.min_element() >= -MOST_REACH && hi.max_element() <= MOST_REACH);
        assert!(lo.max_element() < -MOST_REACH + 96.0 && hi.min_element() > MOST_REACH - 96.0);
        assert!(g.within(IVec2::new(-116, -122)) && !g.within(IVec2::new(-117, 0)));
        assert_eq!(g.chunk_at(Vec2::new(-4800.0, -4224.0)), IVec2::ZERO);
        assert_eq!(g.chunk_at(Vec2::new(-4801.0, 0.0)), IVec2::new(-1, 44));
    }

    /// The file's rectangles are merged (rows of the same run join), read back the
    /// same, and today's map is one line.
    #[test]
    fn the_chunk_list_round_trips_merged() {
        let g = grid();
        let today = rectangle(g);
        assert_eq!(today.rects(), vec![[0, 0, 99, 87]]);
        assert_eq!(today.count(), 8800);
        let mut chunks = Chunks::empty(g);
        // An L of two rectangles, a lone chunk at negative indices, and one rectangle given
        // as two overlapping ones.
        chunks.add(IVec2::new(0, 0), IVec2::new(9, 2));
        chunks.add(IVec2::new(0, 3), IVec2::new(2, 7));
        chunks.add(IVec2::new(-30, -5), IVec2::new(-30, -5));
        chunks.add(IVec2::new(20, 20), IVec2::new(25, 22));
        chunks.add(IVec2::new(23, 20), IVec2::new(29, 22));
        assert_eq!(
            chunks.rects(),
            vec![
                [-30, -5, -30, -5],
                [0, 0, 9, 2],
                [0, 3, 2, 7],
                [20, 20, 29, 22]
            ]
        );
        let text = chunks.write();
        assert!(text.contains("\norigin -4800 -4224\n"), "{text}");
        let (origin, rects) = Chunks::parse(&text).unwrap();
        assert_eq!(origin, Some(g.origin));
        let back = Chunks::from_rects(g, &rects);
        assert_eq!(back.inside, chunks.inside);
        assert_eq!(back.write(), text);
        assert!(Chunks::parse("1 2 3").is_err() && Chunks::parse("5 0 4 0").is_err());
        assert!(Chunks::parse("origin 1").is_err());
        assert_eq!(
            Chunks::parse("# c\n\n1 2 3 4 # d\n"),
            Ok((None, vec![[1, 2, 3, 4]]))
        );
        // Gerach's own list is on its grid.
        let gerach = std::fs::read_to_string(crate::editor::repo_file("map/gerach.chunks"));
        let (origin, _) = Chunks::parse(&gerach.unwrap()).unwrap();
        assert_eq!(origin, Some(g.origin));
    }

    #[test]
    fn steps_undo_and_redo() {
        let mut chunks = rectangle(grid());
        let none = Protected::default();
        chunks.add(IVec2::new(100, 0), IVec2::new(101, 1));
        chunks.toggle(IVec2::new(5, 5), &none).unwrap();
        assert_eq!(chunks.changes(), (4, 1));
        // Adding what's in already is no step.
        assert_eq!(chunks.add(IVec2::new(0, 0), IVec2::new(3, 3)), 0);
        assert!(chunks.undo());
        assert!(chunks.has(IVec2::new(5, 5)));
        assert!(chunks.undo());
        assert_eq!(chunks.changes(), (0, 0));
        assert!(!chunks.undo());
        assert!(chunks.redo() && chunks.has(IVec2::new(101, 1)));
        chunks.toggle(IVec2::new(7, 7), &none).unwrap();
        assert!(!chunks.can_redo(), "a new step drops what was undone");
        assert!(chunks.dirty());
    }

    /// On an L-shaped selection the distance to the edge is to the nearest chunk out,
    /// round its inner corner too, and the narrow arm and an island are found.
    #[test]
    fn the_edge_distance_follows_an_l() {
        let g = grid();
        let mut chunks = Chunks::empty(g);
        // The L: 10 × 3 chunks along x, and 3 × 10 down from its left end.
        chunks.add(IVec2::new(0, 0), IVec2::new(9, 2));
        chunks.add(IVec2::new(0, 3), IVec2::new(2, 9));
        let at = |x: f32, z: f32| g.origin + Vec2::new(x, z);
        // In the middle of the arm along x: 1.5 chunks from its sides.
        assert!((chunks.distance_out(at(480.0, 144.0)) - 144.0).abs() < 1e-3);
        // Near the outer edge.
        assert!((chunks.distance_out(at(480.0, 20.0)) - 20.0).abs() < 1e-3);
        // Inside the inner corner (288, 288): to the corner, diagonally.
        let d = chunks.distance_out(at(268.0, 268.0));
        assert!((d - 20.0 * 2f32.sqrt()).abs() < 1e-3, "{d}");
        // Out: 0; in the far deep: capped.
        assert_eq!(chunks.distance_out(at(500.0, 500.0)), 0.0);
        assert_eq!(chunks.distance_out(at(-10.0, 10.0)), 0.0);
        let mut big = rectangle(g);
        assert_eq!(big.distance_out(at(4800.0, 4000.0)), 192.0);
        big.set([(IVec2::new(50, 40), false)]);
        // A hole has an edge like the outside.
        assert!((big.distance_out(at(4800.0, 4000.0)) - 64.0).abs() < 1e-3);

        assert!(chunks.narrow().is_empty(), "both arms are 3 chunks wide");
        chunks.set([(IVec2::new(2, 9), false), (IVec2::new(2, 8), false)]);
        let mut narrow = chunks.narrow();
        narrow.sort_by_key(|c| (c.y, c.x));
        assert_eq!(
            narrow,
            vec![
                IVec2::new(0, 8),
                IVec2::new(1, 8),
                IVec2::new(0, 9),
                IVec2::new(1, 9)
            ]
        );
        assert!(chunks.islands().is_empty());
        chunks.add(IVec2::new(20, 20), IVec2::new(21, 20));
        chunks.add(IVec2::new(10, 3), IVec2::new(10, 3));
        assert_eq!(chunks.islands().len(), 2, "a corner doesn't join");
    }
}
